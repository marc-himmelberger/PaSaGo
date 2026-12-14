//! Live vehicle positions (PRD FR-30, FR-31, NFR-3, NFR-6).
//!
//! **Why positions are not operations.** A position arrives every few seconds
//! from every sharing vehicle. The operation log rebuilds the whole state on
//! every append and is replayed by every client, so positions there would make
//! it grow and slow down without end. They use a lighter channel instead: a
//! device `POST`s its fix, the server keeps the latest position per vehicle
//! (overwritten in place) plus the vehicle's track, and clients poll `GET`
//! every few seconds. A position is also not a repeatable action: a newer fix
//! simply replaces an older one, so no operation id is needed.
//!
//! The vehicle is found from the operation log state, so positions belong to
//! the vehicle the participant is in, never to the participant.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use domain::oplog::State as LogState;
use domain::position::{Fix, is_outdated, recorded_at};
use serde::Deserialize;
use serde_json::json;

use crate::participant::{ApiError, SharedStore, authenticate, find, lock};

/// Routes under `/api`: `collections/{token}/positions` (POST a fix, GET all vehicles).
pub fn router(store: SharedStore) -> Router {
    Router::new()
        .route("/collections/{token}/positions", get(read).post(share))
        .with_state(store)
}

/// What a device sends: the fix and, for a fix recorded while offline and sent later from the
/// offline queue (FR-38), how many seconds ago it was recorded. An age instead of a time, so
/// a wrong device clock does no harm; the track keeps the original timing.
#[derive(Deserialize)]
struct Shared {
    #[serde(flatten)]
    fix: Fix,
    #[serde(default)]
    age_secs: Option<i64>,
}

/// A device shares its fix for the vehicle its participant is in: `200`, `409` without vehicle,
/// `422 {rejected}` for invalid values, `403` when the collection is closed.
async fn share(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(shared): Json<Shared>,
) -> Result<Response, ApiError> {
    let Shared { fix, age_secs } = shared;
    if let Err(reason) = fix.validate() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "rejected": reason })),
        )
            .into_response());
    }
    let mut store = lock(&store)?;
    let c = find(&store, &token)?;
    let me = authenticate(&store, &headers, &c)?;
    store.ensure_open(c.id)?;
    let state = LogState::from_log(&store.operations(c.id, 0)?);
    let vehicle = state.vehicle_of(me.id).ok_or(ApiError::Conflict)?;
    let recorded_at = recorded_at(store.now(), age_secs);
    store.record_position_at(c.id, &vehicle.id, &fix, recorded_at)?;
    Ok(Json(json!({})).into_response())
}

/// All vehicles with team name, icon and, if they share their location, their latest position
/// with its age and whether it is outdated. Vehicles without a position are in the list too.
async fn read(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = lock(&store)?;
    let c = find(&store, &token)?;
    authenticate(&store, &headers, &c)?;
    let state = LogState::from_log(&store.operations(c.id, 0)?);
    let positions = store.latest_positions(c.id)?;
    let now = store.now();
    let vehicles: Vec<_> = state
        .vehicles
        .iter()
        .map(|v| {
            let position = positions.iter().find(|p| p.vehicle_id == v.id).map(|p| {
                let age = now - p.received_at;
                json!({
                    "lon": p.fix.lon,
                    "lat": p.fix.lat,
                    "accuracy_m": p.fix.accuracy_m,
                    "received_at": p.received_at,
                    "age_secs": age,
                    "outdated": is_outdated(age),
                })
            });
            json!({
                "vehicle_id": v.id,
                "team_name": v.team_name,
                "icon": v.icon,
                "position": position,
            })
        })
        .collect();
    Ok(Json(json!({ "vehicles": vehicles })))
}
