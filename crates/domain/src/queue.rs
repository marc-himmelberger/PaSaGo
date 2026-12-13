//! The offline queue (PRD FR-38, FR-39, ADR 0003): what a device could not send
//! yet, in the order it happened. The browser persists it as JSON and sends the
//! entries from the front on reconnection; this module decides what the queue
//! contains (ordering, deduplication, merging, size) and how the pending
//! operations show up in the local view. It does no I/O.
//!
//! Operations are uniquely identified and repeatable (ADR 0003), so an entry may
//! be sent several times, e.g. when the answer got lost: the server applies an id
//! once. Positions are not operations; they carry the time they were recorded so
//! the track keeps its original timing (`position::recorded_at`).

use serde::{Deserialize, Serialize};

use crate::oplog::{NewOperation, State};
use crate::position::Fix;

/// More positions than this are not kept; the oldest are dropped first.
pub const MAX_QUEUED_POSITIONS: usize = 5000;

/// One thing waiting to be sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Pending {
    /// An operation for the operation log, with its fixed id.
    Operation { operation: NewOperation },
    /// A position of this device's vehicle and when the device recorded it (Unix milliseconds).
    Position { fix: Fix, recorded_ms: i64 },
}

/// The offline queue: entries in the order they were made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    entries: Vec<Pending>,
}

impl Queue {
    /// Reads a stored queue; anything that is not a valid queue gives an empty one.
    #[must_use]
    pub fn from_json(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_default()
    }

    /// The queue as JSON, for storing it on the device.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| r#"{"entries":[]}"#.to_owned())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry to send next.
    #[must_use]
    pub fn front(&self) -> Option<&Pending> {
        self.entries.first()
    }

    /// Removes the front entry (it was sent or the server refused it for good).
    pub fn pop_front(&mut self) {
        if !self.entries.is_empty() {
            self.entries.remove(0);
        }
    }

    /// The operations still waiting, in order.
    pub fn operations(&self) -> impl Iterator<Item = &NewOperation> {
        self.entries.iter().filter_map(|e| match e {
            Pending::Operation { operation } => Some(operation),
            Pending::Position { .. } => None,
        })
    }

    /// Adds an operation. An id that is already waiting is not added twice.
    pub fn push_operation(&mut self, operation: NewOperation) {
        if self.operations().any(|o| o.id == operation.id) {
            return;
        }
        self.entries.push(Pending::Operation { operation });
    }

    /// Adds a position. A fix identical to the one queued last (a standing vehicle resends
    /// its fix) only refreshes that entry's time, so the queue does not fill with copies.
    pub fn push_position(&mut self, fix: Fix, recorded_ms: i64) {
        if let Some(Pending::Position {
            fix: last,
            recorded_ms: last_ms,
        }) = self.entries.last_mut()
            && *last == fix
        {
            *last_ms = (*last_ms).max(recorded_ms);
            return;
        }
        self.entries.push(Pending::Position { fix, recorded_ms });
        let is_position = |e: &Pending| matches!(e, Pending::Position { .. });
        if self.entries.iter().filter(|e| is_position(e)).count() > MAX_QUEUED_POSITIONS
            && let Some(oldest) = self.entries.iter().position(is_position)
        {
            self.entries.remove(oldest);
        }
    }

    /// The state as the participant should see it right now: the server's state with the
    /// waiting operations applied on top, as `author`. Operations the server already has
    /// are repeats and change nothing; ones it will reject have no effect here either.
    #[must_use]
    pub fn state_with_pending(&self, confirmed: &State, author: i64) -> State {
        let mut state = confirmed.clone();
        for operation in self.operations() {
            state.apply(&operation.clone().by(author));
        }
        state
    }
}

/// For the browser: the state derived from a JSON log (`[LogEntry]`) with the waiting
/// operations of a stored queue applied on top, as JSON. `last_seq` stays the server's.
///
/// # Errors
/// If the log is not valid JSON of the expected shape.
pub fn state_with_pending_json(
    log_json: &str,
    queue_json: &str,
    author: i64,
) -> Result<String, serde_json::Error> {
    let log: Vec<crate::oplog::LogEntry> = serde_json::from_str(log_json)?;
    let confirmed = State::from_log(&log);
    serde_json::to_string(&Queue::from_json(queue_json).state_with_pending(&confirmed, author))
}

/// Queue operations for the browser bridge: every function takes the stored queue as JSON
/// and returns the new one (the browser keeps no queue logic).
pub mod json {
    use super::{Fix, NewOperation, Queue};

    /// Adds an operation (`{"id", "type", ...}`); a bad operation leaves the queue unchanged.
    #[must_use]
    pub fn push_operation(queue: &str, operation: &str) -> String {
        let mut q = Queue::from_json(queue);
        if let Ok(op) = serde_json::from_str::<NewOperation>(operation) {
            q.push_operation(op);
        }
        q.to_json()
    }

    /// Adds a position (`{"lon", "lat", "accuracy_m"?}`) recorded at `recorded_ms`.
    #[must_use]
    pub fn push_position(queue: &str, fix: &str, recorded_ms: i64) -> String {
        let mut q = Queue::from_json(queue);
        if let Ok(fix) = serde_json::from_str::<Fix>(fix) {
            q.push_position(fix, recorded_ms);
        }
        q.to_json()
    }

