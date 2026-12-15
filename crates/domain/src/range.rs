//! Dragging along a street and multi-street selection (PRD FR-23, FR-24).
//!
//! A *range* is what a drag along one street covers: the pieces of the street from the one nearest
//! to the start of the drag to the one nearest to its end, found by position along the street
//! (by length), not by order of the taps. As with a tap, only the part of those pieces that
//! belongs to the *current area* (the start piece's area, or the half it was dragged on) is
//! marked. A *selection* is the union of several taps and ranges that the participant confirms as
//! one action (one operation, one history entry); it needs no logic beyond [`merge_targets`].
//!
//! A *path* drag follows the finger across street changes: every point of the finger path is
//! snapped to the nearest piece within reach, runs on the same way become one range each
//! (see [`path_targets`]), and the ranges are merged. A street is kept while the finger stays near
//! it, so crossing an intersection does not add the cross street.
//!
//! *Both halves* turns every half target into its whole piece, so a border piece is marked on
//! both halves (the browser's "Beide Hälften" switch).

use crate::oplog::PieceTarget;
use crate::tap::{SectionPiece, pieces_from_json, target_in_area};
use crate::{Coord, PieceAssignment, Side};
use serde::Deserialize;

/// Metres per degree of latitude (spherical earth, as the haversine length used elsewhere).
const M_PER_DEGREE: f64 = 111_195.0;

/// Index into `along` (the pieces of one way ordered by index) of the piece nearest to `point`.
fn nearest_piece(along: &[&SectionPiece], point: Coord) -> Option<usize> {
    let kx = point.lat.to_radians().cos() * M_PER_DEGREE;
    let local = |c: Coord| ((c.lon - point.lon) * kx, (c.lat - point.lat) * M_PER_DEGREE);
    let mut best: Option<(usize, f64)> = None;
    let mut consider = |i: usize, d: f64| {
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((i, d));
        }
    };
    for (i, piece) in along.iter().enumerate() {
        if let [only] = piece.geometry[..] {
            let (x, y) = local(only);
            consider(i, x.hypot(y));
        }
        for w in piece.geometry.windows(2) {
            let ((ax, ay), (bx, by)) = (local(w[0]), local(w[1]));
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            // The point is the origin: t is the foot of the perpendicular on a-b, clamped.
            let t = if len2 == 0.0 {
                0.0
            } else {
                (-(ax * dx + ay * dy) / len2).clamp(0.0, 1.0)
            };
            consider(i, (ax + t * dx).hypot(ay + t * dy));
        }
    }
    best.map(|(i, _)| i)
}

/// The pieces (or halves) a drag from `from` to `to` along street `way` marks. `side` is the side
/// of the street the drag was on (picks the half of a border piece). Pieces from the one nearest
/// to `from` to the one nearest to `to` (either direction) are covered; empty if the street is
/// unknown. Without a side on a border piece the drag marks whole pieces, whatever their area.
#[must_use]
pub fn range_targets(
    pieces: &[SectionPiece],
    way: i64,
    from: Coord,
    to: Coord,
    side: Option<Side>,
) -> Vec<PieceTarget> {
    let mut along: Vec<&SectionPiece> = pieces.iter().filter(|p| p.way == way).collect();
    along.sort_by_key(|p| p.index);
    let (Some(a), Some(b)) = (nearest_piece(&along, from), nearest_piece(&along, to)) else {
        return Vec::new();
    };
    let area = match (along[a].assignment, side) {
        (PieceAssignment::Whole(x), _) => Some(Some(x)),
        (PieceAssignment::Unassigned, _) => Some(None),
        (PieceAssignment::Halves { left, .. }, Some(Side::Left)) => Some(left),
        (PieceAssignment::Halves { right, .. }, Some(Side::Right)) => Some(right),
        (PieceAssignment::Halves { .. }, None) => None,
    };
    along[a.min(b)..=a.max(b)]
        .iter()
        .filter_map(|p| match area {
            Some(area) => target_in_area(p, area),
            None => Some(PieceTarget {
                way: p.way,
                index: p.index,
                side: None,
            }),
        })
        .collect()
}

/// A point of a finger path snapped to the nearest street within reach.
struct Snap {
    way: i64,
    point: Coord,
    side: Side,
}

