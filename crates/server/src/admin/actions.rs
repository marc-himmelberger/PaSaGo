//! The Action Log of a collection for the Platform Admin (PRD FR-36). Read-only, so it also
//! works for closed collections.

use axum::{
    Json,
    extract::{Path, State},
};

use super::{AdminState, ApiError};
use crate::store::ActionRow;

pub(super) async fn list(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<ActionRow>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    store.collection(id)?.ok_or(ApiError::NotFound)?;
    Ok(Json(store.action_log(id)?))
}
