//! Admin access (PRD FR-6): no setup function without the password.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, Response, StatusCode},
};
use server::admin::{self, AdminConfig, ConfigError};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::overpass::parse_response;
use server::store::Store;
use tower::ServiceExt;

const V1: &str = include_str!("fixtures/musterhausen_v1.json");
/// Fictional; injected at runtime, never a real secret.
const PASSWORD: &str = "fictional-test-password";

struct Canned;

impl StreetSource for Canned {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        Ok(parse_response(V1)?)
    }
}

fn app() -> Router {
    let config = AdminConfig::new(PASSWORD).unwrap();
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    admin::router(config, store, Arc::new(Canned))
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    password: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, String) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(p) = password {
        req = req.header("authorization", format!("Bearer {p}"));
    }
    let req = if let Some(b) = body {
        req.header("content-type", "application/json")
            .body(Body::from(b.to_owned()))
    } else {
        req.body(Body::empty())
    }
    .unwrap();
    let res: Response<Body> = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

const NEW: &str = r#"{"osm_relation_id":424242,"name":"Musterhausen"}"#;

#[tokio::test]
async fn every_setup_function_is_denied_without_the_password() {
    let app = app();
    for (method, uri, body) in [
        ("GET", "/municipalities", None),
        ("POST", "/municipalities", Some(NEW)),
        ("POST", "/municipalities/1/import", None),
    ] {
        for password in [None, Some("wrong"), Some("")] {
            let (status, _) = call(&app, method, uri, password, body).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }
    // Nothing was created by the denied requests.
    let (_, list) = call(&app, "GET", "/municipalities", Some(PASSWORD), None).await;
    assert_eq!(list, "[]");
}

#[tokio::test]
async fn admin_creates_a_municipality_imports_and_sees_versions() {
    let app = app();
    let (status, body) = call(&app, "POST", "/municipalities", Some(PASSWORD), Some(NEW)).await;
    assert_eq!(status, StatusCode::CREATED);
    let created: serde_json::Value = serde_json::from_str(&body).unwrap();
    let id = created["id"].as_i64().unwrap();

    let uri = format!("/municipalities/{id}/import");
    let (status, _) = call(&app, "POST", &uri, Some(PASSWORD), None).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(&app, "POST", &uri, Some(PASSWORD), None).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = call(&app, "GET", "/municipalities", Some(PASSWORD), None).await;
    assert_eq!(status, StatusCode::OK);
    let list: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list[0]["name"], "Musterhausen");
    assert_eq!(list[0]["osm_relation_id"], 424_242);
    let versions = list[0]["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["number"], 1);
    assert_eq!(versions[1]["number"], 2);
    assert_eq!(versions[0]["piece_count"], 24);
}

#[tokio::test]
async fn importing_an_unknown_municipality_is_not_found() {
    let (status, _) = call(
        &app(),
        "POST",
        "/municipalities/99/import",
        Some(PASSWORD),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn missing_or_empty_configuration_fails_clearly() {
    assert!(matches!(AdminConfig::new(""), Err(ConfigError::Missing)));
    assert!(matches!(AdminConfig::new("   "), Err(ConfigError::Missing)));
    let msg = ConfigError::Missing.to_string();
    assert!(msg.contains("PASAGO_ADMIN_PASSWORD"), "{msg}");
}
