//! The History of a participant (PRD FR-33): their own actions, newest first, each
//! with what it changed and whether it was undone (FR-34). Derived from the operation
//! log and its [`State`]; nothing is stored separately.
//!
//! **Adding a kind of action** (GPS-marked run, marked range or area): give its
//! [`OperationKind`] an [`ActionKind`] in [`action_kind`] and record its
//! [`StatusChange`]s in `State::changes` under the operation's id (and its author).
//! It then shows up in the History as one entry and can be undone by `Undo`, like
//! marking by tap.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::oplog::{LogEntry, OperationKind, State, StatusChange, UndoInfo};
use crate::{Coord, polyline_length_m};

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
    /// The area a Mark Area action marked (for outlining it on the map).
    pub area_id: Option<i64>,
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
                area_id: match &e.operation.kind {
                    OperationKind::MarkArea { area_id, .. } => Some(*area_id),
                    _ => None,
                },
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

/// A piece as the browser knows it: street name and geometry (`[lon, lat]` points).
#[derive(Debug, Clone, Deserialize)]
pub struct FocusPiece {
    pub way: i64,
    pub index: i64,
    #[serde(default)]
    pub street: Option<String>,
    pub geometry: Vec<[f64; 2]>,
}

/// The part of one street an action touched, for naming and outlining it on the map
/// (the participant sees "Mellingerstrasse, 40 m", never piece numbers).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FocusSection {
    /// The street name, `None` for a street without a name.
    pub street: Option<String>,
    /// Total length of the pieces, in metres.
    pub length_m: f64,
    /// One line per run of neighbouring pieces, as `[lon, lat]` points.
    pub lines: Vec<Vec<[f64; 2]>>,
}

/// The street sections an action changed: pieces of the same street name (or, without a
/// name, of the same way) are one section, neighbouring pieces join into one line, and the
/// sections are listed longest first. Changes to pieces that are not known are left out.
#[must_use]
pub fn focus_sections(changes: &[StatusChange], pieces: &[FocusPiece]) -> Vec<FocusSection> {
    let known: BTreeMap<(i64, i64), &FocusPiece> =
        pieces.iter().map(|p| ((p.way, p.index), p)).collect();
    // Section key: the street name, else the way. Pieces by (way, index) so runs are in order.
    type Group<'a> = BTreeMap<(i64, i64), &'a FocusPiece>;
    let mut groups: BTreeMap<(Option<&str>, i64), Group> = BTreeMap::new();
    for c in changes {
        if let Some(p) = known.get(&(c.way, c.index)) {
            let key = match p.street.as_deref() {
                Some(name) => (Some(name), 0),
                None => (None, p.way),
            };
            groups.entry(key).or_default().insert((p.way, p.index), p);
        }
    }
    let mut sections: Vec<FocusSection> = groups
        .into_iter()
        .map(|((street, _), group)| {
            let mut length_m = 0.0;
            let mut lines: Vec<Vec<[f64; 2]>> = Vec::new();
            let mut previous: Option<(i64, i64)> = None;
            for (&(way, index), piece) in &group {
                let line: Vec<Coord> = piece
                    .geometry
                    .iter()
                    .map(|&[lon, lat]| Coord { lon, lat })
                    .collect();
                length_m += polyline_length_m(&line);
                let next = previous.is_some_and(|(w, i)| w == way && i + 1 == index);
                match lines.last_mut() {
                    Some(last) if next => last.extend(piece.geometry.iter().copied()),
                    _ => lines.push(piece.geometry.clone()),
                }
                previous = Some((way, index));
            }
            FocusSection {
                street: street.map(str::to_owned),
                length_m,
                lines,
            }
        })
        .collect();
    sections.sort_by(|a, b| b.length_m.total_cmp(&a.length_m));
    sections
}

