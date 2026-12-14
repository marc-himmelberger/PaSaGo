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
    add_default_areas(&mut store, &layout).map_err(internal)?;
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

/// Names of the demo areas along the longer side of the municipality: west to east, or north to south.
const WEST_EAST: [&str; 3] = ["West", "Mitte", "Ost"];
const NORTH_SOUTH: [&str; 3] = ["Nord", "Mitte", "Süd"];

/// Splits the bounds of the layout's streets into three strips along the longer side and makes
/// each an area, so a demo shows claims and area bars. Data-driven: works for any municipality.
fn add_default_areas(
    store: &mut Store,
    layout: &crate::store::AreaLayout,
) -> Result<(), crate::store::StoreError> {
    let coords: Vec<_> = store
        .pieces(layout.version_id)?
        .into_iter()
        .flat_map(|p| p.geometry)
        .collect();
    if coords.is_empty() {
        return Ok(());
    }
    let fold = |f: fn(f64, f64) -> f64, init: f64, get: fn(&domain::Coord) -> f64| {
        coords.iter().map(get).fold(init, f)
    };
    let (west, east) = (
        fold(f64::min, f64::MAX, |c| c.lon),
        fold(f64::max, f64::MIN, |c| c.lon),
    );
    let (south, north) = (
        fold(f64::min, f64::MAX, |c| c.lat),
        fold(f64::max, f64::MIN, |c| c.lat),
    );
    // Degrees of longitude are shorter than degrees of latitude; compare in metres, roughly.
    let wide = (east - west) * south.to_radians().cos() >= north - south;
    let margin = 0.0002;
    let (lo, hi, names) = if wide {
        (west, east, WEST_EAST)
    } else {
        (south, north, NORTH_SOUTH)
    };
    let step = (hi - lo) / 3.0;
    for (i, name) in names.iter().enumerate() {
        let mut a = lo + step * i as f64;
        let mut b = lo + step * (i + 1) as f64;
        if i == 0 {
            a -= margin;
        }
        if i == 2 {
            b += margin;
        }
        let corner = |along: f64, across: f64| {
            if wide {
                domain::Coord {
                    lon: along,
                    lat: across,
                }
            } else {
                domain::Coord {
                    lon: across,
                    lat: along,
                }
            }
        };
        let (c0, c1) = if wide {
            (south - margin, north + margin)
        } else {
            (west - margin, east + margin)
        };
        let polygon = [corner(a, c0), corner(b, c0), corner(b, c1), corner(a, c1)];
        store.create_area(layout.id, name, &polygon)?;
    }
    Ok(())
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
