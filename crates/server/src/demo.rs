//! The fictional demo municipality "Musterhausen" (PRD FR-42, FR-43).
//!
//! Only compiled with the `demo` feature, so production builds do not contain
//! it. The streets come from the fictional fixture; the statuses are made up so
//! that every status is visible on the map.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use domain::{Coord, PieceStatus};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::import::{ImportError, StreetSource, import_municipality};
use crate::overpass::parse_response;
use crate::store::{Municipality, MunicipalityRef, Store};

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

/// What the demo routes know: the store and which municipality demo collections use.
#[derive(Clone)]
struct DemoState {
    store: crate::web::SharedStore,
    /// Name of the demo municipality (`PASAGO_DEMO_MUNICIPALITY`), compared without case.
    selection: Option<String>,
}

fn internal<E>(_: E) -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

/// The municipality demo collections are made on: the selected one by name; without selection
/// the fictional Musterhausen if present, else the first municipality in the database (so a
/// database with only local data is found without configuration).
fn demo_municipality(store: &Store, selection: Option<&str>) -> Result<Municipality, StatusCode> {
    let all = store.municipalities().map_err(internal)?;
    let found = match selection {
        Some(name) => all.into_iter().find(|m| m.name.eq_ignore_ascii_case(name)),
        None => {
            let (fixture, other): (Vec<_>, Vec<_>) = all
                .into_iter()
                .partition(|m| m.osm_relation_id == DEMO_RELATION_ID);
            fixture.into_iter().chain(other).next()
        }
    };
    found.ok_or(StatusCode::NOT_FOUND)
}

/// `GET /demo/info`: which municipality demo collections are made on (for the start page).
async fn info(State(state): State<DemoState>) -> Result<Json<Value>, StatusCode> {
    let store = state.store.lock().map_err(internal)?;
    let m = demo_municipality(&store, state.selection.as_deref())?;
    Ok(Json(json!({ "municipality": m.name })))
}

/// Four areas (north-west, north-east, south-west, south-east) that together cover the
/// bounding box `min`..`max`: the default layout of a municipality without a drawn one.
#[must_use]
pub fn quadrants(min: Coord, max: Coord) -> Vec<(&'static str, Vec<Coord>)> {
    let mid = Coord {
        lon: f64::midpoint(min.lon, max.lon),
        lat: f64::midpoint(min.lat, max.lat),
    };
    let rect = |west: f64, south: f64, east: f64, north: f64| {
        vec![
            Coord {
                lon: west,
                lat: south,
            },
            Coord {
                lon: east,
                lat: south,
            },
            Coord {
                lon: east,
                lat: north,
            },
            Coord {
                lon: west,
                lat: north,
            },
        ]
    };
    vec![
        ("Nordwest", rect(min.lon, mid.lat, mid.lon, max.lat)),
        ("Nordost", rect(mid.lon, mid.lat, max.lon, max.lat)),
        ("Südwest", rect(min.lon, min.lat, mid.lon, mid.lat)),
        ("Südost", rect(mid.lon, min.lat, max.lon, mid.lat)),
    ]
}

/// Bounding box of the pieces, and the street vertex nearest to its middle.
fn extent(pieces: &[crate::store::StoredPiece]) -> Option<(Coord, Coord, Coord)> {
    let all: Vec<Coord> = pieces
        .iter()
        .flat_map(|p| p.geometry.iter().copied())
        .collect();
    let first = *all.first()?;
    let (mut min, mut max) = (first, first);
    for c in &all {
        min = Coord {
            lon: min.lon.min(c.lon),
            lat: min.lat.min(c.lat),
        };
        max = Coord {
            lon: max.lon.max(c.lon),
            lat: max.lat.max(c.lat),
        };
    }
    let mid_lon = f64::midpoint(min.lon, max.lon);
    let mid_lat = f64::midpoint(min.lat, max.lat);
    let distance = |c: &Coord| (c.lon - mid_lon).powi(2) + (c.lat - mid_lat).powi(2);
    let nearest = all
        .into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(first);
    Some((min, max, nearest))
}

/// Creates a collection on the demo municipality with a fresh area layout.
/// Without admin password: it only exists in demo builds that run in demo mode.
///
/// The fictional Musterhausen gets an empty layout, any other (local) municipality four
/// areas over its bounding box and a collection point on the street nearest to its middle.
async fn create_collection(
    State(state): State<DemoState>,
    body: Option<Json<NewDemoCollection>>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    let day = body
        .and_then(|Json(b)| b.day)
        .unwrap_or_else(|| DEFAULT_DAY.to_owned());
    if domain::closing::parse_day(&day).is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut store = state.store.lock().map_err(internal)?;
    let municipality = demo_municipality(&store, state.selection.as_deref())?;
    let layout = store
        .create_layout(municipality.id, "Demo-Gebietsaufteilung", None)
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let point = add_demo_areas(&mut store, &layout, &municipality).map_err(internal)?;
    match store
        .create_collection(layout.id, &day, point, &crate::token::random_hex())
        .map_err(internal)?
    {
        crate::store::CreateOutcome::Created(c) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "token": c.token,
                "join_path": format!("/#join/{}", c.token),
                "municipality": c.municipality_name,
                "collection_point": { "lon": c.collection_point.lon, "lat": c.collection_point.lat },
                // Where the simulated vehicle starts; `null`: the simulator's own default, which
                // is the south end of Hauptstrasse in Musterhausen.
                "simulator_start": point
                    .map(|p| json!({ "lon": p.lon, "lat": p.lat })),
            })),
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

/// Areas of a demo collection, and its collection point. The fictional Musterhausen gets three
/// strips ([`add_default_areas`], collection point: the default); any other municipality (local
/// data) gets four quadrants of its street extent, and the collection point at the street
/// nearest to the middle.
fn add_demo_areas(
    store: &mut Store,
    layout: &crate::store::AreaLayout,
    municipality: &Municipality,
) -> Result<Option<Coord>, crate::store::StoreError> {
    if municipality.osm_relation_id == DEMO_RELATION_ID {
        add_default_areas(store, layout)?;
        return Ok(None);
    }
    let pieces = store.pieces(layout.version_id)?;
    let Some((min, max, nearest)) = extent(&pieces) else {
        return Ok(None);
    };
    for (name, polygon) in quadrants(min, max) {
        store.create_area(layout.id, name, &polygon)?;
    }
    Ok(Some(nearest))
}

/// `POST /demo/collections` (`{day?}`): a demo collection with a join link, and `GET /demo/info`.
/// The caller nests this router under `/api`, and only when the server runs in demo mode
/// (`PASAGO_DEMO=1`). `selection` is the name of the municipality to use (see
/// [`demo_municipality`]).
pub fn router(store: crate::web::SharedStore, selection: Option<String>) -> Router {
    Router::new()
        .route("/demo/collections", post(create_collection))
        .route("/demo/info", get(info))
        .with_state(DemoState { store, selection })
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
