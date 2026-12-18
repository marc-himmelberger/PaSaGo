//! Area layouts with polygon areas (PRD FR-3, FR-6a). Routes are registered in
//! [`super::router`], so they are protected by the admin password like all setup functions.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use domain::border_route::BorderVertex;
use domain::{Coord, is_valid_polygon};
use serde::{Deserialize, Serialize};

use super::{AdminState, ApiError};
use crate::store::{Area, AreaLayout, AssignOutcome, BorderOutcome, Store, StoreError};

#[derive(Serialize)]
pub(super) struct LayoutView {
    id: i64,
    name: String,
    version: VersionRef,
    areas: Vec<AreaView>,
}

#[derive(Serialize)]
struct VersionRef {
    id: i64,
    number: i64,
}

#[derive(Serialize)]
pub(super) struct AreaView {
    id: i64,
    name: String,
    /// `[lon, lat]` points.
    polygon: Vec<[f64; 2]>,
    /// The points the area was drawn with (snapped to streets or free), `null` for a plain polygon.
    border: Option<Vec<BorderVertex>>,
    piece_count: i64,
}

fn area_view(store: &Store, area: Area) -> Result<AreaView, StoreError> {
    Ok(AreaView {
        piece_count: store.area_piece_count(area.id)?,
        polygon: area.polygon.iter().map(|c| [c.lon, c.lat]).collect(),
        border: area.border,
        id: area.id,
        name: area.name,
    })
}

pub(super) fn layout_view(store: &Store, layout: AreaLayout) -> Result<LayoutView, StoreError> {
    let areas = store
        .areas(layout.id)?
        .into_iter()
        .map(|a| area_view(store, a))
        .collect::<Result<_, _>>()?;
    Ok(LayoutView {
        id: layout.id,
        name: layout.name,
        version: VersionRef {
            id: layout.version_id,
            number: layout.version_number,
        },
        areas,
    })
}

fn clean_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        Err(ApiError::BadRequest)
    } else {
        Ok(name.to_owned())
    }
}

fn parse_polygon(points: &[[f64; 2]]) -> Result<Vec<Coord>, ApiError> {
    let polygon: Vec<Coord> = points
        .iter()
        .map(|&[lon, lat]| Coord { lon, lat })
        .collect();
    if is_valid_polygon(&polygon) {
        Ok(polygon)
    } else {
        Err(ApiError::BadRequest)
    }
}

pub(super) async fn list(
    State(state): State<AdminState>,
    Path(municipality_id): Path<i64>,
) -> Result<Json<Vec<LayoutView>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    store
        .municipality(municipality_id)?
        .ok_or(ApiError::NotFound)?;
    let layouts = store
        .layouts(municipality_id)?
        .into_iter()
        .map(|l| layout_view(&store, l))
        .collect::<Result<_, _>>()?;
    Ok(Json(layouts))
}

#[derive(Deserialize)]
pub(super) struct NewLayout {
    name: String,
    /// Defaults to the latest street data version.
    version_id: Option<i64>,
}

pub(super) async fn create(
    State(state): State<AdminState>,
    Path(municipality_id): Path<i64>,
    Json(new): Json<NewLayout>,
) -> Result<(StatusCode, Json<LayoutView>), ApiError> {
    let name = clean_name(&new.name)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    store
        .municipality(municipality_id)?
        .ok_or(ApiError::NotFound)?;
    // No such version (e.g. before the first import): nothing to draw on.
    let layout = store
        .create_layout(municipality_id, &name, new.version_id)?
        .ok_or(ApiError::BadRequest)?;
    Ok((StatusCode::CREATED, Json(layout_view(&store, layout)?)))
}

/// The layout with its areas and all pieces of its version with their area.
pub(super) async fn detail(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let layout = store.layout(id)?.ok_or(ApiError::NotFound)?;
    let features: Vec<serde_json::Value> = store
        .layout_piece_details(id)?
        .ok_or(ApiError::NotFound)?
        .iter()
        .map(|p| {
            let coordinates: Vec<[f64; 2]> =
                p.piece.geometry.iter().map(|c| [c.lon, c.lat]).collect();
            serde_json::json!({
                "type": "Feature",
                "properties": super::markings::piece_properties(p),
                "geometry": { "type": "LineString", "coordinates": coordinates },
            })
        })
        .collect();
    // Where a collection of this layout puts its collection point unless told otherwise.
    let point = store
        .default_collection_point(layout.version_id)?
        .map(|p| [p.lon, p.lat]);
    let mut detail =
        serde_json::to_value(layout_view(&store, layout)?).map_err(|_| ApiError::Internal)?;
    detail["collection_point"] = serde_json::json!(point);
    detail["pieces"] = serde_json::json!({ "type": "FeatureCollection", "features": features });
    Ok(Json(detail))
}

