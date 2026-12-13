//! The operation log of a collection (ADR 0003). The sequence number is assigned
//! here, per collection, in the order operations are appended: that is the
//! fixed order the server distributes.

use domain::oplog::{LogEntry, Operation, OperationKind, Outcome, Rejection, State};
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
        if let OperationKind::ClaimArea { area_id } = &operation.kind {
            let known: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM collection_area WHERE collection_id = ?1 AND id = ?2)",
                params![collection_id, area_id],
                |r| r.get(0),
            )?;
            if !known {
                return Ok(AppendOutcome::Rejected(Rejection::UnknownArea));
            }
        }
        let log = read_log(&tx, collection_id, 0)?;
        let mut state = State::from_log(&log);
        match state.apply(operation) {
            Outcome::Rejected(r) => return Ok(AppendOutcome::Rejected(r)),
            Outcome::Duplicate => return Ok(AppendOutcome::Duplicate(0)),
            Outcome::Applied => {}
        }
        let seq = log.last().map_or(1, |e| e.seq + 1);
        let kind = serde_json::to_string(&operation.kind)?;
        tx.execute(
            "INSERT INTO operation (collection_id, seq, op_id, participant_id, kind)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                collection_id,
                i64::try_from(seq).unwrap_or(i64::MAX),
                operation.id,
                operation.author,
                kind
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
