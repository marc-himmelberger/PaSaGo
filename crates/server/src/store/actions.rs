//! The Action Log of a collection (PRD FR-36): every operation with nickname and time.

use std::collections::HashMap;

use domain::history::kind_name;
use domain::oplog::State;
use serde::Serialize;

use super::{Store, StoreError};

/// One line of the Action Log.
#[derive(Debug, Clone, Serialize)]
pub struct ActionRow {
    pub seq: u64,
    /// When the server logged it (Unix seconds); `None` for entries from before times were kept.
    pub time: Option<i64>,
    pub nickname: String,
    /// The kind of operation, e.g. `mark_collected`, `undo`.
    #[serde(rename = "type")]
    pub kind: String,
    /// How many pieces it changed.
    pub changed: usize,
}

impl Store {
    /// Every operation of the collection in log order, with nickname and time.
    ///
    /// # Errors
    /// On database errors.
    pub fn action_log(&self, collection_id: i64) -> Result<Vec<ActionRow>, StoreError> {
        let log = self.operations(collection_id, 0)?;
        let state = State::from_log(&log);
        let nicknames = self.participants(collection_id)?;
        let mut query = self
            .conn
            .prepare("SELECT seq, created_at FROM operation WHERE collection_id = ?1")?;
        let times: HashMap<u64, Option<i64>> = query
            .query_map([collection_id], |r| {
                Ok((u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0), r.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        Ok(log
            .iter()
            .map(|e| ActionRow {
                seq: e.seq,
                time: times.get(&e.seq).copied().flatten(),
                nickname: nicknames
                    .iter()
                    .find(|p| p.id == e.operation.author)
                    .map(|p| p.nickname.clone())
                    .unwrap_or_default(),
                kind: kind_name(&e.operation.kind),
                changed: state.changes_of(&e.operation.id).len(),
            })
            .collect())
    }
}
