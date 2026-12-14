//! Street data import on the fictional demo municipality "Musterhausen".

use server::import::{ImportError, StreetSource, import_municipality};
use server::overpass::parse_response;
use server::store::{MunicipalityRef, Store};

const V1: &str = include_str!("fixtures/musterhausen_v1.json");
const V2: &str = include_str!("fixtures/musterhausen_v2.json");

/// Serves a canned Overpass response instead of asking the network.
struct Canned(&'static str);

impl StreetSource for Canned {
    fn fetch_streets(
        &self,
        _osm_relation_id: i64,
    ) -> Result<Vec<server::import::SourceStreet>, ImportError> {
        Ok(parse_response(self.0)?)
    }
}

fn musterhausen() -> MunicipalityRef {
    MunicipalityRef {
        osm_relation_id: 424_242,
        name: "Musterhausen".to_owned(),
    }
}

fn piece_count(store: &Store, version_id: i64, street: &str) -> usize {
    store
        .pieces(version_id)
        .unwrap()
        .iter()
        .filter(|p| p.street_name.as_deref() == Some(street))
        .count()
}

#[test]
fn import_divides_the_streets_into_pieces_by_length() {
    let mut store = Store::open_in_memory().unwrap();
    let version = import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();

    assert_eq!(version.number, 1);
    assert_eq!(piece_count(&store, version.id, "Hauptstrasse"), 10); // 100 m
    assert_eq!(piece_count(&store, version.id, "Kurzgasse"), 1); // 18 m
    assert_eq!(piece_count(&store, version.id, "Mittelweg"), 3); // 28 m
    assert_eq!(piece_count(&store, version.id, "Bogenstrasse"), 6); // 60 m with a bend
    // Streets without a name are kept; streets without length are dropped.
    assert_eq!(store.pieces(version.id).unwrap().len(), 10 + 1 + 3 + 6 + 4);
    assert_eq!(
        store
            .pieces(version.id)
            .unwrap()
            .iter()
            .filter(|p| p.street_name.is_none())
            .count(),
        4
    );
}

#[test]
fn pieces_keep_their_geometry_and_length() {
    let mut store = Store::open_in_memory().unwrap();
    let version = import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    let kurzgasse = store
        .pieces(version.id)
        .unwrap()
        .into_iter()
        .find(|p| p.street_name.as_deref() == Some("Kurzgasse"))
        .unwrap();
    assert_eq!(kurzgasse.osm_way_id, 1002);
    assert_eq!(kurzgasse.index, 0);
    assert!((kurzgasse.length_m - 18.0).abs() < 0.1);
    assert_eq!(kurzgasse.geometry.len(), 2);
}

#[test]
fn a_second_import_creates_a_new_version_and_leaves_the_first_unchanged() {
    let mut store = Store::open_in_memory().unwrap();
    let first = import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    let before = store.pieces(first.id).unwrap();

    let second = import_municipality(&mut store, &Canned(V2), &musterhausen()).unwrap();

    assert_eq!(second.number, 2);
    assert_ne!(first.id, second.id);
    assert_eq!(first.municipality_id, second.municipality_id);
    assert_eq!(
        store.versions(first.municipality_id).unwrap(),
        vec![first.clone(), second.clone()]
    );
    assert_eq!(store.pieces(first.id).unwrap(), before);
}

#[test]
fn changed_source_data_is_imported_as_it_is_now() {
    let mut store = Store::open_in_memory().unwrap();
    import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    let second = import_municipality(&mut store, &Canned(V2), &musterhausen()).unwrap();

    // Split street: two ways with one name, pieces of 60 m and 40 m.
    assert_eq!(piece_count(&store, second.id, "Hauptstrasse"), 6 + 4);
    // Renamed street.
    assert_eq!(piece_count(&store, second.id, "Kurzgasse"), 0);
    assert_eq!(piece_count(&store, second.id, "Kurzweg"), 1);
    // New street, removed street.
    assert_eq!(piece_count(&store, second.id, "Neue Strasse"), 8);
    assert_eq!(piece_count(&store, second.id, "Mittelweg"), 0);
}

#[test]
fn the_same_municipality_is_not_created_twice() {
    let mut store = Store::open_in_memory().unwrap();
    import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    assert_eq!(store.municipalities().unwrap().len(), 1);
}

#[test]
fn an_empty_source_creates_no_version() {
    let mut store = Store::open_in_memory().unwrap();
    let first = import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap();
    let empty = Canned(r#"{"elements": []}"#);

    assert!(import_municipality(&mut store, &empty, &musterhausen()).is_err());
    assert_eq!(store.versions(first.municipality_id).unwrap(), vec![first]);
}

#[test]
fn versions_survive_reopening_the_database_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pasago.sqlite");
    let version = {
        let mut store = Store::open(&path).unwrap();
        import_municipality(&mut store, &Canned(V1), &musterhausen()).unwrap()
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.pieces(version.id).unwrap().len(), 24);
}

#[test]
fn a_response_that_is_not_overpass_json_is_an_error() {
    assert!(parse_response("<html>504 Gateway Time-out</html>").is_err());
}

#[test]
fn a_file_with_overpass_json_is_a_street_source() {
    // The local demo imports streets cut from an OSM extract, written in the Overpass shape.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("streets.json");
    std::fs::write(&path, V1).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let source = server::import::FileSource::new(&path);
    let version = import_municipality(&mut store, &source, &musterhausen()).unwrap();
    assert_eq!(piece_count(&store, version.id, "Hauptstrasse"), 10);
}

#[test]
fn a_missing_file_fails_the_import_without_a_version() {
    let mut store = Store::open_in_memory().unwrap();
    let source = server::import::FileSource::new("does-not-exist.json");
    let err = import_municipality(&mut store, &source, &musterhausen()).unwrap_err();
    assert!(matches!(err, ImportError::Fetch(_)), "{err}");
    assert!(store.municipalities().unwrap().is_empty());
}
