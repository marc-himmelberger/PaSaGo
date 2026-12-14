//! Live vehicle positions (PRD FR-30, FR-31, FR-15, NFR-3, NFR-6).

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

/// A collection with a join token, the sessions of two participants (Anna: id 1, Ben: id 2) and the store.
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

fn at_time(store: &Arc<Mutex<Store>>, t: i64) {
    store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(t)));
}

async fn share(api: &Api, token: &str, session: &str, lon: f64, lat: f64) -> (StatusCode, Value) {
    api.call(
        "POST",
        &format!("/api/collections/{token}/positions"),
        Some(session),
        Some(json!({"lon": lon, "lat": lat, "accuracy_m": 8.0})),
    )
    .await
}

async fn positions(api: &Api, token: &str, session: &str) -> Value {
    let (status, body) = api
        .call(
            "GET",
            &format!("/api/collections/{token}/positions"),
            Some(session),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body
}

/// Before the end of the collection day 2027-05-08: open.
const T0: i64 = 1_809_000_000;

#[tokio::test]
async fn a_vehicle_with_location_sharing_is_on_the_map_for_everyone() {
    let (api, token, anna, ben, store) = setup_with_store().await;
    at_time(&store, T0);
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    send(&api, &token, &ben, create("v2", "Igel", "hedgehog")).await;

    let (status, _) = share(&api, &token, &anna, 8.5, 47.4).await;
    assert_eq!(status, StatusCode::OK);

    // Ben sees Anna's vehicle with team name and icon; his own vehicle shares nothing yet.
    let body = positions(&api, &token, &ben).await;
    let vehicles = body["vehicles"].as_array().unwrap();
    assert_eq!(vehicles.len(), 2);
    let raben = vehicles.iter().find(|v| v["vehicle_id"] == "v1").unwrap();
    assert_eq!(raben["team_name"], "Raben");
    assert_eq!(raben["icon"], "owl");
    assert_eq!(raben["position"]["lon"], 8.5);
    assert_eq!(raben["position"]["outdated"], false);
    // A vehicle without location sharing is listed without a position (FR-15, FR-30).
    let igel = vehicles.iter().find(|v| v["vehicle_id"] == "v2").unwrap();
    assert!(igel["position"].is_null());
}

#[tokio::test]
async fn positions_become_outdated_but_do_not_disappear() {
    let (api, token, anna, _, store) = setup_with_store().await;
    at_time(&store, T0);
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    share(&api, &token, &anna, 8.5, 47.4).await;
    at_time(&store, T0 + 31);
    let body = positions(&api, &token, &anna).await;
    let p = &body["vehicles"][0]["position"];
    assert_eq!(p["age_secs"], 31);
    assert_eq!(p["outdated"], true);
    // A new fix makes it current again and replaces the old one.
    share(&api, &token, &anna, 8.6, 47.5).await;
    let body = positions(&api, &token, &anna).await;
    assert_eq!(body["vehicles"][0]["position"]["lon"], 8.6);
    assert_eq!(body["vehicles"][0]["position"]["outdated"], false);
}

#[tokio::test]
async fn a_position_needs_a_vehicle_and_valid_values() {
    let (api, token, anna, _, store) = setup_with_store().await;
    at_time(&store, T0);
    let (status, _) = share(&api, &token, &anna, 8.5, 47.4).await;
    assert_eq!(status, StatusCode::CONFLICT, "no vehicle yet");
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    let (status, body) = share(&api, &token, &anna, 200.0, 47.4).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "out_of_range");
    let (status, _) = share(&api, &token, "wrong", 8.5, 47.4).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn positions_stay_out_of_the_operation_log_and_are_kept_as_a_track() {
    let (api, token, anna, _, store) = setup_with_store().await;
    at_time(&store, T0);
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    for i in 0..3_i64 {
        at_time(&store, T0 + i);
        share(&api, &token, &anna, 8.5 + i as f64 / 1000.0, 47.4).await;
    }
    let s = store.lock().unwrap();
    assert_eq!(s.operations(1, 0).unwrap().len(), 1, "only the vehicle");
    let track = s.vehicle_track(1, "v1").unwrap();
    assert_eq!(track.len(), 3);
    assert!(track[0].received_at < track[2].received_at);
}

#[tokio::test]
async fn a_closed_collection_refuses_positions_but_shows_the_last_ones() {
    let (api, token, anna, _, store) = setup_with_store().await;
    at_time(&store, T0);
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    share(&api, &token, &anna, 8.5, 47.4).await;
    at_time(&store, 2_000_000_000);
    let (status, _) = share(&api, &token, &anna, 8.6, 47.4).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let body = positions(&api, &token, &anna).await;
    assert_eq!(body["vehicles"][0]["position"]["lon"], 8.5);
}

#[tokio::test]
async fn positions_recorded_offline_keep_their_time_and_never_replace_a_newer_one() {
    let (api, token, anna, _, store) = setup_with_store().await;
    at_time(&store, T0);
    send(&api, &token, &anna, create("v1", "Raben", "owl")).await;
    let url = format!("/api/collections/{token}/positions");
    // Reconnected at T0 + 100: a live fix is sent at once, then two fixes recorded
    // 90 s and 60 s ago arrive from the offline queue.
    at_time(&store, T0 + 100);
    share(&api, &token, &anna, 8.7, 47.4).await;
    for (lon, age) in [(8.5, 90), (8.6, 60)] {
        let body = json!({"lon": lon, "lat": 47.4, "age_secs": age});
        let (status, _) = api.call("POST", &url, Some(&anna), Some(body)).await;
        assert_eq!(status, StatusCode::OK);
    }
    let s = store.lock().unwrap();
    let times: Vec<i64> = s
        .vehicle_track(1, "v1")
        .unwrap()
        .iter()
        .map(|p| p.received_at)
        .collect();
    assert_eq!(times, vec![T0 + 100, T0 + 10, T0 + 40], "original times");
    // The live position stays the latest one.
    let latest = s.latest_positions(1).unwrap();
    assert!((latest[0].fix.lon - 8.7).abs() < 1e-9);
    assert_eq!(latest[0].received_at, T0 + 100);
}
