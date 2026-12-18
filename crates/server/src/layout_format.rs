//! The export format of an area layout (PRD FR-10, FR-10a), documented in
//! `docs/layout-export.md`. It is plain JSON that can be read without PaSaGo.
//!
//! The document contains no personal data: names of the layout and its areas,
//! polygons, and references to pieces of public street data.

use domain::border_route::BorderVertex;
use domain::{Marking, PieceAssignment};
use serde::{Deserialize, Serialize};

use crate::store::{Store, StoreError};

/// Value of the `format` field.
pub const FORMAT: &str = "pasago-area-layout";
/// The only `format_version` this code writes and reads.
pub const FORMAT_VERSION: i64 = 1;

/// An exported area layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutExport {
    pub format: String,
    pub format_version: i64,
    /// Name of the layout.
    pub name: String,
    pub municipality: MunicipalityInfo,
    /// Number of the street data version the layout was drawn on.
    pub street_data_version: i64,
    pub areas: Vec<AreaExport>,
    /// Only pieces with an area, halves or a marking.
    pub pieces: Vec<PieceExport>,
}

/// Identifies the municipality by its OpenStreetMap boundary relation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MunicipalityInfo {
    pub osm_relation_id: i64,
    pub name: String,
}

/// An area. `id` is only meaningful inside this document (1, 2, 3, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaExport {
    pub id: i64,
    pub name: String,
    /// Ring of `[lon, lat]` points (WGS 84).
    pub polygon: Vec<[f64; 2]>,
    /// The points the area was drawn with, if it was drawn as a border: `{lon, lat, snapped}`.
    /// The polygon is the truth for which pieces lie in the area; this only lets the editor
    /// show how the border was drawn. Absent for plain polygons and older exports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Vec<BorderVertex>>,
}

/// What the layout says about one piece. A piece is identified by `way` (OSM
/// way id of its street) and `index` (position within the street).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceExport {
    pub way: i64,
    pub index: i64,
    /// Informational: street name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub street: Option<String>,
    /// Informational: length in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_m: Option<f64>,
    /// Points `[lon, lat]` of the piece. Lets an import onto a newer street
    /// data version find the piece again (PRD FR-1a); optional on import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Vec<[f64; 2]>>,
    /// Area id of a piece assigned as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<i64>,
    /// Area ids of the two halves of a border piece (left and right in the
    /// direction of the piece's geometry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub halves: Option<HalvesExport>,
    /// `no_entrances`, `not_relevant` or `not_drivable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HalvesExport {
    pub left: Option<i64>,
    pub right: Option<i64>,
}

/// Exports a layout; `None` if it does not exist.
///
/// # Errors
/// On database errors.
pub fn export_layout(store: &Store, layout_id: i64) -> Result<Option<LayoutExport>, StoreError> {
    let Some(layout) = store.layout(layout_id)? else {
        return Ok(None);
    };
    let Some(municipality) = store.municipality(layout.municipality_id)? else {
        return Ok(None);
    };
    let Some(details) = store.layout_piece_details(layout_id)? else {
        return Ok(None);
    };
    let areas = store.areas(layout_id)?;
    // Database ids are local to this database; the document numbers areas 1, 2, ...
    let number = |db_id: i64| {
        areas
            .iter()
            .position(|a| a.id == db_id)
            .and_then(|i| i64::try_from(i + 1).ok())
    };
    let pieces = details
        .into_iter()
        .filter(|p| p.marking.is_some() || p.assignment != PieceAssignment::Unassigned)
        .map(|p| {
            let (area, halves) = match p.assignment {
                PieceAssignment::Unassigned => (None, None),
                PieceAssignment::Whole(id) => (number(id), None),
                PieceAssignment::Halves { left, right } => (
                    None,
                    Some(HalvesExport {
                        left: left.and_then(number),
                        right: right.and_then(number),
                    }),
                ),
            };
            PieceExport {
                way: p.piece.osm_way_id,
                index: p.piece.index,
                street: p.piece.street_name,
                length_m: Some(p.piece.length_m),
                geometry: Some(p.piece.geometry.iter().map(|c| [c.lon, c.lat]).collect()),
                area,
                halves,
                marking: p.marking.map(|m: Marking| m.as_str().to_owned()),
            }
        })
        .collect();
    Ok(Some(LayoutExport {
        format: FORMAT.to_owned(),
        format_version: FORMAT_VERSION,
        name: layout.name,
        municipality: MunicipalityInfo {
            osm_relation_id: municipality.osm_relation_id,
            name: municipality.name,
        },
        street_data_version: layout.version_number,
        areas: areas
            .iter()
            .zip(1..)
            .map(|(a, id)| AreaExport {
                id,
                name: a.name.clone(),
                polygon: a.polygon.iter().map(|c| [c.lon, c.lat]).collect(),
                border: a.border.clone(),
            })
            .collect(),
        pieces,
    }))
}
