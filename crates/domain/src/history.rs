//! The History of a participant (PRD FR-33): their own actions, newest first, each
//! with what it changed and whether it was undone (FR-34). Derived from the operation
//! log and its [`State`]; nothing is stored separately.
//!
//! **Adding a kind of action** (GPS-marked run, marked range or area): give its
//! [`OperationKind`] an [`ActionKind`] in [`action_kind`] and record its
//! [`StatusChange`]s in `State::changes` under the operation's id (and its author).
//! It then shows up in the History as one entry and can be undone by `Undo`, like
//! marking by tap.

use serde::Serialize;

use crate::oplog::{LogEntry, OperationKind, State, StatusChange, UndoInfo};

/// What kind of action a History entry is (the web page picks the German text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Marked pieces as Collected by hand.
    MarkCollected,
    /// Marked a whole area as collected.
    MarkArea,
    /// Marked pieces as Controlled (control run).
    MarkControlled,
}

/// The action kind of an operation kind, or `None` if it is not an undoable action
/// (vehicles, claims, undo itself).
#[must_use]
pub fn action_kind(kind: &OperationKind) -> Option<ActionKind> {
    match kind {
        OperationKind::MarkCollected { .. } => Some(ActionKind::MarkCollected),
        OperationKind::MarkArea { .. } => Some(ActionKind::MarkArea),
        OperationKind::MarkControlled { .. } => Some(ActionKind::MarkControlled),
        _ => None,
    }
}

/// The name of an operation kind as in the JSON (`"mark_collected"`), for the Action Log.
#[must_use]
pub fn kind_name(kind: &OperationKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

/// One entry of the History.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    /// The id of the action's operation (what `Undo` names).
    pub id: String,
    pub seq: u64,
    pub action: ActionKind,
    /// The pieces the action changed (actions that changed nothing are not listed).
    pub changes: Vec<StatusChange>,
    /// Set once the action was undone: how many pieces were reverted and skipped.
    pub undone: Option<UndoInfo>,
}

/// The History of `participant`, newest first. Actions that changed nothing are left out.
#[must_use]
pub fn history(log: &[LogEntry], state: &State, participant: i64) -> Vec<HistoryEntry> {
    log.iter()
        .rev()
        .filter(|e| e.operation.author == participant)
        .filter_map(|e| {
            let action = action_kind(&e.operation.kind)?;
            let changes = state.changes_of(&e.operation.id);
            if changes.is_empty() || state.author_of(&e.operation.id) != Some(participant) {
                return None;
            }
            Some(HistoryEntry {
                id: e.operation.id.clone(),
                seq: e.seq,
                action,
                changes: changes.to_vec(),
                undone: state.undone.get(&e.operation.id).cloned(),
            })
        })
        .collect()
}

/// For the browser: the History as JSON from a JSON log (`[LogEntry]`).
///
/// # Errors
/// If the log is not valid JSON of the expected shape.
pub fn history_json(log_json: &str, participant: i64) -> Result<String, serde_json::Error> {
    let log: Vec<LogEntry> = serde_json::from_str(log_json)?;
    let state = State::from_log(&log);
    serde_json::to_string(&history(&log, &state, participant))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oplog::{Operation, PieceTarget};

    fn entry(seq: u64, id: &str, author: i64, kind: OperationKind) -> LogEntry {
        LogEntry {
            seq,
            operation: Operation {
                id: id.into(),
                author,
                kind,
            },
        }
    }

    fn mark(way: i64, index: i64) -> OperationKind {
        OperationKind::MarkCollected {
            pieces: vec![PieceTarget {
                way,
                index,
                side: None,
            }],
        }
    }

    fn log() -> Vec<LogEntry> {
        vec![
            entry(1, "a", 1, mark(10, 0)),
            entry(2, "b", 2, mark(10, 1)),
            entry(3, "c", 1, mark(10, 0)), // nothing left to change
            entry(4, "d", 1, mark(10, 2)),
            entry(5, "u", 1, OperationKind::Undo { target: "a".into() }),
        ]
    }

    #[test]
    fn a_control_run_is_an_action_of_its_own() {
        let kind = OperationKind::MarkControlled { pieces: vec![] };
        assert_eq!(action_kind(&kind), Some(ActionKind::MarkControlled));
        assert_eq!(kind_name(&kind), "mark_controlled");
    }

    #[test]
    fn lists_only_own_actions_with_effect_newest_first() {
        let log = log();
        let state = State::from_log(&log);
        let ids: Vec<_> = history(&log, &state, 1)
            .iter()
            .map(|e| e.id.clone())
            .collect();
        assert_eq!(ids, ["d", "a"]);
        assert_eq!(history(&log, &state, 2).len(), 1);
        assert!(history(&log, &state, 3).is_empty());
    }

    #[test]
    fn an_undone_action_shows_how_many_pieces_were_reverted_and_skipped() {
        let log = log();
        let state = State::from_log(&log);
        let h = history(&log, &state, 1);
        assert_eq!(h[0].undone, None);
        let undone = h[1].undone.as_ref().unwrap();
        assert_eq!((undone.reverted, undone.skipped), (1, 0));
        assert_eq!(h[1].action, ActionKind::MarkCollected);
    }

    #[test]
    fn a_multi_street_selection_is_one_entry_undone_as_a_whole() {
        let selection = OperationKind::MarkCollected {
            pieces: [(10, 0), (10, 1), (20, 0)]
                .map(|(way, index)| PieceTarget {
                    way,
                    index,
                    side: None,
                })
                .to_vec(),
        };
        let mut log = vec![entry(1, "s", 1, selection)];
        let state = State::from_log(&log);
        let h = history(&log, &state, 1);
        assert_eq!((h.len(), h[0].changes.len()), (1, 3));
        log.push(entry(2, "u", 1, OperationKind::Undo { target: "s".into() }));
        let state = State::from_log(&log);
        let undone = history(&log, &state, 1)[0].undone.clone().unwrap();
        assert_eq!((undone.reverted, undone.skipped), (3, 0));
    }

    #[test]
    fn the_browser_bridge_returns_json() {
        let json = serde_json::to_string(&log()).unwrap();
        let out: serde_json::Value =
            serde_json::from_str(&history_json(&json, 1).unwrap()).unwrap();
        assert_eq!(out[0]["id"], "d");
        assert_eq!(out[0]["action"], "mark_collected");
        assert_eq!(out[1]["undone"]["reverted"], 1);
        assert!(history_json("nope", 1).is_err());
    }

    #[test]
    fn kinds_have_names() {
        assert_eq!(kind_name(&mark(1, 1)), "mark_collected");
        assert_eq!(kind_name(&OperationKind::LeaveVehicle), "leave_vehicle");
    }
}
