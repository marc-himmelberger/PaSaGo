//! Area layouts with polygon areas (PRD FR-3, FR-6a).

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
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

struct Api(Router);

impl Api {
    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_as(Some(PASSWORD), method, uri, body).await
    }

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
        let res = self.0.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }
}

/// An API with the imported municipality 1 (24 pieces).
async fn api() -> Api {
    let config = AdminConfig::new(PASSWORD).unwrap();
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let api = Api(admin::router(config, store, Arc::new(Canned)));
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.call("POST", "/municipalities", Some(new)).await;
    let (status, _) = api.call("POST", "/municipalities/1/import", None).await;
    assert_eq!(status, StatusCode::CREATED);
    api
}

/// Covers Hauptstrasse (10 pieces) and Kurzgasse (1 piece).
fn west() -> Value {
    rect(7.9998, 8.0006)
}

/// Covers the other 13 pieces.
fn east() -> Value {
    rect(8.0006, 8.0040)
}

fn rect(w: f64, e: f64) -> Value {
    json!([[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]])
}

async fn create_layout(api: &Api, name: &str) -> i64 {
    let (status, layout) = api
        .call(
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": name})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    layout["id"].as_i64().unwrap()
}

async fn create_area(api: &Api, layout: i64, name: &str, polygon: Value) -> Value {
    let (status, area) = api
        .call(
            "POST",
            &format!("/layouts/{layout}/areas"),
            Some(json!({"name": name, "polygon": polygon})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    area
}

fn assigned(detail: &Value, area_id: i64) -> usize {
    detail["pieces"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["properties"]["area_id"] == area_id)
        .count()
}

#[tokio::test]
async fn every_layout_function_is_denied_without_the_password() {
    let api = api().await;
    let polygon = json!({"name": "A", "polygon": west()});
    for (method, uri, body) in [
        ("GET", "/municipalities/1/layouts", None),
        (
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": "x"})),
        ),
        ("GET", "/layouts/1", None),
        ("PATCH", "/layouts/1", Some(json!({"name": "y"}))),
        ("DELETE", "/layouts/1", None),
        ("POST", "/layouts/1/areas", Some(polygon.clone())),
        ("PUT", "/layouts/1/areas/1", Some(polygon)),
        ("DELETE", "/layouts/1/areas/1", None),
        (
            "PUT",
            "/layouts/1/pieces/1001/0/area",
            Some(json!({"area_id": 1})),
        ),
    ] {
        for password in [None, Some("wrong")] {
            let (status, _) = api.call_as(password, method, uri, body.clone()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }
    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn saving_a_polygon_assigns_every_piece_inside_it_to_the_area() {
    let api = api().await;
    let layout = create_layout(&api, "Gemeinde (Verein A)").await;
    let a = create_area(&api, layout, "Nord", west()).await;
    assert_eq!(a["piece_count"], 11);
    let b = create_area(&api, layout, "Süd", east()).await;
    assert_eq!(b["piece_count"], 13);

    let (status, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["pieces"]["features"].as_array().unwrap().len(), 24);
    assert_eq!(assigned(&detail, a["id"].as_i64().unwrap()), 11);
    assert_eq!(assigned(&detail, b["id"].as_i64().unwrap()), 13);
    // The area is shown on the map: its polygon is part of the detail.
    assert_eq!(detail["areas"][0]["name"], "Nord");
    assert_eq!(detail["areas"][0]["polygon"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn a_border_piece_can_be_reassigned_to_a_chosen_area() {
    let api = api().await;
    let layout = create_layout(&api, "A").await;
    let a = create_area(&api, layout, "Nord", west()).await["id"]
        .as_i64()
        .unwrap();
    let b = create_area(&api, layout, "Süd", east()).await["id"]
        .as_i64()
        .unwrap();

    // Kurzgasse (way 1002) lies in the west area; give it to the east area.
    let uri = format!("/layouts/{layout}/pieces/1002/0/area");
    let (status, _) = api.call("PUT", &uri, Some(json!({"area_id": b}))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, a), 10);
    assert_eq!(assigned(&detail, b), 14);

    // A piece can also be left without an area.
    let (status, _) = api.call("PUT", &uri, Some(json!({"area_id": null}))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, b), 13);

    // An area of another layout is rejected, and so is an unknown piece.
    let other = create_layout(&api, "B").await;
    let foreign = create_area(&api, other, "X", west()).await["id"]
        .as_i64()
        .unwrap();
    let (status, _) = api
        .call("PUT", &uri, Some(json!({"area_id": foreign})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = api
        .call(
            "PUT",
            &format!("/layouts/{layout}/pieces/9999/0/area"),
            Some(json!({"area_id": a})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn changes_in_one_layout_do_not_change_another() {
    let api = api().await;
    let one = create_layout(&api, "Verein A").await;
    let two = create_layout(&api, "Verein B").await;
    let area = create_area(&api, one, "Nord", west()).await["id"]
        .as_i64()
        .unwrap();
    create_area(&api, two, "Alles", rect(7.9998, 8.0040)).await;

    api.call(
        "PUT",
        &format!("/layouts/{one}/pieces/1002/0/area"),
        Some(json!({"area_id": null})),
    )
    .await;
    api.call("DELETE", &format!("/layouts/{one}/areas/{area}"), None)
        .await;

    let (_, detail) = api.call("GET", &format!("/layouts/{two}"), None).await;
    let all = detail["areas"][0]["id"].as_i64().unwrap();
    assert_eq!(assigned(&detail, all), 24);
    let (_, detail) = api.call("GET", &format!("/layouts/{one}"), None).await;
    assert_eq!(detail["areas"], json!([]));
}

#[tokio::test]
async fn layouts_can_be_renamed_and_deleted() {
    let api = api().await;
    let one = create_layout(&api, "Verein A").await;
    let two = create_layout(&api, "Verein B").await;
    create_area(&api, one, "Nord", west()).await;

    let (status, _) = api
        .call(
            "PATCH",
            &format!("/layouts/{one}"),
            Some(json!({"name": " Verein Alpha "})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list[0]["name"], "Verein Alpha");
    assert_eq!(list[1]["name"], "Verein B");

    let (status, _) = api.call("DELETE", &format!("/layouts/{one}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], two);
    let (status, _) = api.call("GET", &format!("/layouts/{one}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api.call("DELETE", &format!("/layouts/{one}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = api
        .call(
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": "  "})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_layout_belongs_to_the_street_data_version_it_was_drawn_on() {
    let api = api().await;
    let old = create_layout(&api, "Alt").await;
    create_area(&api, old, "Nord", west()).await;
    api.call("POST", "/municipalities/1/import", None).await;

    let new = create_layout(&api, "Neu").await;
    let (_, old_detail) = api.call("GET", &format!("/layouts/{old}"), None).await;
    let (_, new_detail) = api.call("GET", &format!("/layouts/{new}"), None).await;
    assert_eq!(old_detail["version"]["number"], 1);
    assert_eq!(new_detail["version"]["number"], 2);
    // The re-import did not touch the existing layout.
    let area = old_detail["areas"][0]["id"].as_i64().unwrap();
    assert_eq!(assigned(&old_detail, area), 11);

    // A layout can also be started on an explicitly chosen version.
    let (status, layout) = api
        .call(
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": "Auf Version 1", "version_id": old_detail["version"]["id"]})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(layout["version"]["number"], 1);
}

#[tokio::test]
async fn areas_can_be_redrawn_and_deleted_and_bad_polygons_are_rejected() {
    let api = api().await;
    let layout = create_layout(&api, "A").await;
    let area = create_area(&api, layout, "Nord", west()).await["id"]
        .as_i64()
        .unwrap();

    let uri = format!("/layouts/{layout}/areas/{area}");
    let (status, redrawn) = api
        .call("PUT", &uri, Some(json!({"name": "Ost", "polygon": east()})))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(redrawn["name"], "Ost");
    assert_eq!(redrawn["piece_count"], 13);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, area), 13);

    let (status, _) = api
        .call(
            "POST",
            &format!("/layouts/{layout}/areas"),
            Some(json!({"name": "Kaputt", "polygon": [[8.0, 47.0], [8.1, 47.0]]})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = api.call("DELETE", &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, area), 0);
    assert_eq!(detail["areas"], json!([]));
}

#[tokio::test]
async fn renaming_an_area_keeps_individual_reassignments() {
    let api = api().await;
    let layout = create_layout(&api, "A").await;
    let a = create_area(&api, layout, "Nord", west()).await["id"]
        .as_i64()
        .unwrap();
    let b = create_area(&api, layout, "Süd", east()).await["id"]
        .as_i64()
        .unwrap();
    api.call(
        "PUT",
        &format!("/layouts/{layout}/pieces/1002/0/area"),
        Some(json!({"area_id": b})),
    )
    .await;
    let (status, renamed) = api
        .call(
            "PATCH",
            &format!("/layouts/{layout}/areas/{a}"),
            Some(json!({"name": " Westen "})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["name"], "Westen");
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, a), 10);
    assert_eq!(assigned(&detail, b), 14);
    let (status, _) = api
        .call(
            "PATCH",
            &format!("/layouts/{layout}/areas/{a}"),
            Some(json!({"name": " "})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_whole_street_can_be_assigned_at_once() {
    let api = api().await;
    let layout = create_layout(&api, "A").await;
    let a = create_area(&api, layout, "Nord", west()).await["id"]
        .as_i64()
        .unwrap();
    let b = create_area(&api, layout, "Süd", east()).await["id"]
        .as_i64()
        .unwrap();
    // Hauptstrasse (way 1001, 10 pieces) lies in the west area.
    let uri = format!("/layouts/{layout}/streets/1001/area");
    let (status, _) = api.call("PUT", &uri, Some(json!({"area_id": b}))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, a), 1);
    assert_eq!(assigned(&detail, b), 23);
    let (status, _) = api.call("PUT", &uri, Some(json!({"area_id": null}))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, b), 13);

    let other = create_layout(&api, "B").await;
    let foreign = create_area(&api, other, "X", west()).await["id"]
        .as_i64()
        .unwrap();
    let (status, _) = api
        .call("PUT", &uri, Some(json!({"area_id": foreign})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, detail) = api.call("GET", &format!("/layouts/{layout}"), None).await;
    assert_eq!(assigned(&detail, b), 13);
    let (status, _) = api
        .call(
            "PUT",
            &format!("/layouts/{layout}/streets/9999/area"),
            Some(json!({"area_id": a})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
