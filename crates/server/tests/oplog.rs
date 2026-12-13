//! Operation log and live sync (PRD FR-12, FR-13, NFR-3; ADR 0003).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::oplog::{LogEntry, State};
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

struct Api(Router);

impl Api {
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
        let res = self.0.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

/// A collection with a join token, plus the sessions of two participants (Anna: id 1, Ben: id 2).
async fn setup() -> (Api, String, String, String) {
    let (api, token, anna, ben, _) = setup_with_store().await;
    (api, token, anna, ben)
}

async fn setup_with_store() -> (Api, String, String, String, Arc<Mutex<Store>>) {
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
    let api = Api(app(store.clone(), &dirs).nest("/api/admin", admin));
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.call("POST", "/api/admin/municipalities", None, Some(new))
        .await;
    api.call("POST", "/api/admin/municipalities/1/import", None, None)
        .await;
    let body = json!({"name": "Verein A"});
    api.call(
        "POST",
        "/api/admin/municipalities/1/layouts",
        None,
        Some(body),
    )
    .await;
    let body = json!({"layout_id": 1, "day": "2027-05-08"});
    let (_, c) = api
        .call("POST", "/api/admin/collections", None, Some(body))
        .await;
    let token = c["token"].as_str().unwrap().to_owned();
    let anna = join(&api, &token, "Anna").await;
    let ben = join(&api, &token, "Ben").await;
    (api, token, anna, ben, store)
}

async fn join(api: &Api, token: &str, nickname: &str) -> String {
    let (_, joined) = api
        .call(
            "POST",
            &format!("/api/join/{token}"),
            None,
            Some(json!({"nickname": nickname})),
        )
        .await;
    joined["session"].as_str().unwrap().to_owned()
}

async fn send(api: &Api, token: &str, session: &str, op: Value) -> (StatusCode, Value) {
    api.call(
        "POST",
        &format!("/api/collections/{token}/operations"),
        Some(session),
        Some(op),
    )
    .await
}

fn create(id: &str, name: &str, icon: &str) -> Value {
    json!({"id": id, "type": "create_vehicle", "team_name": name, "icon": icon})
}

#[tokio::test]
async fn operations_need_a_session_of_the_collection() {
    let (api, token, _, _) = setup().await;
    let (status, _) = send(&api, &token, "wrong", create("a", "Raben", "duck")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/operations"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_server_orders_operations_and_sending_twice_has_the_effect_of_once() {
    let (api, token, anna, ben) = setup().await;
    let (status, first) = send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    assert_eq!((status, &first["seq"]), (StatusCode::OK, &json!(1)));
    let (_, again) = send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    assert_eq!(again, json!({"seq": 1, "duplicate": true}));
    let join_op = json!({"id": "j1", "type": "join_vehicle", "vehicle_id": "v1"});
    let (_, second) = send(&api, &token, &ben, join_op).await;
    assert_eq!(second["seq"], 2);

    let (_, log) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/operations?after=1"),
            Some(&ben),
            None,
        )
        .await;
    assert_eq!(log["entries"].as_array().unwrap().len(), 1);
    assert_eq!(log["entries"][0]["author"], 2);
    assert_eq!(log["last_seq"], 2);

    let (_, state) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/state"),
            Some(&ben),
            None,
        )
        .await;
    assert_eq!(state["vehicles"].as_array().unwrap().len(), 1);
    assert_eq!(state["vehicles"][0]["members"], json!([1, 2]));
}

#[tokio::test]
async fn rules_are_enforced_and_rejected_operations_are_not_logged() {
    let (api, token, anna, ben) = setup().await;
    send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    let (status, body) = send(&api, &token, &ben, create("v2", "Igel", "duck")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body, json!({"rejected": "icon_taken"}));
    let (_, log) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/operations"),
            Some(&ben),
            None,
        )
        .await;
    assert_eq!(log["entries"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_state_can_be_rebuilt_from_the_log() {
    let (api, token, anna, ben) = setup().await;
    send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    send(&api, &token, &ben, create("v2", "Igel", "hedgehog")).await;
    let join_op = json!({"id": "j1", "type": "join_vehicle", "vehicle_id": "v2"});
    send(&api, &token, &anna, join_op).await;
    let (_, log) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/operations"),
            Some(&ben),
            None,
        )
        .await;
    let entries: Vec<LogEntry> = serde_json::from_value(log["entries"].clone()).unwrap();
    let rebuilt = State::from_log(&entries);
    let (_, served) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/state"),
            Some(&ben),
            None,
        )
        .await;
    assert_eq!(serde_json::to_value(&rebuilt).unwrap(), served);
    assert_eq!(rebuilt.vehicles[1].members, [2, 1]);
}

#[tokio::test]
async fn a_waiting_request_returns_as_soon_as_an_operation_arrives() {
    let (api, token, anna, ben) = setup().await;
    let waiting = {
        let api = Api(api.0.clone());
        let token = token.clone();
        tokio::spawn(async move {
            api.call(
                "GET",
                &format!("/api/collections/{token}/operations?after=0&wait=10"),
                Some(&ben),
                None,
            )
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    let (status, log) = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .expect("returns before the wait runs out")
        .unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(log["entries"][0]["id"], "v1");
}

#[tokio::test]
async fn collections_have_separate_logs() {
    let (api, token, anna, _) = setup().await;
    let body = json!({"layout_id": 1, "day": "2027-05-08"});
    let (_, other) = api
        .call("POST", "/api/admin/collections", None, Some(body))
        .await;
    let other_token = other["token"].as_str().unwrap();
    let carl = join(&api, other_token, "Carl").await;
    send(&api, &token, &anna, create("v1", "Raben", "duck")).await;
    let (status, _) = send(&api, other_token, &carl, create("v1", "Igel", "duck")).await;
    assert_eq!(status, StatusCode::OK);
    // Anna's session does not work in the other collection.
    let (status, _) = send(&api, other_token, &anna, create("v9", "X", "owl")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_closed_collection_refuses_operations_but_stays_readable() {
    let (api, token, anna, _, store) = setup_with_store().await;
    // Day 2027-05-08: one day before it is open, years later it is closed.
    let set_clock = |t| {
        let mut s = store.lock().unwrap();
        s.set_clock(Arc::new(domain::closing::FixedClock(t)));
    };
    set_clock(1_809_000_000);
    let (status, _) = send(&api, &token, &anna, create("a", "Raben", "duck")).await;
    assert_eq!(status, StatusCode::OK);
    set_clock(2_000_000_000);
    let (status, _) = send(&api, &token, &anna, create("b", "Eulen", "owl")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let ops = format!("/api/collections/{token}/operations");
    let (status, log) = api.call("GET", &ops, Some(&anna), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(log["entries"].as_array().unwrap().len(), 1);
    let (status, _) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/state"),
            Some(&anna),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}
