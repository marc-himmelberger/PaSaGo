//! SQLite persistence behind a narrow interface (ADR 0002).
//!
//! Nothing outside this module sees SQL. A later move to another database
//! only has to replace this module.

mod closing;
mod collections;
pub use closing::OpenError;
pub use collections::{
    Collection, CollectionArea, CollectionPiece, CollectionPieceDetail, CreateOutcome, JoinOutcome,
    Participant,
};

use std::path::Path;
use std::sync::Arc;

use domain::border_route::{BorderVertex, StreetGraph, border_assignment, plan_border};
use domain::{Coord, PieceAssignment, PieceStatus, Side, is_valid_polygon};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS municipality (
    id INTEGER PRIMARY KEY,
    osm_relation_id INTEGER NOT NULL UNIQUE,
    name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS street_data_version (
    id INTEGER PRIMARY KEY,
    municipality_id INTEGER NOT NULL REFERENCES municipality(id),
    number INTEGER NOT NULL,
    imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (municipality_id, number)
);
CREATE TABLE IF NOT EXISTS piece (
    id INTEGER PRIMARY KEY,
    version_id INTEGER NOT NULL REFERENCES street_data_version(id),
    osm_way_id INTEGER NOT NULL,
    street_name TEXT,
    idx INTEGER NOT NULL,
    length_m REAL NOT NULL,
    geometry TEXT NOT NULL,
    UNIQUE (version_id, osm_way_id, idx)
);
CREATE TABLE IF NOT EXISTS piece_status (
    piece_id INTEGER PRIMARY KEY REFERENCES piece(id),
    status TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS area_layout (
    id INTEGER PRIMARY KEY,
    municipality_id INTEGER NOT NULL REFERENCES municipality(id),
    version_id INTEGER NOT NULL REFERENCES street_data_version(id),
    name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS area (
    id INTEGER PRIMARY KEY,
    layout_id INTEGER NOT NULL REFERENCES area_layout(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    polygon TEXT NOT NULL,
    border TEXT
);
CREATE TABLE IF NOT EXISTS piece_area (
    layout_id INTEGER NOT NULL REFERENCES area_layout(id) ON DELETE CASCADE,
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    area_id INTEGER NOT NULL REFERENCES area(id) ON DELETE CASCADE,
    PRIMARY KEY (layout_id, piece_id)
);
";

mod actions;
mod layout_import;
mod markings;
mod oplog;
mod positions;
pub use actions::ActionRow;
pub use layout_import::{ChangedPiece, ImportedLayout, LayoutImportError, LayoutReview};
pub use markings::{EditOutcome, LayoutPiece};
pub use oplog::AppendOutcome;
pub use positions::StoredPosition;

/// Storage error.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("stored geometry is corrupt: {0}")]
    Geometry(#[from] serde_json::Error),
}

/// A municipality as identified by its OpenStreetMap boundary relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MunicipalityRef {
    pub osm_relation_id: i64,
    pub name: String,
}

/// A stored municipality.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Municipality {
    pub id: i64,
    pub osm_relation_id: i64,
    pub name: String,
}

/// One import of a municipality. Immutable once created (ADR 0005).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreetDataVersion {
    pub id: i64,
    pub municipality_id: i64,
    /// 1, 2, 3, ... per municipality.
    pub number: i64,
}

/// A piece; `index` is its position within its street.
#[derive(Debug, Clone, PartialEq)]
pub struct NewPiece {
    pub osm_way_id: i64,
    pub street_name: Option<String>,
    pub index: i64,
    pub length_m: f64,
    pub geometry: Vec<Coord>,
}

/// A stored piece.
pub type StoredPiece = NewPiece;

/// An area layout; it belongs to one street data version (ADR 0005).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaLayout {
    pub id: i64,
    pub municipality_id: i64,
    pub version_id: i64,
    pub version_number: i64,
    pub name: String,
}