#[derive(Deserialize)]
pub(super) struct Rename {
    name: String,
}

pub(super) async fn rename(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
    Json(rename): Json<Rename>,
) -> Result<Json<LayoutView>, ApiError> {
    let name = clean_name(&rename.name)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    if !store.rename_layout(id, &name)? {
        return Err(ApiError::NotFound);
    }
    let layout = store.layout(id)?.ok_or(ApiError::NotFound)?;
    Ok(Json(layout_view(&store, layout)?))
}

/// Deletes the layout only; street data is untouched. Collections will keep
/// their own snapshot of the layout (FR-7), so none is affected.
pub(super) async fn delete(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    if store.delete_layout(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound)
    }
}

#[derive(Deserialize)]
pub(super) struct AreaBody {
    name: String,
    /// Not needed with a `border`: then the polygon is derived from it.
    #[serde(default)]
    polygon: Vec<[f64; 2]>,
    /// Border points, snapped to streets or free. Between two snapped points the area follows
    /// the streets; the streets it follows become border streets with halves (FR-4).
    border: Option<Vec<BorderVertex>>,
}

pub(super) async fn create_area(
    State(state): State<AdminState>,
    Path(layout_id): Path<i64>,
    Json(body): Json<AreaBody>,
) -> Result<(StatusCode, Json<AreaView>), ApiError> {
    let name = clean_name(&body.name)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let area = if let Some(border) = &body.border {
        if border
            .iter()
            .any(|v| !v.lon.is_finite() || !v.lat.is_finite())
        {
            return Err(ApiError::BadRequest);
        }
        match store.create_bordered_area(layout_id, &name, border)? {
            BorderOutcome::Created(area) => area,
            BorderOutcome::NoLayout => return Err(ApiError::NotFound),
            BorderOutcome::Invalid => return Err(ApiError::BadRequest),
        }
    } else {
        let polygon = parse_polygon(&body.polygon)?;
        store
            .create_area(layout_id, &name, &polygon)?
            .ok_or(ApiError::NotFound)?
    };
    Ok((StatusCode::CREATED, Json(area_view(&store, area)?)))
}

pub(super) async fn update_area(
    State(state): State<AdminState>,
    Path((layout_id, area_id)): Path<(i64, i64)>,
    Json(body): Json<AreaBody>,
) -> Result<Json<AreaView>, ApiError> {
    let name = clean_name(&body.name)?;
    let polygon = parse_polygon(&body.polygon)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let area = store
        .update_area(layout_id, area_id, &name, &polygon)?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(area_view(&store, area)?))
}

#[derive(Deserialize)]
pub(super) struct AreaName {
    name: String,
}

/// Renames an area; pieces and individual reassignments stay as they are.
pub(super) async fn rename_area(
    State(state): State<AdminState>,
    Path((layout_id, area_id)): Path<(i64, i64)>,
    Json(body): Json<AreaName>,
) -> Result<Json<AreaView>, ApiError> {
    let name = clean_name(&body.name)?;
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    if !store.rename_area(layout_id, area_id, &name)? {
        return Err(ApiError::NotFound);
    }
    let area = store
        .areas(layout_id)?
        .into_iter()
        .find(|a| a.id == area_id)
        .ok_or(ApiError::NotFound)?;
    Ok(Json(area_view(&store, area)?))
}

pub(super) async fn delete_area(
    State(state): State<AdminState>,
    Path((layout_id, area_id)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    if store.delete_area(layout_id, area_id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound)
    }
}

#[derive(Deserialize)]
pub(super) struct Assignment {
    /// `null` leaves the piece without an area.
    area_id: Option<i64>,
}

/// Assigns all pieces of a street to the chosen area.
pub(super) async fn assign_street(
    State(state): State<AdminState>,
    Path((layout_id, way)): Path<(i64, i64)>,
    Json(assignment): Json<Assignment>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    match store.set_street_area(layout_id, way, assignment.area_id)? {
        AssignOutcome::Assigned => Ok(StatusCode::NO_CONTENT),
        AssignOutcome::PieceNotFound => Err(ApiError::NotFound),
        AssignOutcome::AreaNotInLayout => Err(ApiError::BadRequest),
    }
}

/// Assigns a single piece (e.g. a border piece) to the chosen area.
pub(super) async fn assign_piece(
    State(state): State<AdminState>,
    Path((layout_id, way, index)): Path<(i64, i64, i64)>,
    Json(assignment): Json<Assignment>,
) -> Result<StatusCode, ApiError> {
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    match store.set_piece_area(layout_id, way, index, assignment.area_id)? {
        AssignOutcome::Assigned => Ok(StatusCode::NO_CONTENT),
        AssignOutcome::PieceNotFound => Err(ApiError::NotFound),
        AssignOutcome::AreaNotInLayout => Err(ApiError::BadRequest),
    }
}
