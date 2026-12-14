//! What the Platform Admin sees of collections: today's date, refused past days, and the overview of
//! one collection with progress, vehicles and participants (PRD FR-7, FR-9, FR-17, FR-36; success
//! criterion 1). The clock is injected.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::closing::{FixedClock, end_of_day};
use serde_json::{Value, json};
use server::admin::{self, AdminConfig};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::overpass::parse_response;
use server::store::Store;
use server::web::{AppDirs, app};
use tower::ServiceExt;

const V1: &str = include_str!("fixtures/musterhausen_v1.json");
const PASSWORD: &str = "fictional-test-password";
const DAY: &str = "2027-05-08";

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
        admin: bool,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if admin {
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

    async fn admin(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call(method, &format!("/api/admin{uri}"), true, None, body)
            .await
    }

    async fn public(
        &self,
        method: &str,
        uri: &str,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.call(method, &format!("/api{uri}"), false, session, body)
            .await
    }
}

/// Layout 1 with the area "Nord" over the western streets; the clock shows `now`.
async fn api_at(now: i64) -> Api {
    let mut store = Store::open_in_memory().unwrap();
    store.set_clock(Arc::new(FixedClock(now)));
    let store = Arc::new(Mutex::new(store));
    let admin = admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store.clone(),
        Arc::new(Canned),
    );
    let dirs = AppDirs {
        web: "does-not-exist".into(),
        tiles: "does-not-exist".into(),
    };
    let api = Api(app(store, &dirs).nest("/api/admin", admin));
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.admin("POST", "/municipalities", Some(new)).await;
    api.admin("POST", "/municipalities/1/import", None).await;
    api.admin(
        "POST",
        "/municipalities/1/layouts",
        Some(json!({"name": "Verein A"})),
    )
    .await;
    api.admin(
        "POST",
        "/layouts/1/areas",
        Some(json!({"name": "Nord", "polygon": [[7.9998, 46.999], [8.0006, 46.999], [8.0006, 47.002], [7.9998, 47.002]]})),
    )
    .await;
    api
}

fn noon_of(day: &str) -> i64 {
    end_of_day(day).unwrap() - 12 * 3600
}

#[tokio::test]
async fn today_is_the_swiss_day_not_the_utc_day() {
    // 00:30 in Switzerland on 9 May is still 8 May in UTC.
    let api = api_at(end_of_day(DAY).unwrap() + 1800).await;
    let (status, today) = api.admin("GET", "/today", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(today["day"], "2027-05-09");
    let (status, _) = api.call("GET", "/api/admin/today", false, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_collection_for_a_past_day_is_refused_with_a_reason() {
    let api = api_at(noon_of(DAY)).await;
    let (status, body) = api
        .admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": "2027-05-07"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "day_in_past");
    let (_, all) = api.admin("GET", "/collections", None).await;
    assert!(all.as_array().unwrap().is_empty());
    // Today and later days are fine.
    for day in [DAY, "2027-05-09"] {
        let (status, _) = api
            .admin(
                "POST",
                "/collections",
                Some(json!({"layout_id": 1, "day": day})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{day}");
    }
}

#[tokio::test]
async fn the_collection_list_knows_its_municipality_and_whether_it_is_today() {
    let api = api_at(noon_of(DAY)).await;
    for day in [DAY, "2027-05-09"] {
        api.admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": day})),
        )
        .await;
    }
    let (_, all) = api.admin("GET", "/collections", None).await;
    let all = all.as_array().unwrap();
    // Newest day first.
    assert_eq!(all[0]["day"], "2027-05-09");
    assert_eq!(all[0]["is_today"], false);
    assert_eq!(all[1]["municipality_id"], 1);
    assert_eq!(all[1]["is_today"], true);
}

#[tokio::test]
async fn the_layout_offers_a_default_collection_point() {
    let api = api_at(noon_of(DAY)).await;
    let (_, layout) = api.admin("GET", "/layouts/1", None).await;
    let [lon, lat] = layout["collection_point"]
        .as_array()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .unwrap();
    assert!((8.0..8.002).contains(&lon) && (47.0..47.001).contains(&lat));
    // Creating a collection without a point uses exactly this one.
    let (_, c) = api
        .admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": DAY})),
        )
        .await;
    assert_eq!(c["collection_point"], layout["collection_point"]);
}

#[tokio::test]
async fn the_overview_shows_progress_vehicles_and_participants_to_the_admin_only() {
    let api = api_at(noon_of(DAY)).await;
    let (_, c) = api
        .admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": DAY})),
        )
        .await;
    let token = c["token"].as_str().unwrap();
    let (_, joined) = api
        .public(
            "POST",
            &format!("/join/{token}"),
            None,
            Some(json!({"nickname": "Anna"})),
        )
        .await;
    let session = joined["session"].as_str().unwrap();
    api.public(
        "POST",
        &format!("/collections/{token}/operations"),
        Some(session),
        Some(json!({"id": "v1", "type": "create_vehicle", "team_name": "Raben", "icon": "owl"})),
    )
    .await;

    let (status, _) = api
        .call(
            "GET",
            "/api/admin/collections/1/overview",
            false,
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, o) = api.admin("GET", "/collections/1/overview", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(o["collection"]["participant_count"], 1);
    assert_eq!(o["participants"], json!(["Anna"]));
    let vehicles = o["vehicles"].as_array().unwrap();
    assert_eq!(vehicles.len(), 1);
    assert_eq!(vehicles[0]["team_name"], "Raben");
    assert_eq!(vehicles[0]["icon"], "owl");
    assert_eq!(vehicles[0]["members"], json!(["Anna"]));
    assert!(vehicles[0]["position"].is_null());
    let overall = &o["progress"]["overall"];
    assert!(overall["total_m"].as_f64().unwrap() > 0.0);
    assert_eq!(overall["collected_m"], 0.0);
    assert_eq!(o["progress"]["areas"][0]["name"], "Nord");

    let (status, pieces) = api.admin("GET", "/collections/1/pieces", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pieces["features"].as_array().unwrap().len(), 24);
    let (status, _) = api.admin("GET", "/collections/99/overview", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
