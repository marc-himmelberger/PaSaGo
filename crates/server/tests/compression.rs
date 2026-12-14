//! Response compression: static assets and JSON are compressed (the phone is on a slow network),
//! the tile file with its Range responses never is (PMTiles reads exact byte ranges).

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, http::Request};
use server::store::Store;
use server::web::{AppDirs, app};
use tower::ServiceExt;

fn router(dir: &std::path::Path) -> Router {
    std::fs::create_dir_all(dir.join("web")).unwrap();
    std::fs::create_dir_all(dir.join("tiles")).unwrap();
    std::fs::write(
        dir.join("web/app.js"),
        "console.log('pasago');\n".repeat(400),
    )
    .unwrap();
    std::fs::write(dir.join("web/core.wasm"), vec![0u8; 20_000]).unwrap();
    std::fs::write(dir.join("tiles/test.pmtiles"), vec![7u8; 5_000]).unwrap();
    app(
        Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
        &AppDirs {
            web: dir.join("web"),
            tiles: dir.join("tiles"),
        },
    )
}

async fn get(router: &Router, uri: &str, headers: &[(&str, &str)]) -> axum::response::Response {
    let mut request = Request::get(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

fn encoding(response: &axum::response::Response) -> Option<String> {
    response
        .headers()
        .get("content-encoding")
        .map(|v| v.to_str().unwrap().to_owned())
}

#[tokio::test]
async fn scripts_wasm_and_json_are_compressed() {
    let dir = tempfile::tempdir().unwrap();
    let router = router(dir.path());
    for uri in ["/app.js", "/core.wasm", "/api/config"] {
        let response = get(&router, uri, &[("accept-encoding", "br, gzip")]).await;
        assert_eq!(response.status(), 200, "{uri}");
        assert!(encoding(&response).is_some(), "{uri} is compressed");
    }
    let gzip = get(&router, "/app.js", &[("accept-encoding", "gzip")]).await;
    assert_eq!(encoding(&gzip).as_deref(), Some("gzip"));
    let plain = get(&router, "/app.js", &[]).await;
    assert_eq!(encoding(&plain), None, "no Accept-Encoding, no compression");
}

#[tokio::test]
async fn tile_ranges_are_served_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let router = router(dir.path());
    let response = get(
        &router,
        "/tiles/test.pmtiles",
        &[("accept-encoding", "br, gzip"), ("range", "bytes=10-19")],
    )
    .await;
    assert_eq!(response.status(), 206);
    assert_eq!(encoding(&response), None);
    assert_eq!(
        response.headers().get("content-range").unwrap(),
        "bytes 10-19/5000"
    );
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(body.len(), 10);
    // Also a whole-file read is left alone: the archive is already compressed inside.
    let whole = get(
        &router,
        "/tiles/test.pmtiles",
        &[("accept-encoding", "gzip")],
    )
    .await;
    assert_eq!(encoding(&whole), None);
}
