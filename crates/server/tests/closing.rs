//! Automatic closing and read-only collections (PRD FR-9, FR-35). The clock is
//! injected; nothing here depends on the wall clock.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::closing::{Clock, end_of_day};
use serde_json::{Value, json};
use server::admin::{self, AdminConfig};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::overpass::parse_response;
use server::store::{OpenError, Store};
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

/// A clock the test can set.
struct TestClock(Arc<AtomicI64>);

impl Clock for TestClock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

struct Env {
    router: Router,
    store: Arc<Mutex<Store>>,
    now: Arc<AtomicI64>,
}

impl Env {
    fn set_now(&self, t: i64) {
        self.now.store(t, Ordering::SeqCst);
    }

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

    async fn join(&self, token: &str, nickname: &str) -> (StatusCode, Value) {
        self.public(
            "POST",
            &format!("/join/{token}"),
            None,
            Some(json!({"nickname": nickname})),
        )
        .await
    }
}

/// A collection of [`DAY`], at noon Swiss time that day; one participant "Anna" joined.
async fn env() -> (Env, Value, String) {
    let now = Arc::new(AtomicI64::new(end_of_day(DAY).unwrap() - 12 * 3600));
    let mut store = Store::open_in_memory().unwrap();
    store.set_clock(Arc::new(TestClock(now.clone())));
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
    let env = Env {
        router: app(store.clone(), &dirs).nest("/api/admin", admin),
        store,
        now,
    };
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    env.admin("POST", "/municipalities", Some(new)).await;
    env.admin("POST", "/municipalities/1/import", None).await;
    env.admin(
        "POST",
        "/municipalities/1/layouts",
        Some(json!({"name": "Verein A"})),
    )
    .await;
    let (status, c) = env
        .admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": DAY})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    let (status, joined) = env.join(token(&c), "Anna").await;
    assert_eq!(status, StatusCode::CREATED);
    let session = joined["session"].as_str().unwrap().to_owned();
    (env, c, session)
}

fn token(c: &Value) -> &str {
    c["token"].as_str().unwrap()
}

