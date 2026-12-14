//! Collections and their participants (PRD FR-7, FR-8, FR-11, NFR-10).
//!
//! A collection copies its own snapshot of the area layout (areas and the
//! assignment of pieces to areas, border halves and street markings), so later changes to the layout or deleting it
//! do not touch the collection. Pieces themselves are immutable street data
//! (ADR 0005) and are referenced. Everything a collection owns carries its id,
//! which keeps parallel collections isolated.

use domain::{Coord, Marking, PieceAssignment, PieceStatus};
use rusqlite::{OptionalExtension, params};

use super::{Store, StoreError, StoredPiece, decode_geometry, encode_geometry};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS collection (
    id INTEGER PRIMARY KEY,
    municipality_id INTEGER NOT NULL REFERENCES municipality(id),
    version_id INTEGER NOT NULL REFERENCES street_data_version(id),
    layout_name TEXT NOT NULL,
    day TEXT NOT NULL,
    token TEXT NOT NULL UNIQUE,
    point_lon REAL NOT NULL,
    point_lat REAL NOT NULL,
    closes_at INTEGER
);
CREATE TABLE IF NOT EXISTS collection_area (
    id INTEGER PRIMARY KEY,
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    name TEXT NOT NULL,
    polygon TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS collection_piece (
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    area_id INTEGER REFERENCES collection_area(id),
    status TEXT NOT NULL DEFAULT 'open',
    status_right TEXT,
    PRIMARY KEY (collection_id, piece_id)
);
CREATE TABLE IF NOT EXISTS collection_piece_half (
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    side TEXT NOT NULL,
    area_id INTEGER NOT NULL REFERENCES collection_area(id),
    PRIMARY KEY (collection_id, piece_id, side)
);
CREATE TABLE IF NOT EXISTS collection_piece_marking (
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    marking TEXT NOT NULL,
    PRIMARY KEY (collection_id, piece_id)
);
CREATE TABLE IF NOT EXISTS participant (
    id INTEGER PRIMARY KEY,
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    nickname TEXT NOT NULL COLLATE NOCASE,
    session TEXT NOT NULL UNIQUE,
    UNIQUE (collection_id, nickname)
);
";

/// A collection: one day, one municipality, one layout snapshot, one collection point.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub municipality_id: i64,
    pub municipality_name: String,
    pub version_id: i64,
    /// Name of the layout when the collection was created.
    pub layout_name: String,
    /// `YYYY-MM-DD`.
    pub day: String,
    /// The secret of the join link.
    pub token: String,
    pub collection_point: Coord,
    /// Closing time the Platform Admin chose (Unix seconds); `None`: end of the day (FR-9).
    pub admin_closes_at: Option<i64>,
}

/// An area of a collection's snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionArea {
    pub id: i64,
    pub name: String,
    pub polygon: Vec<Coord>,
}

/// What a collection's snapshot says about one piece: its assignment to the
/// snapshot areas (`collection_area` ids) and its marking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionPieceDetail {
    pub osm_way_id: i64,
    pub index: i64,
    pub assignment: PieceAssignment,
    pub marking: Option<Marking>,
}

/// A piece with the collection's own state. `status` is the status of the whole piece, or of
/// its left half; `right_status` is the right half's when it differs (`None`: the same).
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionPiece {
    pub piece: StoredPiece,
    pub area_id: Option<i64>,
    pub status: PieceStatus,
    pub right_status: Option<PieceStatus>,
    pub assignment: PieceAssignment,
    pub marking: Option<Marking>,
}

/// A participant of a collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    pub id: i64,
    pub nickname: String,
}

/// Result of [`Store::create_collection`].
#[derive(Debug, Clone, PartialEq)]
pub enum CreateOutcome {
    Created(Collection),
    LayoutNotFound,
    /// No collection point given and the layout's street data has no pieces to derive one from.
    NoCollectionPoint,
}

/// Result of [`Store::join_collection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinOutcome {
    Joined(Participant),
    NicknameTaken,
}

const COLLECTION_COLUMNS: &str = "c.id, c.municipality_id, m.name, c.version_id, c.layout_name,
    c.day, c.token, c.point_lon, c.point_lat, c.closes_at";

