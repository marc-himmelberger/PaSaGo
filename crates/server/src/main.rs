//! PaSaGo server (walking skeleton: serves a health check only).

use axum::{Router, routing::get};

fn app() -> Router {
    Router::new().route("/health", get(|| async { "ok" }))
}

/// `server import --relation <osm relation id> --name <name> [--db <file>] [--overpass <url>]`
///
/// Platform Admin function: imports the current streets of a municipality as a
/// new street data version. Not exposed over HTTP until the admin password
/// exists (M2).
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
    let address = std::env::var("PASAGO_ADDRESS").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("listening on {address}");
    axum::serve(listener, app()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_check_answers_ok() {
        let response = app()
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
    }
}
