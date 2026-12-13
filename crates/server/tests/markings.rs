//! Border halves and street markings of an area layout (PRD FR-4, FR-5, FR-17).

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::PieceStatus;
use serde_json::{Value, json};
use server::admin::{self, AdminConfig};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::overpass::parse_response;
use server::store::Store;
use tower::ServiceExt;

const V1: &str = include_str!("fixtures/musterhausen_v1.json");
const PASSWORD: &str = "fictional-test-password";

struct Canned;

impl StreetSource for Canned {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        Ok(parse_response(V1)?)
    }
}

struct Api {
    router: Router,
    store: Arc<Mutex<Store>>,
}

impl Api {
    async fn call_as(
        &self,
        password: Option<&str>,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(p) = password {
            req = req.header("authorization", format!("Bearer {p}"));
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

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_as(Some(PASSWORD), method, uri, body).await
    }

    async fn area(&self, layout: i64, name: &str, w: f64, e: f64) -> i64 {
        let polygon = json!([[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]]);
        let (status, area) = self
            .call(
                "POST",
                &format!("/layouts/{layout}/areas"),
                Some(json!({"name": name, "polygon": polygon})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        area["id"].as_i64().unwrap()
    }

    async fn layout(&self, name: &str) -> i64 {
        let (status, layout) = self
            .call(
                "POST",
                "/municipalities/1/layouts",
                Some(json!({"name": name})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        layout["id"].as_i64().unwrap()
    }

    async fn piece(&self, layout: i64, way: i64, index: i64) -> Value {
        let (_, detail) = self.call("GET", &format!("/layouts/{layout}"), None).await;
        detail["pieces"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["properties"]["way"] == way && f["properties"]["index"] == index)
            .unwrap()["properties"]
            .clone()
    }

    async fn progress(&self, layout: i64, area: i64) -> Value {
        let (status, all) = self
            .call("GET", &format!("/layouts/{layout}/progress"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        all.as_array()
            .unwrap()
            .iter()
            .find(|p| p["area_id"] == area)
            .unwrap()
            .clone()
    }
}

/// An API with the imported municipality 1 (Hauptstrasse way 1001, 10 pieces; Kurzgasse 1002).
async fn api() -> Api {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let router = admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store.clone(),
        Arc::new(Canned),
    );
    let api = Api { router, store };
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.call("POST", "/municipalities", Some(new)).await;
    let (status, _) = api.call("POST", "/municipalities/1/import", None).await;
    assert_eq!(status, StatusCode::CREATED);
    api
}

fn close(a: &Value, b: f64) -> bool {
    (a.as_f64().unwrap() - b).abs() < 1e-6
}

#[tokio::test]
async fn the_halves_of_a_border_street_count_only_for_their_own_area() {
    let api = api().await;
    let layout = api.layout("A").await;
    let a = api.area(layout, "Nord", 7.9998, 8.0006).await;
    let b = api.area(layout, "Süd", 8.0006, 8.0040).await;
    api.store
        .lock()
        .unwrap()
        .set_piece_status(1, 1002, 0, PieceStatus::Collected)
        .unwrap();
    let kurz = api.piece(layout, 1002, 0).await;
    let length = kurz["length_m"].as_f64().unwrap();

    // Before: Kurzgasse counts fully for the area it lies in.
    assert!(close(&api.progress(layout, a).await["collected_m"], length));

    let uri = format!("/layouts/{layout}/pieces/1002/0/halves");
    let (status, _) = api
        .call("PUT", &uri, Some(json!({"left": a, "right": b})))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let piece = api.piece(layout, 1002, 0).await;
    assert_eq!(piece["left_area_id"], a);
    assert_eq!(piece["right_area_id"], b);
    assert!(piece["area_id"].is_null());
    assert!(close(
        &api.progress(layout, a).await["collected_m"],
        length / 2.0
    ));
    assert!(close(
        &api.progress(layout, b).await["collected_m"],
        length / 2.0
    ));

    // Assigning the piece as a whole again removes the halves.
    let whole = format!("/layouts/{layout}/pieces/1002/0/area");
    api.call("PUT", &whole, Some(json!({"area_id": b}))).await;
    let piece = api.piece(layout, 1002, 0).await;
    assert_eq!(piece["area_id"], b);
    assert!(piece["left_area_id"].is_null());
    assert!(close(&api.progress(layout, a).await["collected_m"], 0.0));
}

#[tokio::test]
async fn halves_reject_areas_of_another_layout_and_unknown_pieces() {
    let api = api().await;
    let layout = api.layout("A").await;
    let other = api.layout("B").await;
    let foreign = api.area(other, "X", 7.9998, 8.0006).await;
    let own = api.area(layout, "Nord", 7.9998, 8.0006).await;
    let uri = format!("/layouts/{layout}/pieces/1002/0/halves");
    let (status, _) = api
        .call("PUT", &uri, Some(json!({"left": foreign, "right": own})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let missing = format!("/layouts/{layout}/pieces/9/0/halves");
    let (status, _) = api
        .call("PUT", &missing, Some(json!({"left": own, "right": null})))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn marked_pieces_are_excluded_and_not_counted_in_progress() {
    let api = api().await;
    let layout = api.layout("A").await;
    let a = api.area(layout, "Nord", 7.9998, 8.0006).await;
    let total = api.progress(layout, a).await["total_m"].as_f64().unwrap();
    let kurz = api.piece(layout, 1002, 0).await["length_m"]
        .as_f64()
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .set_piece_status(1, 1002, 0, PieceStatus::Collected)
        .unwrap();

    let uri = format!("/layouts/{layout}/pieces/1002/0/marking");
    let (status, _) = api
        .call("PUT", &uri, Some(json!({"marking": "not_drivable"})))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let piece = api.piece(layout, 1002, 0).await;
    assert_eq!(piece["marking"], "not_drivable");
    assert_eq!(piece["status"], "excluded");
    let after = api.progress(layout, a).await;
    assert!(close(&after["total_m"], total - kurz));
    assert!(close(&after["collected_m"], 0.0));

    // Removing the marking brings the piece back with its stored status.
    api.call("PUT", &uri, Some(json!({"marking": null}))).await;
    assert_eq!(api.piece(layout, 1002, 0).await["status"], "collected");
    assert!(close(&api.progress(layout, a).await["total_m"], total));

    let (status, _) = api
        .call("PUT", &uri, Some(json!({"marking": "boring"})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn marking_a_street_marks_all_its_pieces_and_belongs_to_the_layout_only() {
    let api = api().await;
    let one = api.layout("A").await;
    let two = api.layout("B").await;
    let a = api.area(one, "Nord", 7.9998, 8.0006).await;

    let (status, _) = api
        .call(
            "PUT",
            &format!("/layouts/{one}/streets/1001/marking"),
            Some(json!({"marking": "no_entrances"})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for index in 0..10 {
        assert_eq!(api.piece(one, 1001, index).await["status"], "excluded");
        // The other layout of the same municipality is unaffected.
        assert_eq!(api.piece(two, 1001, index).await["status"], "open");
    }
    // Only Kurzgasse is left in the area.
    let kurz = api.piece(one, 1002, 0).await["length_m"].as_f64().unwrap();
    assert!(close(&api.progress(one, a).await["total_m"], kurz));
    let (status, _) = api
        .call(
            "PUT",
            &format!("/layouts/{one}/streets/77/marking"),
            Some(json!({"marking": "not_relevant"})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn halves_markings_and_progress_need_the_admin_password() {
    let api = api().await;
    for (method, uri, body) in [
        (
            "PUT",
            "/layouts/1/pieces/1002/0/halves",
            Some(json!({"left": null, "right": null})),
        ),
        (
            "PUT",
            "/layouts/1/pieces/1002/0/marking",
            Some(json!({"marking": null})),
        ),
        (
            "PUT",
            "/layouts/1/streets/1002/marking",
            Some(json!({"marking": null})),
        ),
        ("GET", "/layouts/1/progress", None),
    ] {
        for password in [None, Some("wrong")] {
            let (status, _) = api.call_as(password, method, uri, body.clone()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }
}