/// Nearest piece of every way to `point`: `(way, distance in m, side of the line)`, nearest first.
fn nearest_per_way(pieces: &[SectionPiece], point: Coord) -> Vec<(i64, f64, Side)> {
    let kx = point.lat.to_radians().cos() * M_PER_DEGREE;
    let local = |c: Coord| ((c.lon - point.lon) * kx, (c.lat - point.lat) * M_PER_DEGREE);
    let mut per_way: Vec<(i64, f64, Side)> = Vec::new();
    for piece in pieces {
        for w in piece.geometry.windows(2) {
            let ((ax, ay), (bx, by)) = (local(w[0]), local(w[1]));
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (-(ax * dx + ay * dy) / len2).clamp(0.0, 1.0)
            };
            let d = (ax + t * dx).hypot(ay + t * dy);
            // Seen from above with north up: the point is right of the direction a to b when the
            // cross product of (b - a) and (point - a) is negative.
            let side = if dx * -ay - dy * -ax <= 0.0 {
                Side::Right
            } else {
                Side::Left
            };
            match per_way.iter_mut().find(|(way, _, _)| *way == piece.way) {
                Some(entry) if d < entry.1 => *entry = (piece.way, d, side),
                Some(_) => {}
                None => per_way.push((piece.way, d, side)),
            }
        }
    }
    per_way.sort_by(|a, b| a.1.total_cmp(&b.1));
    per_way
}

/// The finger stays on its street while that street is at most this share of the reach farther
/// than the nearest one, so an intersection does not switch the street for a moment.
const STICKY_SHARE: f64 = 0.25;

/// The pieces (or halves) a finger path marks: each point of `path` is snapped to the nearest
/// street within `reach_m`, points off every street are ignored, and every run of points on one
/// street is a range of that street (see [`range_targets`]; its area is that of the run's first
/// piece, its half the side the finger was on). The ranges are merged.
#[must_use]
pub fn path_targets(pieces: &[SectionPiece], path: &[Coord], reach_m: f64) -> Vec<PieceTarget> {
    let mut snaps: Vec<Snap> = Vec::new();
    for &point in path {
        let near = nearest_per_way(pieces, point);
        let Some(&(best_way, best_d, best_side)) = near.first() else {
            continue;
        };
        if best_d > reach_m {
            continue;
        }
        let current = snaps.last().map(|s| s.way);
        let (way, side) = match near.iter().find(|(w, ..)| Some(*w) == current) {
            Some(&(w, d, s)) if d <= reach_m && d <= best_d + reach_m * STICKY_SHARE => (w, s),
            _ => (best_way, best_side),
        };
        snaps.push(Snap { way, point, side });
    }
    let mut lists: Vec<Vec<PieceTarget>> = Vec::new();
    let mut i = 0;
    while i < snaps.len() {
        let mut j = i;
        while j + 1 < snaps.len() && snaps[j + 1].way == snaps[i].way {
            j += 1;
        }
        lists.push(range_targets(
            pieces,
            snaps[i].way,
            snaps[i].point,
            snaps[j].point,
            Some(snaps[i].side),
        ));
        i = j + 1;
    }
    merge_targets(lists)
}

#[derive(Debug, Deserialize)]
struct WirePath {
    path: Vec<[f64; 2]>,
    reach_m: f64,
    #[serde(default)]
    both_halves: bool,
}

/// For the browser: [`path_targets`] on a JSON list of pieces and `{"path": [[lon, lat]],
/// "reach_m", "both_halves"?}`.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn path_targets_json(pieces_json: &str, path_json: &str) -> Result<String, serde_json::Error> {
    let pieces = pieces_from_json(pieces_json)?;
    let p: WirePath = serde_json::from_str(path_json)?;
    let path: Vec<Coord> = p
        .path
        .iter()
        .map(|&[lon, lat]| Coord { lon, lat })
        .collect();
    let targets = path_targets(&pieces, &path, p.reach_m);
    let targets = if p.both_halves {
        both_halves(&targets)
    } else {
        targets
    };
    serde_json::to_string(&targets)
}

/// Turns every half target into its whole piece (both halves marked); duplicates collapse.
#[must_use]
pub fn both_halves(targets: &[PieceTarget]) -> Vec<PieceTarget> {
    let whole = targets
        .iter()
        .map(|t| PieceTarget { side: None, ..*t })
        .collect();
    merge_targets([whole])
}

