//! The HTTP side: health check, map data, the tile file and the built web page.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Json, Router, routing::get};
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, Predicate};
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

/// The base map archive to use: the first `*.pmtiles` file (by name) in the tiles directory,
/// or `None` if there is none. The web page asks for it (`GET /api/config`) instead of
/// hard-coding a file name; selecting a file per municipality is a later step (ADR 0004).
#[must_use]
pub fn tiles_archive(tiles_dir: &std::path::Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(tiles_dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            std::path::Path::new(n)
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("pmtiles"))
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

/// `GET /api/config`: what the web page needs to know about this installation.
/// `tiles_url` is the base map archive (`/tiles/<name>`), `null` if the tiles directory has none.
async fn config(State(tiles_dir): State<PathBuf>) -> Json<Value> {
    let tiles_url = tiles_archive(&tiles_dir).map(|name| format!("/tiles/{name}"));
    Json(json!({ "tiles_url": tiles_url }))
}

/// Serves `/health`, `/api/...`, `/tiles/...` and, for everything else, the built web page.
pub fn app(store: SharedStore, dirs: &AppDirs) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(
            Router::new()
                .route("/api/config", get(config))
                .with_state(dirs.tiles.clone()),
        )
        .route("/api/municipalities", get(municipalities))
        .route("/api/municipalities/{id}/pieces", get(pieces))
        .with_state(store.clone())
        .nest("/api", crate::participant::router(store.clone()))
        .nest("/api", crate::oplog::router(store.clone()))
        .nest("/api", crate::positions::router(store))
        .fallback_service(ServeDir::new(&dirs.web))
        .layer(axum::middleware::from_fn(cache_headers))
        // Scripts, WASM, styles and JSON are compressed (gzip or brotli, as the browser accepts).
        // The tile file is added after the layer: PMTiles reads exact byte ranges of it.
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(NotPartial)))
        .nest_service("/tiles", ServeDir::new(&dirs.tiles))
}

/// Cache headers for the built web page: files under `assets/` carry a content hash in their name
/// (Vite), so they never change and are cached for a year; the page itself (`/`, `*.html`, and the
/// page served for any other path) is always revalidated, so a new build is picked up at once.
async fn cache_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    let page = path == "/"
        || std::path::Path::new(&path)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("html"));
    let value = if path.starts_with("/assets/") && response.status() == StatusCode::OK {
        Some("public, max-age=31536000, immutable")
    } else if page && response.status() == StatusCode::OK {
        Some("no-cache")
    } else {
        None
    };
    if let Some(value) = value {
        response.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static(value),
        );
    }
    response
}

/// Never compress a partial response (`206`, `Content-Range`): its bytes are addressed exactly.
#[derive(Clone, Copy)]
struct NotPartial;

impl Predicate for NotPartial {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool {
        response.status() != StatusCode::PARTIAL_CONTENT
            && !response
                .headers()
                .contains_key(axum::http::header::CONTENT_RANGE)
    }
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