/// An area of a layout, defined by a polygon (a ring of points, open or closed).
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub id: i64,
    pub layout_id: i64,
    pub name: String,
    pub polygon: Vec<Coord>,
    /// The points the polygon was drawn with (snapped to streets or free), if it was drawn as
    /// a border; the polygon is derived from them (ADR 0006).
    pub border: Option<Vec<BorderVertex>>,
}

/// The areas of the left and right half of a piece.
type Halves = [(Side, Option<i64>); 2];

/// Result of [`Store::create_bordered_area`].
#[derive(Debug, Clone, PartialEq)]
pub enum BorderOutcome {
    Created(Area),
    /// The layout does not exist.
    NoLayout,
    /// The border does not enclose an area (fewer than three points or a degenerate ring).
    Invalid,
}

/// Result of assigning a single piece to an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOutcome {
    Assigned,
    PieceNotFound,
    /// The area does not exist in this layout.
    AreaNotInLayout,
}

/// The database.
pub struct Store {
    conn: Connection,
    /// Current time for closing collections (FR-9); see `closing`.
    clock: Arc<dyn domain::closing::Clock>,
}

impl Store {
    /// Opens (and if needed creates) the database file.
    ///
    /// # Errors
    /// If the file cannot be opened or the schema cannot be created.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::init(Connection::open(path)?)
    }

    /// A database that lives only in memory (tests).
    ///
    /// # Errors
    /// If the schema cannot be created.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(markings::SCHEMA)?;
        conn.execute_batch(collections::SCHEMA)?;
        collections::migrate(&conn)?;
        migrate_areas(&conn)?;
        conn.execute_batch(oplog::SCHEMA)?;
        oplog::migrate(&conn)?;
        conn.execute_batch(positions::SCHEMA)?;
        Ok(Self {
            conn,
            clock: Arc::new(crate::clock::SystemClock),
        })
    }

    /// Stores a new street data version with its pieces, all or nothing.
    /// Creates the municipality on its first import. Existing versions are not touched.
    ///
    /// # Errors
    /// On database errors; then nothing is stored.
    pub fn create_version(
        &mut self,
        municipality: &MunicipalityRef,
        pieces: &[NewPiece],
    ) -> Result<StreetDataVersion, StoreError> {
        let tx = self.conn.transaction()?;
        let municipality_id = upsert_municipality(&tx, municipality)?;
        let number: i64 = tx.query_row(
            "SELECT COALESCE(MAX(number), 0) + 1 FROM street_data_version WHERE municipality_id = ?1",
            [municipality_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO street_data_version (municipality_id, number) VALUES (?1, ?2)",
            params![municipality_id, number],
        )?;
        let id = tx.last_insert_rowid();
        {
            let mut insert = tx.prepare(
                "INSERT INTO piece (version_id, osm_way_id, street_name, idx, length_m, geometry)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for p in pieces {
                insert.execute(params![
                    id,
                    p.osm_way_id,
                    p.street_name,
                    p.index,
                    p.length_m,
                    encode_geometry(&p.geometry)?
                ])?;
            }
        }
        tx.commit()?;
        Ok(StreetDataVersion {
            id,
            municipality_id,
            number,
        })
    }

    /// Creates a municipality without street data, or renames the existing one
    /// with the same OSM relation.
    ///
    /// # Errors
    /// On database errors.
    pub fn create_municipality(&mut self, m: &MunicipalityRef) -> Result<Municipality, StoreError> {
        let tx = self.conn.transaction()?;
        let id = upsert_municipality(&tx, m)?;
        tx.commit()?;
        Ok(Municipality {
            id,
            osm_relation_id: m.osm_relation_id,
            name: m.name.clone(),
        })
    }

    /// The municipality with this id, if any.
    ///
    /// # Errors
    /// On database errors.
    pub fn municipality(&self, id: i64) -> Result<Option<Municipality>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, osm_relation_id, name FROM municipality WHERE id = ?1",
                [id],
                |r| {
                    Ok(Municipality {
                        id: r.get(0)?,
                        osm_relation_id: r.get(1)?,
                        name: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Number of pieces of a version.
    ///
    /// # Errors
    /// On database errors.
    pub fn piece_count(&self, version_id: i64) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM piece WHERE version_id = ?1",
            [version_id],
            |r| r.get(0),
        )?)
    }

    /// All municipalities.
    ///
    /// # Errors
    /// On database errors.
    pub fn municipalities(&self) -> Result<Vec<Municipality>, StoreError> {
        let mut q = self
            .conn
            .prepare("SELECT id, osm_relation_id, name FROM municipality ORDER BY id")?;
        let rows = q.query_map([], |r| {
            Ok(Municipality {
                id: r.get(0)?,
                osm_relation_id: r.get(1)?,
                name: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The versions of a municipality, oldest first.
    ///
    /// # Errors
    /// On database errors.
    pub fn versions(&self, municipality_id: i64) -> Result<Vec<StreetDataVersion>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT id, municipality_id, number FROM street_data_version
             WHERE municipality_id = ?1 ORDER BY number",
        )?;
        let rows = q.query_map([municipality_id], |r| {
            Ok(StreetDataVersion {
                id: r.get(0)?,
                municipality_id: r.get(1)?,
                number: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Sets the status of one piece of a version. Pieces without a stored
    /// status are Open.
    ///
    /// # Errors
    /// On database errors or if the piece does not exist in this version.
    pub fn set_piece_status(
        &mut self,
        version_id: i64,
        osm_way_id: i64,
        index: i64,
        status: PieceStatus,
    ) -> Result<(), StoreError> {
        let piece_id: i64 = self.conn.query_row(
            "SELECT id FROM piece WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
            params![version_id, osm_way_id, index],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO piece_status (piece_id, status) VALUES (?1, ?2)
             ON CONFLICT(piece_id) DO UPDATE SET status = excluded.status",
            params![piece_id, status.as_str()],
        )?;
        Ok(())
    }

    /// The pieces of a version with their status, ordered like [`Store::pieces`].
    ///
    /// # Errors
    /// On database errors.
    pub fn pieces_with_status(
        &self,
        version_id: i64,
    ) -> Result<Vec<(StoredPiece, PieceStatus)>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT p.osm_way_id, p.street_name, p.idx, p.length_m, p.geometry, s.status
             FROM piece p LEFT JOIN piece_status s ON s.piece_id = p.id
             WHERE p.version_id = ?1 ORDER BY p.osm_way_id, p.idx",
        )?;
        let rows = q.query_map([version_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut pieces = Vec::new();
        for row in rows {
            let (osm_way_id, street_name, index, length_m, geometry, status) = row?;
            pieces.push((
                NewPiece {
                    osm_way_id,
                    street_name,
                    index,
                    length_m,
                    geometry: decode_geometry(&geometry)?,
                },
                status
                    .as_deref()
                    .and_then(PieceStatus::parse)
                    .unwrap_or(PieceStatus::Open),
            ));
        }
        Ok(pieces)
    }

    /// Creates an area layout on the given street data version, or on the
    /// latest one. `None` if the municipality has no such version.
    ///
    /// # Errors
    /// On database errors.
    pub fn create_layout(
        &mut self,
        municipality_id: i64,
        name: &str,
        version_id: Option<i64>,
    ) -> Result<Option<AreaLayout>, StoreError> {
        let mut versions = self.versions(municipality_id)?;
        let version = match version_id {
            Some(id) => versions.into_iter().find(|v| v.id == id),
            None => versions.pop(),
        };
        let Some(version) = version else {
            return Ok(None);
        };
        let name = self.unique_layout_name(municipality_id, name, None)?;
        self.conn.execute(
            "INSERT INTO area_layout (municipality_id, version_id, name) VALUES (?1, ?2, ?3)",
            params![municipality_id, version.id, name],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(Some(AreaLayout {
            id,
            municipality_id,
            version_id: version.id,
            version_number: version.number,
            name,
        }))
    }

    /// `name` if no other layout of the municipality has it (ignoring case and surrounding
    /// blanks), else `name (2)`, `name (3)`, ... the first free one. `except` is a layout
    /// that does not count (the one being renamed).
    ///
    /// # Errors
    /// On database errors.
    pub fn unique_layout_name(
        &self,
        municipality_id: i64,
        name: &str,
        except: Option<i64>,
    ) -> Result<String, StoreError> {
        let name = name.trim();
        let taken: Vec<String> = self
            .layouts(municipality_id)?
            .into_iter()
            .filter(|l| Some(l.id) != except)
            .map(|l| l.name.trim().to_lowercase())
            .collect();
        let is_free = |candidate: &str| !taken.contains(&candidate.to_lowercase());
        if is_free(name) {
            return Ok(name.to_owned());
        }
        Ok((2..)
            .map(|n| format!("{name} ({n})"))
            .find(|c| is_free(c))
            .unwrap_or_else(|| name.to_owned()))
    }

    /// The layouts of a municipality, oldest first.
    ///
    /// # Errors
    /// On database errors.
    pub fn layouts(&self, municipality_id: i64) -> Result<Vec<AreaLayout>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT l.id, l.municipality_id, l.version_id, v.number, l.name
             FROM area_layout l JOIN street_data_version v ON v.id = l.version_id
             WHERE l.municipality_id = ?1 ORDER BY l.id",
        )?;
        let rows = q.query_map([municipality_id], layout_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The layout with this id, if any.
    ///
    /// # Errors
    /// On database errors.
    pub fn layout(&self, id: i64) -> Result<Option<AreaLayout>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT l.id, l.municipality_id, l.version_id, v.number, l.name
                 FROM area_layout l JOIN street_data_version v ON v.id = l.version_id
                 WHERE l.id = ?1",
                [id],
                layout_row,
            )
            .optional()?)
    }

    /// Renames a layout; `false` if it does not exist.
    ///
    /// # Errors
    /// On database errors.
    pub fn rename_layout(&mut self, id: i64, name: &str) -> Result<bool, StoreError> {
        let Some(layout) = self.layout(id)? else {
            return Ok(false);
        };
        let name = self.unique_layout_name(layout.municipality_id, name, Some(id))?;
        let n = self.conn.execute(
            "UPDATE area_layout SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(n > 0)
    }

    /// Deletes a layout with its areas and assignments; `false` if it does not exist.
    /// Street data is untouched.
    ///
    /// # Errors
    /// On database errors.
    pub fn delete_layout(&mut self, id: i64) -> Result<bool, StoreError> {
        let n = self
            .conn
            .execute("DELETE FROM area_layout WHERE id = ?1", [id])?;
        Ok(n > 0)
    }

    /// The areas of a layout, in the order they were created.
    ///
    /// # Errors
    /// On database errors.
    pub fn areas(&self, layout_id: i64) -> Result<Vec<Area>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT id, layout_id, name, polygon, border FROM area WHERE layout_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([layout_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        let mut areas = Vec::new();
        for row in rows {
            let (id, layout_id, name, polygon, border) = row?;
            areas.push(Area {
                id,
                layout_id,
                name,
                polygon: decode_geometry(&polygon)?,
                border: border.map(|b| serde_json::from_str(&b)).transpose()?,
            });
        }
        Ok(areas)
    }

    /// Saves a new area and assigns every piece of the layout's version that lies
    /// inside the polygon to it (PRD FR-3); pieces already assigned to another
    /// area of the layout move to this one. `None` if the layout does not exist.
    ///
    /// # Errors
    /// On database errors.
    pub fn create_area(
        &mut self,
        layout_id: i64,
        name: &str,
        polygon: &[Coord],
    ) -> Result<Option<Area>, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(None);
        };
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO area (layout_id, name, polygon) VALUES (?1, ?2, ?3)",
            params![layout_id, name, encode_geometry(polygon)?],
        )?;
        let id = tx.last_insert_rowid();
        assign_inside(&tx, &layout, id, polygon)?;
        tx.commit()?;
        Ok(Some(Area {
            id,
            layout_id,
            name: name.to_owned(),
            polygon: polygon.to_vec(),
            border: None,
        }))
    }

    /// Saves a new area drawn as a border (see [`domain::border_route`]): the polygon is the
    /// ring of the border closed over streets and free lines. Every piece inside it belongs to
    /// the area, except the pieces the border runs along: these are Border Pieces whose half
    /// on the polygon's side goes to the new area and whose other half keeps its area.
    ///
    /// # Errors
    /// On database errors.
    pub fn create_bordered_area(
        &mut self,
        layout_id: i64,
        name: &str,
        vertices: &[BorderVertex],
    ) -> Result<BorderOutcome, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(BorderOutcome::NoLayout);
        };
        let Some(details) = self.layout_piece_details(layout_id)? else {
            return Ok(BorderOutcome::NoLayout);
        };
        let geometries: Vec<Vec<Coord>> =
            details.iter().map(|d| d.piece.geometry.clone()).collect();
        let graph = StreetGraph::new(&geometries);
        let plan = plan_border(&graph, vertices, true);
        let polygon: Vec<Coord> = plan
            .ring
            .iter()
            .map(|&[lon, lat]| Coord { lon, lat })
            .collect();
        if vertices.len() < 3 || !is_valid_polygon(&polygon) {
            return Ok(BorderOutcome::Invalid);
        }
        let others = self.areas(layout_id)?;
        let other_rings: Vec<(i64, &[Coord])> = others
            .iter()
            .map(|a| (a.id, a.polygon.as_slice()))
            .collect();
        // Decided before the polygon takes over the pieces inside it.
        let halves: Vec<(usize, Halves)> = plan
            .border_pieces()
            .iter()
            .filter_map(|r| {
                let d = &details[r.piece];
                // The new area's id is not known yet: 0 stands for it.
                match border_assignment(&d.piece.geometry, d.assignment, 0, &polygon, &other_rings)?
                {
                    PieceAssignment::Halves { left, right } => {
                        Some((r.piece, [(Side::Left, left), (Side::Right, right)]))
                    }
                    _ => None,
                }
            })
            .collect();
        let piece_ids: Vec<i64> = {
            let mut q = self
                .conn
                .prepare("SELECT id FROM piece WHERE version_id = ?1 ORDER BY osm_way_id, idx")?;
            q.query_map([layout.version_id], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO area (layout_id, name, polygon, border) VALUES (?1, ?2, ?3, ?4)",
            params![
                layout_id,
                name,
                encode_geometry(&polygon)?,
                serde_json::to_string(vertices)?
            ],
        )?;
        let id = tx.last_insert_rowid();
        assign_inside(&tx, &layout, id, &polygon)?;
        for (piece, sides) in halves {
            let sides = sides.map(|(side, area)| (side, area.map(|a| if a == 0 { id } else { a })));
            markings::write_halves(&tx, layout_id, piece_ids[piece], sides)?;
        }
        tx.commit()?;
        Ok(BorderOutcome::Created(Area {
            id,
            layout_id,
            name: name.to_owned(),
            polygon,
            border: Some(vertices.to_vec()),
        }))
    }

    /// Renames an area and redraws its polygon: its pieces are derived again from
    /// the new polygon (individual reassignments of this area are lost).
    /// `None` if the area does not exist in the layout.
    ///
    /// # Errors
    /// On database errors.
    pub fn update_area(
        &mut self,
        layout_id: i64,
        area_id: i64,
        name: &str,
        polygon: &[Coord],
    ) -> Result<Option<Area>, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(None);
        };
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE area SET name = ?3, polygon = ?4, border = NULL WHERE id = ?2 AND layout_id = ?1",
            params![layout_id, area_id, name, encode_geometry(polygon)?],
        )?;
        if n == 0 {
            return Ok(None);
        }
        tx.execute("DELETE FROM piece_area WHERE area_id = ?1", [area_id])?;
        tx.execute("DELETE FROM piece_half WHERE area_id = ?1", [area_id])?;
        assign_inside(&tx, &layout, area_id, polygon)?;
        tx.commit()?;
        Ok(Some(Area {
            id: area_id,
            layout_id,
            name: name.to_owned(),
            polygon: polygon.to_vec(),
            border: None,
        }))
    }

    /// Renames an area and nothing else (its pieces and reassignments stay). `false` if it does
    /// not exist in the layout.
    ///
    /// # Errors
    /// On database errors.
    pub fn rename_area(
        &mut self,
        layout_id: i64,
        area_id: i64,
        name: &str,
    ) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "UPDATE area SET name = ?3 WHERE id = ?2 AND layout_id = ?1",
            params![layout_id, area_id, name],
        )?;
        Ok(n > 0)
    }

    /// Deletes an area; its pieces become unassigned. `false` if it does not exist in the layout.
    ///
    /// # Errors
    /// On database errors.
    pub fn delete_area(&mut self, layout_id: i64, area_id: i64) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "DELETE FROM area WHERE id = ?1 AND layout_id = ?2",
            params![area_id, layout_id],
        )?;
        Ok(n > 0)
    }

    /// Number of pieces assigned to an area.
    ///
    /// # Errors
    /// On database errors.
    pub fn area_piece_count(&self, area_id: i64) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM piece_area WHERE area_id = ?1",
            [area_id],
            |r| r.get(0),
        )?)
    }

    /// Assigns one piece (e.g. a border piece) to an area of the layout, or to
    /// no area (`None`).
    ///
    /// # Errors
    /// On database errors.
    pub fn set_piece_area(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        index: i64,
        area_id: Option<i64>,
    ) -> Result<AssignOutcome, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(AssignOutcome::PieceNotFound);
        };
        let piece_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM piece WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
                params![layout.version_id, osm_way_id, index],
                |r| r.get(0),
            )
            .optional()?;
        let Some(piece_id) = piece_id else {
            return Ok(AssignOutcome::PieceNotFound);
        };
        match area_id {
            None => {
                self.conn.execute(
                    "DELETE FROM piece_area WHERE layout_id = ?1 AND piece_id = ?2",
                    params![layout_id, piece_id],
                )?;
                markings::clear_halves(&self.conn, layout_id, piece_id)?;
            }
            Some(area_id) => {
                let in_layout: bool = self.conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM area WHERE id = ?1 AND layout_id = ?2)",
                    params![area_id, layout_id],
                    |r| r.get(0),
                )?;
                if !in_layout {
                    return Ok(AssignOutcome::AreaNotInLayout);
                }
                upsert_assignment(&self.conn, layout_id, piece_id, area_id)?;
            }
        }
        Ok(AssignOutcome::Assigned)
    }

    /// Assigns all pieces of one street (the street the way belongs to, see [`Store::street_members`]) to the area, or frees them with `None`. All or
    /// nothing: an unknown way or an area of another layout changes nothing.
    ///
    /// # Errors
    /// On database errors.
    pub fn set_street_area(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        area_id: Option<i64>,
    ) -> Result<AssignOutcome, StoreError> {
        let members = self.street_members(layout_id, osm_way_id, None)?;
        if members.is_empty() {
            return Ok(AssignOutcome::PieceNotFound);
        }
        self.conn.execute_batch("BEGIN")?;
        for m in members {
            match self.set_piece_area(layout_id, m.way, m.index, area_id) {
                Ok(AssignOutcome::Assigned) => {}
                other => {
                    self.conn.execute_batch("ROLLBACK")?;
                    return other;
                }
            }
        }
        self.conn.execute_batch("COMMIT")?;
        Ok(AssignOutcome::Assigned)
    }

    /// The pieces of the layout's version with the area each is assigned to,
    /// ordered like [`Store::pieces`].
    ///
    /// # Errors
    /// On database errors.
    pub fn layout_pieces(
        &self,
        layout_id: i64,
    ) -> Result<Vec<(StoredPiece, Option<i64>)>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT p.osm_way_id, p.street_name, p.idx, p.length_m, p.geometry, a.area_id
             FROM area_layout l
             JOIN piece p ON p.version_id = l.version_id
             LEFT JOIN piece_area a ON a.layout_id = l.id AND a.piece_id = p.id
             WHERE l.id = ?1 ORDER BY p.osm_way_id, p.idx",
        )?;
        let rows = q.query_map([layout_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })?;
        let mut pieces = Vec::new();
        for row in rows {
            let (osm_way_id, street_name, index, length_m, geometry, area) = row?;
            pieces.push((
                NewPiece {
                    osm_way_id,
                    street_name,
                    index,
                    length_m,
                    geometry: decode_geometry(&geometry)?,
                },
                area,
            ));
        }
        Ok(pieces)
    }

    /// The pieces of a version, ordered by street (way id) and position.
    ///
    /// # Errors
    /// On database errors.
    pub fn pieces(&self, version_id: i64) -> Result<Vec<StoredPiece>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT osm_way_id, street_name, idx, length_m, geometry FROM piece
             WHERE version_id = ?1 ORDER BY osm_way_id, idx",
        )?;
        let rows = q.query_map([version_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut pieces = Vec::new();
        for row in rows {
            let (osm_way_id, street_name, index, length_m, geometry) = row?;
            pieces.push(NewPiece {
                osm_way_id,
                street_name,
                index,
                length_m,
                geometry: decode_geometry(&geometry)?,
            });
        }
        Ok(pieces)
    }
}

