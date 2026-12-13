//! The operation log of a collection (ADR 0003). The sequence number is assigned
//! here, per collection, in the order operations are appended: that is the
//! fixed order the server distributes.

use domain::oplog::{
    LogEntry, Operation, OperationKind, Outcome, PieceTarget, Rejection, State, StatusChange,
};
use domain::{PieceAssignment, Side};
use rusqlite::{OptionalExtension, params};

use super::{Store, StoreError};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS operation (
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    seq INTEGER NOT NULL,
    op_id TEXT NOT NULL,
    participant_id INTEGER NOT NULL REFERENCES participant(id),
    kind TEXT NOT NULL,
    PRIMARY KEY (collection_id, seq),
    UNIQUE (collection_id, op_id)
);
";

/// Adds columns that databases created by earlier versions lack.
pub(super) fn migrate(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let has_time = conn
        .prepare("SELECT 1 FROM pragma_table_info('operation') WHERE name = 'created_at'")?
        .exists([])?;
    if !has_time {
        conn.execute_batch("ALTER TABLE operation ADD COLUMN created_at INTEGER")?;
    }
    Ok(())
}

/// What [`Store::append_operation`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppendOutcome {
    /// Put at the end of the log.
    Appended(LogEntry),
    /// The id is in the log already (at this sequence number); nothing changed.
    Duplicate(u64),
    /// Breaks a rule; not logged.
    Rejected(Rejection),
}

impl Store {
    /// Validates the operation against the current state and, if it applies,
    /// appends it to the collection's log. Sending an id again is harmless.
    ///
    /// # Errors
    /// On database errors.
    pub fn append_operation(
        &mut self,
        collection_id: i64,
        operation: &Operation,
    ) -> Result<AppendOutcome, StoreError> {
        let tx = self.conn.transaction()?;
        let seen: Option<i64> = tx
            .query_row(
                "SELECT seq FROM operation WHERE collection_id = ?1 AND op_id = ?2",
                params![collection_id, operation.id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(seq) = seen {
            return Ok(AppendOutcome::Duplicate(u64::try_from(seq).unwrap_or(0)));
        }
        if let OperationKind::ClaimArea { area_id } | OperationKind::MarkArea { area_id, .. } =
            &operation.kind
        {
            let known: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM collection_area WHERE collection_id = ?1 AND id = ?2)",
                params![collection_id, area_id],
                |r| r.get(0),
            )?;
            if !known {
                return Ok(AppendOutcome::Rejected(Rejection::UnknownArea));
            }
        }
        let (pieces, area) = match &operation.kind {
            OperationKind::MarkCollected { pieces } | OperationKind::MarkControlled { pieces } => {
                (Some(pieces), None)
            }
            OperationKind::MarkArea { area_id, pieces } => (Some(pieces), Some(*area_id)),
            _ => (None, None),
        };
        if let Some(pieces) = pieces
            && let Some(rejection) = check_pieces(&tx, collection_id, pieces, area)?
        {
            return Ok(AppendOutcome::Rejected(rejection));
        }
        let log = read_log(&tx, collection_id, 0)?;
        let mut state = State::from_log(&log);
        match state.apply(operation) {
            Outcome::Rejected(r) => return Ok(AppendOutcome::Rejected(r)),
            Outcome::Duplicate => return Ok(AppendOutcome::Duplicate(0)),
            Outcome::Applied => {}
        }
        // The state derived from the log is the truth; the piece table is its materialized
        // form, written in the same transaction so progress can be read without replaying.
        for change in state.changes_of(&operation.id) {
            write_change(&tx, collection_id, change)?;
        }
        let seq = log.last().map_or(1, |e| e.seq + 1);
        let kind = serde_json::to_string(&operation.kind)?;
        tx.execute(
            "INSERT INTO operation (collection_id, seq, op_id, participant_id, kind, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                collection_id,
                i64::try_from(seq).unwrap_or(i64::MAX),
                operation.id,
                operation.author,
                kind,
                self.clock.now()
            ],
        )?;
        tx.commit()?;
        Ok(AppendOutcome::Appended(LogEntry {
            seq,
            operation: operation.clone(),
        }))
    }

    /// The log entries after sequence number `after` (0 for all), in order.
    ///
    /// # Errors
    /// On database errors.
    pub fn operations(&self, collection_id: i64, after: u64) -> Result<Vec<LogEntry>, StoreError> {
        read_log(&self.conn, collection_id, after)
    }
}

