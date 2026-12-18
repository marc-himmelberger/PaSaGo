//! Border halves and street markings of an area layout (PRD FR-4, FR-5).
//!
//! Both belong to the layout, not to the municipality: a second layout of the
//! same street data version has its own halves and markings.

use domain::street::{StreetMember, StreetPiece, street_of};
use domain::{Marking, PieceAssignment, PieceStatus, Side};
use rusqlite::{OptionalExtension, params};

use super::{NewPiece, Store, StoreError, StoredPiece, decode_geometry};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS piece_half (
    layout_id INTEGER NOT NULL REFERENCES area_layout(id) ON DELETE CASCADE,
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    side TEXT NOT NULL,
    area_id INTEGER NOT NULL REFERENCES area(id) ON DELETE CASCADE,
    PRIMARY KEY (layout_id, piece_id, side)
);
CREATE TABLE IF NOT EXISTS piece_marking (
    layout_id INTEGER NOT NULL REFERENCES area_layout(id) ON DELETE CASCADE,
    piece_id INTEGER NOT NULL REFERENCES piece(id),
    marking TEXT NOT NULL,
    PRIMARY KEY (layout_id, piece_id)
);
";

/// A piece of a layout's version with everything the layout says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutPiece {
    pub piece: StoredPiece,
    pub status: PieceStatus,
    pub marking: Option<Marking>,
    pub assignment: PieceAssignment,
}

/// Result of a change to a single piece or street of a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOutcome {
    Done,
    /// The layout or the piece (street) does not exist.
    NotFound,
    /// A given area does not exist in this layout.
    AreaNotInLayout,
}

impl Store {
    /// The pieces of the layout's version with status, marking and area
    /// assignment in this layout, ordered like [`Store::pieces`]. `None` if the
    /// layout does not exist.
    ///
    /// # Errors
    /// On database errors.
    pub fn layout_piece_details(
        &self,
        layout_id: i64,
    ) -> Result<Option<Vec<LayoutPiece>>, StoreError> {
        if self.layout(layout_id)?.is_none() {
            return Ok(None);
        }
        let mut q = self.conn.prepare(
            "SELECT p.osm_way_id, p.street_name, p.idx, p.length_m, p.geometry, s.status,
                    m.marking, a.area_id, hl.area_id, hr.area_id
             FROM area_layout l
             JOIN piece p ON p.version_id = l.version_id
             LEFT JOIN piece_status s ON s.piece_id = p.id
             LEFT JOIN piece_marking m ON m.layout_id = l.id AND m.piece_id = p.id
             LEFT JOIN piece_area a ON a.layout_id = l.id AND a.piece_id = p.id
             LEFT JOIN piece_half hl
                    ON hl.layout_id = l.id AND hl.piece_id = p.id AND hl.side = 'left'
             LEFT JOIN piece_half hr
                    ON hr.layout_id = l.id AND hr.piece_id = p.id AND hr.side = 'right'
             WHERE l.id = ?1 ORDER BY p.osm_way_id, p.idx",
        )?;
        let rows = q.query_map([layout_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, Option<i64>>(9)?,
            ))
        })?;
        let mut pieces = Vec::new();
        for row in rows {
            let (
                osm_way_id,
                street_name,
                index,
                length_m,
                geometry,
                status,
                marking,
                whole,
                left,
                right,
            ) = row?;
            let assignment = if left.is_some() || right.is_some() {
                PieceAssignment::Halves { left, right }
            } else {
                whole.map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
            };
            pieces.push(LayoutPiece {
                piece: NewPiece {
                    osm_way_id,
                    street_name,
                    index,
                    length_m,
                    geometry: decode_geometry(&geometry)?,
                },
                status: status
                    .as_deref()
                    .and_then(PieceStatus::parse)
                    .unwrap_or(PieceStatus::Open),
                marking: marking.as_deref().and_then(Marking::parse),
                assignment,
            });
        }
        Ok(Some(pieces))
    }

    /// Assigns the halves of a border piece to areas (or to none). The piece
    /// then no longer belongs to a single area; assigning it as a whole again
    /// ([`Store::set_piece_area`]) undoes this.
    ///
    /// # Errors
    /// On database errors.
    pub fn set_piece_halves(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        index: i64,
        halves: [(Side, Option<i64>); 2],
    ) -> Result<EditOutcome, StoreError> {
        let Some(piece_id) = self.layout_piece_id(layout_id, osm_way_id, index)? else {
            return Ok(EditOutcome::NotFound);
        };
        for (_, area_id) in halves {
            if let Some(area_id) = area_id
                && !self.area_in_layout(layout_id, area_id)?
            {
                return Ok(EditOutcome::AreaNotInLayout);
            }
        }
        let tx = self.conn.transaction()?;
        write_halves(&tx, layout_id, piece_id, halves)?;
        tx.commit()?;
        Ok(EditOutcome::Done)
    }

    /// Marks one piece of the layout (`Some`) or removes its marking (`None`).
    ///
    /// # Errors
    /// On database errors.
    pub fn set_piece_marking(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        index: i64,
        marking: Option<Marking>,
    ) -> Result<EditOutcome, StoreError> {
        let Some(piece_id) = self.layout_piece_id(layout_id, osm_way_id, index)? else {
            return Ok(EditOutcome::NotFound);
        };
        write_marking(&self.conn, layout_id, piece_id, marking)?;
        Ok(EditOutcome::Done)
    }

    /// Marks every piece of a street (way) of the layout's version, or removes
    /// their markings.
    ///
    /// # Errors
    /// On database errors.
    pub fn set_street_marking(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        marking: Option<Marking>,
    ) -> Result<EditOutcome, StoreError> {
        let members = self.street_members(layout_id, osm_way_id, None)?;
        if members.is_empty() {
            return Ok(EditOutcome::NotFound);
        }
        let ids = self.member_piece_ids(layout_id, &members)?;
        let tx = self.conn.transaction()?;
        for (piece_id, _) in ids {
            write_marking(&tx, layout_id, piece_id, marking)?;
        }
        tx.commit()?;
        Ok(EditOutcome::Done)
    }

    /// Assigns the halves of every piece of the street that contains the piece `(osm_way_id,
    /// index)`. `left` and `right` are seen in the direction of that piece; on pieces whose
    /// geometry runs the other way round they swap, so each area gets the same physical side
    /// along the whole street. All or nothing.
    ///
    /// # Errors
    /// On database errors.
    pub fn set_street_halves(
        &mut self,
        layout_id: i64,
        osm_way_id: i64,
        index: i64,
        halves: [(Side, Option<i64>); 2],
    ) -> Result<EditOutcome, StoreError> {
        let members = self.street_members(layout_id, osm_way_id, Some(index))?;
        if members.is_empty() {
            return Ok(EditOutcome::NotFound);
        }
        for (_, area_id) in halves {
            if let Some(area_id) = area_id
                && !self.area_in_layout(layout_id, area_id)?
            {
                return Ok(EditOutcome::AreaNotInLayout);
            }
        }
        let ids = self.member_piece_ids(layout_id, &members)?;
        let tx = self.conn.transaction()?;
        for (piece_id, reversed) in ids {
            let [(s0, a0), (s1, a1)] = halves;
            let here = if reversed {
                [(s0, a1), (s1, a0)]
            } else {
                halves
            };
            write_halves(&tx, layout_id, piece_id, here)?;
        }
        tx.commit()?;
        Ok(EditOutcome::Done)
    }

    /// The pieces of the street (see [`domain::street::street_of`]) that contains the piece
    /// `(osm_way_id, index)` of the layout's version; with `None` the first piece of the way.
    /// Empty if there is no such piece.
    ///
    /// # Errors
    /// On database errors.
    pub fn street_members(
        &self,
        layout_id: i64,
        osm_way_id: i64,
        index: Option<i64>,
    ) -> Result<Vec<StreetMember>, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(Vec::new());
        };
        let stored = self.pieces(layout.version_id)?;
        let pieces: Vec<StreetPiece> = stored
            .iter()
            .map(|p| StreetPiece {
                way: p.osm_way_id,
                index: p.index,
                street_name: p.street_name.as_deref(),
                geometry: &p.geometry,
            })
            .collect();
        let start = index.or_else(|| {
            pieces
                .iter()
                .filter(|p| p.way == osm_way_id)
                .map(|p| p.index)
                .min()
        });
        Ok(start.map_or_else(Vec::new, |i| street_of(&pieces, osm_way_id, i)))
    }

    fn member_piece_ids(
        &self,
        layout_id: i64,
        members: &[StreetMember],
    ) -> Result<Vec<(i64, bool)>, StoreError> {
        let mut ids = Vec::with_capacity(members.len());
        for m in members {
            if let Some(id) = self.layout_piece_id(layout_id, m.way, m.index)? {
                ids.push((id, m.reversed));
            }
        }
        Ok(ids)
    }

    fn layout_piece_id(
        &self,
        layout_id: i64,
        osm_way_id: i64,
        index: i64,
    ) -> Result<Option<i64>, StoreError> {
        let Some(layout) = self.layout(layout_id)? else {
            return Ok(None);
        };
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM piece WHERE version_id = ?1 AND osm_way_id = ?2 AND idx = ?3",
                params![layout.version_id, osm_way_id, index],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn area_in_layout(&self, layout_id: i64, area_id: i64) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM area WHERE id = ?1 AND layout_id = ?2)",
            params![area_id, layout_id],
            |r| r.get(0),
        )?)
    }
}

