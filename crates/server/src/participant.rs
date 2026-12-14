//! What a participant can do without an account (PRD FR-11, FR-13, NFR-10):
//! look at a join link, join with a nickname, and see the collection they joined.
//!
//! The join link's token only opens the join page. Everything else needs the
//! session secret that [`join`] hands out, sent as `X-Session`; it is valid for
//! the collection it was issued for only. No setup function is reachable here
//! (FR-6): those are in [`crate::admin::router`].

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use domain::{
    PieceAssignment, PieceStatus, Progress, ProgressPiece, area_progress, effective_status,
    overall_progress,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::{Collection, JoinOutcome, OpenError, Participant, Store, StoreError};
use crate::token::random_hex;

pub(crate) type SharedStore = Arc<Mutex<Store>>;

/// Longest nickname, in characters.
pub const NICKNAME_MAX_CHARS: usize = 40;

/// Routes under `/api`: `join/{token}` and `collections/{token}[/pieces]`.
pub fn router(store: SharedStore) -> Router {
    Router::new()
        .route("/join/{token}", get(join_info).post(join))
        .route("/collections/{token}", get(collection))
        .route("/collections/{token}/pieces", get(pieces))
        .route("/collections/{token}/progress", get(progress))
        .with_state(store)
}

pub(crate) enum ApiError {
    NotFound,
    BadRequest,
    Unauthorized,
    Conflict,
    /// The collection is closed and read-only (FR-9).
    Closed,
    Internal,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Conflict => StatusCode::CONFLICT,
            Self::Closed => StatusCode::FORBIDDEN,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
        .into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(_: StoreError) -> Self {
        Self::Internal
    }
}

impl From<OpenError> for ApiError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::NotFound => Self::NotFound,
            OpenError::Closed => Self::Closed,
            OpenError::Store(_) => Self::Internal,
        }
    }
}

pub(crate) fn lock(store: &SharedStore) -> Result<std::sync::MutexGuard<'_, Store>, ApiError> {
    store.lock().map_err(|_| ApiError::Internal)
}

pub(crate) fn find(store: &Store, token: &str) -> Result<Collection, ApiError> {
    store.collection_by_token(token)?.ok_or(ApiError::NotFound)
}

/// The participant behind the `X-Session` header, within this collection only.
pub(crate) fn authenticate(
    store: &Store,
    headers: &HeaderMap,
    collection: &Collection,
) -> Result<Participant, ApiError> {
    let session = headers
        .get("x-session")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;
    store
        .participant_by_session(collection.id, session)?
        .ok_or(ApiError::Unauthorized)
}

async fn join_info(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = lock(&store)?;
    let c = find(&store, &token)?;
    Ok(Json(json!({
        "municipality": c.municipality_name,
        "layout_name": c.layout_name,
        "day": c.day,
        "closed": store.is_closed(&c),
    })))
}

#[derive(Deserialize)]
struct JoinRequest {
    nickname: String,
}

async fn join(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    Json(request): Json<JoinRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let nickname = request.nickname.trim();
    if nickname.is_empty() || nickname.chars().count() > NICKNAME_MAX_CHARS {
        return Err(ApiError::BadRequest);
    }
    let mut store = lock(&store)?;
    let c = find(&store, &token)?;
    store.ensure_open(c.id)?;
    let session = random_hex();
    match store.join_collection(c.id, nickname, &session)? {
        JoinOutcome::Joined(p) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "session": session,
                "participant": { "id": p.id, "nickname": p.nickname },
            })),
        )),
        JoinOutcome::NicknameTaken => Err(ApiError::Conflict),
    }
}

