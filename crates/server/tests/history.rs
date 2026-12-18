//! Undo and the Action Log over HTTP (PRD FR-33 to FR-36, ADR 0003).

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use server::admin::{self, AdminConfig};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::overpass::parse_response;
use server::store::Store;
use server::web::{AppDirs, app};
use tower::ServiceExt;

const V1: &str = include_str!("fixtures/musterhausen_v1.json");
const PASSWORD: &str = "fictional-test-password";

struct Canned;

impl StreetSource for Canned {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        Ok(parse_response(V1)?)
    }
}

struct Setup {
    router: Router,
    store: Arc<Mutex<Store>>,
    token: String,
    anna: String,
    ben: String,
}

impl Setup {
    async fn call(
        &self,
        method: &str,
        uri: &str,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if uri.starts_with("/api/admin") {
            req = req.header("authorization", format!("Bearer {PASSWORD}"));
        }
        if let Some(s) = session {
            req = req.header("x-session", s);
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn send(&self, session: &str, op: Value) -> (StatusCode, Value) {
        let uri = format!("/api/collections/{}/operations", self.token);
        self.call("POST", &uri, Some(session), Some(op)).await
    }

    async fn mark(&self, session: &str, id: &str, indices: &[i64]) -> (StatusCode, Value) {
        let pieces: Vec<Value> = indices
            .iter()
            .map(|i| json!({"way": 1001, "index": i}))
            .collect();
        self.send(
            session,
            json!({"id": id, "type": "mark_collected", "pieces": pieces}),
        )
        .await
    }

    async fn collected(&self, session: &str) -> Vec<i64> {
        let uri = format!("/api/collections/{}/pieces", self.token);
        let (_, pieces) = self.call("GET", &uri, Some(session), None).await;
        let mut found: Vec<i64> = pieces["features"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["properties"]["way"] == 1001 && f["properties"]["status"] == "collected")
            .map(|f| f["properties"]["index"].as_i64().unwrap())
            .collect();
        found.sort_unstable();
        found
    }
}

async fn setup() -> Setup {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let admin = admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store.clone(),
        Arc::new(Canned),
    );
    let dirs = AppDirs {
        web: "does-not-exist".into(),
        tiles: "does-not-exist".into(),
    };
    let mut s = Setup {
        router: app(store.clone(), &dirs).nest("/api/admin", admin),
        store,
        token: String::new(),
        anna: String::new(),
        ben: String::new(),
    };
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    s.call("POST", "/api/admin/municipalities", None, Some(new))
        .await;
    s.call("POST", "/api/admin/municipalities/1/import", None, None)
        .await;
    s.call(
        "POST",
        "/api/admin/municipalities/1/layouts",
        None,
        Some(json!({"name": "Verein A"})),
    )
    .await;
    let (_, c) = s
        .call(
            "POST",
            "/api/admin/collections",
            None,
            Some(json!({"layout_id": 1, "day": "2027-05-08"})),
        )
        .await;
    s.token = c["token"].as_str().unwrap().to_owned();
    for name in ["Anna", "Ben"] {
        let (_, j) = s
            .call(
                "POST",
                &format!("/api/join/{}", s.token),
                None,
                Some(json!({"nickname": name})),
            )
            .await;
        let session = j["session"].as_str().unwrap().to_owned();
        if name == "Anna" {
            s.anna = session;
        } else {
            s.ben = session;
        }
    }
    s
}

fn undo(id: &str, target: &str) -> Value {
    json!({"id": id, "type": "undo", "target": target})
}

#[tokio::test]
async fn undo_reopens_the_pieces_in_the_piece_table_and_for_everyone() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0, 1, 2]).await;
    s.mark(&s.ben, "m2", &[5]).await;
    assert_eq!(s.collected(&s.ben).await, [0, 1, 2, 5]);
    let (status, body) = s.send(&s.anna, undo("u1", "m1")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.collected(&s.ben).await, [5]);
    // Sending the undo again changes nothing.
    let (_, again) = s.send(&s.anna, undo("u1", "m1")).await;
    assert_eq!(again["duplicate"], true);
    // The state shows how many pieces were reverted and skipped.
    let (_, state) = s
        .call(
            "GET",
            &format!("/api/collections/{}/state", s.token),
            Some(&s.anna),
            None,
        )
        .await;
    assert_eq!(state["undone"]["m1"]["reverted"], 3);
    assert_eq!(state["undone"]["m1"]["skipped"], 0);
}

fn redo(id: &str, target: &str) -> Value {
    json!({"id": id, "type": "redo", "target": target})
}