#[tokio::test]
async fn a_collection_is_open_during_its_day() {
    let (env, c, _) = env().await;
    assert_eq!(c["closed"], false);
    assert_eq!(c["closes_at"], end_of_day(DAY).unwrap());
    assert_eq!(c["closing_set_by_admin"], false);
    let (_, info) = env
        .public("GET", &format!("/join/{}", token(&c)), None, None)
        .await;
    assert_eq!(info["closed"], false);
    assert_eq!(env.join(token(&c), "Ben").await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn a_collection_closes_by_itself_at_the_end_of_its_day() {
    let (env, c, session) = env().await;
    let end = end_of_day(DAY).unwrap();
    env.set_now(end - 1);
    assert_eq!(env.join(token(&c), "Ben").await.0, StatusCode::CREATED);
    env.set_now(end);
    let (status, _) = env.join(token(&c), "Cleo").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, view) = env
        .public(
            "GET",
            &format!("/collections/{}", token(&c)),
            Some(&session),
            None,
        )
        .await;
    assert_eq!(view["closed"], true);
}

#[tokio::test]
async fn a_closed_collection_stays_viewable_and_loses_nothing() {
    let (env, c, session) = env().await;
    env.set_now(end_of_day(DAY).unwrap() + 30 * 86_400);
    let (status, view) = env
        .public(
            "GET",
            &format!("/collections/{}", token(&c)),
            Some(&session),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["participants"].as_array().unwrap().len(), 1);
    let (status, pieces) = env
        .public(
            "GET",
            &format!("/collections/{}/pieces", token(&c)),
            Some(&session),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!pieces["features"].as_array().unwrap().is_empty());
    let (_, all) = env.admin("GET", "/collections", None).await;
    assert_eq!(all[0]["closed"], true);
    assert_eq!(all[0]["participant_count"], 1);
}

#[tokio::test]
async fn the_admin_can_close_earlier() {
    let (env, c, _) = env().await;
    let id = c["id"].as_i64().unwrap();
    let (status, closed) = env
        .admin("POST", &format!("/collections/{id}/close"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(closed["closed"], true);
    assert_eq!(closed["closing_set_by_admin"], true);
    assert_eq!(env.join(token(&c), "Ben").await.0, StatusCode::FORBIDDEN);
    // Closing again changes nothing.
    let (status, _) = env
        .admin("POST", &format!("/collections/{id}/close"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_admin_can_close_later_and_back_to_the_end_of_the_day() {
    let (env, c, _) = env().await;
    let id = c["id"].as_i64().unwrap();
    env.set_now(end_of_day(DAY).unwrap() + 3600);
    assert_eq!(env.join(token(&c), "Ben").await.0, StatusCode::FORBIDDEN);

    let (status, later) = env
        .admin(
            "PUT",
            &format!("/collections/{id}/closing"),
            Some(json!({"until_day": "2027-05-09"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(later["closed"], false);
    assert_eq!(later["closes_at"], end_of_day("2027-05-09").unwrap());
    assert_eq!(env.join(token(&c), "Ben").await.0, StatusCode::CREATED);

    env.set_now(end_of_day("2027-05-09").unwrap());
    assert_eq!(env.join(token(&c), "Cleo").await.0, StatusCode::FORBIDDEN);

    let (_, reset) = env
        .admin(
            "PUT",
            &format!("/collections/{id}/closing"),
            Some(json!({"until_day": null})),
        )
        .await;
    assert_eq!(reset["closing_set_by_admin"], false);
    assert_eq!(reset["closes_at"], end_of_day(DAY).unwrap());
    assert_eq!(reset["closed"], true);
}

#[tokio::test]
async fn closing_needs_the_password_a_known_collection_and_a_real_day() {
    let (env, _, _) = env().await;
    let (status, _) = env
        .call("POST", "/api/admin/collections/1/close", false, None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = env.admin("POST", "/collections/99/close", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = env
        .admin(
            "PUT",
            "/collections/99/closing",
            Some(json!({"until_day": "2027-05-09"})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = env
        .admin(
            "PUT",
            "/collections/1/closing",
            Some(json!({"until_day": "2027-02-30"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_closing_day_that_has_already_ended_is_refused_with_a_message() {
    let (env, c, _) = env().await;
    let id = c["id"].as_i64().unwrap();
    // The clock stands at noon of DAY: the end of DAY is still ahead, the day before is over.
    let uri = format!("/collections/{id}/closing");
    let (status, _) = env
        .admin("PUT", &uri, Some(json!({"until_day": DAY})))
        .await;
    assert_eq!(status, StatusCode::OK);
    let res = env
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/admin{uri}"))
                .header("authorization", format!("Bearer {PASSWORD}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"until_day": "2027-05-07"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let text = String::from_utf8(
        axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(text.contains("already over"), "{text}");
    // The collection is unchanged: it still closes at the end of DAY.
    let (_, v) = env.admin("GET", "/collections", None).await;
    assert_eq!(v[0]["closes_at"], end_of_day(DAY).unwrap());
}

#[tokio::test]
async fn the_shared_guard_refuses_changes_to_a_closed_collection() {
    let (env, _, _) = env().await;
    {
        let store = env.store.lock().unwrap();
        assert!(store.ensure_open(1).is_ok());
        assert!(matches!(store.ensure_open(99), Err(OpenError::NotFound)));
    }
    env.set_now(end_of_day(DAY).unwrap());
    let store = env.store.lock().unwrap();
    assert!(matches!(store.ensure_open(1), Err(OpenError::Closed)));
}

#[test]
fn a_database_from_before_closing_is_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE collection (
                id INTEGER PRIMARY KEY, municipality_id INTEGER NOT NULL,
                version_id INTEGER NOT NULL, layout_name TEXT NOT NULL, day TEXT NOT NULL,
                token TEXT NOT NULL UNIQUE, point_lon REAL NOT NULL, point_lat REAL NOT NULL);",
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert!(store.collections().unwrap().is_empty());
}

#[test]
fn a_database_from_before_half_statuses_is_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE collection_piece (
                collection_id INTEGER NOT NULL, piece_id INTEGER NOT NULL, area_id INTEGER,
                status TEXT NOT NULL DEFAULT 'open', PRIMARY KEY (collection_id, piece_id));",
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert!(store.collection_pieces(1).unwrap().is_empty());
}