/// The collection as its participants see it: snapshot areas, collection point, participants.
async fn collection(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let store = lock(&store)?;
    let c = find(&store, &token)?;
    let me = authenticate(&store, &headers, &c)?;
    let areas: Vec<Value> = store
        .collection_areas(c.id)?
        .into_iter()
        .map(|a| {
            let polygon: Vec<[f64; 2]> = a.polygon.iter().map(|p| [p.lon, p.lat]).collect();
            json!({ "id": a.id, "name": a.name, "polygon": polygon })
        })
        .collect();
    // Who is actually at the collection point follows from the operation log (vehicles); `at_collection_point` here is not used by the web page.
    let participants: Vec<Value> = store
        .participants(c.id)?
        .into_iter()
        .map(|p| json!({ "id": p.id, "nickname": p.nickname, "at_collection_point": true }))
        .collect();
    Ok(Json(json!({
        "municipality": c.municipality_name,
        "layout_name": c.layout_name,
        "day": c.day,
        "closed": store.is_closed(&c),
        "closes_at": c.closes_at(),
        "collection_point": { "lon": c.collection_point.lon, "lat": c.collection_point.lat },
        "me": { "id": me.id, "nickname": me.nickname },
        "areas": areas,
        "participants": participants,
    })))
}

/// Progress by length (PRD FR-17, FR-18): `overall` and one entry per area, in metres.
/// Excluded and marked pieces are not counted.
async fn progress(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let store = lock(&store)?;
    let c = find(&store, &token)?;
    authenticate(&store, &headers, &c)?;
    Ok(Json(progress_json(&store, &c)?))
}

/// The progress of a collection as JSON (shared with the Platform Admin's overview).
pub(crate) fn progress_json(store: &Store, c: &Collection) -> Result<Value, StoreError> {
    let pieces: Vec<ProgressPiece> = store
        .collection_pieces(c.id)?
        .iter()
        .map(|p| ProgressPiece {
            length_m: p.piece.length_m,
            status: p.status,
            right_status: p.right_status,
            marking: p.marking,
            assignment: p.assignment,
        })
        .collect();
    let areas = store.collection_areas(c.id)?;
    let view = |p: Progress| {
        json!({
            "controlled_m": p.controlled_m,
            "collected_m": p.collected_m,
            "open_m": p.open_m,
            "total_m": p.total_m(),
        })
    };
    let ids: Vec<i64> = areas.iter().map(|a| a.id).collect();
    let per_area: Vec<Value> = areas
        .iter()
        .map(|a| {
            let mut v = view(area_progress(&pieces, a.id));
            v["area_id"] = json!(a.id);
            v["name"] = json!(a.name);
            v
        })
        .collect();
    Ok(json!({
        "overall": view(overall_progress(&pieces, &ids)),
        "areas": per_area,
    }))
}

/// The collection's pieces as GeoJSON with the collection's own status and snapshot area.
async fn pieces(
    State(store): State<SharedStore>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let store = lock(&store)?;
    let c = find(&store, &token)?;
    authenticate(&store, &headers, &c)?;
    Ok(Json(pieces_json(&store, &c)?))
}

/// The pieces of a collection as GeoJSON (shared with the Platform Admin's overview).
pub(crate) fn pieces_json(store: &Store, c: &Collection) -> Result<Value, StoreError> {
    let features: Vec<Value> = store
        .collection_pieces(c.id)?
        .into_iter()
        .map(|p| {
            let coordinates: Vec<[f64; 2]> =
                p.piece.geometry.iter().map(|c| [c.lon, c.lat]).collect();
            let (left, right) = match p.assignment {
                PieceAssignment::Halves { left, right } => (left, right),
                _ => (None, None),
            };
            // The marking of the layout makes a piece Excluded, whatever it was collected as.
            let status = |s: PieceStatus| effective_status(s, p.marking).as_str();
            json!({
                "type": "Feature",
                "properties": {
                    "way": p.piece.osm_way_id,
                    "index": p.piece.index,
                    "street": p.piece.street_name,
                    "length_m": p.piece.length_m,
                    "status": status(p.status),
                    "status_right": status(p.right_status.unwrap_or(p.status)),
                    "area_id": p.area_id,
                    "left_area_id": left,
                    "right_area_id": right,
                },
                "geometry": { "type": "LineString", "coordinates": coordinates },
            })
        })
        .collect();
    Ok(json!({ "type": "FeatureCollection", "features": features }))
}
