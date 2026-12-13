//! The fictional demo municipality "Musterhausen" (PRD FR-42, FR-43).
//!
//! Only compiled with the `demo` feature, so production builds do not contain
//! it. The streets come from the fictional fixture; the statuses are made up so
//! that every status is visible on the map.

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use domain::PieceStatus;
use serde::Deserialize;
use serde_json::{Value, json};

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

/// Day of a demo collection when none is given: far in the future, so it stays open.
const DEFAULT_DAY: &str = "2099-12-31";

#[derive(Deserialize, Default)]
struct NewDemoCollection {
    /// `YYYY-MM-DD`; defaults to [`DEFAULT_DAY`].
    day: Option<String>,
}

/// Creates a collection on the demo municipality with a fresh area layout.
/// Without admin password: it only exists in demo builds that run in demo mode.
async fn create_collection(
    State(store): State<crate::web::SharedStore>,
    body: Option<Json<NewDemoCollection>>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    let day = body
        .and_then(|Json(b)| b.day)
        .unwrap_or_else(|| DEFAULT_DAY.to_owned());
    if domain::closing::parse_day(&day).is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    fn internal<E>(_: E) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }
    let mut store = store.lock().map_err(internal)?;
    let municipality = store
        .municipalities()
        .map_err(internal)?
        .into_iter()
        .find(|m| m.osm_relation_id == DEMO_RELATION_ID)
        .ok_or(StatusCode::NOT_FOUND)?;
    let layout = store
        .create_layout(municipality.id, "Demo-Gebietsaufteilung", None)
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    match store
        .create_collection(layout.id, &day, None, &crate::token::random_hex())
        .map_err(internal)?
    {
        crate::store::CreateOutcome::Created(c) => Ok((
            StatusCode::CREATED,
            Json(json!({ "token": c.token, "join_path": format!("/#join/{}", c.token) })),
        )),
        _ => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// `POST /demo/collections` (`{day?}`): a demo collection with a join link. The caller nests
/// this router under `/api`, and only when the server runs in demo mode (`PASAGO_DEMO=1`).
pub fn router(store: crate::web::SharedStore) -> Router {
    Router::new()
        .route("/demo/collections", post(create_collection))
        .with_state(store)
}

const DEMO_RELATION_ID: i64 = 424_242;

/// Imports Musterhausen from the fixture and sets some statuses.
///
/// # Errors
/// If the import or a status update fails.
pub fn seed(store: &mut Store) -> Result<(), ImportError> {
    let municipality = MunicipalityRef {
        osm_relation_id: DEMO_RELATION_ID,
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