pub(super) fn write_halves(
    conn: &rusqlite::Connection,
    layout_id: i64,
    piece_id: i64,
    halves: [(Side, Option<i64>); 2],
) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM piece_area WHERE layout_id = ?1 AND piece_id = ?2",
        params![layout_id, piece_id],
    )?;
    clear_halves(conn, layout_id, piece_id)?;
    for (side, area_id) in halves {
        if let Some(area_id) = area_id {
            conn.execute(
                "INSERT INTO piece_half (layout_id, piece_id, side, area_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![layout_id, piece_id, side.as_str(), area_id],
            )?;
        }
    }
    Ok(())
}

fn write_marking(
    conn: &rusqlite::Connection,
    layout_id: i64,
    piece_id: i64,
    marking: Option<Marking>,
) -> Result<(), StoreError> {
    match marking {
        Some(m) => conn.execute(
            "INSERT INTO piece_marking (layout_id, piece_id, marking) VALUES (?1, ?2, ?3)
             ON CONFLICT(layout_id, piece_id) DO UPDATE SET marking = excluded.marking",
            params![layout_id, piece_id, m.as_str()],
        )?,
        None => conn.execute(
            "DELETE FROM piece_marking WHERE layout_id = ?1 AND piece_id = ?2",
            params![layout_id, piece_id],
        )?,
    };
    Ok(())
}

/// Used by whole-piece assignment: a piece assigned as a whole has no halves.
pub(super) fn clear_halves(
    conn: &rusqlite::Connection,
    layout_id: i64,
    piece_id: i64,
) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM piece_half WHERE layout_id = ?1 AND piece_id = ?2",
        params![layout_id, piece_id],
    )?;
    Ok(())
}