/// Every piece must belong to the collection; a half only on a piece that has halves. With
/// `area` (Mark Area) every piece or half must also belong to that area in the collection's
/// snapshot assignment.
fn check_pieces(
    tx: &rusqlite::Transaction<'_>,
    collection_id: i64,
    pieces: &[PieceTarget],
    area: Option<i64>,
) -> Result<Option<Rejection>, StoreError> {
    let mut q = tx.prepare_cached(
        "SELECT cp.area_id,
                (SELECT h.area_id FROM collection_piece_half h
                 WHERE h.collection_id = cp.collection_id AND h.piece_id = cp.piece_id AND h.side = 'left'),
                (SELECT h.area_id FROM collection_piece_half h
                 WHERE h.collection_id = cp.collection_id AND h.piece_id = cp.piece_id AND h.side = 'right'),
                EXISTS (SELECT 1 FROM collection_piece_half h
                        WHERE h.collection_id = cp.collection_id AND h.piece_id = cp.piece_id)
         FROM collection_piece cp JOIN piece p ON p.id = cp.piece_id
         WHERE cp.collection_id = ?1 AND p.osm_way_id = ?2 AND p.idx = ?3",
    )?;
    for target in pieces {
        let found = q
            .query_row(params![collection_id, target.way, target.index], |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })
            .optional()?;
        let Some((whole, left, right, has_halves)) = found else {
            return Ok(Some(Rejection::UnknownPiece));
        };
        if !has_halves && target.side.is_some() {
            return Ok(Some(Rejection::InvalidHalf));
        }
        if let Some(area_id) = area {
            let assignment = if left.is_some() || right.is_some() {
                PieceAssignment::Halves { left, right }
            } else {
                whole.map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
            };
            if !assignment.contains_only(area_id, target.side) {
                return Ok(Some(Rejection::PieceNotInArea));
            }
        }
    }
    Ok(None)
}

/// Writes one status change into the collection's piece row.
fn write_change(
    tx: &rusqlite::Transaction<'_>,
    collection_id: i64,
    change: &StatusChange,
) -> Result<(), StoreError> {
    let after = change.after.as_str();
    // The left half shares the column `status` with the whole piece; `status_right` is
    // empty while both halves are the same, so it is filled before `status` changes.
    let set = match change.side {
        None => "status = ?4, status_right = NULL",
        Some(Side::Left) => "status_right = COALESCE(status_right, status), status = ?4",
        Some(Side::Right) => "status_right = ?4",
    };
    tx.execute(
        &format!(
            "UPDATE collection_piece SET {set}
             WHERE collection_id = ?1 AND piece_id =
                   (SELECT id FROM piece WHERE osm_way_id = ?2 AND idx = ?3
                    AND version_id = (SELECT version_id FROM collection WHERE id = ?1))"
        ),
        params![collection_id, change.way, change.index, after],
    )?;
    Ok(())
}

fn read_log(
    conn: &rusqlite::Connection,
    collection_id: i64,
    after: u64,
) -> Result<Vec<LogEntry>, StoreError> {
    let mut q = conn.prepare(
        "SELECT seq, op_id, participant_id, kind FROM operation
         WHERE collection_id = ?1 AND seq > ?2 ORDER BY seq",
    )?;
    let rows = q.query_map(
        params![collection_id, i64::try_from(after).unwrap_or(i64::MAX)],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    let mut entries = Vec::new();
    for row in rows {
        let (seq, id, author, kind) = row?;
        let seq = u64::try_from(seq).unwrap_or(0);
        let kind: OperationKind = serde_json::from_str(&kind)?;
        entries.push(LogEntry {
            seq,
            operation: Operation { id, author, kind },
        });
    }
    Ok(entries)
}
