//! Platform Admin access (PRD FR-6).
//!
//! All setup functions live in [`router`], and every route of it requires the
//! static admin password. The password comes from the operator's environment
//! (`PASAGO_ADMIN_PASSWORD`); it is never stored in the repository. Later
//! setup functions (layouts, ...) must be added to this router so they are
//! protected the same way.

mod actions;
mod collections;
mod layout_transfer;
mod layouts;
mod markings;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};

use crate::import::{ImportError, StreetSource, import_municipality};
use crate::store::{MunicipalityRef, Store, StoreError};

/// Name of the environment variable holding the admin password.
pub const PASSWORD_VAR: &str = "PASAGO_ADMIN_PASSWORD";

/// The admin password is not configured.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "the admin password is not configured: set the environment variable {PASSWORD_VAR} to a non-empty secret"
    )]
    Missing,
}

/// The configured admin password.
#[derive(Clone)]
pub struct AdminConfig {
    password: Arc<str>,
}

impl AdminConfig {
    /// # Errors
    /// If the password is empty.
    pub fn new(password: &str) -> Result<Self, ConfigError> {
        if password.trim().is_empty() {
            return Err(ConfigError::Missing);
        }
        Ok(Self {
            password: password.into(),
        })
    }

    /// Reads the password from the environment.
    ///
    /// # Errors
    /// If the variable is unset or empty.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::new(&std::env::var(PASSWORD_VAR).unwrap_or_default())
    }

    fn accepts(&self, candidate: &str) -> bool {
        constant_time_eq(self.password.as_bytes(), candidate.as_bytes())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

type SharedStore = Arc<Mutex<Store>>;
type SharedSource = Arc<dyn StreetSource + Send + Sync>;

#[derive(Clone)]
struct AdminState {
    store: SharedStore,
    source: SharedSource,
}

/// The admin routes (to be nested under `/api/admin`); all need the password
/// as `Authorization: Bearer <password>`.
pub fn router(config: AdminConfig, store: SharedStore, source: SharedSource) -> Router {
    routes(store, source).layer(middleware::from_fn_with_state(config, require_password))
}

/// The admin routes WITHOUT the password check, for the local demo (`server::demo::admin_router`,
/// demo builds in demo mode only). Never nest this in a server that is reachable by others.
#[cfg(feature = "demo")]
pub(crate) fn router_without_password(store: SharedStore, source: SharedSource) -> Router {
    routes(store, source)
}

fn routes(store: SharedStore, source: SharedSource) -> Router {
    Router::new()
        .route("/municipalities", get(list).post(create))
        .route("/municipalities/{id}/import", post(start_import))
        .route(
            "/municipalities/{id}/layouts",
            get(layouts::list).post(layouts::create),
        )
        .route(
            "/layouts/{id}",
            get(layouts::detail)
                .patch(layouts::rename)
                .delete(layouts::delete),
        )
        .route("/layouts/{id}/areas", post(layouts::create_area))
        .route(
            "/layouts/{id}/areas/{area_id}",
            put(layouts::update_area)
                .patch(layouts::rename_area)
                .delete(layouts::delete_area),
        )
        .route(
            "/layouts/{id}/pieces/{way}/{index}/area",
            put(layouts::assign_piece),
        )
        .route(
            "/layouts/{id}/pieces/{way}/{index}/halves",
            put(markings::set_halves),
        )
        .route(
            "/layouts/{id}/pieces/{way}/{index}/marking",
            put(markings::set_piece_marking),
        )
        .route(
            "/layouts/{id}/streets/{way}/area",
            put(layouts::assign_street),
        )
        .route(
            "/layouts/{id}/streets/{way}/{index}/halves",
            put(markings::set_street_halves),
        )
        .route(
            "/layouts/{id}/streets/{way}/marking",
            put(markings::set_street_marking),
        )
        .route("/layouts/{id}/progress", get(markings::progress))
        .route("/layouts/{id}/export", get(layout_transfer::export))
        .route(
            "/municipalities/{id}/layouts/import",
            post(layout_transfer::import),
        )
        .route(
            "/collections",
            get(collections::list).post(collections::create),
        )
        .route("/today", get(collections::today))
        .route("/collections/{id}/overview", get(collections::overview))
        .route("/collections/{id}/pieces", get(collections::pieces))
        .route("/collections/{id}/actions", get(actions::list))
        .route("/collections/{id}/close", post(collections::close))
        .route("/collections/{id}/closing", put(collections::set_closing))
        .with_state(AdminState { store, source })
}

async fn require_password(
    State(config): State<AdminConfig>,
    request: Request,
    next: Next,
) -> Response {
    let allowed = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|p| config.accepts(p));
    if allowed {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

enum ApiError {
    NotFound,
    BadRequest,
    /// A request that is understood but refused, with the reason (plain text, English).
    Rejected(&'static str),
    Store(StoreError),
    Import(ImportError),
    Internal,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND.into_response(),
            Self::BadRequest => StatusCode::BAD_REQUEST.into_response(),
            Self::Rejected(reason) => (StatusCode::BAD_REQUEST, reason).into_response(),
            Self::Store(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
            Self::Import(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

#[derive(Serialize)]
struct VersionView {
    id: i64,
    number: i64,
    piece_count: i64,
}

#[derive(Serialize)]
struct MunicipalityView {
    id: i64,
    osm_relation_id: i64,
    name: String,
    versions: Vec<VersionView>,
}

fn view(store: &Store, id: i64) -> Result<MunicipalityView, ApiError> {
    let m = store.municipality(id)?.ok_or(ApiError::NotFound)?;
    let versions = store
        .versions(id)?
        .into_iter()
        .map(|v| {
            Ok(VersionView {
                id: v.id,
                number: v.number,
                piece_count: store.piece_count(v.id)?,
            })
        })
        .collect::<Result<_, StoreError>>()?;
    Ok(MunicipalityView {
        id: m.id,
        osm_relation_id: m.osm_relation_id,
        name: m.name,
        versions,
    })
}

async fn list(State(state): State<AdminState>) -> Result<Json<Vec<MunicipalityView>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let all = store
        .municipalities()?
        .iter()
        .map(|m| view(&store, m.id))
        .collect::<Result<_, _>>()?;
    Ok(Json(all))
}

#[derive(Deserialize)]
struct NewMunicipality {
    osm_relation_id: i64,
    name: String,
}

async fn create(
    State(state): State<AdminState>,
    Json(new): Json<NewMunicipality>,
) -> Result<(StatusCode, Json<MunicipalityView>), ApiError> {
    if new.name.trim().is_empty() {
        return Err(ApiError::BadRequest);
    }
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let m = store.create_municipality(&MunicipalityRef {
        osm_relation_id: new.osm_relation_id,
        name: new.name.trim().to_owned(),
    })?;
    Ok((StatusCode::CREATED, Json(view(&store, m.id)?)))
}

async fn start_import(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<(StatusCode, Json<MunicipalityView>), ApiError> {
    // The import blocks (network, database), so it runs off the async threads.
    tokio::task::spawn_blocking(move || {
        let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
        let m = store.municipality(id)?.ok_or(ApiError::NotFound)?;
        import_municipality(
            &mut store,
            state.source.as_ref(),
            &MunicipalityRef {
                osm_relation_id: m.osm_relation_id,
                name: m.name,
            },
        )
        .map_err(ApiError::Import)?;
        Ok((StatusCode::CREATED, Json(view(&store, id)?)))
    })
    .await
    .map_err(|_| ApiError::Internal)?
}
