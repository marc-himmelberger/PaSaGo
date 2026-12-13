//! PaSaGo server (walking skeleton: health check and the built web page).

use std::path::{Path, PathBuf};

use axum::{Router, routing::get};
use tower_http::services::ServeDir;

/// Serves `/health` and, for everything else, the files of the built web page.
fn app(web_dir: &Path) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .fallback_service(ServeDir::new(web_dir))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let address = std::env::var("PASAGO_ADDRESS").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let web_dir =
        PathBuf::from(std::env::var("PASAGO_WEB_DIR").unwrap_or_else(|_| "web/dist".to_owned()));
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("listening on {address}");
    axum::serve(listener, app(&web_dir)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn temp_web_dir(index: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pasago-web-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), index).unwrap();
        dir
    }

    #[tokio::test]
    async fn serves_the_built_page_at_the_root() {
        let dir = temp_web_dir("<h1>fictional page</h1>");
        let response = app(&dir)
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], b"<h1>fictional page</h1>");
    }

    #[tokio::test]
    async fn health_check_answers_ok() {
        let response = app(std::path::Path::new("does-not-exist"))
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
    }
}
