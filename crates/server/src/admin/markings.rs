//! Border halves, street markings and area progress of a layout (PRD FR-4, FR-5, FR-17).
//! Routes are registered in [`super::router`] (password required).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use domain::{Marking, PieceAssignment, ProgressPiece, Side, area_progress, effective_status};
use serde::{Deserialize, Serialize};

use super::{AdminState, ApiError};
use crate::store::{EditOutcome, LayoutPiece};

fn outcome(outcome: EditOutcome) -> Result<StatusCode, ApiError> {
    match outcome {
        EditOutcome::Done => Ok(StatusCode::NO_CONTENT),
        EditOutcome::NotFound => Err(ApiError::NotFound),
        EditOutcome::AreaNotInLayout => Err(ApiError::BadRequest),
    }
}

#[derive(Deserialize)]
pub(super) struct Halves {
    /// Area of the left half (in the direction of the piece's geometry); `null` for none.
    left: Option<i64>,
    right: Option<i64>,
}

/// Assigns the two halves of a border piece to areas.
pub(super) async fn set_halves(
    State(state): State<AdminState>,
    Path((layout_id, way, index)): Path<(i64, i64, i64)>,
    Json(halves): Json<Halves>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    outcome(store.set_piece_halves(
        layout_id,
        way,
        index,
        [(Side::Left, halves.left), (Side::Right, halves.right)],
    )?)
}

/// Assigns the halves of every piece of a street; `left` and `right` are seen in the direction
/// of the piece `{way}/{index}`, the others follow it along the street.
pub(super) async fn set_street_halves(
    State(state): State<AdminState>,
    Path((layout_id, way, index)): Path<(i64, i64, i64)>,
    Json(halves): Json<Halves>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    outcome(store.set_street_halves(
        layout_id,
        way,
        index,
        [(Side::Left, halves.left), (Side::Right, halves.right)],
    )?)
}

#[derive(Deserialize)]
pub(super) struct MarkingBody {
    /// `no_entrances`, `not_relevant`, `not_drivable`, or `null` to remove the marking.
    marking: Option<String>,
}

fn parse_marking(body: &MarkingBody) -> Result<Option<Marking>, ApiError> {
    match &body.marking {
        None => Ok(None),
        Some(name) => Marking::parse(name).map(Some).ok_or(ApiError::BadRequest),
    }
}

pub(super) async fn set_piece_marking(
    State(state): State<AdminState>,
    Path((layout_id, way, index)): Path<(i64, i64, i64)>,
    Json(body): Json<MarkingBody>,
) -> Result<StatusCode, ApiError> {
    let marking = parse_marking(&body)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    outcome(store.set_piece_marking(layout_id, way, index, marking)?)
}

/// Marks all pieces of a street at once.
pub(super) async fn set_street_marking(
    State(state): State<AdminState>,
    Path((layout_id, way)): Path<(i64, i64)>,
    Json(body): Json<MarkingBody>,
) -> Result<StatusCode, ApiError> {
    let marking = parse_marking(&body)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    outcome(store.set_street_marking(layout_id, way, marking)?)
}

#[derive(Serialize)]
pub(super) struct AreaProgressView {
    area_id: i64,
    name: String,
    controlled_m: f64,
    collected_m: f64,
    open_m: f64,
    total_m: f64,
}

/// Progress per area by length; marked and Excluded pieces are not counted.
pub(super) async fn progress(
    State(state): State<AdminState>,
    Path(layout_id): Path<i64>,
) -> Result<Json<Vec<AreaProgressView>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let pieces: Vec<ProgressPiece> = store
        .layout_piece_details(layout_id)?
        .ok_or(ApiError::NotFound)?
        .iter()
        .map(progress_piece)
        .collect();
    let views = store
        .areas(layout_id)?
        .into_iter()
        .map(|area| {
            let p = area_progress(&pieces, area.id);
            AreaProgressView {
                area_id: area.id,
                name: area.name,
                controlled_m: p.controlled_m,
                collected_m: p.collected_m,
                open_m: p.open_m,
                total_m: p.total_m(),
            }
        })
        .collect();
    Ok(Json(views))
}

fn progress_piece(p: &LayoutPiece) -> ProgressPiece {
    ProgressPiece {
        length_m: p.piece.length_m,
        status: p.status,
        right_status: None,
        marking: p.marking,
        assignment: p.assignment,
    }
}

/// The properties a piece has in the layout detail, besides its identity.
pub(super) fn piece_properties(p: &LayoutPiece) -> serde_json::Value {
    let (area_id, left, right) = match p.assignment {
        PieceAssignment::Unassigned => (None, None, None),
        PieceAssignment::Whole(a) => (Some(a), None, None),
        PieceAssignment::Halves { left, right } => (None, left, right),
    };
    serde_json::json!({
        "way": p.piece.osm_way_id,
        "index": p.piece.index,
        "street": p.piece.street_name,
        "length_m": p.piece.length_m,
        "area_id": area_id,
        "left_area_id": left,
        "right_area_id": right,
        "marking": p.marking.map(Marking::as_str),
        "status": effective_status(p.status, p.marking).as_str(),
    })
}
