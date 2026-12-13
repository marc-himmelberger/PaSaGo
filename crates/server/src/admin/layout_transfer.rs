//! Export and import of area layouts (PRD FR-10, FR-10a). Routes are
//! registered in [`super::router`] (password required).

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
};

use super::layouts::{LayoutView, layout_view};
use super::{AdminState, ApiError};
use crate::layout_format::{LayoutExport, export_layout};
use crate::store::LayoutImportError;

/// The layout in the documented export format, as a file download.
pub(super) async fn export(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<(HeaderMap, Json<LayoutExport>), ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let doc = export_layout(&store, id)?.ok_or(ApiError::NotFound)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"gebietsaufteilung.json\""),
    );
    Ok((headers, Json(doc)))
}

/// Adds a new layout from an export; never changes an existing layout.
pub(super) async fn import(
    State(state): State<AdminState>,
    Path(municipality_id): Path<i64>,
    Json(body): Json<serde_json::Value>,
) -> Result<(StatusCode, Json<LayoutView>), ApiError> {
    let doc: LayoutExport = serde_json::from_value(body).map_err(|_| ApiError::BadRequest)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let layout = store
        .import_layout(municipality_id, &doc)
        .map_err(|e| match e {
            LayoutImportError::NoSuchMunicipality => ApiError::NotFound,
            LayoutImportError::Rejected(_) => ApiError::BadRequest,
            LayoutImportError::Store(e) => ApiError::Store(e),
        })?;
    Ok((StatusCode::CREATED, Json(layout_view(&store, layout)?)))
}
