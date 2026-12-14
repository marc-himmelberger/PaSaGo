//! Creating and listing collections (PRD FR-7, FR-8). Routes are registered in
//! [`super::router`], so they are protected by the admin password.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use domain::Coord;
use domain::oplog::State as LogState;
use domain::position::is_outdated;
use serde::{Deserialize, Serialize};

use super::{AdminState, ApiError};
use crate::participant::{pieces_json, progress_json};
use crate::store::{Collection, CreateOutcome, Store, StoreError};
use crate::token::random_hex;

#[derive(Serialize)]
pub(super) struct CollectionView {
    id: i64,
    municipality_id: i64,
    municipality: String,
    layout_name: String,
    day: String,
    /// The secret part of the join link.
    token: String,
    /// The join link relative to the page's origin.
    join_path: String,
    collection_point: [f64; 2],
    participant_count: usize,
    /// Closed collections are read-only (FR-9).
    closed: bool,
    /// When the collection closes (Unix seconds): the admin's choice or the end of its day.
    closes_at: Option<i64>,
    /// Whether `closes_at` was set by the Platform Admin rather than being the end of the day.
    closing_set_by_admin: bool,
    /// Whether the collection's day is today (Swiss time).
    is_today: bool,
}

pub(super) fn view(store: &Store, c: Collection) -> Result<CollectionView, StoreError> {
    Ok(CollectionView {
        participant_count: store.participants(c.id)?.len(),
        join_path: format!("/#join/{}", c.token),
        collection_point: [c.collection_point.lon, c.collection_point.lat],
        closed: store.is_closed(&c),
        closes_at: c.closes_at(),
        closing_set_by_admin: c.admin_closes_at.is_some(),
        is_today: c.day == domain::closing::swiss_day(store.now()),
        id: c.id,
        municipality_id: c.municipality_id,
        municipality: c.municipality_name,
        layout_name: c.layout_name,
        day: c.day,
        token: c.token,
    })
}

pub(super) async fn list(
    State(state): State<AdminState>,
) -> Result<Json<Vec<CollectionView>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let all = store
        .collections()?
        .into_iter()
        .map(|c| view(&store, c))
        .collect::<Result<_, _>>()?;
    Ok(Json(all))
}

#[derive(Deserialize)]
pub(super) struct NewCollection {
    layout_id: i64,
    /// `YYYY-MM-DD`.
    day: String,
    /// `[lon, lat]`; defaults to the middle of the layout's street data.
    collection_point: Option<[f64; 2]>,
}

pub(super) async fn create(
    State(state): State<AdminState>,
    Json(new): Json<NewCollection>,
) -> Result<Response, ApiError> {
    if domain::closing::parse_day(&new.day).is_none() {
        return Err(ApiError::BadRequest);
    }
    let point = new.collection_point.map(|[lon, lat]| Coord { lon, lat });
    if point.is_some_and(|p| !(-180.0..=180.0).contains(&p.lon) || !(-90.0..=90.0).contains(&p.lat))
    {
        return Err(ApiError::BadRequest);
    }
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    // A collection of a past day would be closed at once; the page does not offer such days.
    if domain::closing::is_past_day(&new.day, store.now()) {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({ "rejected": "day_in_past" })),
        )
            .into_response());
    }
    match store.create_collection(new.layout_id, &new.day, point, &random_hex())? {
        CreateOutcome::Created(c) => {
            Ok((StatusCode::CREATED, Json(view(&store, c)?)).into_response())
        }
        CreateOutcome::LayoutNotFound => Err(ApiError::NotFound),
        CreateOutcome::NoCollectionPoint => Err(ApiError::BadRequest),
    }
}

/// Today's date in Swiss time, by the server's clock: the default day of a new collection.
pub(super) async fn today(
    State(state): State<AdminState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    Ok(Json(
        serde_json::json!({ "day": domain::closing::swiss_day(store.now()) }),
    ))
}

