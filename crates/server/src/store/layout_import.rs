//! Import of an exported area layout (PRD FR-10a): always adds a new layout.

use std::collections::{HashMap, HashSet};

use domain::{Coord, Marking, Side, is_valid_polygon};
use rusqlite::{OptionalExtension, params};

use super::{AreaLayout, Store, StoreError, encode_geometry};
use crate::layout_format::{FORMAT, FORMAT_VERSION, LayoutExport};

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
        let Some(version) = self
            .versions(municipality_id)?
            .into_iter()
            .find(|v| v.number == doc.street_data_version)
        else {
            return rejected(format!(
                "the municipality has no street data version {}",
                doc.street_data_version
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

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO area_layout (municipality_id, version_id, name) VALUES (?1, ?2, ?3)",
            params![municipality_id, version.id, doc.name],
        )?;
        let layout_id = tx.last_insert_rowid();
        let mut area_ids = HashMap::new();
        for (area, polygon) in doc.areas.iter().zip(&polygons) {
            tx.execute(
                "INSERT INTO area (layout_id, name, polygon) VALUES (?1, ?2, ?3)",
                params![layout_id, area.name, encode_geometry(polygon)?],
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
        let mut seen = HashSet::new();
        for p in &doc.pieces {
            if !seen.insert((p.way, p.index)) {
                return rejected(format!("piece {}/{} is listed twice", p.way, p.index));
            }
            let piece_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM piece WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
                    params![version.id, p.way, p.index],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(piece_id) = piece_id else {
                return rejected(format!("unknown piece {}/{}", p.way, p.index));
            };
            if p.area.is_some() && p.halves.is_some() {
                return rejected(format!(
                    "piece {}/{} has an area and halves",
                    p.way, p.index
                ));
            }
            if let Some(area) = lookup(p.area)? {
                tx.execute(
                    "INSERT INTO piece_area (layout_id, piece_id, area_id) VALUES (?1, ?2, ?3)",
                    params![layout_id, piece_id, area],
                )?;
            }
            if let Some(halves) = &p.halves {
                for (side, area) in [(Side::Left, halves.left), (Side::Right, halves.right)] {
                    if let Some(area) = lookup(area)? {
                        tx.execute(
                            "INSERT INTO piece_half (layout_id, piece_id, side, area_id)
                             VALUES (?1, ?2, ?3, ?4)",
                            params![layout_id, piece_id, side.as_str(), area],
                        )?;
                    }
                }
            }
            if let Some(name) = &p.marking {
                let Some(marking) = Marking::parse(name) else {
                    return rejected(format!("unknown marking {name}"));
                };
                tx.execute(
                    "INSERT INTO piece_marking (layout_id, piece_id, marking) VALUES (?1, ?2, ?3)",
                    params![layout_id, piece_id, marking.as_str()],
                )?;
            }
        }
        tx.commit()?;
        Ok(AreaLayout {
            id: layout_id,
            municipality_id,
            version_id: version.id,
            version_number: version.number,
            name: doc.name.clone(),
        })
    }
}
