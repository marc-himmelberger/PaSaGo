//! A whole street is the connected chain of pieces with one name, not one OSM way: assigning it,
//! its sides and its exclusion reach all its pieces, whichever way the street data runs.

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

/// "Hauptstrasse" is split into two ways: way 1 runs east (0 to 40 m), way 2 runs the other
/// direction (80 m back to 40 m). "Seeweg" is another street starting at the junction.
struct Split;

impl StreetSource for Split {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        let street = |osm_way_id, name: &str, geometry| SourceStreet {
            osm_way_id,
            name: Some(name.to_owned()),
            geometry,
        };
        Ok(vec![
            street(1, "Hauptstrasse", vec![at(0.0, 0.0), at(40.0, 0.0)]),
            street(2, "Hauptstrasse", vec![at(80.0, 0.0), at(40.0, 0.0)]),
            street(3, "Seeweg", vec![at(40.0, 0.0), at(40.0, 40.0)]),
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
            .header("content-type", "application/json");
        let req = req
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
}

/// Layout 1 with two areas (ids 1 and 2) drawn far from the streets, so no piece is assigned.
async fn api() -> Api {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let api = Api(admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store,
        Arc::new(Split),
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
    for name in ["Nord", "Süd"] {
        let far = json!([[7.0, 46.0], [7.1, 46.0], [7.1, 46.1]]);
        let body = json!({"name": name, "polygon": far});
        api.call("POST", "/layouts/1/areas", Some(body)).await;
    }
    api
}

fn pieces_of(detail: &Value, street: &str) -> Vec<Value> {
    detail["pieces"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["properties"].clone())
        .filter(|p| p["street"] == street)
        .collect()
}

#[tokio::test]
async fn a_whole_street_assignment_reaches_every_way_of_the_street() {
    let api = api().await;
    let (status, _) = api
        .call(
            "PUT",
            "/layouts/1/streets/1/area",
            Some(json!({"area_id": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", "/layouts/1", None).await;
    let main = pieces_of(&detail, "Hauptstrasse");
    assert_eq!(main.len(), 8);
    assert!(main.iter().all(|p| p["area_id"] == 1), "{main:?}");
    // The other street is not touched.
    assert!(
        pieces_of(&detail, "Seeweg")
            .iter()
            .all(|p| p["area_id"].is_null())
    );
}

#[tokio::test]
async fn a_whole_street_exclusion_reaches_every_way_of_the_street() {
    let api = api().await;
    let uri = "/layouts/1/streets/2/marking";
    let (status, _) = api
        .call("PUT", uri, Some(json!({"marking": "not_drivable"})))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", "/layouts/1", None).await;
    let main = pieces_of(&detail, "Hauptstrasse");
    assert!(
        main.iter().all(|p| p["marking"] == "not_drivable"),
        "{main:?}"
    );
}

#[tokio::test]
async fn street_sides_mean_the_same_physical_side_on_every_piece() {
    let api = api().await;
    // Left of way 1 (running east) is north. Way 2 runs west, so north is its right side.
    let (status, _) = api
        .call(
            "PUT",
            "/layouts/1/streets/1/0/halves",
            Some(json!({"left": 1, "right": 2})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, detail) = api.call("GET", "/layouts/1", None).await;
    let main = pieces_of(&detail, "Hauptstrasse");
    assert_eq!(main.len(), 8);
    for p in &main {
        let (north, south) = if p["way"] == 1 {
            (&p["left_area_id"], &p["right_area_id"])
        } else {
            (&p["right_area_id"], &p["left_area_id"])
        };
        assert_eq!((north, south), (&json!(1), &json!(2)), "{p}");
    }
    assert!(pieces_of(&detail, "Seeweg")[0]["left_area_id"].is_null());

    let bad = json!({"left": 99, "right": null});
    let (status, _) = api
        .call("PUT", "/layouts/1/streets/1/0/halves", Some(bad))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = api
        .call(
            "PUT",
            "/layouts/1/streets/9/0/halves",
            Some(json!({"left": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
