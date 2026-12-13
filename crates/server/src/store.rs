//! SQLite persistence behind a narrow interface (ADR 0002).
//!
//! Nothing outside this module sees SQL. A later move to another database
//! only has to replace this module.

use std::path::Path;

use domain::{Coord, PieceStatus};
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
";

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

/// The database.
pub struct Store {
    conn: Connection,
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
        Ok(Self { conn })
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
