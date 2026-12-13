//! Mark Area (PRD FR-25): what marking a whole area as collected would change, and how much
//! of the area is still open (for the confirmation dialog).
//!
//! The pieces to mark are all Open, relevant (not Excluded) pieces and halves that belong to
//! the area. The open share comes from [`area_progress`], so it is the same figure as the
//! area's progress bar. The result of the operation is the same state as a GPS run over every
//! one of these pieces would leave (no separate state).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::oplog::{HalfStatuses, PieceTarget};
use crate::{
    Coord, PieceAssignment, PieceStatus, Progress, ProgressPiece, Side, area_progress,
    polyline_length_m,
};

/// A piece as the browser sends it (properties of the collection's pieces, `[lon, lat]` points).
#[derive(Debug, Deserialize)]
struct WirePiece {
    way: i64,
    index: i64,
    geometry: Vec<[f64; 2]>,
    status: PieceStatus,
    status_right: Option<PieceStatus>,
    area_id: Option<i64>,
    left_area_id: Option<i64>,
    right_area_id: Option<i64>,
}

/// What Mark Area would do to one area.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AreaPlan {
    /// The remaining Open, relevant pieces and halves of the area.
    pub targets: Vec<PieceTarget>,
    pub open_m: f64,
    pub total_m: f64,
    /// The open share of the area by length, rounded to whole percent; at least 1 while
    /// anything is open and at most 99 unless everything is.
    pub open_percent: u32,
}

fn open_percent(progress: &Progress) -> u32 {
    let total = progress.total_m();
    if total <= 0.0 || progress.open_m <= 0.0 {
        return 0;
    }
    let percent = (progress.open_m / total * 100.0).round();
    let percent = if percent < 1.0 {
        1.0
    } else if percent > 99.0 && progress.collected_m + progress.controlled_m > 0.0 {
        99.0
    } else {
        percent
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = percent as u32;
    whole
}

/// For the browser: [`plan`] for a JSON list of pieces (statuses as loaded), the state's
/// `pieces` object (`"way:index"` to `{left, right}`, which wins over the loaded status) and
/// the area.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn plan_json(
    pieces_json: &str,
    known_json: &str,
    area_id: i64,
) -> Result<String, serde_json::Error> {
    let wire: Vec<WirePiece> = serde_json::from_str(pieces_json)?;
    let known: BTreeMap<String, HalfStatuses> = serde_json::from_str(known_json)?;
    let pieces: Vec<AreaPiece> = wire
        .into_iter()
        .map(|w| {
            let mut status = w.status;
            let mut right = w.status_right.unwrap_or(w.status);
            if status != PieceStatus::Excluded
                && let Some(h) = known.get(&format!("{}:{}", w.way, w.index))
            {
                status = h.left;
                right = h.right;
            }
            let assignment = if w.left_area_id.is_some() || w.right_area_id.is_some() {
                PieceAssignment::Halves {
                    left: w.left_area_id,
                    right: w.right_area_id,
                }
            } else {
                w.area_id
                    .map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
            };
            AreaPiece {
                way: w.way,
                index: w.index,
                geometry: w
                    .geometry
                    .into_iter()
                    .map(|[lon, lat]| Coord { lon, lat })
                    .collect(),
                status,
                right_status: right,
                assignment,
            }
        })
        .collect();
    serde_json::to_string(&plan(&pieces, area_id))
}

/// A piece as Mark Area needs it. `status` is the whole piece or the left half.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaPiece {
    pub way: i64,
    pub index: i64,
    pub geometry: Vec<Coord>,
    pub status: PieceStatus,
    pub right_status: PieceStatus,
    pub assignment: PieceAssignment,
}

