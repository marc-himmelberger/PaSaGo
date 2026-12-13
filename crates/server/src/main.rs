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

/// `server import --relation <osm relation id> --name <name> [--db <file>] [--overpass <url>]`
///
/// Platform Admin function: imports the current streets of a municipality as a
/// new street data version. Run locally by the operator; the HTTP equivalent
/// is `POST /api/admin/municipalities/{id}/import` (admin password).
fn run_import(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut relation = None;
    let mut name = None;
    let mut db = "pasago.sqlite".to_owned();
    let mut endpoint = server::overpass::DEFAULT_ENDPOINT.to_owned();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--relation" => relation = Some(value.parse::<i64>()?),
            "--name" => name = Some(value.clone()),
            "--db" => db.clone_from(value),
            "--overpass" => endpoint.clone_from(value),
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let municipality = server::store::MunicipalityRef {
        osm_relation_id: relation.ok_or("--relation is required")?,
        name: name.ok_or("--name is required")?,
    };
    let mut store = server::store::Store::open(std::path::Path::new(&db))?;
    let source = server::import::OverpassSource::new(endpoint);
    let version = server::import::import_municipality(&mut store, &source, &municipality)?;
    let pieces = store.pieces(version.id)?.len();
    println!(
        "{}: street data version {} with {pieces} pieces",
        municipality.name, version.number
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("import") {
        return run_import(&args[1..]);
    }
    // Fails clearly at start if the operator has not configured the admin password.
    let admin_config = server::admin::AdminConfig::from_env()?;
    let db = std::env::var("PASAGO_DB").unwrap_or_else(|_| "pasago.sqlite".to_owned());
    let store = std::sync::Arc::new(std::sync::Mutex::new(server::store::Store::open(
        Path::new(&db),
    )?));
    let source = std::sync::Arc::new(server::import::OverpassSource::new(
        std::env::var("PASAGO_OVERPASS_URL")
            .unwrap_or_else(|_| server::overpass::DEFAULT_ENDPOINT.to_owned()),
    ));
    let admin = server::admin::router(admin_config, store, source);
    let address = std::env::var("PASAGO_ADDRESS").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let web_dir =
        PathBuf::from(std::env::var("PASAGO_WEB_DIR").unwrap_or_else(|_| "web/dist".to_owned()));
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("listening on {address}");
    axum::serve(listener, app(&web_dir).nest("/api/admin", admin)).await?;
    Ok(())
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
