//! Import of an exported area layout (PRD FR-10a, FR-1a): always adds a new
//! layout, on the version the export was drawn on or on a newer one.
//!
//! Piece ids `(osm_way_id, index)` are not stable across street data versions,
//! so across versions the pieces are matched by street name and geometry
//! (`domain::match_pieces`). Pieces without counterpart are the changed pieces:
//! they are reported for review and not assigned in the new layout.

use std::collections::{HashMap, HashSet};

use domain::{Coord, Marking, PieceShape, Side, is_valid_polygon, match_pieces};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::{AreaLayout, Store, StoreError, decode_geometry, encode_geometry};
use crate::layout_format::{FORMAT, FORMAT_VERSION, LayoutExport, PieceExport};

/// Why an export cannot be imported into a municipality.
#[derive(Debug, thiserror::Error)]
pub enum LayoutImportError {
    #[error("the municipality does not exist")]
    NoSuchMunicipality,
    /// The document is not a valid export or does not fit the municipality's street data.
    #[error("the export cannot be imported: {0}")]
    Rejected(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for LayoutImportError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Store(e.into())
    }
}

impl From<serde_json::Error> for LayoutImportError {
    fn from(e: serde_json::Error) -> Self {
        Self::Store(e.into())
    }
}

fn rejected<T>(reason: impl Into<String>) -> Result<T, LayoutImportError> {
    Err(LayoutImportError::Rejected(reason.into()))
}

/// A piece of an export that has no counterpart on the street data version
/// the export was imported onto (glossary: Changed Piece). It is not assigned
/// in the new layout; the admin reviews it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangedPiece {
    /// Way id and index of the piece in the version the export was drawn on.
    pub way: i64,
    pub index: i64,
    pub street: Option<String>,
    pub length_m: Option<f64>,
    /// Names of the areas the piece (or its halves) belonged to in the export.
    pub areas: Vec<String>,
    pub marking: Option<String>,
    /// Points `[lon, lat]` of the piece as it was in the version the export was drawn on
    /// (empty if unknown): lets the admin see where the change is.
    pub geometry: Vec<[f64; 2]>,
}

/// What the admin reviews after an import (PRD FR-1a).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LayoutReview {
    /// Street data version the export was drawn on.
    pub from_version: i64,
    /// Street data version of the new layout.
    pub to_version: i64,
    pub changed: Vec<ChangedPiece>,
}

/// The new layout and the review of its changed pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedLayout {
    pub layout: AreaLayout,
    pub review: LayoutReview,
}

impl Store {
    /// Adds a new layout from an export, on the street data version with the
    /// number the export was drawn on. All or nothing; existing layouts are
    /// never touched.
    ///
    /// # Errors
    /// [`LayoutImportError::Rejected`] if the export is invalid or does not
    /// fit the municipality (other municipality, missing version, unknown
    /// piece); then nothing is stored.
    pub fn import_layout(
        &mut self,
        municipality_id: i64,
        doc: &LayoutExport,
    ) -> Result<AreaLayout, LayoutImportError> {
        Ok(self
            .import_layout_reviewed(municipality_id, doc, None)?
            .layout)
    }