/// Adds columns that databases created by earlier versions lack.
fn migrate_areas(conn: &Connection) -> rusqlite::Result<()> {
    let has_border = conn
        .prepare("SELECT 1 FROM pragma_table_info('area') WHERE name = 'border'")?
        .exists([])?;
    if !has_border {
        conn.execute_batch("ALTER TABLE area ADD COLUMN border TEXT")?;
    }
    Ok(())
}

fn layout_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AreaLayout> {
    Ok(AreaLayout {
        id: r.get(0)?,
        municipality_id: r.get(1)?,
        version_id: r.get(2)?,
        version_number: r.get(3)?,
        name: r.get(4)?,
    })
}

fn upsert_assignment(
    conn: &Connection,
    layout_id: i64,
    piece_id: i64,
    area_id: i64,
) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO piece_area (layout_id, piece_id, area_id) VALUES (?1, ?2, ?3)
         ON CONFLICT(layout_id, piece_id) DO UPDATE SET area_id = excluded.area_id",
        params![layout_id, piece_id, area_id],
    )?;
    markings::clear_halves(conn, layout_id, piece_id)
}

/// Assigns the pieces of the layout's version inside the polygon to the area.
fn assign_inside(
    tx: &Transaction,
    layout: &AreaLayout,
    area_id: i64,
    polygon: &[Coord],
) -> Result<(), StoreError> {
    let mut q = tx.prepare("SELECT id, geometry FROM piece WHERE version_id = ?1")?;
    let rows = q.query_map([layout.version_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut inside = Vec::new();
    for row in rows {
        let (piece_id, geometry) = row?;
        if domain::piece_in_polygon(&decode_geometry(&geometry)?, polygon) {
            inside.push(piece_id);
        }
    }
    drop(q);
    for piece_id in inside {
        upsert_assignment(tx, layout.id, piece_id, area_id)?;
    }
    Ok(())
}

fn upsert_municipality(tx: &Transaction, m: &MunicipalityRef) -> Result<i64, StoreError> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM municipality WHERE osm_relation_id = ?1",
            [m.osm_relation_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        tx.execute(
            "UPDATE municipality SET name = ?2 WHERE id = ?1",
            params![id, m.name],
        )?;
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO municipality (osm_relation_id, name) VALUES (?1, ?2)",
        params![m.osm_relation_id, m.name],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Geometry is stored as a JSON array of `[lon, lat]`.
fn encode_geometry(geometry: &[Coord]) -> Result<String, serde_json::Error> {
    let pairs: Vec<[f64; 2]> = geometry.iter().map(|c| [c.lon, c.lat]).collect();
    serde_json::to_string(&pairs)
}

fn decode_geometry(text: &str) -> Result<Vec<Coord>, serde_json::Error> {
    let pairs: Vec<[f64; 2]> = serde_json::from_str(text)?;
    Ok(pairs
        .into_iter()
        .map(|[lon, lat]| Coord { lon, lat })
        .collect())
}
