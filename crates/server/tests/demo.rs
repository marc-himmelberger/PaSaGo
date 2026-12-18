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

    /// Musterhausen and Beispielstadt (the same fictional streets), both offered by the demo, and the
    /// demo's admin routes. Returns the store too, to prepare layouts.
    fn two_villages() -> (Router, Arc<Mutex<Store>>) {
        let mut store = Store::open_in_memory().unwrap();
        server::demo::seed(&mut store).unwrap();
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
        let source = Arc::new(server::import::OverpassSource::new("http://127.0.0.1:1"));
        let router = app(store.clone(), &dirs())
            .nest(
                "/api",
                server::demo::router(
                    store.clone(),
                    Some("Beispielstadt, Musterhausen".to_owned()),
                ),
            )
            .nest(
                "/api/demo/admin",
                server::demo::admin_router(store.clone(), source),
            );
        (router, store)
    }

    async fn status_of(router: &Router, uri: &str) -> StatusCode {
        let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
        router.clone().oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn the_info_lists_every_demo_municipality_with_where_it_is() {
        let (router, _) = two_villages();
        let info = get(&router, "/api/demo/info", None).await;
        let list = info["municipalities"].as_array().unwrap();
        let names: Vec<_> = list.iter().map(|m| m["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            ["Beispielstadt", "Musterhausen"],
            "in the order of the selection"
        );
        assert_eq!(info["municipality"], "Beispielstadt");
        for m in list {
            assert!(m["id"].is_i64());
            let b: Vec<f64> = m["bounds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect();
            assert!(
                b[0] < b[2] && b[1] < b[3],
                "west < east, south < north: {b:?}"
            );
            let (lon, lat) = (
                m["centre"]["lon"].as_f64().unwrap(),
                m["centre"]["lat"].as_f64().unwrap(),
            );
            assert!(b[0] <= lon && lon <= b[2] && b[1] <= lat && lat <= b[3]);
            assert!(
                m["outline"].as_array().unwrap().len() >= 3,
                "a polygon around the streets"
            );
            assert!(m["piece_count"].as_i64().unwrap() > 0);
        }
    }

    #[tokio::test]
    async fn without_a_selection_the_info_lists_only_the_fictional_municipality_if_present() {
        let info = get(&local_app(true, None), "/api/demo/info", None).await;
        assert_eq!(info["municipalities"].as_array().unwrap().len(), 1);
        let info = get(&local_app(false, None), "/api/demo/info", None).await;
        assert_eq!(info["municipalities"][0]["name"], "Beispielstadt");
    }

    #[tokio::test]
    async fn a_demo_collection_is_made_on_the_chosen_municipality() {
        let (router, _) = two_villages();
        let info = get(&router, "/api/demo/info", None).await;
        let musterhausen = info["municipalities"][1]["id"].as_i64().unwrap();
        let body = format!(r#"{{"municipality":{musterhausen}}}"#);
        let (status, created) = post(&router, "/api/demo/collections", &body).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["municipality"], "Musterhausen");
        let (status, _) = post(
            &router,
            "/api/demo/collections",
            r#"{"municipality":99999}"#,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "not one of the demo municipalities"
        );
    }

    #[tokio::test]
    async fn a_demo_collection_can_use_a_layout_of_the_municipality() {
        let (router, store) = two_villages();
        let (own, other) = {
            let mut store = store.lock().unwrap();
            let all = store.municipalities().unwrap();
            let id = |name: &str| all.iter().find(|m| m.name == name).unwrap().id;
            let own = store
                .create_layout(id("Beispielstadt"), "Eigene", None)
                .unwrap()
                .unwrap();
            let other = store
                .create_layout(id("Musterhausen"), "Fremde", None)
                .unwrap()
                .unwrap();
            let area = [(8.0, 47.0), (8.1, 47.0), (8.1, 47.1)]
                .map(|(lon, lat)| domain::Coord { lon, lat });
            store.create_area(own.id, "Alles", &area).unwrap();
            (own, other)
        };
        let body = format!(
            r#"{{"municipality":{},"layout":{}}}"#,
            own.municipality_id, own.id
        );
        let (status, created) = post(&router, "/api/demo/collections", &body).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["layout"], "chosen");
        assert!(created["simulator_start"]["lon"].is_f64(), "{created}");
        let token = created["token"].as_str().unwrap();
        let (_, joined) = post(
            &router,
            &format!("/api/join/{token}"),
            r#"{"nickname":"Anna"}"#,
        )
        .await;
        let session = joined["session"].as_str().unwrap();
        let view = get(&router, &format!("/api/collections/{token}"), Some(session)).await;
        assert_eq!(view["municipality"], "Beispielstadt");
        assert_eq!(
            view["areas"].as_array().unwrap().len(),
            1,
            "the chosen layout, not a new one"
        );
        // A layout of another municipality is refused.
        let body = format!(
            r#"{{"municipality":{},"layout":{}}}"#,
            own.municipality_id, other.id
        );
        let (status, _) = post(&router, "/api/demo/collections", &body).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_generated_demo_layout_does_not_pile_up_in_the_layouts_of_the_municipality() {
        let (router, store) = two_villages();
        let (_, created) = post(&router, "/api/demo/collections", "{}").await;
        let token = created["token"].as_str().unwrap();
        let (_, joined) = post(
            &router,
            &format!("/api/join/{token}"),
            r#"{"nickname":"Anna"}"#,
        )
        .await;
        let session = joined["session"].as_str().unwrap();
        let view = get(&router, &format!("/api/collections/{token}"), Some(session)).await;
        assert_eq!(
            view["areas"].as_array().unwrap().len(),
            4,
            "the collection keeps its areas"
        );
        let store = store.lock().unwrap();
        for m in store.municipalities().unwrap() {
            assert!(store.layouts(m.id).unwrap().is_empty(), "{}", m.name);
        }
    }

    #[tokio::test]
    async fn the_demo_acts_as_admin_without_a_password_on_its_own_path() {
        let (router, _) = two_villages();
        assert_eq!(
            status_of(&router, "/api/demo/admin/municipalities").await,
            StatusCode::OK
        );
        // The real admin routes are not nested here at all; with the password layer they would be 401.
        assert_ne!(
            status_of(&router, "/api/admin/municipalities").await,
            StatusCode::OK
        );
    }

    #[test]
    fn the_outline_is_the_convex_hull_of_the_points() {
        let p = |lon, lat| domain::Coord { lon, lat };
        let hull = server::demo::convex_hull(&[
            p(0.0, 0.0),
            p(1.0, 0.0),
            p(0.5, 0.5),
            p(1.0, 1.0),
            p(0.0, 1.0),
            p(0.5, 0.0),
        ]);
        assert_eq!(hull.len(), 4, "{hull:?}");
        assert!(!hull.contains(&p(0.5, 0.5)));
        assert!(server::demo::convex_hull(&[p(0.0, 0.0)]).len() <= 1);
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
