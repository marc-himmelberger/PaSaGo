//! The fictional demo municipality "Musterhausen" (PRD FR-42, FR-43).
//!
//! Only compiled with the `demo` feature, so production builds do not contain
//! it. The streets come from the fictional fixture; the statuses are made up so
//! that every status is visible on the map.

use domain::PieceStatus;

use crate::import::{ImportError, StreetSource, import_municipality};
use crate::overpass::parse_response;
use crate::store::{MunicipalityRef, Store};

const STREETS: &str = include_str!("../tests/fixtures/musterhausen_v1.json");

struct Fixture;

impl StreetSource for Fixture {
    fn fetch_streets(
        &self,
        _osm_relation_id: i64,
    ) -> Result<Vec<crate::import::SourceStreet>, ImportError> {
        Ok(parse_response(STREETS)?)
    }
}

/// Imports Musterhausen from the fixture and sets some statuses.
///
/// # Errors
/// If the import or a status update fails.
pub fn seed(store: &mut Store) -> Result<(), ImportError> {
    let municipality = MunicipalityRef {
        osm_relation_id: 424_242,
        name: "Musterhausen".to_owned(),
    };
    let version = import_municipality(store, &Fixture, &municipality)?;
    for index in 0..=3 {
        store.set_piece_status(version.id, 1001, index, PieceStatus::Controlled)?;
    }
    for index in 4..=6 {
        store.set_piece_status(version.id, 1001, index, PieceStatus::Collected)?;
    }
    store.set_piece_status(version.id, 1003, 1, PieceStatus::Excluded)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_is_present_in_the_demo_municipality() {
        let mut store = Store::open_in_memory().unwrap();
        seed(&mut store).unwrap();
        let version = store
            .versions(store.municipalities().unwrap()[0].id)
            .unwrap()[0]
            .id;
        let statuses: Vec<_> = store
            .pieces_with_status(version)
            .unwrap()
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        for status in PieceStatus::ALL {
            assert!(statuses.contains(&status), "{status:?} missing");
        }
    }
}
