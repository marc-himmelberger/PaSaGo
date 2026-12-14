//! Demo mode (PRD FR-41, FR-43): demo collections can be created in demo builds only.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use server::store::Store;
use server::web::{AppDirs, app};
use tower::ServiceExt;

async fn post(router: &Router, uri: &str, body: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn dirs() -> AppDirs {
    AppDirs {
        web: "does-not-exist".into(),
        tiles: "does-not-exist".into(),
    }
}

#[tokio::test]
async fn the_app_itself_has_no_way_to_create_a_demo_collection() {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let router = app(store, &dirs());
    let (status, _) = post(&router, "/api/demo/collections", "{}").await;
    assert!(!status.is_success(), "got {status}");
}

#[cfg(feature = "demo")]
mod demo_build {
    use super::*;

    fn demo_app() -> Router {
        let mut store = Store::open_in_memory().unwrap();
        server::demo::seed(&mut store).unwrap();
        let store = Arc::new(Mutex::new(store));
        app(store.clone(), &dirs()).nest("/api", server::demo::router(store, None))
    }

    async fn get(router: &Router, uri: &str, session: Option<&str>) -> Value {
        let mut req = Request::builder().uri(uri);
        if let Some(s) = session {
            req = req.header("x-session", s);
        }
        let res = router
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }

    /// A local municipality (the fictional streets again, under another name) next to the seeded one.
    fn local_app(seeded: bool, selection: Option<&str>) -> Router {
        let mut store = Store::open_in_memory().unwrap();
        if seeded {
            server::demo::seed(&mut store).unwrap();
        }
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/musterhausen_v1.json"
        );
        server::import::import_municipality(
            &mut store,
            &server::import::FileSource::new(fixture),
            &server::store::MunicipalityRef {
                osm_relation_id: 7,
                name: "Beispielstadt".to_owned(),
            },
        )
        .unwrap();
        let store = Arc::new(Mutex::new(store));
        app(store.clone(), &dirs()).nest(
            "/api",
            server::demo::router(store, selection.map(str::to_owned)),
        )
    }

    async fn municipality_of_new_collection(router: &Router) -> (Value, Value) {
        let (status, created) = post(router, "/api/demo/collections", "{}").await;
        assert_eq!(status, StatusCode::CREATED);
        let token = created["token"].as_str().unwrap().to_owned();
        let (_, joined) = post(
            router,
            &format!("/api/join/{token}"),
            r#"{"nickname":"Anna"}"#,
        )
        .await;
        let session = joined["session"].as_str().unwrap();
        let view = get(router, &format!("/api/collections/{token}"), Some(session)).await;
        (created, view)
    }

    #[tokio::test]
    async fn the_selected_local_municipality_gets_four_areas_and_a_start_point() {
        let router = local_app(true, Some("beispielstadt"));
        let (created, view) = municipality_of_new_collection(&router).await;
        assert_eq!(view["municipality"], "Beispielstadt");
        assert_eq!(view["areas"].as_array().unwrap().len(), 4);
        // The simulator starts where the collection starts, from the data and not a constant.
        let point = &created["collection_point"];
        assert_eq!(&created["simulator_start"], point);
        assert_eq!(point["lon"], view["collection_point"]["lon"]);
        assert_eq!(point["lat"], view["collection_point"]["lat"]);
        let info = get(&router, "/api/demo/info", None).await;
        assert_eq!(info["municipality"], "Beispielstadt");
    }

    #[tokio::test]
    async fn without_a_selection_musterhausen_wins_and_otherwise_the_only_municipality() {
        let (created, view) = municipality_of_new_collection(&local_app(true, None)).await;
        assert_eq!(view["municipality"], "Musterhausen");
        assert!(created["simulator_start"].is_null());
        assert_eq!(view["areas"].as_array().unwrap().len(), 3);
        let (_, view) = municipality_of_new_collection(&local_app(false, None)).await;
        assert_eq!(view["municipality"], "Beispielstadt");
    }

    #[tokio::test]
    async fn an_unknown_selection_is_not_found() {
        let router = local_app(true, Some("Nirgendwo"));
        let (status, _) = post(&router, "/api/demo/collections", "{}").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_demo_collection_can_be_created_and_joined() {
        let router = demo_app();
        let (status, created) = post(&router, "/api/demo/collections", "{}").await;
        assert_eq!(status, StatusCode::CREATED);
        let token = created["token"].as_str().unwrap();
        assert_eq!(created["join_path"], format!("/#join/{token}"));
        let (status, joined) = post(
            &router,
            &format!("/api/join/{token}"),
            r#"{"nickname":"Anna"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(joined["session"].is_string());
    }

    #[tokio::test]
    async fn every_demo_collection_is_its_own() {
        let router = demo_app();
        let (_, a) = post(&router, "/api/demo/collections", "{}").await;
        let (_, b) = post(&router, "/api/demo/collections", r#"{"day":"2099-01-02"}"#).await;
        assert_ne!(a["token"], b["token"]);
        let (status, _) = post(&router, "/api/demo/collections", r#"{"day":"nonsense"}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_demo_collection_has_areas_with_streets_in_each() {
        let router = demo_app();
        let (_, created) = post(&router, "/api/demo/collections", "{}").await;
        let token = created["token"].as_str().unwrap();
        let (_, joined) = post(
            &router,
            &format!("/api/join/{token}"),
            r#"{"nickname":"Anna"}"#,
        )
        .await;
        let session = joined["session"].as_str().unwrap();
        let get = |uri: String| {
            let router = router.clone();
            let session = session.to_owned();
            async move {
                let req = Request::builder()
                    .uri(uri)
                    .header("x-session", session)
                    .body(Body::empty())
                    .unwrap();
                let res = router.oneshot(req).await.unwrap();
                let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap();
                serde_json::from_slice::<Value>(&bytes).unwrap()
            }
        };
        let view = get(format!("/api/collections/{token}")).await;
        let areas = view["areas"].as_array().unwrap();
        assert!((3..=4).contains(&areas.len()), "{} areas", areas.len());
        let progress = get(format!("/api/collections/{token}/progress")).await;
        for area in progress["areas"].as_array().unwrap() {
            assert!(area["total_m"].as_f64().unwrap() > 0.0, "{area}");
        }
    }
}