/// The plan for marking `area_id` as collected.
#[must_use]
pub fn plan(pieces: &[AreaPiece], area_id: i64) -> AreaPlan {
    let progress_pieces: Vec<ProgressPiece> = pieces
        .iter()
        .map(|p| ProgressPiece {
            length_m: polyline_length_m(&p.geometry),
            status: p.status,
            right_status: Some(p.right_status),
            marking: None,
            assignment: p.assignment,
        })
        .collect();
    let progress = area_progress(&progress_pieces, area_id);
    let mut targets = Vec::new();
    for p in pieces {
        let open = |status: PieceStatus| status == PieceStatus::Open;
        let target = |side| PieceTarget {
            way: p.way,
            index: p.index,
            side,
        };
        match p.assignment {
            PieceAssignment::Whole(a) if a == area_id && open(p.status) => {
                targets.push(target(None));
            }
            PieceAssignment::Halves { left, right } => {
                if left == Some(area_id) && open(p.status) {
                    targets.push(target(Some(Side::Left)));
                }
                if right == Some(area_id) && open(p.right_status) {
                    targets.push(target(Some(Side::Right)));
                }
            }
            _ => {}
        }
    }
    AreaPlan {
        targets,
        open_m: progress.open_m,
        total_m: progress.total_m(),
        open_percent: open_percent(&progress),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece of about 111 m going north from (0, lat).
    fn piece(index: i64, status: PieceStatus, assignment: PieceAssignment) -> AreaPiece {
        let lat = f64::from(i32::try_from(index).unwrap()) * 0.001;
        AreaPiece {
            way: 1,
            index,
            geometry: vec![
                Coord { lon: 0.0, lat },
                Coord {
                    lon: 0.0,
                    lat: lat + 0.001,
                },
            ],
            status,
            right_status: status,
            assignment,
        }
    }

    #[test]
    fn only_open_relevant_pieces_of_the_area_are_targets_and_the_open_share_is_by_length() {
        let a = PieceAssignment::Whole(1);
        let pieces = [
            piece(0, PieceStatus::Open, a),
            piece(1, PieceStatus::Collected, a),
            piece(2, PieceStatus::Controlled, a),
            piece(3, PieceStatus::Excluded, a),
            piece(4, PieceStatus::Open, PieceAssignment::Whole(2)),
            piece(5, PieceStatus::Open, PieceAssignment::Unassigned),
        ];
        let plan = plan(&pieces, 1);
        let ways: Vec<_> = plan.targets.iter().map(|t| (t.index, t.side)).collect();
        assert_eq!(ways, [(0, None)]);
        // One of three relevant pieces of equal length is open.
        assert_eq!(plan.open_percent, 33);
        assert!((plan.total_m - 3.0 * plan.open_m).abs() < 1e-6);
    }

    #[test]
    fn halves_count_and_mark_per_side() {
        let mut border = piece(
            0,
            PieceStatus::Open,
            PieceAssignment::Halves {
                left: Some(1),
                right: Some(2),
            },
        );
        border.right_status = PieceStatus::Collected;
        let other = piece(
            1,
            PieceStatus::Open,
            PieceAssignment::Halves {
                left: Some(2),
                right: Some(1),
            },
        );
        let plan = plan(&[border, other], 1);
        let got: Vec<_> = plan.targets.iter().map(|t| (t.index, t.side)).collect();
        // Left half of piece 0 is open; its right half belongs to area 2. Piece 1: right half.
        assert_eq!(got, [(0, Some(Side::Left)), (1, Some(Side::Right))]);
        assert_eq!(plan.open_percent, 100);
    }

    #[test]
    fn percent_is_never_rounded_to_zero_or_to_one_hundred_while_something_is_done() {
        let a = PieceAssignment::Whole(1);
        let mut pieces: Vec<_> = (0..300)
            .map(|i| piece(i, PieceStatus::Collected, a))
            .collect();
        pieces.push(piece(300, PieceStatus::Open, a));
        assert_eq!(plan(&pieces, 1).open_percent, 1);
        let done = [piece(0, PieceStatus::Collected, a)];
        let p = plan(&done, 1);
        assert_eq!((p.open_percent, p.targets.len()), (0, 0));
    }

    #[test]
    fn the_log_state_wins_over_the_loaded_status_and_marked_pieces_stay_out() {
        let pieces = r#"[
          {"way":1,"index":0,"geometry":[[0,0],[0,0.001]],"status":"open","status_right":"open","area_id":1,"left_area_id":null,"right_area_id":null},
          {"way":1,"index":1,"geometry":[[0,0.001],[0,0.002]],"status":"open","status_right":"open","area_id":1,"left_area_id":null,"right_area_id":null},
          {"way":1,"index":2,"geometry":[[0,0.002],[0,0.003]],"status":"excluded","status_right":"excluded","area_id":1,"left_area_id":null,"right_area_id":null}]"#;
        let known = r#"{"1:0":{"left":"collected","right":"collected"},"1:2":{"left":"collected","right":"collected"}}"#;
        let out: serde_json::Value =
            serde_json::from_str(&plan_json(pieces, known, 1).unwrap()).unwrap();
        assert_eq!(out["targets"], serde_json::json!([{"way":1,"index":1}]));
        assert_eq!(out["open_percent"], 50);
        assert!(plan_json("x", "{}", 1).is_err());
    }
}