fn collection_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Collection> {
    Ok(Collection {
        id: r.get(0)?,
        municipality_id: r.get(1)?,
        municipality_name: r.get(2)?,
        version_id: r.get(3)?,
        layout_name: r.get(4)?,
        day: r.get(5)?,
        token: r.get(6)?,
        collection_point: Coord {
            lon: r.get(7)?,
            lat: r.get(8)?,
        },
        admin_closes_at: r.get(9)?,
    })
}

/// Adds columns that databases created by earlier versions lack.
pub(super) fn migrate(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let has_closes_at = conn
        .prepare("SELECT 1 FROM pragma_table_info('collection') WHERE name = 'closes_at'")?
        .exists([])?;
    if !has_closes_at {
        conn.execute_batch("ALTER TABLE collection ADD COLUMN closes_at INTEGER")?;
    }
    let has_status_right = conn
        .prepare("SELECT 1 FROM pragma_table_info('collection_piece') WHERE name = 'status_right'")?
        .exists([])?;
    if !has_status_right {
        conn.execute_batch("ALTER TABLE collection_piece ADD COLUMN status_right TEXT")?;
    }
    Ok(())
}

/// The middle of the bounding box of all points.
fn center(pieces: &[StoredPiece]) -> Option<Coord> {
    let mut points = pieces.iter().flat_map(|p| p.geometry.iter());
    let first = points.next()?;
    let (mut min, mut max) = (*first, *first);
    for c in points {
        min = Coord {
            lon: min.lon.min(c.lon),
            lat: min.lat.min(c.lat),
        };
        max = Coord {
            lon: max.lon.max(c.lon),
            lat: max.lat.max(c.lat),
        };
    }
    Some(Coord {
        lon: f64::midpoint(min.lon, max.lon),
        lat: f64::midpoint(min.lat, max.lat),
    })
}

impl Store {
    /// The collection point used when none is given: the middle of the street data of a version.
    ///
    /// # Errors
    /// On database errors.
    pub fn default_collection_point(&self, version_id: i64) -> Result<Option<Coord>, StoreError> {
        Ok(center(&self.pieces(version_id)?))
    }