#[tokio::test]
async fn redo_restores_the_pieces_in_the_piece_table_skips_changed_ones_and_is_idempotent() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0, 1, 2]).await;
    s.send(&s.anna, undo("u1", "m1")).await;
    assert!(s.collected(&s.ben).await.is_empty());
    // Ben collects piece 1 meanwhile; Anna redoes: 2 restored, 1 skipped.
    s.mark(&s.ben, "m2", &[1]).await;
    let (status, body) = s.send(&s.anna, redo("r1", "m1")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.collected(&s.ben).await, [0, 1, 2]);
    let (_, again) = s.send(&s.anna, redo("r1", "m1")).await;
    assert_eq!(again["duplicate"], true);
    let state_uri = format!("/api/collections/{}/state", s.token);
    let (_, state) = s.call("GET", &state_uri, Some(&s.anna), None).await;
    assert_eq!(state["redone"]["m1"]["restored"], 2);
    assert_eq!(state["redone"]["m1"]["skipped"], 1);
    assert!(state["undone"].get("m1").is_none());
    // Undo again takes back only what the redo restored: Ben's piece stays.
    assert_eq!(s.send(&s.anna, undo("u2", "m1")).await.0, StatusCode::OK);
    assert_eq!(s.collected(&s.ben).await, [1]);
}

#[tokio::test]
async fn redo_is_refused_for_others_actions_not_undone_ones_and_nothing_to_restore() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0]).await;
    let (status, body) = s.send(&s.anna, redo("r0", "m1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "not_undone");
    s.send(&s.anna, undo("u1", "m1")).await;
    let (_, body) = s.send(&s.ben, redo("r1", "m1")).await;
    assert_eq!(body["rejected"], "not_your_action");
    let (_, body) = s.send(&s.anna, redo("r2", "nope")).await;
    assert_eq!(body["rejected"], "unknown_action");
    s.mark(&s.ben, "m2", &[0]).await;
    let (status, body) = s.send(&s.anna, redo("r3", "m1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "nothing_to_redo");
}

#[tokio::test]
async fn a_closed_collection_refuses_redo_and_keeps_the_pieces_open() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0, 1]).await;
    s.send(&s.anna, undo("u1", "m1")).await;
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(2_000_000_000)));
    assert_eq!(
        s.send(&s.anna, redo("r1", "m1")).await.0,
        StatusCode::FORBIDDEN
    );
    assert!(s.collected(&s.anna).await.is_empty());
}

#[tokio::test]
async fn nobody_can_undo_an_action_of_another_participant_or_twice() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0]).await;
    let (status, body) = s.send(&s.ben, undo("u1", "m1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "not_your_action");
    assert_eq!(s.send(&s.anna, undo("u2", "m1")).await.0, StatusCode::OK);
    let (status, body) = s.send(&s.anna, undo("u3", "m1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "already_undone");
    let (_, body) = s.send(&s.anna, undo("u4", "nope")).await;
    assert_eq!(body["rejected"], "unknown_action");
}

#[tokio::test]
async fn a_closed_collection_refuses_undo_and_keeps_the_marks() {
    let s = setup().await;
    s.mark(&s.anna, "m1", &[0, 1]).await;
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(2_000_000_000)));
    assert_eq!(
        s.send(&s.anna, undo("u1", "m1")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(s.collected(&s.anna).await, [0, 1]);
}

#[tokio::test]
async fn the_action_log_lists_every_action_with_nickname_and_time_for_the_admin_only() {
    let s = setup().await;
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(1_800_000_000)));
    s.mark(&s.anna, "m1", &[0, 1]).await;
    s.send(
        &s.ben,
        json!({"id": "v1", "type": "create_vehicle", "team_name": "Raben", "icon": "owl"}),
    )
    .await;
    s.send(&s.anna, undo("u1", "m1")).await;
    let (status, log) = s
        .call("GET", "/api/admin/collections/1/actions", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let rows = log.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["nickname"], "Anna");
    assert_eq!(rows[0]["type"], "mark_collected");
    assert_eq!(rows[0]["changed"], 2);
    assert_eq!(rows[0]["time"], 1_800_000_000);
    assert_eq!(rows[1]["nickname"], "Ben");
    assert_eq!(rows[1]["type"], "create_vehicle");
    assert_eq!(rows[2]["type"], "undo");
    assert_eq!(rows[2]["changed"], 2);
    // Participants have no access to the admin route.
    let req = Request::builder()
        .uri("/api/admin/collections/1/actions")
        .header("x-session", &s.anna)
        .body(Body::empty())
        .unwrap();
    let res = s.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    // Still readable once the collection is closed.
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(2_000_000_000)));
    let (status, log) = s
        .call("GET", "/api/admin/collections/1/actions", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(log.as_array().unwrap().len(), 3);
}
