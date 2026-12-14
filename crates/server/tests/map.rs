//! The map data and the tile file as the browser gets them, on the fictional
//! demo municipality "Musterhausen".

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, http::Request};
use domain::PieceStatus;
use server::import::{ImportError, SourceStreet, StreetSource, import_municipality};
use server::overpass::parse_response;
use server::store::{MunicipalityRef, Store};
use server::web::{AppDirs, app};
use tower::ServiceExt;

const V1: &str = include_str!("fixtures/musterhausen_v1.json");

struct Canned;

impl StreetSource for Canned {
    fn fetch_streets(&self, _osm_relation_id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        Ok(parse_response(V1)?)
    }
}

fn store_with_musterhausen() -> (Store, i64) {
    let mut store = Store::open_in_memory().unwrap();
    let m = MunicipalityRef {
        osm_relation_id: 424_242,
        name: "Musterhausen".to_owned(),
    };
    let version = import_municipality(&mut store, &Canned, &m).unwrap();
    (store, version.id)
}

fn router(store: Store, tiles_dir: &std::path::Path) -> Router {
    app(
        Arc::new(Mutex::new(store)),
        &AppDirs {
            web: "does-not-exist".into(),
            tiles: tiles_dir.to_owned(),
        },
    )
}

async fn get_json(router: &Router, uri: &str) -> serde_json::Value {
    let response = router
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "{uri}");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn new_pieces_are_open_and_a_status_can_be_set() {
    let (mut store, version) = store_with_musterhausen();
    let before = store.pieces_with_status(version).unwrap();
    assert!(before.iter().all(|(_, s)| *s == PieceStatus::Open));

    store
        .set_piece_status(version, 1001, 0, PieceStatus::Collected)
        .unwrap();

    let after = store.pieces_with_status(version).unwrap();
    let changed: Vec<_> = after
        .iter()
        .filter(|(_, s)| *s != PieceStatus::Open)
        .map(|(p, s)| (p.osm_way_id, p.index, *s))
        .collect();
    assert_eq!(changed, vec![(1001, 0, PieceStatus::Collected)]);
}

#[tokio::test]
async fn the_municipalities_are_listed() {
    let (store, _) = store_with_musterhausen();
    let router = router(store, std::path::Path::new("."));
    let json = get_json(&router, "/api/municipalities").await;
    assert_eq!(json[0]["name"], "Musterhausen");
    assert!(json[0]["id"].is_i64());
}

#[tokio::test]
async fn the_pieces_of_the_latest_version_are_served_as_geojson_with_their_status() {
    let (mut store, version) = store_with_musterhausen();
    store
        .set_piece_status(version, 1001, 3, PieceStatus::Controlled)
        .unwrap();
    let router = router(store, std::path::Path::new("."));
    let municipality = get_json(&router, "/api/municipalities").await[0]["id"]
        .as_i64()
        .unwrap();

    let json = get_json(
        &router,
        &format!("/api/municipalities/{municipality}/pieces"),
    )
    .await;

    assert_eq!(json["type"], "FeatureCollection");
    let features = json["features"].as_array().unwrap();
    assert_eq!(features.len(), 24);
    let controlled: Vec<_> = features
        .iter()
        .filter(|f| f["properties"]["status"] == "controlled")
        .collect();
    assert_eq!(controlled.len(), 1);
    assert_eq!(controlled[0]["properties"]["street"], "Hauptstrasse");
    assert_eq!(controlled[0]["geometry"]["type"], "LineString");
    assert_eq!(
        features
            .iter()
            .filter(|f| f["properties"]["status"] == "open")
            .count(),
        23
    );
}

#[tokio::test]
async fn the_tile_file_is_served_with_range_support() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("demo.pmtiles"), b"0123456789").unwrap();
    let (store, _) = store_with_musterhausen();
    let router = router(store, dir.path());

    let response = router
        .oneshot(
            Request::get("/tiles/demo.pmtiles")
                .header("range", "bytes=2-5")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&body[..], b"2345");
}

#[tokio::test]
async fn health_check_answers_ok_and_the_built_page_is_served_at_the_root() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "<h1>fictional page</h1>").unwrap();
    let (store, _) = store_with_musterhausen();
    let router = app(
        Arc::new(Mutex::new(store)),
        &AppDirs {
            web: dir.path().to_owned(),
            tiles: "does-not-exist".into(),
        },
    );

    let health = router
        .clone()
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health.status(), 200);

    let page = router
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let body = axum::body::to_bytes(page.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&body[..], b"<h1>fictional page</h1>");
}

#[tokio::test]
async fn the_config_names_the_base_map_archive_of_the_tiles_directory() {
    let dir = std::env::temp_dir().join(format!("pasago-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let router = router(Store::open_in_memory().unwrap(), &dir);
    // No archive: the page learns that there is none.
    assert_eq!(
        get_json(&router, "/api/config").await["tiles_url"],
        serde_json::Value::Null
    );
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    std::fs::write(dir.join("zeta.pmtiles"), "x").unwrap();
    std::fs::write(dir.join("alpha.pmtiles"), "x").unwrap();
    assert_eq!(
        get_json(&router, "/api/config").await["tiles_url"],
        "/tiles/alpha.pmtiles"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
