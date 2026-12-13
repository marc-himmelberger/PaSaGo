//! Operations and live sync (ADR 0003, PRD FR-12, FR-13, NFR-3).
//!
//! Participants send operations ([`domain::oplog::NewOperation`]) with their
//! `X-Session`; the server validates them with the domain's state rules,
//! appends them to the collection's log and tells everyone waiting.
//!
//! **Live transport: long polling.** `GET .../operations?after=<seq>&wait=<s>`
//! returns the log entries after `seq` and, when there are none yet, holds the
//! request for up to `wait` seconds (at most [`MAX_WAIT_SECS`]) until one is
//! appended. The client repeats the request with the last `seq` it knows, so a
//! change reaches everyone at once, a lost connection costs nothing (the next
//! request catches up from `after`), and the session stays in the `X-Session`
//! header instead of a URL. It works through any proxy and needs no extra
//! protocol; later tickets (positions, markings) use the same endpoint.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use domain::oplog::{NewOperation, State as LogState};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::participant::{ApiError, SharedStore, authenticate, find, lock};
use crate::store::AppendOutcome;

/// Longest time a request waits for news.
pub const MAX_WAIT_SECS: u64 = 25;

/// Tells waiting requests that a collection's log grew.
#[derive(Default)]
pub struct Hub {
    senders: Mutex<HashMap<i64, watch::Sender<u64>>>,
}

impl Hub {
    fn sender(&self, collection_id: i64) -> watch::Sender<u64> {
        let mut map = self
            .senders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.entry(collection_id)
            .or_insert_with(|| watch::channel(0).0)
            .clone()
    }

    fn subscribe(&self, collection_id: i64) -> watch::Receiver<u64> {
        self.sender(collection_id).subscribe()
    }

    fn announce(&self, collection_id: i64, seq: u64) {
        self.sender(collection_id).send_replace(seq);
    }
}

#[derive(Clone)]
struct OpState {
    store: SharedStore,
    hub: Arc<Hub>,
}

/// Routes under `/api`: `collections/{token}/operations` (POST, GET) and `collections/{token}/state` (GET).
pub fn router(store: SharedStore) -> Router {
    Router::new()
        .route(
            "/collections/{token}/operations",
            get(read).post(append),
        )
        .route("/collections/{token}/state", get(state))
        .with_state(OpState {
            store,
            hub: Arc::default(),
        })
}

/// Result of an operation: `200 {seq, duplicate}` or `422 {rejected}`.
async fn append(
    State(s): State<OpState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(new): Json<NewOperation>,
) -> Result<Response, ApiError> {
    let (collection_id, outcome) = {
        let mut store = lock(&s.store)?;
        let c = find(&store, &token)?;
        let me = authenticate(&store, &headers, &c)?;
        (c.id, store.append_operation(c.id, &new.by(me.id))?)
    };
    Ok(match outcome {
        AppendOutcome::Appended(entry) => {
            s.hub.announce(collection_id, entry.seq);
            Json(json!({ "seq": entry.seq, "duplicate": false })).into_response()
        }
        AppendOutcome::Duplicate(seq) => {
            Json(json!({ "seq": seq, "duplicate": true })).into_response()
        }
        AppendOutcome::Rejected(reason) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "rejected": reason })),
        )
            .into_response(),
    })
}

#[derive(Deserialize)]
struct ReadQuery {
    #[serde(default)]
    after: u64,
    #[serde(default)]
    wait: u64,
}

/// The log entries after `after`, waiting up to `wait` seconds if there are none.
async fn read(
    State(s): State<OpState>,
    Path(token): Path<String>,
    Query(q): Query<ReadQuery>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let collection_id = {
        let store = lock(&s.store)?;
        let c = find(&store, &token)?;
        authenticate(&store, &headers, &c)?;
        c.id
    };
    // Subscribe before reading so an operation appended in between is not missed.
    let mut news = s.hub.subscribe(collection_id);
    let mut entries = lock(&s.store)?.operations(collection_id, q.after)?;
    if entries.is_empty() && q.wait > 0 {
        let wait = Duration::from_secs(q.wait.min(MAX_WAIT_SECS));
        let _ = tokio::time::timeout(wait, news.changed()).await;
        entries = lock(&s.store)?.operations(collection_id, q.after)?;
    }
    let last_seq = entries.last().map_or(q.after, |e| e.seq);
    Ok(Json(json!({ "entries": entries, "last_seq": last_seq })))
}

/// The current state derived from the whole log (what a client would rebuild itself).
async fn state(
    State(s): State<OpState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let store = lock(&s.store)?;
    let c = find(&store, &token)?;
    authenticate(&store, &headers, &c)?;
    let log = store.operations(c.id, 0)?;
    Ok(Json(json!(LogState::from_log(&log))))
}