/// The union of several target lists as one list, in first-seen order. A whole piece covers its
/// halves, so a half target of a piece that is also there as a whole is dropped.
#[must_use]
pub fn merge_targets(lists: impl IntoIterator<Item = Vec<PieceTarget>>) -> Vec<PieceTarget> {
    let all: Vec<PieceTarget> = lists.into_iter().flatten().collect();
    let mut merged: Vec<PieceTarget> = Vec::new();
    for t in &all {
        let covered = merged.contains(t)
            || (t.side.is_some()
                && all
                    .iter()
                    .any(|o| o.way == t.way && o.index == t.index && o.side.is_none()));
        if !covered {
            merged.push(*t);
        }
    }
    merged
}

#[derive(Debug, Deserialize)]
struct WireRange {
    way: i64,
    from: [f64; 2],
    to: [f64; 2],
    side: Option<Side>,
    #[serde(default)]
    both_halves: bool,
}

/// For the browser: [`range_targets`] on a JSON list of pieces (as for `tap_targets_json`) and a
/// drag `{"way", "from": [lon, lat], "to": [lon, lat], "side"?, "both_halves"?}`.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn range_targets_json(
    pieces_json: &str,
    range_json: &str,
) -> Result<String, serde_json::Error> {
    let pieces = pieces_from_json(pieces_json)?;
    let r: WireRange = serde_json::from_str(range_json)?;
    let coord = |[lon, lat]: [f64; 2]| Coord { lon, lat };
    let targets = range_targets(&pieces, r.way, coord(r.from), coord(r.to), r.side);
    let targets = if r.both_halves {
        both_halves(&targets)
    } else {
        targets
    };
    serde_json::to_string(&targets)
}

/// For the browser: [`both_halves`] on a JSON list of targets.
///
/// # Errors
/// If the targets are not valid JSON.
pub fn both_halves_json(targets_json: &str) -> Result<String, serde_json::Error> {
    let targets: Vec<PieceTarget> = serde_json::from_str(targets_json)?;
    serde_json::to_string(&both_halves(&targets))
}

