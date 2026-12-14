//! Collections, join links and nicknames (PRD FR-7, FR-8, FR-11, FR-13, NFR-10).

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use domain::{Marking, PieceAssignment};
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
    async fn admin(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call(
            method,
            &format!("/api/admin{uri}"),
            Some(PASSWORD),
            None,
            body,
        )
        .await
    }

    async fn public(
        &self,
        method: &str,
        uri: &str,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.call(method, &format!("/api{uri}"), None, session, body)
            .await
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        password: Option<&str>,
        session: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(p) = password {
            req = req.header("authorization", format!("Bearer {p}"));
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
}

/// Municipality 1 with an imported street data version and layout 1 with two areas.
async fn api() -> Api {
    api_with_store().await.0
}

async fn api_with_store() -> (Api, Arc<Mutex<Store>>) {
    let mut store = Store::open_in_memory().unwrap();
    // Noon on the collections' day, so they stay open whatever the wall clock says.
    store.set_clock(Arc::new(domain::closing::FixedClock(1_809_770_400)));
    let store = Arc::new(Mutex::new(store));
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
    api.admin("POST", "/municipalities", Some(new)).await;
    api.admin("POST", "/municipalities/1/import", None).await;
    api.admin(
        "POST",
        "/municipalities/1/layouts",
        Some(json!({"name": "Verein A"})),
    )
    .await;
    for (name, w, e) in [("Nord", 7.9998, 8.0006), ("Süd", 8.0006, 8.0040)] {
        let polygon = json!([[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]]);
        api.admin(
            "POST",
            "/layouts/1/areas",
            Some(json!({"name": name, "polygon": polygon})),
        )
        .await;
    }
    (api, store)
}

async fn create_collection(api: &Api, day: &str) -> Value {
    let (status, c) = api
        .admin(
            "POST",
            "/collections",
            Some(json!({"layout_id": 1, "day": day})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    c
}

async fn join(api: &Api, token: &str, nickname: &str) -> String {
    let (status, joined) = api
        .public(
            "POST",
            &format!("/join/{token}"),
            None,
            Some(json!({"nickname": nickname})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{joined}");
    joined["session"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_collection_needs_the_admin_password() {
    let api = api().await;
    let (status, _) = api
        .call(
            "POST",
            "/api/admin/collections",
            None,
            None,
            Some(json!({"layout_id": 1, "day": "2027-05-08"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_collection_gets_its_own_join_link() {
    let api = api().await;
    let a = create_collection(&api, "2027-05-08").await;
    let b = create_collection(&api, "2027-05-08").await;
    let token = a["token"].as_str().unwrap();
    assert!(token.len() >= 32);
    assert_ne!(a["token"], b["token"]);
    assert_eq!(a["join_path"], format!("/#join/{token}"));
    assert_eq!(a["municipality"], "Musterhausen");
    assert_eq!(a["layout_name"], "Verein A");
    assert_eq!(a["day"], "2027-05-08");

    let (_, list) = api.admin("GET", "/collections", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn invalid_collections_are_rejected() {
    let api = api().await;
    for body in [
        json!({"layout_id": 99, "day": "2027-05-08"}),
        json!({"layout_id": 1, "day": "tomorrow"}),
        json!({"layout_id": 1, "day": "2027-13-40"}),
    ] {
        let (status, _) = api.admin("POST", "/collections", Some(body)).await;
        assert!(status.is_client_error(), "{status}");
    }
}

#[tokio::test]
async fn the_join_page_gets_the_collection_info() {
    let api = api().await;
    let c = create_collection(&api, "2027-05-08").await;
    let token = c["token"].as_str().unwrap();
    let (status, info) = api
        .public("GET", &format!("/join/{token}"), None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["municipality"], "Musterhausen");
    assert_eq!(info["day"], "2027-05-08");

    let (status, _) = api.public("GET", "/join/unknown", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn participants_join_with_a_nickname_and_start_at_the_collection_point() {
    let api = api().await;
    let c = create_collection(&api, "2027-05-08").await;
    let token = c["token"].as_str().unwrap();
    let anna = join(&api, token, "Anna").await;
    join(&api, token, "Ben").await;

    let (status, view) = api
        .public("GET", &format!("/collections/{token}"), Some(&anna), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["me"]["nickname"], "Anna");
    let participants = view["participants"].as_array().unwrap();
    let names: Vec<_> = participants
        .iter()
        .map(|p| p["nickname"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Anna", "Ben"]);
    assert!(
        participants
            .iter()
            .all(|p| p["at_collection_point"] == true)
    );
    assert!(view["collection_point"]["lon"].is_number());
    assert_eq!(view["areas"].as_array().unwrap().len(), 2);

    let (_, pieces) = api
        .public(
            "GET",
            &format!("/collections/{token}/pieces"),
            Some(&anna),
            None,
        )
        .await;
    assert_eq!(pieces["features"].as_array().unwrap().len(), 24);
}

#[tokio::test]
async fn nicknames_are_checked() {
    let api = api().await;
    let c = create_collection(&api, "2027-05-08").await;
    let token = c["token"].as_str().unwrap();
    join(&api, token, "Anna").await;
    for (nickname, expected) in [
        ("  ", StatusCode::BAD_REQUEST),
        (&"x".repeat(41), StatusCode::BAD_REQUEST),
        ("anna", StatusCode::CONFLICT),
    ] {
        let (status, _) = api
            .public(
                "POST",
                &format!("/join/{token}"),
                None,
                Some(json!({"nickname": nickname})),
            )
            .await;
        assert_eq!(status, expected, "{nickname:?}");
    }
    let (status, _) = api
        .public(
            "POST",
            "/join/unknown",
            None,
            Some(json!({"nickname": "Zoe"})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn parallel_collections_are_isolated() {
    let api = api().await;
    let one = create_collection(&api, "2027-05-08").await;
    let two = create_collection(&api, "2027-05-08").await;
    let (t1, t2) = (
        one["token"].as_str().unwrap(),
        two["token"].as_str().unwrap(),
    );
    join(&api, t1, "Anna").await;
    let ben = join(&api, t1, "Ben").await;
    let carl = join(&api, t2, "Carl").await;

    let (status, _) = api
        .public("GET", &format!("/collections/{t1}"), None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // A session of collection two is no key to collection one.
    let (status, _) = api
        .public("GET", &format!("/collections/{t1}"), Some(&carl), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (_, view1) = api
        .public("GET", &format!("/collections/{t1}"), Some(&ben), None)
        .await;
    assert_eq!(view1["participants"].as_array().unwrap().len(), 2);
    let (_, view2) = api
        .public("GET", &format!("/collections/{t2}"), Some(&carl), None)
        .await;
    assert_eq!(view2["participants"].as_array().unwrap().len(), 1);
    assert_eq!(view2["participants"][0]["nickname"], "Carl");
    // The same nickname is free in another collection.
    join(&api, t2, "Anna").await;
}

#[tokio::test]
async fn a_collection_keeps_its_snapshot_when_the_layout_changes_or_is_deleted() {
    let api = api().await;
    let c = create_collection(&api, "2027-05-08").await;
    let token = c["token"].as_str().unwrap();
    let anna = join(&api, token, "Anna").await;
    let uri = format!("/collections/{token}");
    let (_, before) = api.public("GET", &uri, Some(&anna), None).await;
    let (_, pieces_before) = api
        .public("GET", &format!("{uri}/pieces"), Some(&anna), None)
        .await;

    // Redraw and rename an area, delete the other, then delete the layout.
    let small = json!([[8.0010, 46.999], [8.0012, 46.999], [8.0012, 47.002]]);
    api.admin(
        "PUT",
        "/layouts/1/areas/1",
        Some(json!({"name": "Umbenannt", "polygon": small})),
    )
    .await;
    api.admin("DELETE", "/layouts/1/areas/2", None).await;
    let (_, mid) = api.public("GET", &uri, Some(&anna), None).await;
    assert_eq!(mid, before);
    api.admin("PATCH", "/layouts/1", Some(json!({"name": "Anders"})))
        .await;
    let (status, _) = api.admin("DELETE", "/layouts/1", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, after) = api.public("GET", &uri, Some(&anna), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, before);
    assert_eq!(after["layout_name"], "Verein A");
    let (_, pieces_after) = api
        .public("GET", &format!("{uri}/pieces"), Some(&anna), None)
        .await;
    assert_eq!(pieces_after, pieces_before);
}

#[tokio::test]
async fn a_collection_keeps_halves_and_markings_when_the_layout_changes() {
    let (api, store) = api_with_store().await;
    let pieces = store
        .lock()
        .unwrap()
        .layout_piece_details(1)
        .unwrap()
        .unwrap();
    let (halved, marked) = (&pieces[0].piece, &pieces[1].piece);
    api.admin(
        "PUT",
        &format!(
            "/layouts/1/pieces/{}/{}/halves",
            halved.osm_way_id, halved.index
        ),
        Some(json!({"left": 1, "right": 2})),
    )
    .await;
    api.admin(
        "PUT",
        &format!(
            "/layouts/1/pieces/{}/{}/marking",
            marked.osm_way_id, marked.index
        ),
        Some(json!({"marking": "no_entrances"})),
    )
    .await;
    let c = create_collection(&api, "2027-05-08").await;
    let id = c["id"].as_i64().unwrap();

    let snapshot = |store: &Arc<Mutex<Store>>| {
        let store = store.lock().unwrap();
        let areas = store.collection_areas(id).unwrap();
        let details = store.collection_piece_details(id).unwrap();
        (areas, details)
    };
    let (areas, before) = snapshot(&store);
    let by_piece = |d: &[server::store::CollectionPieceDetail], p: &server::store::StoredPiece| {
        d.iter()
            .find(|d| d.osm_way_id == p.osm_way_id && d.index == p.index)
            .unwrap()
            .clone()
    };
    assert_eq!(
        by_piece(&before, halved).assignment,
        PieceAssignment::Halves {
            left: Some(areas[0].id),
            right: Some(areas[1].id)
        }
    );
    assert_eq!(
        by_piece(&before, marked).marking,
        Some(Marking::NoEntrances)
    );

    // Reassign the halves, remove the marking, then delete the layout.
    api.admin(
        "PUT",
        &format!(
            "/layouts/1/pieces/{}/{}/halves",
            halved.osm_way_id, halved.index
        ),
        Some(json!({"left": 2, "right": null})),
    )
    .await;
    api.admin(
        "PUT",
        &format!(
            "/layouts/1/pieces/{}/{}/marking",
            marked.osm_way_id, marked.index
        ),
        Some(json!({"marking": null})),
    )
    .await;
    assert_eq!(snapshot(&store).1, before);
    let (status, _) = api.admin("DELETE", "/layouts/1", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(snapshot(&store).1, before);
}
