//! Creating and listing collections (PRD FR-7, FR-8). Routes are registered in
//! [`super::router`], so they are protected by the admin password.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use domain::Coord;
use serde::{Deserialize, Serialize};

use super::{AdminState, ApiError};
use crate::store::{Collection, CreateOutcome, Store, StoreError};
use crate::token::random_hex;

#[derive(Serialize)]
pub(super) struct CollectionView {
    id: i64,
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
}

fn view(store: &Store, c: Collection) -> Result<CollectionView, StoreError> {
    Ok(CollectionView {
        participant_count: store.participants(c.id)?.len(),
        join_path: format!("/#join/{}", c.token),
        collection_point: [c.collection_point.lon, c.collection_point.lat],
        closed: store.is_closed(&c),
        closes_at: c.closes_at(),
        closing_set_by_admin: c.admin_closes_at.is_some(),
        id: c.id,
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
) -> Result<(StatusCode, Json<CollectionView>), ApiError> {
    if domain::closing::parse_day(&new.day).is_none() {
        return Err(ApiError::BadRequest);
    }
    let point = new.collection_point.map(|[lon, lat]| Coord { lon, lat });
    if point.is_some_and(|p| !(-180.0..=180.0).contains(&p.lon) || !(-90.0..=90.0).contains(&p.lat))
    {
        return Err(ApiError::BadRequest);
    }
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    match store.create_collection(new.layout_id, &new.day, point, &random_hex())? {
        CreateOutcome::Created(c) => Ok((StatusCode::CREATED, Json(view(&store, c)?))),
        CreateOutcome::LayoutNotFound => Err(ApiError::NotFound),
        CreateOutcome::NoCollectionPoint => Err(ApiError::BadRequest),
    }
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
    if !store.set_closes_at(id, at)? {
        return Err(ApiError::NotFound);
    }
    respond(&store, id)
}

fn respond(store: &Store, id: i64) -> Result<Json<CollectionView>, ApiError> {
    let c = store.collection(id)?.ok_or(ApiError::NotFound)?;
    Ok(Json(view(store, c)?))
}