    /// The front entry as JSON, or `null` when the queue is empty.
    #[must_use]
    pub fn front(queue: &str) -> String {
        let q = Queue::from_json(queue);
        serde_json::to_string(&q.front().cloned()).unwrap_or_else(|_| "null".into())
    }

    /// The queue without its front entry.
    #[must_use]
    pub fn pop_front(queue: &str) -> String {
        let mut q = Queue::from_json(queue);
        q.pop_front();
        q.to_json()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oplog::{LogEntry, Operation, OperationKind, PieceTarget};

    fn mark(id: &str) -> NewOperation {
        NewOperation {
            id: id.to_owned(),
            kind: OperationKind::MarkCollected {
                pieces: vec![PieceTarget {
                    way: 1,
                    index: 0,
                    side: None,
                }],
            },
        }
    }

    fn fix(lon: f64) -> Fix {
        Fix {
            lon,
            lat: 47.0,
            accuracy_m: None,
        }
    }

    #[test]
    fn entries_keep_the_order_they_were_made_in() {
        let mut q = Queue::default();
        q.push_operation(mark("a"));
        q.push_position(fix(8.0), 1000);
        q.push_operation(mark("b"));
        assert!(matches!(q.front(), Some(Pending::Operation { operation }) if operation.id == "a"));
        q.pop_front();
        assert!(matches!(q.front(), Some(Pending::Position { .. })));
        q.pop_front();
        assert!(matches!(q.front(), Some(Pending::Operation { operation }) if operation.id == "b"));
        q.pop_front();
        assert!(q.is_empty());
        q.pop_front();
    }

    #[test]
    fn an_operation_id_is_queued_once() {
        let mut q = Queue::default();
        q.push_operation(mark("a"));
        q.push_operation(mark("a"));
        assert_eq!(q.operations().count(), 1);
    }

    #[test]
    fn a_standing_vehicle_does_not_fill_the_queue() {
        let mut q = Queue::default();
        q.push_position(fix(8.0), 1000);
        q.push_position(fix(8.0), 5000);
        q.push_position(fix(8.1), 9000);
        let json = q.to_json();
        assert_eq!(json.matches("recorded_ms").count(), 2);
        assert!(json.contains("5000"));
        assert!(!json.contains("1000"));
    }

    #[test]
    fn the_oldest_positions_go_first_when_too_many_pile_up() {
        let mut q = Queue::default();
        q.push_operation(mark("a"));
        for i in 0..=MAX_QUEUED_POSITIONS {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
            q.push_position(fix(8.0 + i as f64 * 1e-5), i as i64);
        }
        assert_eq!(q.operations().count(), 1, "operations are never dropped");
        let json = q.to_json();
        assert_eq!(json.matches("recorded_ms").count(), MAX_QUEUED_POSITIONS);
        assert!(!json.contains("\"recorded_ms\":0}"));
    }

    #[test]
    fn the_queue_survives_storing_and_a_broken_store_is_empty() {
        let mut q = Queue::default();
        q.push_operation(mark("a"));
        q.push_position(fix(8.0), 1000);
        assert_eq!(Queue::from_json(&q.to_json()), q);
        assert!(Queue::from_json("not json").is_empty());
    }

    #[test]
    fn pending_marks_show_locally_and_collected_stays_collected() {
        let mut q = Queue::default();
        q.push_operation(mark("offline"));
        let local = q.state_with_pending(&State::default(), 7);
        assert_eq!(local.pieces.len(), 1, "shown at once, before it is sent");

        // Reconnection: the log has another participant's mark and then ours. Still queued
        // (the answer got lost): applying it again changes nothing (FR-39).
        let log = [("online", 2), ("offline", 7)]
            .iter()
            .zip(1_u64..)
            .map(|((id, author), seq)| LogEntry {
                seq,
                operation: mark(id).by(*author),
            })
            .collect::<Vec<_>>();
        let server = State::from_log(&log);
        assert_eq!(q.state_with_pending(&server, 7), server);
    }

    #[test]
    fn the_state_with_pending_keeps_the_servers_sequence_number() {
        let log = vec![LogEntry {
            seq: 4,
            operation: Operation {
                id: "x".into(),
                author: 1,
                kind: OperationKind::LeaveVehicle,
            },
        }];
        let log_json = serde_json::to_string(&log).unwrap();
        let mut q = Queue::default();
        q.push_operation(mark("m"));
        let out = state_with_pending_json(&log_json, &q.to_json(), 1).unwrap();
        assert!(out.contains("\"last_seq\":4"));
    }

    #[test]
    fn the_json_bridge_round_trips() {
        let mut queue = json::push_operation("", r#"{"id":"a","type":"leave_vehicle"}"#);
        queue = json::push_position(&queue, r#"{"lon":8.0,"lat":47.0}"#, 12);
        queue = json::push_operation(&queue, "garbage");
        assert!(json::front(&queue).contains("leave_vehicle"));
        queue = json::pop_front(&queue);
        assert!(json::front(&queue).contains("recorded_ms"));
        queue = json::pop_front(&queue);
        assert_eq!(json::front(&queue), "null");
    }
}
