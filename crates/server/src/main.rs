//! PaSaGo server: street data import, map data, tiles and the built web page.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use server::store::Store;
use server::web::{AppDirs, app};

/// `server import --relation <osm relation id> --name <name> [--db <file>] [--overpass <url> | --file <overpass.json>]`
///
/// With `--file` the streets are read from a file in the Overpass JSON shape instead of the network.
///
/// Platform Admin function: imports the current streets of a municipality as a
/// new street data version. Run locally by the operator; the HTTP equivalent
/// is `POST /api/admin/municipalities/{id}/import` (admin password).
fn run_import(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut relation = None;
    let mut name = None;
    let mut db = "pasago.sqlite".to_owned();
    let mut endpoint = server::overpass::DEFAULT_ENDPOINT.to_owned();
    let mut file: Option<String> = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--relation" => relation = Some(value.parse::<i64>()?),
            "--name" => name = Some(value.clone()),
            "--db" => db.clone_from(value),
            "--overpass" => endpoint.clone_from(value),
            "--file" => file = Some(value.clone()),
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let municipality = server::store::MunicipalityRef {
        osm_relation_id: relation.ok_or("--relation is required")?,
        name: name.ok_or("--name is required")?,
    };
    let mut store = server::store::Store::open(std::path::Path::new(&db))?;
    let source: Box<dyn server::import::StreetSource> = match file {
        Some(path) => Box::new(server::import::FileSource::new(path)),
        None => Box::new(server::import::OverpassSource::new(endpoint)),
    };
    let version = server::import::import_municipality(&mut store, &*source, &municipality)?;
    let pieces = store.pieces(version.id)?.len();
    println!(
        "{}: street data version {} with {pieces} pieces",
        municipality.name, version.number
    );
    Ok(())
}

/// The database file (`PASAGO_DB`); with the `demo` feature and `PASAGO_DEMO=1` and no
/// `PASAGO_DB` instead an in-memory database with the fictional demo municipality. In demo mode
/// with `PASAGO_DB` the file is used (the local demo with real data, `scripts/demo-local.sh`);
/// if it has no municipality yet, the fictional one is added.
fn open_store() -> Result<Store, Box<dyn std::error::Error>> {
    #[cfg(feature = "demo")]
    if std::env::var("PASAGO_DEMO").is_ok_and(|v| v == "1") {
        let mut store = match std::env::var("PASAGO_DB") {
            Ok(db) => Store::open(std::path::Path::new(&db))?,
            Err(_) => Store::open_in_memory()?,
        };
        if store.municipalities()?.is_empty() {
            server::demo::seed(&mut store)?;
        }
        return Ok(store);
    }
    let db = std::env::var("PASAGO_DB").unwrap_or_else(|_| "pasago.sqlite".to_owned());
    Ok(Store::open(std::path::Path::new(&db))?)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("import") {
        return run_import(&args[1..]);
    }
    // Fails clearly at start if the operator has not configured the admin password.
    let admin_config = server::admin::AdminConfig::from_env()?;
    let store = Arc::new(Mutex::new(open_store()?));
    let source = Arc::new(server::import::OverpassSource::new(
        std::env::var("PASAGO_OVERPASS_URL")
            .unwrap_or_else(|_| server::overpass::DEFAULT_ENDPOINT.to_owned()),
    ));
    #[cfg(feature = "demo")]
    let demo_source = source.clone();
    let admin = server::admin::router(admin_config, store.clone(), source);
    let address = std::env::var("PASAGO_ADDRESS").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let dirs = AppDirs {
        web: PathBuf::from(
            std::env::var("PASAGO_WEB_DIR").unwrap_or_else(|_| "web/dist".to_owned()),
        ),
        tiles: PathBuf::from(
            std::env::var("PASAGO_TILES_DIR").unwrap_or_else(|_| "tiles".to_owned()),
        ),
    };
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("listening on {address}");
    let app = app(store.clone(), &dirs).nest("/api/admin", admin);
    // Demo collections can only be created by a demo build that runs in demo mode (PRD FR-43).
    #[cfg(feature = "demo")]
    let app = if std::env::var("PASAGO_DEMO").is_ok_and(|v| v == "1") {
        // The demo start page edits area layouts as admin without typing the password: a demo
        // server is for local use only (docs/base-map.md).
        app.nest(
            "/api",
            server::demo::router(
                store.clone(),
                std::env::var("PASAGO_DEMO_MUNICIPALITY").ok(),
            ),
        )
        .nest(
            "/api/demo/admin",
            server::demo::admin_router(store, demo_source),
        )
    } else {
        app
    };
    axum::serve(listener, app).await?;
    Ok(())
}
