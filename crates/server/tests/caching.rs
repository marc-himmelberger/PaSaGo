//! Cache headers: files with a content hash in their name (Vite's `assets/`) never change and are
//! cached for a year; the page that names them is always revalidated, so a new build is picked up.

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, http::Request};
use server::store::Store;
use server::web::{AppDirs, app};
use tower::ServiceExt;

fn router(dir: &std::path::Path) -> Router {
    std::fs::create_dir_all(dir.join("web/assets")).unwrap();
    std::fs::create_dir_all(dir.join("tiles")).unwrap();
    std::fs::write(dir.join("web/index.html"), "<!doctype html><p>PaSaGo").unwrap();
    std::fs::write(dir.join("web/assets/index-AbC123.js"), "console.log(1)").unwrap();
    std::fs::write(dir.join("web/assets/client_wasm_bg-9xYz.wasm"), [0u8; 16]).unwrap();
    app(
        Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
        &AppDirs {
            web: dir.join("web"),
            tiles: dir.join("tiles"),
        },
    )
}

async fn cache_control(router: &Router, uri: &str) -> (u16, Option<String>) {
    let response = router
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let value = response
        .headers()
        .get("cache-control")
        .map(|v| v.to_str().unwrap().to_owned());
    (response.status().as_u16(), value)
}

#[tokio::test]
async fn hashed_assets_are_immutable() {
    let dir = tempfile::tempdir().unwrap();
    let router = router(dir.path());
    for uri in [
        "/assets/index-AbC123.js",
        "/assets/client_wasm_bg-9xYz.wasm",
    ] {
        let (status, cache) = cache_control(&router, uri).await;
        assert_eq!(status, 200, "{uri}");
        assert_eq!(
            cache.as_deref(),
            Some("public, max-age=31536000, immutable"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn the_page_is_always_revalidated() {
    let dir = tempfile::tempdir().unwrap();
    let router = router(dir.path());
    for uri in ["/", "/index.html"] {
        let (status, cache) = cache_control(&router, uri).await;
        assert_eq!(status, 200, "{uri}");
        assert_eq!(cache.as_deref(), Some("no-cache"), "{uri}");
    }
}

#[tokio::test]
async fn missing_assets_and_the_api_are_not_cached_as_immutable() {
    let dir = tempfile::tempdir().unwrap();
    let router = router(dir.path());
    let (status, cache) = cache_control(&router, "/assets/gone-0000.js").await;
    assert_eq!(status, 404);
    assert_eq!(cache, None);
    let (_, cache) = cache_control(&router, "/api/config").await;
    assert_eq!(cache, None);
}
