//! Areas drawn with a border along streets: the streets between snapped points become border
//! streets with halves for the area on each side (PRD FR-3, FR-4).

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::Coord;
use serde_json::{Value, json};
use server::admin::{self, AdminConfig};
use server::import::{ImportError, SourceStreet, StreetSource};
use server::store::Store;
use tower::ServiceExt;

const PASSWORD: &str = "fictional-test-password";

fn at(east: f64, north: f64) -> Coord {
    Coord {
        lon: 8.0 + east / 75_900.0,
        lat: 47.0 + north / 111_195.0,
    }
}

fn vertex(east: f64, north: f64, snapped: bool) -> Value {
    let c = at(east, north);
    json!({"lon": c.lon, "lat": c.lat, "snapped": snapped})
}

/// "Hauptstrasse" runs east (0 to 60 m, six pieces), "Seeweg" north from its middle (40 m).
struct Village;

impl StreetSource for Village {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        let street = |osm_way_id, name: &str, geometry| SourceStreet {
            osm_way_id,
            name: Some(name.to_owned()),
            geometry,
        };
        Ok(vec![
            street(1, "Hauptstrasse", vec![at(0.0, 0.0), at(30.0, 0.0)]),
            street(2, "Hauptstrasse", vec![at(30.0, 0.0), at(60.0, 0.0)]),
            street(3, "Seeweg", vec![at(30.0, 0.0), at(30.0, 40.0)]),
            street(4, "Hafenweg", vec![at(30.0, 0.0), at(30.0, -40.0)]),
        ])
    }
}

struct Api(Router);

impl Api {
    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {PASSWORD}"))
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let res = self.0.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn draw(&self, name: &str, border: Value) -> (StatusCode, Value) {
        self.call(
            "POST",
            "/layouts/1/areas",
            Some(json!({"name": name, "border": border})),
        )
        .await
    }

    async fn pieces(&self, street: &str) -> Vec<Value> {
        let (_, detail) = self.call("GET", "/layouts/1", None).await;
        detail["pieces"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["properties"].clone())
            .filter(|p| p["street"] == street)
            .collect()
    }
}

async fn api() -> Api {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let api = Api(admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store,
        Arc::new(Village),
    ));
    let new = json!({"osm_relation_id": 1, "name": "Musterhausen"});
    api.call("POST", "/municipalities", Some(new)).await;
    api.call("POST", "/municipalities/1/import", None).await;
    api.call(
        "POST",
        "/municipalities/1/layouts",
        Some(json!({"name": "A"})),
    )
    .await;
    api
}

#[tokio::test]
async fn a_border_along_a_street_makes_its_pieces_border_pieces() {
    let api = api().await;
    // North area: along the main street from end to end, then free through open country.
    let (status, north) = api
        .draw(
            "Nord",
            json!([
                vertex(0.0, 0.0, true),
                vertex(60.0, 0.0, true),
                vertex(60.0, 80.0, false),
                vertex(0.0, 80.0, false),
            ]),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{north}");
    let north_id = north["id"].as_i64().unwrap();
    // The vertices come back for restoring the drawing.
    assert_eq!(north["border"].as_array().unwrap().len(), 4);

    let main = api.pieces("Hauptstrasse").await;
    assert_eq!(main.len(), 6);
    for p in &main {
        // Both ways run east, so north is the left side.
        assert_eq!(
            (&p["left_area_id"], &p["right_area_id"]),
            (&json!(north_id), &Value::Null),
            "{p}"
        );
        assert_eq!(p["area_id"], Value::Null);
    }
    // The side street north of it lies inside the area; the south one does not.
    assert!(
        api.pieces("Seeweg")
            .await
            .iter()
            .all(|p| p["area_id"] == north_id)
    );
    assert!(
        api.pieces("Hafenweg")
            .await
            .iter()
            .all(|p| p["area_id"].is_null())
    );

    // The south area along the same street fills the free side; the north half stays.
    let (status, south) = api
        .draw(
            "Süd",
            json!([
                vertex(60.0, 0.0, true),
                vertex(0.0, 0.0, true),
                vertex(0.0, -80.0, false),
                vertex(60.0, -80.0, false),
            ]),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{south}");
    let south_id = south["id"].as_i64().unwrap();
    for p in api.pieces("Hauptstrasse").await {
        assert_eq!(
            (&p["left_area_id"], &p["right_area_id"]),
            (&json!(north_id), &json!(south_id)),
            "{p}"
        );
    }
    assert!(
        api.pieces("Hafenweg")
            .await
            .iter()
            .all(|p| p["area_id"] == south_id)
    );
}

#[tokio::test]
async fn a_border_needs_three_points_and_a_polygon_still_works_without_one() {
    let api = api().await;
    let (status, _) = api
        .draw(
            "Zu klein",
            json!([vertex(0.0, 0.0, true), vertex(60.0, 0.0, true)]),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // The old way: a polygon, no border.
    let polygon = json!([[7.99, 46.99], [8.01, 46.99], [8.01, 47.01]]);
    let (status, area) = api
        .call(
            "POST",
            "/layouts/1/areas",
            Some(json!({"name": "Alt", "polygon": polygon})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(area["border"], Value::Null);
}

#[tokio::test]
async fn the_border_survives_export_and_import() {
    let api = api().await;
    api.draw(
        "Nord",
        json!([
            vertex(0.0, 0.0, true),
            vertex(60.0, 0.0, true),
            vertex(30.0, 80.0, false)
        ]),
    )
    .await;
    let (status, export) = api.call("GET", "/layouts/1/export", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(export["areas"][0]["border"].as_array().unwrap().len(), 3);
    let (status, imported) = api
        .call("POST", "/municipalities/1/layouts/import", Some(export))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    assert_eq!(imported["areas"][0]["border"].as_array().unwrap().len(), 3);
}