/// For the browser: [`focus_sections`] from JSON `[StatusChange]` and `[FocusPiece]`.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn focus_json(changes_json: &str, pieces_json: &str) -> Result<String, serde_json::Error> {
    let changes: Vec<StatusChange> = serde_json::from_str(changes_json)?;
    let pieces: Vec<FocusPiece> = serde_json::from_str(pieces_json)?;
    serde_json::to_string(&focus_sections(&changes, &pieces))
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
    fn a_redone_entry_is_normal_again_and_stays_in_place() {
        let mut log = log();
        log.push(entry(6, "r", 1, OperationKind::Redo { target: "a".into() }));
        let state = State::from_log(&log);
        let h = history(&log, &state, 1);
        // Still two entries, same order; the undo and the redo are no entries of their own.
        assert_eq!(
            h.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["d", "a"]
        );
        assert_eq!(h[1].undone, None);
        assert_eq!(h[1].changes.len(), 1);
        // Undone again: an undone entry once more.
        log.push(entry(
            7,
            "u2",
            1,
            OperationKind::Undo { target: "a".into() },
        ));
        let state = State::from_log(&log);
        assert_eq!(
            history(&log, &state, 1)[1].undone.as_ref().unwrap().by,
            "u2"
        );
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

    fn change(way: i64, index: i64) -> StatusChange {
        StatusChange {
            way,
            index,
            side: None,
            before: crate::PieceStatus::Open,
            after: crate::PieceStatus::Collected,
        }
    }

    /// A piece of about 10 m going east, starting `index * 10` m from the origin.
    fn piece(way: i64, index: i64, street: Option<&str>) -> FocusPiece {
        let step = 10.0 / 111_320.0; // degrees of longitude at the equator, about 10 m
        FocusPiece {
            way,
            index,
            street: street.map(str::to_owned),
            geometry: vec![
                [step * index as f64, way as f64 * 0.001],
                [step * (index + 1) as f64, way as f64 * 0.001],
            ],
        }
    }

    #[test]
    fn neighbouring_pieces_are_one_named_section_with_its_length() {
        let pieces: Vec<_> = (0..5)
            .map(|i| piece(10, i, Some("Mellingerstrasse")))
            .collect();
        let changes = [change(10, 1), change(10, 2), change(10, 3)];
        let sections = focus_sections(&changes, &pieces);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].street.as_deref(), Some("Mellingerstrasse"));
        assert!((sections[0].length_m - 30.0).abs() < 0.5);
        assert_eq!(sections[0].lines.len(), 1);
        assert_eq!(sections[0].lines[0].len(), 6); // 3 pieces of 2 points, joined
    }

    #[test]
    fn a_gap_makes_two_lines_of_the_same_street() {
        let pieces: Vec<_> = (0..5).map(|i| piece(10, i, Some("Hauptstrasse"))).collect();
        let sections = focus_sections(&[change(10, 0), change(10, 3)], &pieces);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].lines.len(), 2);
    }

    #[test]
    fn two_ways_of_one_street_name_are_one_section_and_streets_are_longest_first() {
        let mut pieces = vec![piece(10, 0, Some("Bahnweg")), piece(11, 0, Some("Bahnweg"))];
        pieces.extend((0..3).map(|i| piece(12, i, Some("Dorfstrasse"))));
        let changes = [
            change(10, 0),
            change(11, 0),
            change(12, 0),
            change(12, 1),
            change(12, 2),
        ];
        let sections = focus_sections(&changes, &pieces);
        let names: Vec<_> = sections.iter().map(|s| s.street.as_deref()).collect();
        assert_eq!(names, [Some("Dorfstrasse"), Some("Bahnweg")]);
        assert!((sections[1].length_m - 20.0).abs() < 0.5);
    }

    #[test]
    fn a_street_without_a_name_stays_per_way_and_unknown_pieces_are_left_out() {
        let pieces = vec![piece(10, 0, None), piece(11, 0, None)];
        let sections = focus_sections(&[change(10, 0), change(11, 0), change(99, 0)], &pieces);
        assert_eq!(sections.len(), 2);
        assert!(sections.iter().all(|s| s.street.is_none()));
    }

    #[test]
    fn the_focus_bridge_returns_json_and_a_mark_area_entry_names_its_area() {
        let pieces = serde_json::to_string(&[serde_json::json!({
            "way": 10, "index": 0, "street": "Bahnweg", "geometry": [[8.0, 47.0], [8.0001, 47.0]]
        })])
        .unwrap();
        let changes = serde_json::to_string(&[change(10, 0)]).unwrap();
        let out: serde_json::Value =
            serde_json::from_str(&focus_json(&changes, &pieces).unwrap()).unwrap();
        assert_eq!(out[0]["street"], "Bahnweg");
        assert!(focus_json("nope", &pieces).is_err());

        let log = vec![entry(
            1,
            "m",
            1,
            OperationKind::MarkArea {
                area_id: 7,
                pieces: vec![PieceTarget {
                    way: 10,
                    index: 0,
                    side: None,
                }],
            },
        )];
        let state = State::from_log(&log);
        assert_eq!(history(&log, &state, 1)[0].area_id, Some(7));
    }

    #[test]
    fn kinds_have_names() {
        assert_eq!(kind_name(&mark(1, 1)), "mark_collected");
        assert_eq!(kind_name(&OperationKind::LeaveVehicle), "leave_vehicle");
    }
}