    /// Like [`Store::import_layout`], but onto the version with number
    /// `target_version` (default: the one the export was drawn on). If that is
    /// another version, the pieces are matched by street name and geometry;
    /// pieces of the export without counterpart are listed as changed and left
    /// unassigned. Existing versions, layouts and collections are not touched.
    ///
    /// # Errors
    /// [`LayoutImportError::Rejected`] if the export is invalid, belongs to
    /// another municipality, or a version does not exist; then nothing is stored.
    pub fn import_layout_reviewed(
        &mut self,
        municipality_id: i64,
        doc: &LayoutExport,
        target_version: Option<i64>,
    ) -> Result<ImportedLayout, LayoutImportError> {
        let Some(municipality) = self.municipality(municipality_id)? else {
            return Err(LayoutImportError::NoSuchMunicipality);
        };
        if doc.format != FORMAT || doc.format_version != FORMAT_VERSION {
            return rejected("unknown format or format version");
        }
        if doc.name.trim().is_empty() {
            return rejected("the layout has no name");
        }
        if doc.municipality.osm_relation_id != municipality.osm_relation_id {
            return rejected("the export belongs to another municipality");
        }
        let target_number = target_version.unwrap_or(doc.street_data_version);
        let versions = self.versions(municipality_id)?;
        let Some(version) = versions.iter().find(|v| v.number == target_number) else {
            return rejected(format!(
                "the municipality has no street data version {target_number}"
            ));
        };
        let polygons = doc
            .areas
            .iter()
            .map(|a| {
                let polygon: Vec<Coord> = a
                    .polygon
                    .iter()
                    .map(|&[lon, lat]| Coord { lon, lat })
                    .collect();
                if a.name.trim().is_empty() || !is_valid_polygon(&polygon) {
                    return rejected(format!("area {} is invalid", a.id));
                }
                Ok(polygon)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut ids = HashSet::new();
        if !doc.areas.iter().all(|a| ids.insert(a.id)) {
            return rejected("area ids are not unique");
        }
        let mut seen = HashSet::new();
        for p in &doc.pieces {
            if !seen.insert((p.way, p.index)) {
                return rejected(format!("piece {}/{} is listed twice", p.way, p.index));
            }
        }
        let old_version_id = versions
            .iter()
            .find(|v| v.number == doc.street_data_version)
            .map(|v| v.id);
        let old_geometries = doc
            .pieces
            .iter()
            .map(|p| {
                Ok(self
                    .old_shape(old_version_id, p)?
                    .geometry
                    .iter()
                    .map(|c| [c.lon, c.lat])
                    .collect::<Vec<_>>())
            })
            .collect::<Result<Vec<_>, LayoutImportError>>()?;
        let targets = if target_number == doc.street_data_version {
            self.same_version_pieces(version.id, doc)?
        } else {
            self.matched_pieces(version.id, old_version_id, doc)?
        };

        let name = self.unique_layout_name(municipality_id, &doc.name, None)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO area_layout (municipality_id, version_id, name) VALUES (?1, ?2, ?3)",
            params![municipality_id, version.id, name],
        )?;
        let layout_id = tx.last_insert_rowid();
        let mut area_ids = HashMap::new();
        for (area, polygon) in doc.areas.iter().zip(&polygons) {
            tx.execute(
                "INSERT INTO area (layout_id, name, polygon, border) VALUES (?1, ?2, ?3, ?4)",
                params![
                    layout_id,
                    area.name,
                    encode_geometry(polygon)?,
                    area.border
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?
                ],
            )?;
            area_ids.insert(area.id, tx.last_insert_rowid());
        }
        let lookup = |id: Option<i64>| match id {
            None => Ok(None),
            Some(id) => area_ids
                .get(&id)
                .copied()
                .map(Some)
                .ok_or_else(|| LayoutImportError::Rejected(format!("unknown area {id}"))),
        };
        let mut changed = Vec::new();
        for ((p, target), old_geometry) in doc.pieces.iter().zip(targets).zip(old_geometries) {
            if p.area.is_some() && p.halves.is_some() {
                return rejected(format!(
                    "piece {}/{} has an area and halves",
                    p.way, p.index
                ));
            }
            let whole = lookup(p.area)?;
            let halves = match &p.halves {
                Some(h) => Some((lookup(h.left)?, lookup(h.right)?)),
                None => None,
            };
            let marking = match &p.marking {
                Some(name) => match Marking::parse(name) {
                    Some(m) => Some(m),
                    None => return rejected(format!("unknown marking {name}")),
                },
                None => None,
            };
            let Some((piece_id, reversed)) = target else {
                changed.push(changed_piece(doc, p, old_geometry));
                continue;
            };
            if let Some(area) = whole {
                tx.execute(
                    "INSERT INTO piece_area (layout_id, piece_id, area_id) VALUES (?1, ?2, ?3)",
                    params![layout_id, piece_id, area],
                )?;
            }
            if let Some((left, right)) = halves {
                // A piece that runs the other way round has its halves swapped.
                let (left, right) = if reversed {
                    (right, left)
                } else {
                    (left, right)
                };
                for (side, area) in [(Side::Left, left), (Side::Right, right)] {
                    if let Some(area) = area {
                        tx.execute(
                            "INSERT INTO piece_half (layout_id, piece_id, side, area_id)
                             VALUES (?1, ?2, ?3, ?4)",
                            params![layout_id, piece_id, side.as_str(), area],
                        )?;
                    }
                }
            }
            if let Some(marking) = marking {
                tx.execute(
                    "INSERT INTO piece_marking (layout_id, piece_id, marking) VALUES (?1, ?2, ?3)",
                    params![layout_id, piece_id, marking.as_str()],
                )?;
            }
        }
        tx.commit()?;
        Ok(ImportedLayout {
            layout: AreaLayout {
                id: layout_id,
                municipality_id,
                version_id: version.id,
                version_number: version.number,
                name,
            },
            review: LayoutReview {
                from_version: doc.street_data_version,
                to_version: version.number,
                changed,
            },
        })
    }

    /// The pieces of the export on the version it was drawn on, by id. An
    /// unknown piece rejects the import.
    fn same_version_pieces(
        &self,
        version_id: i64,
        doc: &LayoutExport,
    ) -> Result<Vec<Option<(i64, bool)>>, LayoutImportError> {
        doc.pieces
            .iter()
            .map(|p| {
                let id: Option<i64> = self
                    .conn
                    .query_row(
                        "SELECT id FROM piece WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
                        params![version_id, p.way, p.index],
                        |r| r.get(0),
                    )
                    .optional()?;
                match id {
                    Some(id) => Ok(Some((id, false))),
                    None => rejected(format!("unknown piece {}/{}", p.way, p.index)),
                }
            })
            .collect()
    }

    /// The counterparts of the export's pieces on another version, found by
    /// street name and geometry; `None` for changed pieces. The geometry comes
    /// from the export or, for exports without it, from the version the export
    /// was drawn on if this database has it.
    fn matched_pieces(
        &self,
        version_id: i64,
        old_version_id: Option<i64>,
        doc: &LayoutExport,
    ) -> Result<Vec<Option<(i64, bool)>>, LayoutImportError> {
        let mut q = self.conn.prepare(
            "SELECT id, street_name, geometry FROM piece WHERE version_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([version_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut new_ids = Vec::new();
        let mut new_shapes = Vec::new();
        for row in rows {
            let (id, street_name, geometry) = row?;
            new_ids.push(id);
            new_shapes.push(PieceShape {
                street_name,
                geometry: decode_geometry(&geometry)?,
            });
        }
        let old_shapes = doc
            .pieces
            .iter()
            .map(|p| self.old_shape(old_version_id, p))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match_pieces(&old_shapes, &new_shapes)
            .into_iter()
            .map(|m| m.map(|m| (new_ids[m.index], m.reversed)))
            .collect())
    }

    fn old_shape(
        &self,
        old_version_id: Option<i64>,
        p: &PieceExport,
    ) -> Result<PieceShape, LayoutImportError> {
        if let Some(points) = &p.geometry {
            return Ok(PieceShape {
                street_name: p.street.clone(),
                geometry: points
                    .iter()
                    .map(|&[lon, lat]| Coord { lon, lat })
                    .collect(),
            });
        }
        let stored = match old_version_id {
            Some(version_id) => self
                .conn
                .query_row(
                    "SELECT street_name, geometry FROM piece
                     WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
                    params![version_id, p.way, p.index],
                    |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?,
            None => None,
        };
        Ok(match stored {
            Some((street_name, geometry)) => PieceShape {
                street_name,
                geometry: decode_geometry(&geometry)?,
            },
            // Nothing to compare: the piece cannot be found again.
            None => PieceShape {
                street_name: p.street.clone(),
                geometry: Vec::new(),
            },
        })
    }
}

fn changed_piece(doc: &LayoutExport, p: &PieceExport, geometry: Vec<[f64; 2]>) -> ChangedPiece {
    let name = |id: i64| {
        doc.areas
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
    };
    let mut areas: Vec<String> = Vec::new();
    let ids = p.area.into_iter().chain(
        p.halves
            .iter()
            .flat_map(|h| [h.left, h.right].into_iter().flatten()),
    );
    for n in ids.filter_map(name) {
        if !areas.contains(&n) {
            areas.push(n);
        }
    }
    ChangedPiece {
        way: p.way,
        index: p.index,
        street: p.street.clone(),
        length_m: p.length_m,
        areas,
        marking: p.marking.clone(),
        geometry,
    }
}