    /// Creates a collection from a layout: copies the layout's areas and the
    /// assignment of its pieces. `token` is the secret of the join link. Without
    /// `collection_point` the middle of the layout's street data is used.
    ///
    /// # Errors
    /// On database errors; then nothing is stored.
    pub fn create_collection(
        &mut self,
        layout_id: i64,
        day: &str,
        collection_point: Option<Coord>,
        token: &str,
    ) -> Result<CreateOutcome, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(CreateOutcome::LayoutNotFound);
        };
        let point = match collection_point {
            Some(p) => p,
            None => match center(&self.pieces(layout.version_id)?) {
                Some(p) => p,
                None => return Ok(CreateOutcome::NoCollectionPoint),
            },
        };
        let areas = self.areas(layout_id)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO collection (municipality_id, version_id, layout_name, day, token, point_lon, point_lat)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                layout.municipality_id,
                layout.version_id,
                layout.name,
                day,
                token,
                point.lon,
                point.lat
            ],
        )?;
        let id = tx.last_insert_rowid();
        let mut copied = std::collections::HashMap::new();
        for area in &areas {
            tx.execute(
                "INSERT INTO collection_area (collection_id, name, polygon) VALUES (?1, ?2, ?3)",
                params![id, area.name, encode_geometry(&area.polygon)?],
            )?;
            copied.insert(area.id, tx.last_insert_rowid());
        }
        {
            let mut q = tx.prepare(
                "SELECT p.id, a.area_id FROM piece p
                 LEFT JOIN piece_area a ON a.piece_id = p.id AND a.layout_id = ?2
                 WHERE p.version_id = ?1",
            )?;
            let rows = q
                .query_map(params![layout.version_id, layout_id], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut insert = tx.prepare(
                "INSERT INTO collection_piece (collection_id, piece_id, area_id) VALUES (?1, ?2, ?3)",
            )?;
            for (piece_id, area) in rows {
                let area = area.and_then(|a| copied.get(&a).copied());
                insert.execute(params![id, piece_id, area])?;
            }
        }
        copy_halves_and_markings(&tx, layout_id, id, &copied)?;
        tx.commit()?;
        Ok(self
            .collection(id)?
            .map_or(CreateOutcome::LayoutNotFound, CreateOutcome::Created))
    }

    /// The snapshot's assignment and marking of every piece (halves refer to
    /// `collection_area` ids), ordered by street and position.
    ///
    /// # Errors
    /// On database errors.
    pub fn collection_piece_details(
        &self,
        collection_id: i64,
    ) -> Result<Vec<CollectionPieceDetail>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT p.osm_way_id, p.idx, cp.area_id, hl.area_id, hr.area_id, m.marking
             FROM collection_piece cp
             JOIN piece p ON p.id = cp.piece_id
             LEFT JOIN collection_piece_half hl ON hl.collection_id = cp.collection_id
                    AND hl.piece_id = cp.piece_id AND hl.side = 'left'
             LEFT JOIN collection_piece_half hr ON hr.collection_id = cp.collection_id
                    AND hr.piece_id = cp.piece_id AND hr.side = 'right'
             LEFT JOIN collection_piece_marking m ON m.collection_id = cp.collection_id
                    AND m.piece_id = cp.piece_id
             WHERE cp.collection_id = ?1 ORDER BY p.osm_way_id, p.idx",
        )?;
        let rows = q.query_map([collection_id], |r| {
            let (left, right) = (r.get::<_, Option<i64>>(3)?, r.get::<_, Option<i64>>(4)?);
            let whole: Option<i64> = r.get(2)?;
            let assignment = if left.is_some() || right.is_some() {
                PieceAssignment::Halves { left, right }
            } else {
                whole.map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
            };
            Ok(CollectionPieceDetail {
                osm_way_id: r.get(0)?,
                index: r.get(1)?,
                assignment,
                marking: r
                    .get::<_, Option<String>>(5)?
                    .as_deref()
                    .and_then(Marking::parse),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The collection with this id.
    ///
    /// # Errors
    /// On database errors.
    pub fn collection(&self, id: i64) -> Result<Option<Collection>, StoreError> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLLECTION_COLUMNS} FROM collection c
                     JOIN municipality m ON m.id = c.municipality_id WHERE c.id = ?1"
                ),
                [id],
                collection_row,
            )
            .optional()?)
    }

    /// The collection behind a join link token.
    ///
    /// # Errors
    /// On database errors.
    pub fn collection_by_token(&self, token: &str) -> Result<Option<Collection>, StoreError> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLLECTION_COLUMNS} FROM collection c
                     JOIN municipality m ON m.id = c.municipality_id WHERE c.token = ?1"
                ),
                [token],
                collection_row,
            )
            .optional()?)
    }

    /// All collections, newest day first.
    ///
    /// # Errors
    /// On database errors.
    pub fn collections(&self) -> Result<Vec<Collection>, StoreError> {
        let mut q = self.conn.prepare(&format!(
            "SELECT {COLLECTION_COLUMNS} FROM collection c
             JOIN municipality m ON m.id = c.municipality_id ORDER BY c.day DESC, c.id DESC"
        ))?;
        let rows = q.query_map([], collection_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The areas of the collection's snapshot, in layout order.
    ///
    /// # Errors
    /// On database errors.
    pub fn collection_areas(&self, collection_id: i64) -> Result<Vec<CollectionArea>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT id, name, polygon FROM collection_area WHERE collection_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([collection_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        let mut areas = Vec::new();
        for row in rows {
            let (id, name, polygon) = row?;
            areas.push(CollectionArea {
                id,
                name,
                polygon: decode_geometry(&polygon)?,
            });
        }
        Ok(areas)
    }

    /// The pieces of the collection with the collection's own status, snapshot
    /// assignment and marking, ordered by street and position.
    ///
    /// # Errors
    /// On database errors.
    pub fn collection_pieces(
        &self,
        collection_id: i64,
    ) -> Result<Vec<CollectionPiece>, StoreError> {
        let details: std::collections::HashMap<(i64, i64), CollectionPieceDetail> = self
            .collection_piece_details(collection_id)?
            .into_iter()
            .map(|d| ((d.osm_way_id, d.index), d))
            .collect();
        let mut q = self.conn.prepare(
            "SELECT p.osm_way_id, p.street_name, p.idx, p.length_m, p.geometry, cp.area_id,
                    cp.status, cp.status_right
             FROM collection_piece cp JOIN piece p ON p.id = cp.piece_id
             WHERE cp.collection_id = ?1 ORDER BY p.osm_way_id, p.idx",
        )?;
        let rows = q.query_map([collection_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        let mut pieces = Vec::new();
        for row in rows {
            let (osm_way_id, street_name, index, length_m, geometry, area_id, status, right) = row?;
            let detail = details.get(&(osm_way_id, index));
            pieces.push(CollectionPiece {
                piece: StoredPiece {
                    osm_way_id,
                    street_name,
                    index,
                    length_m,
                    geometry: decode_geometry(&geometry)?,
                },
                area_id,
                status: PieceStatus::parse(&status).unwrap_or(PieceStatus::Open),
                right_status: right.as_deref().and_then(PieceStatus::parse),
                assignment: detail.map_or(PieceAssignment::Unassigned, |d| d.assignment),
                marking: detail.and_then(|d| d.marking),
            });
        }
        Ok(pieces)
    }

    /// Adds a participant with a fresh `session` secret; nicknames are unique per
    /// collection, ignoring case.
    ///
    /// # Errors
    /// On database errors.
    pub fn join_collection(
        &mut self,
        collection_id: i64,
        nickname: &str,
        session: &str,
    ) -> Result<JoinOutcome, StoreError> {
        let taken: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM participant WHERE collection_id = ?1 AND nickname = ?2)",
            params![collection_id, nickname],
            |r| r.get(0),
        )?;
        if taken {
            return Ok(JoinOutcome::NicknameTaken);
        }
        self.conn.execute(
            "INSERT INTO participant (collection_id, nickname, session) VALUES (?1, ?2, ?3)",
            params![collection_id, nickname, session],
        )?;
        Ok(JoinOutcome::Joined(Participant {
            id: self.conn.last_insert_rowid(),
            nickname: nickname.to_owned(),
        }))
    }

    /// The participant of this collection with this session secret.
    ///
    /// # Errors
    /// On database errors.
    pub fn participant_by_session(
        &self,
        collection_id: i64,
        session: &str,
    ) -> Result<Option<Participant>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, nickname FROM participant WHERE collection_id = ?1 AND session = ?2",
                params![collection_id, session],
                |r| {
                    Ok(Participant {
                        id: r.get(0)?,
                        nickname: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    /// The participants of a collection in join order.
    ///
    /// # Errors
    /// On database errors.
    pub fn participants(&self, collection_id: i64) -> Result<Vec<Participant>, StoreError> {
        let mut q = self
            .conn
            .prepare("SELECT id, nickname FROM participant WHERE collection_id = ?1 ORDER BY id")?;
        let rows = q.query_map([collection_id], |r| {
            Ok(Participant {
                id: r.get(0)?,
                nickname: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// Copies the layout's border halves and markings; halves point to the copied areas.
fn copy_halves_and_markings(
    tx: &rusqlite::Transaction<'_>,
    layout_id: i64,
    collection_id: i64,
    copied: &std::collections::HashMap<i64, i64>,
) -> Result<(), StoreError> {
    let halves = {
        let mut q =
            tx.prepare("SELECT piece_id, side, area_id FROM piece_half WHERE layout_id = ?1")?;
        q.query_map([layout_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };
    for (piece_id, side, area) in halves {
        if let Some(area) = copied.get(&area) {
            tx.execute(
                "INSERT INTO collection_piece_half (collection_id, piece_id, side, area_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![collection_id, piece_id, side, area],
            )?;
        }
    }
    tx.execute(
        "INSERT INTO collection_piece_marking (collection_id, piece_id, marking)
         SELECT ?2, piece_id, marking FROM piece_marking WHERE layout_id = ?1",
        params![layout_id, collection_id],
    )?;
    Ok(())
}
