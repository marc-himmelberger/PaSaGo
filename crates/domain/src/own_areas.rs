//! The own-area notice (PRD FR-28): which areas a vehicle collected in, derived from the
//! operation log, so it is the same after a reload and on every device of the vehicle.
//!
//! A vehicle "collected in" an area when a Collect marking (tap, GPS run in Collect mode,
//! Mark Area) by one of its members, at a time they were in the vehicle, changed a piece
//! (or half) that belongs to the area. Markings that were undone do not count. Control
//! markings never count. The notice is informational; it never blocks anything.

use std::collections::{BTreeMap, BTreeSet};

use crate::oplog::{LogEntry, State};
use crate::tap::{SectionPiece, pieces_from_json};

/// The areas each vehicle collected in (vehicle id to area ids), given the collection's
/// pieces with their area assignment.
#[must_use]
pub fn collected_areas(state: &State, pieces: &[SectionPiece]) -> BTreeMap<String, BTreeSet<i64>> {
    let assignment: BTreeMap<(i64, i64), _> = pieces
        .iter()
        .map(|p| ((p.way, p.index), p.assignment))
        .collect();
    let mut result: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
    for (vehicle, operation) in state.collecting_operations() {
        for change in state.changes_of(operation) {
            if let Some(assignment) = assignment.get(&(change.way, change.index)) {
                result
                    .entry(vehicle.to_owned())
                    .or_default()
                    .extend(assignment.areas_of(change.side));
            }
        }
    }
    result
}

/// For the browser: [`collected_areas`] from the operation log (JSON `[LogEntry]`) and the
/// collection's pieces (JSON as for `tap_targets`); returns `{vehicle id: [area id]}`.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn collected_areas_json(
    log_json: &str,
    pieces_json: &str,
) -> Result<String, serde_json::Error> {
    let log: Vec<LogEntry> = serde_json::from_str(log_json)?;
    let pieces = pieces_from_json(pieces_json)?;
    serde_json::to_string(&collected_areas(&State::from_log(&log), &pieces))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oplog::{Operation, OperationKind, PieceTarget, VehicleIcon};
    use crate::{PieceAssignment, Side};

    fn op(id: &str, author: i64, kind: OperationKind) -> Operation {
        Operation {
            id: id.to_owned(),
            author,
            kind,
        }
    }

    fn piece(way: i64, index: i64, assignment: PieceAssignment) -> SectionPiece {
        SectionPiece {
            way,
            index,
            geometry: Vec::new(),
            assignment,
        }
    }

    fn target(way: i64, index: i64, side: Option<Side>) -> PieceTarget {
        PieceTarget { way, index, side }
    }

    fn pieces() -> Vec<SectionPiece> {
        vec![
            piece(1, 0, PieceAssignment::Whole(10)),
            piece(2, 0, PieceAssignment::Whole(20)),
            piece(
                3,
                0,
                PieceAssignment::Halves {
                    left: Some(10),
                    right: Some(20),
                },
            ),
        ]
    }

    /// Anna (1) and Ben (2) share the vehicle "v"; Cleo (3) drives alone in "w".
    fn state() -> State {
        let mut s = State::default();
        for (id, author, kind) in [
            (
                "v",
                1,
                OperationKind::CreateVehicle {
                    team_name: "A".into(),
                    icon: VehicleIcon::Owl,
                },
            ),
            (
                "w",
                3,
                OperationKind::CreateVehicle {
                    team_name: "C".into(),
                    icon: VehicleIcon::Duck,
                },
            ),
            (
                "j",
                2,
                OperationKind::JoinVehicle {
                    vehicle_id: "v".into(),
                },
            ),
        ] {
            s.apply(&op(id, author, kind));
        }
        s
    }

    fn collect(s: &mut State, id: &str, author: i64, targets: Vec<PieceTarget>) {
        s.apply(&op(
            id,
            author,
            OperationKind::MarkCollected { pieces: targets },
        ));
    }

    #[test]
    fn a_vehicle_collected_in_the_areas_of_the_pieces_its_members_changed() {
        let mut s = state();
        collect(&mut s, "m1", 1, vec![target(1, 0, None)]);
        // Ben is in the same vehicle: his marking counts for it.
        collect(&mut s, "m2", 2, vec![target(3, 0, Some(Side::Right))]);
        let areas = collected_areas(&s, &pieces());
        assert_eq!(areas["v"], BTreeSet::from([10, 20]));
        assert!(!areas.contains_key("w"));
    }

    #[test]
    fn a_whole_border_piece_touches_both_areas_a_half_only_its_own() {
        let mut s = state();
        collect(&mut s, "m", 3, vec![target(3, 0, None)]);
        assert_eq!(
            collected_areas(&s, &pieces())["w"],
            BTreeSet::from([10, 20])
        );
        let mut s = state();
        collect(&mut s, "m", 3, vec![target(3, 0, Some(Side::Left))]);
        assert_eq!(collected_areas(&s, &pieces())["w"], BTreeSet::from([10]));
    }

    #[test]
    fn marking_that_changed_nothing_control_and_undone_markings_do_not_count() {
        let mut s = state();
        collect(&mut s, "m1", 1, vec![target(1, 0, None)]);
        // Cleo marks the same piece: it is Collected already, nothing changes for her.
        collect(&mut s, "m2", 3, vec![target(1, 0, None)]);
        s.apply(&op(
            "c",
            3,
            OperationKind::MarkControlled {
                pieces: vec![target(1, 0, None)],
            },
        ));
        assert!(!collected_areas(&s, &pieces()).contains_key("w"));
        s.apply(&op(
            "u",
            1,
            OperationKind::Undo {
                target: "m1".into(),
            },
        ));
        assert!(collected_areas(&s, &pieces()).is_empty());
    }

    #[test]
    fn the_vehicle_counts_at_the_time_of_marking() {
        let mut s = state();
        collect(&mut s, "m", 2, vec![target(2, 0, None)]);
        s.apply(&op("l", 2, OperationKind::LeaveVehicle));
        let areas = collected_areas(&s, &pieces());
        assert_eq!(areas["v"], BTreeSet::from([20]));
    }

    #[test]
    fn it_comes_from_json_like_the_other_bridge_functions() {
        let log = r#"[{"seq":1,"id":"v","author":1,"type":"create_vehicle","team_name":"A","icon":"owl"},
            {"seq":2,"id":"m","author":1,"type":"mark_collected","pieces":[{"way":1,"index":0}]}]"#;
        let pieces = r#"[{"way":1,"index":0,"geometry":[[8.0,47.0],[8.0,47.001]],"area_id":10}]"#;
        assert_eq!(collected_areas_json(log, pieces).unwrap(), r#"{"v":[10]}"#);
    }
}
