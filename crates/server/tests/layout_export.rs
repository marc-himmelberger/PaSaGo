//! Export and import of area layouts (PRD FR-10, FR-10a) on the demo municipality.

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
const V2: &str = include_str!("fixtures/musterhausen_v2.json");
const PASSWORD: &str = "fictional-test-password";

/// Serves the given responses one per import; the last one repeats.
struct Canned(Mutex<Vec<&'static str>>);

impl StreetSource for Canned {
    fn fetch_streets(&self, _id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        let mut queue = self.0.lock().unwrap();
        let next = if queue.len() > 1 {
            queue.remove(0)
        } else {
            queue[0]
        };
        Ok(parse_response(next)?)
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
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

/// An API with municipality 1 imported once (V1), or twice (V1, V2).
async fn api(imports: &[&'static str]) -> Api {
    let config = AdminConfig::new(PASSWORD).unwrap();
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let source = Arc::new(Canned(Mutex::new(imports.to_vec())));
    let api = Api(admin::router(config, store, source));
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.call("POST", "/municipalities", Some(new)).await;
    for _ in imports {
        let (status, _) = api.call("POST", "/municipalities/1/import", None).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    api
}

fn rect(w: f64, e: f64) -> Value {
    json!([[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]])
}

/// A layout with two areas, a border piece in halves, an unassigned piece,
/// a piece marking and a street marking.
async fn configured_layout(api: &Api) -> i64 {
    let (_, layout) = api
        .call(
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": "Gemeinde (Verein A)"})),
        )
        .await;
    let id = layout["id"].as_i64().unwrap();
    let mut areas = Vec::new();
    for (name, polygon) in [
        ("West", rect(7.9998, 8.0006)),
        ("Ost", rect(8.0006, 8.0040)),
    ] {
        let (status, area) = api
            .call(
                "POST",
                &format!("/layouts/{id}/areas"),
                Some(json!({"name": name, "polygon": polygon})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        areas.push(area["id"].as_i64().unwrap());
    }
    let (status, _) = api
        .call(
            "PUT",
            &format!("/layouts/{id}/pieces/1002/0/halves"),
            Some(json!({"left": areas[0], "right": areas[1]})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    api.call(
        "PUT",
        &format!("/layouts/{id}/pieces/1001/1/area"),
        Some(json!({"area_id": null})),
    )
    .await;
    api.call(
        "PUT",
        &format!("/layouts/{id}/pieces/1001/2/marking"),
        Some(json!({"marking": "not_drivable"})),
    )
    .await;
    api.call(
        "PUT",
        &format!("/layouts/{id}/streets/1003/marking"),
        Some(json!({"marking": "no_entrances"})),
    )
    .await;
    id
}

async fn export(api: &Api, id: i64) -> Value {
    let (status, body) = api
        .call("GET", &format!("/layouts/{id}/export"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn import(api: &Api, doc: &Value) -> (StatusCode, Value) {
    api.call(
        "POST",
        "/municipalities/1/layouts/import",
        Some(doc.clone()),
    )
    .await
}

#[tokio::test]
async fn the_export_is_self_describing_and_lists_areas_assignments_halves_and_markings() {
    let api = api(&[V1]).await;
    let id = configured_layout(&api).await;
    let doc = export(&api, id).await;

    assert_eq!(doc["format"], "pasago-area-layout");
    assert_eq!(doc["format_version"], 1);
    assert_eq!(doc["name"], "Gemeinde (Verein A)");
    assert_eq!(doc["municipality"]["osm_relation_id"], 424_242);
    assert_eq!(doc["street_data_version"], 1);
    let areas = doc["areas"].as_array().unwrap();
    assert_eq!(areas.len(), 2);
    assert_eq!(areas[0]["name"], "West");
    assert_eq!(areas[0]["polygon"].as_array().unwrap().len(), 4);

    let pieces = doc["pieces"].as_array().unwrap();
    let find = |way: i64, index: i64| {
        pieces
            .iter()
            .find(|p| p["way"] == way && p["index"] == index)
            .cloned()
    };
    let west = areas[0]["id"].clone();
    let east = areas[1]["id"].clone();
    let halves = find(1002, 0).unwrap();
    assert_eq!(halves["halves"], json!({"left": west, "right": east}));
    assert_eq!(find(1001, 0).unwrap()["area"], west);
    assert_eq!(find(1001, 2).unwrap()["marking"], "not_drivable");
    assert_eq!(find(1003, 0).unwrap()["marking"], "no_entrances");
    // A piece without area and marking is not listed.
    assert!(find(1001, 1).is_none_or(|p| p.get("area").is_none()));
}

#[tokio::test]
async fn importing_an_export_adds_a_new_identical_layout_and_leaves_existing_ones_unchanged() {
    let api = api(&[V1]).await;
    let original = configured_layout(&api).await;
    let doc = export(&api, original).await;
    let before = api.call("GET", &format!("/layouts/{original}"), None).await;

    let (status, created) = import(&api, &doc).await;
    assert_eq!(status, StatusCode::CREATED);
    let copy = created["id"].as_i64().unwrap();
    assert_ne!(copy, original);

    assert_eq!(export(&api, copy).await, doc);
    let after = api.call("GET", &format!("/layouts/{original}"), None).await;
    assert_eq!(after, before);

    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    // The copy is independent: changing it does not touch the original.
    api.call(
        "PUT",
        &format!("/layouts/{copy}/streets/1003/marking"),
        Some(json!({"marking": null})),
    )
    .await;
    assert_eq!(export(&api, original).await, doc);
}

#[tokio::test]
async fn importing_twice_adds_two_layouts() {
    let api = api(&[V1]).await;
    let id = configured_layout(&api).await;
    let doc = export(&api, id).await;
    import(&api, &doc).await;
    import(&api, &doc).await;
    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn an_import_that_does_not_fit_is_rejected_and_adds_nothing() {
    let api = api(&[V1]).await;
    let id = configured_layout(&api).await;
    let doc = export(&api, id).await;

    let mut wrong_format = doc.clone();
    wrong_format["format"] = json!("something-else");
    let mut future = doc.clone();
    future["format_version"] = json!(99);
    let mut other_municipality = doc.clone();
    other_municipality["municipality"]["osm_relation_id"] = json!(1);
    let mut missing_version = doc.clone();
    missing_version["street_data_version"] = json!(7);
    let mut unknown_piece = doc.clone();
    unknown_piece["pieces"][0]["way"] = json!(999_999);
    let mut unknown_area = doc.clone();
    unknown_area["pieces"][0] = json!({"way": 1001, "index": 0, "area": 12345});
    let mut bad_marking = doc.clone();
    bad_marking["pieces"][0]["marking"] = json!("boring");
    let mut bad_polygon = doc.clone();
    bad_polygon["areas"][0]["polygon"] = json!([[8.0, 47.0]]);
    let mut duplicate_piece = doc.clone();
    let first = duplicate_piece["pieces"][0].clone();
    duplicate_piece["pieces"]
        .as_array_mut()
        .unwrap()
        .push(first);

    for bad in [
        wrong_format,
        future,
        other_municipality,
        missing_version,
        unknown_piece,
        unknown_area,
        bad_marking,
        bad_polygon,
        duplicate_piece,
        json!({"hello": "world"}),
    ] {
        let (status, _) = import(&api, &bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (_, list) = api.call("GET", "/municipalities/1/layouts", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_export_goes_to_the_version_it_was_drawn_on_even_after_a_re_import() {
    let api = api(&[V1, V2]).await;
    let (_, layout) = api
        .call(
            "POST",
            "/municipalities/1/layouts",
            Some(json!({"name": "Alt", "version_id": 1})),
        )
        .await;
    let id = layout["id"].as_i64().unwrap();
    api.call(
        "POST",
        &format!("/layouts/{id}/areas"),
        Some(json!({"name": "Alles", "polygon": rect(7.9998, 8.0040)})),
    )
    .await;
    let doc = export(&api, id).await;
    assert_eq!(doc["street_data_version"], 1);
    let (status, created) = import(&api, &doc).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["version"]["number"], 1);
}

#[tokio::test]
async fn export_and_import_need_the_admin_password() {
    let api = api(&[V1]).await;
    let id = configured_layout(&api).await;
    let doc = export(&api, id).await;
    let (status, _) = api
        .call_as(None, "GET", &format!("/layouts/{id}/export"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = api
        .call_as(None, "POST", "/municipalities/1/layouts/import", Some(doc))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = api.call("GET", "/layouts/99/export", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