/// Everything the Platform Admin's overview of one collection shows, read-only: the collection,
/// progress overall and per area, the areas, the vehicles with their members, claims and positions,
/// and the participants (FR-13, FR-17, FR-18, FR-30).
pub(super) async fn overview(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let c = store.collection(id)?.ok_or(ApiError::NotFound)?;
    let participants = store.participants(id)?;
    let nickname = |id: i64| {
        participants
            .iter()
            .find(|p| p.id == id)
            .map_or_else(String::new, |p| p.nickname.clone())
    };
    let areas = store.collection_areas(id)?;
    let state_of_log = LogState::from_log(&store.operations(id, 0)?);
    let positions = store.latest_positions(id)?;
    let now = store.now();
    let vehicles: Vec<_> = state_of_log
        .vehicles
        .iter()
        .map(|v| {
            let position = positions.iter().find(|p| p.vehicle_id == v.id).map(|p| {
                let age = now - p.received_at;
                serde_json::json!({
                    "lon": p.fix.lon,
                    "lat": p.fix.lat,
                    "age_secs": age,
                    "outdated": is_outdated(age),
                })
            });
            let claim = state_of_log
                .claims
                .get(&v.id)
                .and_then(|area| areas.iter().find(|a| a.id == *area))
                .map(|a| a.name.clone());
            serde_json::json!({
                "vehicle_id": v.id,
                "team_name": v.team_name,
                "icon": v.icon,
                "members": v.members.iter().map(|m| nickname(*m)).collect::<Vec<_>>(),
                "claim": claim,
                "position": position,
            })
        })
        .collect();
    let area_polygons: Vec<_> = areas
        .iter()
        .map(|a| {
            let polygon: Vec<[f64; 2]> = a.polygon.iter().map(|p| [p.lon, p.lat]).collect();
            serde_json::json!({ "id": a.id, "name": a.name, "polygon": polygon })
        })
        .collect();
    Ok(Json(serde_json::json!({
        "collection": view(&store, c.clone())?,
        "progress": progress_json(&store, &c)?,
        "areas": area_polygons,
        "vehicles": vehicles,
        "participants": participants.iter().map(|p| p.nickname.clone()).collect::<Vec<_>>(),
    })))
}

/// The pieces of the collection with their status, for the read-only map of the overview.
pub(super) async fn pieces(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let c = store.collection(id)?.ok_or(ApiError::NotFound)?;
    Ok(Json(pieces_json(&store, &c)?))
}

/// Closes the collection now, earlier than its day ends (FR-9). Idempotent; the data stays.
pub(super) async fn close(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<Json<CollectionView>, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    if !store.close_collection_now(id)? {
        return Err(ApiError::NotFound);
    }
    respond(&store, id)
}

#[derive(Deserialize)]
pub(super) struct Closing {
    /// Close at the end of this day (`YYYY-MM-DD`, Swiss time), earlier or later than the
    /// collection's own day; `null` restores closing at the end of its own day.
    until_day: Option<String>,
}

/// Sets when the collection closes: later keeps (or reopens) it, earlier closes it.
pub(super) async fn set_closing(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
    Json(closing): Json<Closing>,
) -> Result<Json<CollectionView>, ApiError> {
    let at = match closing.until_day {
        Some(day) => Some(domain::closing::end_of_day(&day).ok_or(ApiError::BadRequest)?),
        None => None,
    };
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    // A closing time that has passed would close the collection on the spot (a reopen to a
    // day that is over, for instance): say so instead. "Close now" has its own route.
    if at.is_some_and(|at| at <= store.now()) {
        return Err(ApiError::Rejected(
            "that day is already over; choose a later day",
        ));
    }
    if !store.set_closes_at(id, at)? {
        return Err(ApiError::NotFound);
    }
    respond(&store, id)
}

fn respond(store: &Store, id: i64) -> Result<Json<CollectionView>, ApiError> {
    let c = store.collection(id)?.ok_or(ApiError::NotFound)?;
    Ok(Json(view(store, c)?))
}
