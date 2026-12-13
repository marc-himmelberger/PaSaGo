//! Marking pieces by hand and progress by length (PRD FR-16 to FR-18, FR-24, FR-26, FR-39).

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
use server::web::{AppDirs, app};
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
    async fn call(
        &self,
        method: &str,
        uri: &str,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if uri.starts_with("/api/admin") {
            req = req.header("authorization", format!("Bearer {PASSWORD}"));
        }
        if let Some(s) = session {
            req = req.header("x-session", s);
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

    async fn mark(
        &self,
        token: &str,
        session: &str,
        id: &str,
        pieces: Value,
    ) -> (StatusCode, Value) {
        let op = json!({"id": id, "type": "mark_collected", "pieces": pieces});
        self.call(
            "POST",
            &format!("/api/collections/{token}/operations"),
            Some(session),
            Some(op),
        )
        .await
    }

    async fn control(
        &self,
        token: &str,
        session: &str,
        id: &str,
        pieces: Value,
    ) -> (StatusCode, Value) {
        let op = json!({"id": id, "type": "mark_controlled", "pieces": pieces});
        self.call(
            "POST",
            &format!("/api/collections/{token}/operations"),
            Some(session),
            Some(op),
        )
        .await
    }

    async fn progress(&self, token: &str, session: &str) -> Value {
        let (status, p) = self
            .call(
                "GET",
                &format!("/api/collections/{token}/progress"),
                Some(session),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        p
    }

    async fn pieces(&self, token: &str, session: &str) -> Vec<Value> {
        let (_, pieces) = self
            .call(
                "GET",
                &format!("/api/collections/{token}/pieces"),
                Some(session),
                None,
            )
            .await;
        pieces["features"].as_array().unwrap().clone()
    }

    async fn piece(&self, token: &str, session: &str, way: i64, index: i64) -> Value {
        self.pieces(token, session)
            .await
            .into_iter()
            .find(|f| f["properties"]["way"] == way && f["properties"]["index"] == index)
            .unwrap()["properties"]
            .clone()
    }
}

struct Setup {
    api: Api,
    store: Arc<Mutex<Store>>,
    token: String,
    anna: String,
    ben: String,
    areas: (i64, i64),
}

/// Hauptstrasse (way 1001, 10 pieces) lies in "Nord"; piece 0 of Kurzgasse (1002) is a border piece
/// (left half Nord, right half Süd); Mittelweg piece 0 (1003) has the marking "not relevant".
async fn setup() -> Setup {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let admin = admin::router(
        AdminConfig::new(PASSWORD).unwrap(),
        store.clone(),
        Arc::new(Canned),
    );
    let dirs = AppDirs {
        web: "does-not-exist".into(),
        tiles: "does-not-exist".into(),
    };
    let api = Api(app(store.clone(), &dirs).nest("/api/admin", admin));
    let new = json!({"osm_relation_id": 424_242, "name": "Musterhausen"});
    api.call("POST", "/api/admin/municipalities", None, Some(new))
        .await;
    api.call("POST", "/api/admin/municipalities/1/import", None, None)
        .await;
    api.call(
        "POST",
        "/api/admin/municipalities/1/layouts",
        None,
        Some(json!({"name": "Verein A"})),
    )
    .await;
    let mut ids = Vec::new();
    for (name, w, e) in [("Nord", 7.9998, 8.0006), ("Süd", 8.0006, 8.0040)] {
        let polygon = json!([[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]]);
        let (_, a) = api
            .call(
                "POST",
                "/api/admin/layouts/1/areas",
                None,
                Some(json!({"name": name, "polygon": polygon})),
            )
            .await;
        ids.push(a["id"].as_i64().unwrap());
    }
    api.call(
        "PUT",
        "/api/admin/layouts/1/pieces/1002/0/halves",
        None,
        Some(json!({"left": ids[0], "right": ids[1]})),
    )
    .await;
    api.call(
        "PUT",
        "/api/admin/layouts/1/pieces/1003/0/marking",
        None,
        Some(json!({"marking": "not_relevant"})),
    )
    .await;
    let (_, c) = api
        .call(
            "POST",
            "/api/admin/collections",
            None,
            Some(json!({"layout_id": 1, "day": "2027-05-08"})),
        )
        .await;
    let token = c["token"].as_str().unwrap().to_owned();
    let mut sessions = Vec::new();
    for name in ["Anna", "Ben"] {
        let (_, j) = api
            .call(
                "POST",
                &format!("/api/join/{token}"),
                None,
                Some(json!({"nickname": name})),
            )
            .await;
        sessions.push(j["session"].as_str().unwrap().to_owned());
    }
    let (_, view) = api
        .call(
            "GET",
            &format!("/api/collections/{token}"),
            Some(&sessions[0]),
            None,
        )
        .await;
    let a = view["areas"].as_array().unwrap();
    let areas = (a[0]["id"].as_i64().unwrap(), a[1]["id"].as_i64().unwrap());
    Setup {
        api,
        store,
        token,
        anna: sessions[0].clone(),
        ben: sessions[1].clone(),
        areas,
    }
}

fn area(progress: &Value, id: i64) -> &Value {
    progress["areas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["area_id"] == id)
        .unwrap()
}

fn m(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[tokio::test]
async fn a_new_collection_is_all_open_and_excluded_pieces_are_not_counted() {
    let s = setup().await;
    let p = s.api.progress(&s.token, &s.anna).await;
    let all = &p["overall"];
    assert!(m(&all["collected_m"]).abs() < 1e-9);
    assert!(m(&all["controlled_m"]).abs() < 1e-9);
    let pieces = s.api.pieces(&s.token, &s.anna).await;
    let marked = s.api.piece(&s.token, &s.anna, 1003, 0).await;
    assert_eq!(marked["status"], "excluded");
    // Everything but the excluded piece is open and lies in an area: the total is their length.
    let open: f64 = pieces
        .iter()
        .filter(|f| f["properties"]["status"] == "open")
        .map(|f| m(&f["properties"]["length_m"]))
        .sum();
    assert!((m(&all["open_m"]) - open).abs() < 1e-6);
    assert!(open > 100.0);
}

#[tokio::test]
async fn marking_collects_open_pieces_for_everyone_and_progress_follows() {
    let s = setup().await;
    let before = s.api.progress(&s.token, &s.ben).await;
    let pieces: Vec<Value> = (0..10).map(|i| json!({"way": 1001, "index": i})).collect();
    let (status, body) = s.api.mark(&s.token, &s.anna, "m1", json!(pieces)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Ben sees it in the state, the pieces and the progress.
    let (_, state) = s
        .api
        .call(
            "GET",
            &format!("/api/collections/{}/state", s.token),
            Some(&s.ben),
            None,
        )
        .await;
    assert_eq!(state["pieces"]["1001:3"]["left"], "collected");
    assert_eq!(
        s.api.piece(&s.token, &s.ben, 1001, 3).await["status"],
        "collected"
    );
    let after = s.api.progress(&s.token, &s.ben).await;
    let hauptstrasse = m(&after["overall"]["collected_m"]);
    assert!(hauptstrasse > 99.0);
    assert!(
        (m(&after["overall"]["open_m"]) + hauptstrasse - m(&before["overall"]["open_m"])).abs()
            < 1e-6
    );
    let nord = area(&after, s.areas.0);
    assert!((m(&nord["collected_m"]) - hauptstrasse).abs() < 1e-6);
    assert!(m(&area(&after, s.areas.1)["collected_m"]).abs() < 1e-9);
}

#[tokio::test]
async fn control_turns_collected_pieces_into_controlled_and_leaves_open_ones() {
    let s = setup().await;
    s.api
        .mark(&s.token, &s.anna, "m1", json!([{"way": 1001, "index": 0}]))
        .await;
    let both = json!([{"way": 1001, "index": 0}, {"way": 1001, "index": 1}]);
    let (status, body) = s.api.control(&s.token, &s.ben, "c1", both.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        s.api.piece(&s.token, &s.anna, 1001, 0).await["status"],
        "controlled"
    );
    assert_eq!(
        s.api.piece(&s.token, &s.anna, 1001, 1).await["status"],
        "open"
    );
    // Sending it again has the effect of once; collecting later does not downgrade.
    let (_, again) = s.api.control(&s.token, &s.ben, "c1", both).await;
    assert_eq!(again["duplicate"], true);
    s.api
        .mark(&s.token, &s.anna, "m2", json!([{"way": 1001, "index": 0}]))
        .await;
    assert_eq!(
        s.api.piece(&s.token, &s.anna, 1001, 0).await["status"],
        "controlled"
    );
    let p = s.api.progress(&s.token, &s.anna).await;
    assert!(m(&p["overall"]["controlled_m"]) > 9.0);
    // Unknown pieces are rejected as for collecting.
    let (status, _) = s
        .api
        .control(&s.token, &s.ben, "c2", json!([{"way": 9, "index": 0}]))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn marking_is_idempotent_and_collected_wins_over_open() {
    let s = setup().await;
    let one = json!([{"way": 1001, "index": 0}]);
    let (_, first) = s.api.mark(&s.token, &s.anna, "m1", one.clone()).await;
    let (status, again) = s.api.mark(&s.token, &s.anna, "m1", one.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["duplicate"], true);
    assert_eq!(again["seq"], first["seq"]);
    let p1 = s.api.progress(&s.token, &s.anna).await;
    // Ben marks the same piece and another one: still collected once.
    let two = json!([{"way": 1001, "index": 0}, {"way": 1001, "index": 1}]);
    s.api.mark(&s.token, &s.ben, "m2", two).await;
    let p2 = s.api.progress(&s.token, &s.anna).await;
    let first_len = m(&s.api.piece(&s.token, &s.anna, 1001, 0).await["length_m"]);
    let second_len = m(&s.api.piece(&s.token, &s.anna, 1001, 1).await["length_m"]);
    assert!((m(&p1["overall"]["collected_m"]) - first_len).abs() < 1e-6);
    assert!((m(&p2["overall"]["collected_m"]) - first_len - second_len).abs() < 1e-6);
}

#[tokio::test]
async fn the_two_halves_of_a_border_piece_belong_to_their_own_areas() {
    let s = setup().await;
    let len = m(&s.api.piece(&s.token, &s.anna, 1002, 0).await["length_m"]);
    let half = json!([{"way": 1002, "index": 0, "side": "left"}]);
    let (status, _) = s.api.mark(&s.token, &s.anna, "h1", half).await;
    assert_eq!(status, StatusCode::OK);
    let piece = s.api.piece(&s.token, &s.anna, 1002, 0).await;
    assert_eq!(piece["status"], "collected");
    assert_eq!(piece["status_right"], "open");
    let p = s.api.progress(&s.token, &s.anna).await;
    assert!((m(&area(&p, s.areas.0)["collected_m"]) - len / 2.0).abs() < 1e-6);
    assert!(m(&area(&p, s.areas.1)["collected_m"]).abs() < 1e-9);
    // Marking the whole piece afterwards only adds the right half.
    let whole = json!([{"way": 1002, "index": 0}]);
    s.api.mark(&s.token, &s.ben, "h2", whole).await;
    let piece = s.api.piece(&s.token, &s.anna, 1002, 0).await;
    assert_eq!(piece["status_right"], "collected");
    let p = s.api.progress(&s.token, &s.anna).await;
    assert!((m(&area(&p, s.areas.1)["collected_m"]) - len / 2.0).abs() < 1e-6);
}

#[tokio::test]
async fn excluded_pieces_stay_excluded_and_uncounted_even_when_marked() {
    let s = setup().await;
    let before = s.api.progress(&s.token, &s.anna).await;
    let marked = json!([{"way": 1003, "index": 0}]);
    s.api.mark(&s.token, &s.anna, "x", marked).await;
    let piece = s.api.piece(&s.token, &s.anna, 1003, 0).await;
    assert_eq!(piece["status"], "excluded");
    assert_eq!(s.api.progress(&s.token, &s.anna).await, before);
}

#[tokio::test]
async fn bad_markings_are_rejected_and_change_nothing() {
    let s = setup().await;
    let before = s.api.progress(&s.token, &s.anna).await;
    for (id, pieces, reason) in [
        ("a", json!([]), "no_pieces"),
        ("b", json!([{"way": 9, "index": 9}]), "unknown_piece"),
        (
            "c",
            json!([{"way": 1001, "index": 0, "side": "left"}]),
            "invalid_half",
        ),
        (
            "d",
            json!([{"way": 1001, "index": 0}, {"way": 9, "index": 9}]),
            "unknown_piece",
        ),
    ] {
        let (status, body) = s.api.mark(&s.token, &s.anna, id, pieces).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["rejected"], reason);
    }
    assert_eq!(s.api.progress(&s.token, &s.anna).await, before);
    let one = json!([{"way": 1001, "index": 0}]);
    let (status, _) = s.api.mark(&s.token, "wrong", "e", one).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_log_records_the_author_and_the_changes_for_undo() {
    let s = setup().await;
    let one = json!([{"way": 1001, "index": 4}]);
    s.api.mark(&s.token, &s.ben, "m", one).await;
    let (_, log) = s
        .api
        .call(
            "GET",
            &format!("/api/collections/{}/operations", s.token),
            Some(&s.anna),
            None,
        )
        .await;
    let entry = &log["entries"][0];
    assert_eq!(entry["author"], 2);
    assert_eq!(entry["type"], "mark_collected");
    let entries: Vec<domain::oplog::LogEntry> =
        serde_json::from_value(log["entries"].clone()).unwrap();
    let state = domain::oplog::State::from_log(&entries);
    let changes = state.changes_of("m");
    assert_eq!(changes.len(), 1);
    assert_eq!((changes[0].way, changes[0].index), (1001, 4));
}

#[tokio::test]
async fn a_closed_collection_refuses_marking_and_stays_unchanged() {
    let s = setup().await;
    let one = json!([{"way": 1001, "index": 0}]);
    let (status, _) = s.api.mark(&s.token, &s.anna, "a", one.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let before = s.api.progress(&s.token, &s.anna).await;
    // Years after the day of the collection it is closed.
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(2_000_000_000)));
    let two = json!([{"way": 1001, "index": 1}]);
    let (status, _) = s.api.mark(&s.token, &s.anna, "b", two).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(s.api.progress(&s.token, &s.anna).await, before);
}

async fn mark_area(s: &Setup, session: &str, id: &str, area_id: i64) -> (StatusCode, Value) {
    let features = s.api.pieces(&s.token, session).await;
    let pieces: Vec<Value> = features
        .iter()
        .map(|f| {
            let mut p = f["properties"].clone();
            p["geometry"] = f["geometry"]["coordinates"].clone();
            p
        })
        .collect();
    let plan: Value = serde_json::from_str(
        &domain::area_marking::plan_json(&Value::Array(pieces).to_string(), "{}", area_id).unwrap(),
    )
    .unwrap();
    let op = json!({"id": id, "type": "mark_area", "area_id": area_id, "pieces": plan["targets"]});
    s.api
        .call(
            "POST",
            &format!("/api/collections/{}/operations", s.token),
            Some(session),
            Some(op),
        )
        .await
}

#[tokio::test]
async fn marking_an_area_collects_what_is_open_in_it_and_nothing_else_and_can_be_undone() {
    let s = setup().await;
    let (nord, sued) = s.areas;
    let before = s.api.progress(&s.token, &s.anna).await;
    let (status, body) = mark_area(&s, &s.anna, "area1", nord).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let p = s.api.progress(&s.token, &s.ben).await;
    assert!(m(&area(&p, nord)["open_m"]).abs() < 1e-9);
    assert!(m(&area(&p, nord)["collected_m"]) > 100.0);
    // The other half of the border piece and the other area stay as they were.
    assert_eq!(
        area(&p, sued)["collected_m"],
        area(&before, sued)["collected_m"]
    );
    assert_eq!(
        s.api.piece(&s.token, &s.ben, 1002, 0).await["status_right"],
        "open"
    );
    // Nothing left to do: a second area marking has no pieces.
    let (status, body) = mark_area(&s, &s.ben, "area2", nord).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "no_pieces");
    // One undo reverts the whole operation.
    let undo = json!({"id": "u", "type": "undo", "target": "area1"});
    let uri = format!("/api/collections/{}/operations", s.token);
    let (status, _) = s.api.call("POST", &uri, Some(&s.anna), Some(undo)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s.api.progress(&s.token, &s.ben).await, before);
}

#[tokio::test]
async fn marking_an_unknown_area_is_rejected_and_a_closed_collection_refuses_it() {
    let s = setup().await;
    let op = json!({"id": "x", "type": "mark_area", "area_id": 999,
        "pieces": [{"way": 1001, "index": 0}]});
    let uri = format!("/api/collections/{}/operations", s.token);
    let (status, body) = s.api.call("POST", &uri, Some(&s.anna), Some(op)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "unknown_area");
    s.store
        .lock()
        .unwrap()
        .set_clock(Arc::new(domain::closing::FixedClock(2_000_000_000)));
    let (status, _) = mark_area(&s, &s.anna, "y", s.areas.0).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn mark_area_rejects_pieces_that_are_not_in_the_area() {
    let s = setup().await;
    let (nord, sued) = s.areas;
    let uri = format!("/api/collections/{}/operations", s.token);
    let send = |id: &'static str, area: i64, pieces: Value| {
        let op = json!({"id": id, "type": "mark_area", "area_id": area, "pieces": pieces});
        let (api, uri, anna) = (&s.api, uri.clone(), s.anna.clone());
        async move { api.call("POST", &uri, Some(&anna), Some(op)).await }
    };
    // A piece of Hauptstrasse (Nord) under the area Süd.
    let (status, body) = send("a", sued, json!([{"way": 1001, "index": 0}])).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["rejected"], "piece_not_in_area");
    // The other half of the border piece (right = Süd) under Nord, and the whole border piece.
    let right = json!([{"way": 1002, "index": 0, "side": "right"}]);
    let (_, body) = send("b", nord, right).await;
    assert_eq!(body["rejected"], "piece_not_in_area");
    let (_, body) = send("c", nord, json!([{"way": 1002, "index": 0}])).await;
    assert_eq!(body["rejected"], "piece_not_in_area");
    // One foreign piece among valid ones rejects the whole operation; nothing changes.
    let mixed = json!([{"way": 1001, "index": 1}, {"way": 1002, "index": 0, "side": "right"}]);
    let (_, body) = send("d", nord, mixed).await;
    assert_eq!(body["rejected"], "piece_not_in_area");
    let piece = s.api.piece(&s.token, &s.ben, 1001, 1).await;
    assert_eq!(piece["status"], "open");
    // The own half and own pieces are fine.
    let own = json!([{"way": 1001, "index": 1}, {"way": 1002, "index": 0, "side": "left"}]);
    let (status, body) = send("e", nord, own).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