/// For the browser: [`merge_targets`] on a JSON list of target lists.
///
/// # Errors
/// If the lists are not valid JSON.
pub fn merge_targets_json(lists_json: &str) -> Result<String, serde_json::Error> {
    let lists: Vec<Vec<PieceTarget>> = serde_json::from_str(lists_json)?;
    serde_json::to_string(&merge_targets(lists))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f64 = 0.0001; // about 11 m of latitude

    fn c(lon: f64, lat: f64) -> Coord {
        Coord { lon, lat }
    }

    fn street(way: i64, lon: f64, count: i64, assignment: PieceAssignment) -> Vec<SectionPiece> {
        (0..count)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let lat = 47.0 + i as f64 * STEP;
                SectionPiece {
                    way,
                    index: i,
                    geometry: vec![c(lon, lat), c(lon, lat + STEP)],
                    assignment,
                }
            })
            .collect()
    }

    fn target(way: i64, index: i64, side: Option<Side>) -> PieceTarget {
        PieceTarget { way, index, side }
    }

    fn ids(t: &[PieceTarget]) -> Vec<(i64, i64, Option<Side>)> {
        t.iter().map(|t| (t.way, t.index, t.side)).collect()
    }

    /// A point on the street at `x` pieces from its start.
    fn at(x: f64) -> Coord {
        c(8.0, 47.0 + x * STEP)
    }

    #[test]
    fn a_drag_marks_the_pieces_from_start_to_end() {
        let pieces = street(1, 8.0, 6, PieceAssignment::Whole(1));
        let t = range_targets(&pieces, 1, at(1.5), at(3.5), None);
        assert_eq!(ids(&t), [(1, 1, None), (1, 2, None), (1, 3, None)]);
    }

    #[test]
    fn a_drag_in_the_other_direction_covers_the_same_range() {
        let pieces = street(1, 8.0, 6, PieceAssignment::Whole(1));
        let t = range_targets(&pieces, 1, at(3.5), at(1.5), None);
        assert_eq!(ids(&t), [(1, 1, None), (1, 2, None), (1, 3, None)]);
    }

    #[test]
    fn a_short_drag_inside_one_piece_marks_that_piece() {
        let pieces = street(1, 8.0, 6, PieceAssignment::Whole(1));
        let t = range_targets(&pieces, 1, at(2.2), at(2.4), None);
        assert_eq!(ids(&t), [(1, 2, None)]);
    }

    #[test]
    fn ends_beyond_the_street_are_clamped_to_its_ends() {
        let pieces = street(1, 8.0, 4, PieceAssignment::Whole(1));
        let t = range_targets(&pieces, 1, at(-3.0), at(1.5), None);
        assert_eq!(ids(&t), [(1, 0, None), (1, 1, None)]);
        let t = range_targets(&pieces, 1, at(2.5), at(40.0), None);
        assert_eq!(ids(&t), [(1, 2, None), (1, 3, None)]);
    }

    #[test]
    fn a_range_stays_on_its_street() {
        let mut pieces = street(1, 8.0, 5, PieceAssignment::Whole(1));
        pieces.extend(street(2, 8.0001, 5, PieceAssignment::Whole(1)));
        let t = range_targets(&pieces, 1, at(0.5), at(4.5), None);
        assert_eq!(t.len(), 5);
        assert!(t.iter().all(|t| t.way == 1));
        assert!(range_targets(&pieces, 9, at(0.5), at(1.5), None).is_empty());
    }

    #[test]
    fn only_the_area_of_the_start_is_marked() {
        let mut pieces = street(1, 8.0, 5, PieceAssignment::Whole(1));
        pieces[2].assignment = PieceAssignment::Whole(2);
        let t = range_targets(&pieces, 1, at(0.5), at(4.5), None);
        assert_eq!(
            ids(&t),
            [(1, 0, None), (1, 1, None), (1, 3, None), (1, 4, None)]
        );
    }

    #[test]
    fn a_drag_on_a_border_street_marks_the_dragged_half() {
        let border = PieceAssignment::Halves {
            left: Some(1),
            right: Some(2),
        };
        let pieces = street(1, 8.0, 3, border);
        let t = range_targets(&pieces, 1, at(0.5), at(2.5), Some(Side::Right));
        assert_eq!(
            ids(&t),
            [
                (1, 0, Some(Side::Right)),
                (1, 1, Some(Side::Right)),
                (1, 2, Some(Side::Right))
            ]
        );
    }

    #[test]
    fn both_halves_mark_whole_pieces_and_collapse_duplicates() {
        let targets = [
            target(1, 0, Some(Side::Left)),
            target(1, 0, Some(Side::Right)),
            target(1, 1, None),
        ];
        assert_eq!(ids(&both_halves(&targets)), [(1, 0, None), (1, 1, None)]);
    }

    #[test]
    fn a_selection_merges_streets_without_duplicates() {
        let a = vec![target(1, 0, None), target(1, 1, Some(Side::Left))];
        let b = vec![target(1, 1, None), target(1, 0, None), target(2, 0, None)];
        assert_eq!(
            ids(&merge_targets([a, b])),
            [(1, 0, None), (1, 1, None), (2, 0, None)]
        );
    }

    #[test]
    fn the_browser_bridge_reads_a_drag_as_json() {
        let json = r#"[{"way":1,"index":0,"geometry":[[8.0,47.0],[8.0,47.0001]],"area_id":3,"left_area_id":null,"right_area_id":null},{"way":1,"index":1,"geometry":[[8.0,47.0001],[8.0,47.0002]],"area_id":3,"left_area_id":null,"right_area_id":null}]"#;
        let drag = r#"{"way":1,"from":[8.0,47.00005],"to":[8.0,47.00015]}"#;
        assert_eq!(
            range_targets_json(json, drag).unwrap(),
            r#"[{"way":1,"index":0},{"way":1,"index":1}]"#
        );
        assert!(range_targets_json("nope", drag).is_err());
        assert_eq!(
            both_halves_json(r#"[{"way":1,"index":0,"side":"left"}]"#).unwrap(),
            r#"[{"way":1,"index":0}]"#
        );
        assert_eq!(
            merge_targets_json(r#"[[{"way":1,"index":0}],[{"way":1,"index":0}]]"#).unwrap(),
            r#"[{"way":1,"index":0}]"#
        );
    }

    /// A second street continuing east from the top of street 1 (way 2, pieces 0..n going east).
    fn l_shape(assignment: PieceAssignment) -> Vec<SectionPiece> {
        let mut pieces = street(1, 8.0, 4, assignment);
        let top = 47.0 + 4.0 * STEP;
        pieces.extend((0..4).map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let lon = 8.0 + i as f64 * 0.00015;
            SectionPiece {
                way: 2,
                index: i,
                geometry: vec![c(lon, top), c(lon + 0.00015, top)],
                assignment,
            }
        }));
        pieces
    }

    #[test]
    fn a_path_across_two_streets_marks_the_pieces_under_it() {
        let pieces = l_shape(PieceAssignment::Whole(1));
        let top = 47.0 + 4.0 * STEP;
        let path = [
            at(1.5),
            at(2.5),
            at(3.5),
            c(8.0, top),
            c(8.0001, top),
            c(8.0004, top),
        ];
        let t = path_targets(&pieces, &path, 15.0);
        assert_eq!(
            ids(&t),
            [
                (1, 1, None),
                (1, 2, None),
                (1, 3, None),
                (2, 0, None),
                (2, 1, None),
                (2, 2, None)
            ]
        );
    }

    #[test]
    fn a_path_ignores_points_off_every_street() {
        let pieces = l_shape(PieceAssignment::Whole(1));
        let path = [c(8.01, 47.01), at(1.5), c(8.01, 47.01), at(2.5)];
        let t = path_targets(&pieces, &path, 15.0);
        assert_eq!(ids(&t), [(1, 1, None), (1, 2, None)]);
        assert!(path_targets(&pieces, &[c(8.01, 47.01)], 15.0).is_empty());
    }

    #[test]
    fn a_path_through_an_intersection_does_not_add_the_cross_street() {
        // Street 1 runs north through the middle of east-west street 2.
        let mut pieces = street(1, 8.0, 6, PieceAssignment::Whole(1));
        let mid = 47.0 + 3.0 * STEP;
        pieces.extend((0..2).map(|i| SectionPiece {
            way: 2,
            index: i,
            geometry: if i == 0 {
                vec![c(7.9997, mid), c(8.0, mid)]
            } else {
                vec![c(8.0, mid), c(8.0003, mid)]
            },
            assignment: PieceAssignment::Whole(1),
        }));
        let path = [at(1.5), at(2.5), c(8.0, mid + 0.00002), at(3.5), at(4.5)];
        let t = path_targets(&pieces, &path, 15.0);
        assert!(t.iter().all(|t| t.way == 1), "{:?}", ids(&t));
        assert_eq!(t.len(), 4);
    }

    #[test]
    fn a_path_on_a_border_street_marks_the_side_of_the_finger() {
        let border = PieceAssignment::Halves {
            left: Some(1),
            right: Some(2),
        };
        let pieces = street(1, 8.0, 3, border);
        // East of a street running north is its right side.
        let east = |x: f64| c(8.00003, 47.0 + x * STEP);
        let t = path_targets(&pieces, &[east(0.5), east(2.5)], 15.0);
        assert_eq!(
            ids(&t),
            [
                (1, 0, Some(Side::Right)),
                (1, 1, Some(Side::Right)),
                (1, 2, Some(Side::Right))
            ]
        );
        let west = |x: f64| c(7.99997, 47.0 + x * STEP);
        let t = path_targets(&pieces, &[west(0.5), west(1.5)], 15.0);
        assert_eq!(
            ids(&t),
            [(1, 0, Some(Side::Left)), (1, 1, Some(Side::Left))]
        );
    }

    #[test]
    fn the_browser_bridge_reads_a_path_as_json() {
        let json = r#"[{"way":1,"index":0,"geometry":[[8.0,47.0],[8.0,47.0001]],"area_id":3,"left_area_id":null,"right_area_id":null}]"#;
        let path = r#"{"path":[[8.0,47.00005]],"reach_m":15}"#;
        assert_eq!(
            path_targets_json(json, path).unwrap(),
            r#"[{"way":1,"index":0}]"#
        );
        assert!(path_targets_json(json, "nope").is_err());
    }
}
