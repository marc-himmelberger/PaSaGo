//! The HTTP side: health check, map data, the tile file and the built web page.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Json, Router, routing::get};
use serde_json::{Value, json};
use tower_http::services::ServeDir;

use crate::store::{Store, StoreError};

/// The store, shared between requests.
pub type SharedStore = Arc<Mutex<Store>>;

/// Directories the server serves files from.
pub struct AppDirs {
    /// The built web page.
    pub web: PathBuf,
    /// The PMTiles files of the base map (ADR 0004), served at `/tiles/` with
    /// HTTP Range support.
    pub tiles: PathBuf,
}

/// Serves `/health`, `/api/...`, `/tiles/...` and, for everything else, the built web page.
pub fn app(store: SharedStore, dirs: &AppDirs) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/municipalities", get(municipalities))
        .route("/api/municipalities/{id}/pieces", get(pieces))
        .with_state(store.clone())
        .nest("/api", crate::participant::router(store.clone()))
        .nest("/api", crate::oplog::router(store.clone()))
        .nest("/api", crate::positions::router(store))
        .nest_service("/tiles", ServeDir::new(&dirs.tiles))
        .fallback_service(ServeDir::new(&dirs.web))
}

struct ApiError(StatusCode);

impl From<StoreError> for ApiError {
    fn from(_: StoreError) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        self.0.into_response()
    }
}

async fn municipalities(State(store): State<SharedStore>) -> Result<Json<Value>, ApiError> {
    let store = store
        .lock()
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR))?;
    let list: Vec<Value> = store
        .municipalities()?
        .into_iter()
        .map(|m| json!({ "id": m.id, "name": m.name }))
        .collect();
    Ok(Json(Value::Array(list)))
}

/// The pieces of the latest street data version as GeoJSON, with their status.
async fn pieces(
    State(store): State<SharedStore>,
    Path(municipality_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let store = store
        .lock()
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR))?;
    let version = store
        .versions(municipality_id)?
        .pop()
        .ok_or(ApiError(StatusCode::NOT_FOUND))?;
    let features: Vec<Value> = store
        .pieces_with_status(version.id)?
        .into_iter()
        .map(|(piece, status)| {
            let coordinates: Vec<[f64; 2]> =
                piece.geometry.iter().map(|c| [c.lon, c.lat]).collect();
            json!({
                "type": "Feature",
                "properties": {
                    "street": piece.street_name,
                    "length_m": piece.length_m,
                    "status": status.as_str(),
                },
                "geometry": { "type": "LineString", "coordinates": coordinates },
            })
        })
        .collect();
    Ok(Json(
        json!({ "type": "FeatureCollection", "features": features }),
    ))
}
