//! Tapping a street (PRD FR-24): which pieces one tap marks.
//!
//! A *street section* is the street between two intersections (glossary). The
//! import works per OSM way and does not split ways at intersections, so a
//! section is derived here: the consecutive pieces of one way, cut wherever
//! another way touches the way at a piece boundary (within
//! [`JUNCTION_TOLERANCE_M`]). A junction in the middle of a piece does not cut
//! it; pieces are the smallest unit with a status, so this is the finest
//! resolution there is.
//!
//! "Ganze Strasse" ([`street_targets`]) goes further: it marks the whole street (all connected
//! pieces of the same name, [`crate::street`]) in the tapped area.
//!
//! One tap marks the section's pieces in the *current area*: the area of the
//! tapped piece (or of the tapped half of a border piece). Pieces of the
//! section that belong to another area are left alone.

use crate::oplog::PieceTarget;
use crate::street::{StreetPiece, street_of};
use crate::{Coord, PieceAssignment, Side, polyline_length_m};
use serde::{Deserialize, Serialize};

/// A vertex of another way this close to a piece boundary (in metres) makes it an intersection.
pub const JUNCTION_TOLERANCE_M: f64 = 1.5;

/// A piece as needed to find the street section around it.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionPiece {
    pub way: i64,
    pub index: i64,
    pub geometry: Vec<Coord>,
    pub assignment: PieceAssignment,
}

/// A piece as the browser sends it (the properties of the collection's pieces, with `[lon, lat]` points).
#[derive(Debug, Deserialize)]
pub(crate) struct WirePiece {
    way: i64,
    index: i64,
    geometry: Vec<[f64; 2]>,
    area_id: Option<i64>,
    left_area_id: Option<i64>,
    right_area_id: Option<i64>,
}

impl From<WirePiece> for SectionPiece {
    fn from(w: WirePiece) -> Self {
        let assignment = if w.left_area_id.is_some() || w.right_area_id.is_some() {
            PieceAssignment::Halves {
                left: w.left_area_id,
                right: w.right_area_id,
            }
        } else {
            w.area_id
                .map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
        };
        Self {
            way: w.way,
            index: w.index,
            geometry: w
                .geometry
                .into_iter()
                .map(|[lon, lat]| Coord { lon, lat })
                .collect(),
            assignment,
        }
    }
}

/// For the browser: [`tap_targets`] on a JSON list of pieces; returns the targets as JSON.
/// The tap is `{"way", "index", "side"?}` with `side` `"left"` or `"right"`.
///
/// # Errors
/// If the pieces are not valid JSON of the expected shape.
pub fn tap_targets_json(pieces_json: &str, tap_json: &str) -> Result<String, serde_json::Error> {
    let pieces = pieces_from_json(pieces_json)?;
    let tap: PieceTarget = serde_json::from_str(tap_json)?;
    serde_json::to_string(&tap_targets(&pieces, tap.way, tap.index, tap.side))
}

/// A tap is "clear" when the nearest street is at least this far (screen px) nearer than the next street.
pub const CLEAR_GAP_PX: f64 = 8.0;

/// A piece near a tap with its distance (screen px) from the tap, as the browser measured it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TapCandidate {
    pub way: i64,
    pub index: i64,
    pub distance: f64,
}

/// A piece named by its way and index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PieceRef {
    pub way: i64,
    pub index: i64,
}

/// What a tap on the map means (PRD FR-24, wrong-street guard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TapChoice {
    /// No street within reach.
    None,
    /// One street is clearly meant.
    Pick { way: i64, index: i64 },
    /// Two streets are about equally near: ask the participant ("Meintest du A oder B?").
    Ask { first: PieceRef, second: PieceRef },
}

/// Decides a tap among the pieces within reach: the nearest street wins when the next street
/// (another way; further pieces of the same way do not count) is at least [`CLEAR_GAP_PX`] farther.
#[must_use]
pub fn choose_tap(candidates: &[TapCandidate]) -> TapChoice {
    let mut sorted: Vec<&TapCandidate> = candidates.iter().collect();
    sorted.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let Some(first) = sorted.first() else {
        return TapChoice::None;
    };
    let Some(second) = sorted.iter().find(|c| c.way != first.way) else {
        return TapChoice::Pick {
            way: first.way,
            index: first.index,
        };
    };
    if second.distance - first.distance >= CLEAR_GAP_PX {
        TapChoice::Pick {
            way: first.way,
            index: first.index,
        }
    } else {
        TapChoice::Ask {
            first: PieceRef {
                way: first.way,
                index: first.index,
            },
            second: PieceRef {
                way: second.way,
                index: second.index,
            },
        }
    }
}

/// For the browser: [`choose_tap`] on a JSON list of `{way, index, distance}`; returns the choice as JSON.
///
/// # Errors
/// If the candidates are not valid JSON of the expected shape.
pub fn choose_tap_json(candidates_json: &str) -> Result<String, serde_json::Error> {
    let candidates: Vec<TapCandidate> = serde_json::from_str(candidates_json)?;
    serde_json::to_string(&choose_tap(&candidates))
}

/// The pieces as the browser sends them (see [`tap_targets_json`]).
pub(crate) fn pieces_from_json(pieces_json: &str) -> Result<Vec<SectionPiece>, serde_json::Error> {
    let wire: Vec<WirePiece> = serde_json::from_str(pieces_json)?;
    Ok(wire.into_iter().map(SectionPiece::from).collect())
}

fn near(a: Coord, b: Coord) -> bool {
    polyline_length_m(&[a, b]) <= JUNCTION_TOLERANCE_M
}

/// The pieces (or halves) a tap on piece `way`/`index` marks. For a border piece, `side` is the
/// tapped half; without it only that piece is marked, on both halves. Empty if the piece is unknown.
#[must_use]
pub fn tap_targets(
    pieces: &[SectionPiece],
    way: i64,
    index: i64,
    side: Option<Side>,
) -> Vec<PieceTarget> {
    let Some(tapped) = pieces.iter().find(|p| p.way == way && p.index == index) else {
        return Vec::new();
    };
    let area = match (tapped.assignment, side) {
        (PieceAssignment::Whole(a), _) => Some(a),
        (PieceAssignment::Unassigned, _) => None,
        (PieceAssignment::Halves { left, .. }, Some(Side::Left)) => left,
        (PieceAssignment::Halves { right, .. }, Some(Side::Right)) => right,
        (PieceAssignment::Halves { .. }, None) => {
            return vec![PieceTarget {
                way,
                index,
                side: None,
            }];
        }
    };

    let mut along: Vec<&SectionPiece> = pieces.iter().filter(|p| p.way == way).collect();
    along.sort_by_key(|p| p.index);
    let Some(position) = along.iter().position(|p| p.index == index) else {
        return Vec::new();
    };
    let joins_other_way = |piece: &SectionPiece| {
        piece.geometry.last().is_some_and(|end| {
            pieces
                .iter()
                .filter(|other| other.way != way)
                .any(|other| other.geometry.iter().any(|v| near(*v, *end)))
        })
    };
    // Walk away from the tapped piece until an intersection or a gap in the indices.
    let mut first = position;
    while first > 0
        && along[first - 1].index + 1 == along[first].index
        && !joins_other_way(along[first - 1])
    {
        first -= 1;
    }
    let mut last = position;
    while last + 1 < along.len()
        && along[last].index + 1 == along[last + 1].index
        && !joins_other_way(along[last])
    {
        last += 1;
    }

    along[first..=last]
        .iter()
        .filter_map(|p| target_in_area(p, area))
        .collect()
}

/// The pieces (or halves) a tap marks when the whole street is meant: every piece of the street
/// (see [`crate::street::street_of`]) that lies in the tapped area, also across ways and over
/// junctions. `names` holds the street name of each piece, in the order of `pieces`.
#[must_use]
pub fn street_targets(
    pieces: &[SectionPiece],
    names: &[Option<String>],
    way: i64,
    index: i64,
    side: Option<Side>,
) -> Vec<PieceTarget> {
    let Some(tapped) = pieces.iter().find(|p| p.way == way && p.index == index) else {
        return Vec::new();
    };
    let area = match (tapped.assignment, side) {
        (PieceAssignment::Whole(a), _) => Some(a),
        (PieceAssignment::Unassigned, _) => None,
        (PieceAssignment::Halves { left, .. }, Some(Side::Left)) => left,
        (PieceAssignment::Halves { right, .. }, Some(Side::Right)) => right,
        (PieceAssignment::Halves { .. }, None) => {
            return vec![PieceTarget {
                way,
                index,
                side: None,
            }];
        }
    };
    let street_pieces: Vec<StreetPiece> = pieces
        .iter()
        .enumerate()
        .map(|(i, p)| StreetPiece {
            way: p.way,
            index: p.index,
            street_name: names.get(i).and_then(|n| n.as_deref()),
            geometry: &p.geometry,
        })
        .collect();
    street_of(&street_pieces, way, index)
        .into_iter()
        .filter_map(|m| {
            pieces
                .iter()
                .find(|p| p.way == m.way && p.index == m.index)
                .and_then(|p| target_in_area(p, area))
        })
        .collect()
}

#[derive(Deserialize)]
struct WireName {
    street: Option<String>,
}

/// For the browser: [`street_targets`] on a JSON list of pieces (as for [`tap_targets_json`],
/// plus `street`) and a tap `{"way", "index", "side"?}`; returns the targets as JSON.
///
/// # Errors
/// If the pieces are not valid JSON of the expected shape.
pub fn street_targets_json(pieces_json: &str, tap_json: &str) -> Result<String, serde_json::Error> {
    let pieces = pieces_from_json(pieces_json)?;
    let names: Vec<WireName> = serde_json::from_str(pieces_json)?;
    let names: Vec<Option<String>> = names.into_iter().map(|n| n.street).collect();
    let tap: PieceTarget = serde_json::from_str(tap_json)?;
    serde_json::to_string(&street_targets(
        &pieces, &names, tap.way, tap.index, tap.side,
    ))
}

/// The target that marks exactly the part of `piece` that belongs to `area`, if any.
pub(crate) fn target_in_area(piece: &SectionPiece, area: Option<i64>) -> Option<PieceTarget> {
    let side = match piece.assignment {
        PieceAssignment::Whole(a) if Some(a) == area => None,
        PieceAssignment::Unassigned if area.is_none() => None,
        PieceAssignment::Halves { left, right } => match (left == area, right == area) {
            (true, true) => None,
            (true, false) => Some(Side::Left),
            (false, true) => Some(Side::Right),
            (false, false) => return None,
        },
        _ => return None,
    };
    Some(PieceTarget {
        way: piece.way,
        index: piece.index,
        side,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(way: i64, index: i64, distance: f64) -> TapCandidate {
        TapCandidate {
            way,
            index,
            distance,
        }
    }

    #[test]
    fn a_lone_street_is_picked() {
        assert_eq!(
            choose_tap(&[cand(1, 0, 20.0)]),
            TapChoice::Pick { way: 1, index: 0 }
        );
        assert_eq!(choose_tap(&[]), TapChoice::None);
    }

    #[test]
    fn a_clearly_nearer_street_wins() {
        let c = [cand(2, 4, 12.0), cand(1, 0, 3.0)];
        assert_eq!(choose_tap(&c), TapChoice::Pick { way: 1, index: 0 });
        // Exactly the clear gap is clear enough.
        let c = [cand(1, 0, 3.0), cand(2, 4, 3.0 + CLEAR_GAP_PX)];
        assert_eq!(choose_tap(&c), TapChoice::Pick { way: 1, index: 0 });
    }

    #[test]
    fn two_streets_close_together_ask_which_one() {
        let c = [cand(1, 0, 20.0), cand(2, 3, 22.0)];
        assert_eq!(
            choose_tap(&c),
            TapChoice::Ask {
                first: PieceRef { way: 1, index: 0 },
                second: PieceRef { way: 2, index: 3 }
            }
        );
    }

    #[test]
    fn other_pieces_of_the_same_street_are_no_second_street() {
        let c = [cand(1, 0, 5.0), cand(1, 1, 6.0), cand(2, 3, 30.0)];
        assert_eq!(choose_tap(&c), TapChoice::Pick { way: 1, index: 0 });
        let c = [cand(1, 0, 5.0), cand(1, 1, 6.0)];
        assert_eq!(choose_tap(&c), TapChoice::Pick { way: 1, index: 0 });
    }

    #[test]
    fn the_choice_works_on_json() {
        let json = r#"[{"way":1,"index":0,"distance":20},{"way":2,"index":3,"distance":22}]"#;
        let out = choose_tap_json(json).unwrap();
        assert!(out.contains(r#""kind":"ask""#), "{out}");
        assert!(out.contains(r#""second":{"way":2,"index":3}"#), "{out}");
    }

    const STEP: f64 = 0.0001; // about 11 m of latitude

    fn c(lon: f64, lat: f64) -> Coord {
        Coord { lon, lat }
    }

    /// A north-going street at `lon` with pieces from `lat0`, one STEP long each.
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

    fn whole(a: i64) -> PieceAssignment {
        PieceAssignment::Whole(a)
    }

    fn indices(targets: &[PieceTarget]) -> Vec<(i64, i64, Option<Side>)> {
        targets.iter().map(|t| (t.way, t.index, t.side)).collect()
    }

    #[test]
    fn a_tap_marks_all_pieces_of_the_street_section() {
        let pieces = street(1, 8.0, 4, whole(1));
        let t = tap_targets(&pieces, 1, 2, None);
        assert_eq!(
            indices(&t),
            [(1, 0, None), (1, 1, None), (1, 2, None), (1, 3, None)]
        );
    }

    #[test]
    fn a_crossing_street_cuts_the_section() {
        let mut pieces = street(1, 8.0, 5, whole(1));
        // A street starting where piece 1 ends (a vertex at the boundary 1|2).
        pieces.push(SectionPiece {
            way: 2,
            index: 0,
            geometry: vec![c(8.0, 47.0 + 2.0 * STEP), c(8.001, 47.0 + 2.0 * STEP)],
            assignment: whole(1),
        });
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 0, None)),
            [(1, 0, None), (1, 1, None)]
        );
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 4, None)),
            [(1, 2, None), (1, 3, None), (1, 4, None)]
        );
    }

    #[test]
    fn only_pieces_of_the_current_area_are_marked() {
        let mut pieces = street(1, 8.0, 4, whole(1));
        pieces[2].assignment = whole(2);
        pieces[3].assignment = whole(2);
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 3, None)),
            [(1, 2, None), (1, 3, None)]
        );
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 0, None)),
            [(1, 0, None), (1, 1, None)]
        );
    }

    #[test]
    fn a_border_street_is_marked_by_the_tapped_half() {
        let border = PieceAssignment::Halves {
            left: Some(1),
            right: Some(2),
        };
        let mut pieces = street(1, 8.0, 3, border);
        pieces[2].assignment = whole(1);
        // The left half belongs to area 1: the whole piece 2 of area 1 goes with it.
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 0, Some(Side::Left))),
            [
                (1, 0, Some(Side::Left)),
                (1, 1, Some(Side::Left)),
                (1, 2, None)
            ]
        );
        // The right half belongs to area 2: only right halves.
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 1, Some(Side::Right))),
            [(1, 0, Some(Side::Right)), (1, 1, Some(Side::Right))]
        );
        // Without a side only the tapped piece, both halves.
        assert_eq!(indices(&tap_targets(&pieces, 1, 1, None)), [(1, 1, None)]);
    }

    #[test]
    fn the_browser_bridge_reads_pieces_as_json() {
        let json = r#"[{"way":1,"index":0,"geometry":[[8.0,47.0],[8.0,47.0001]],"area_id":3,"left_area_id":null,"right_area_id":null}]"#;
        assert_eq!(
            tap_targets_json(json, r#"{"way":1,"index":0}"#).unwrap(),
            r#"[{"way":1,"index":0}]"#
        );
        assert!(tap_targets_json("nope", r#"{"way":1,"index":0}"#).is_err());
    }

    #[test]
    fn unassigned_pieces_form_their_own_group_and_unknown_pieces_nothing() {
        let mut pieces = street(1, 8.0, 3, PieceAssignment::Unassigned);
        pieces[0].assignment = whole(1);
        assert_eq!(
            indices(&tap_targets(&pieces, 1, 2, None)),
            [(1, 1, None), (1, 2, None)]
        );
        assert!(tap_targets(&pieces, 9, 0, None).is_empty());
    }

    #[test]
    fn the_whole_street_runs_over_junctions_and_ways_but_stays_in_the_tapped_area() {
        // Two ways of "Hauptstrasse" end to end, a crossing at the join; the last piece is in area 2.
        let mut pieces = street(1, 8.0, 3, whole(1));
        let mut second = street(2, 8.0, 3, whole(1));
        for (i, p) in second.iter_mut().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let lat = 47.0 + (3 + i) as f64 * STEP;
            p.geometry = vec![c(8.0, lat), c(8.0, lat + STEP)];
        }
        second[2].assignment = whole(2);
        pieces.extend(second);
        let names: Vec<Option<String>> = vec![Some("Hauptstrasse".into()); pieces.len()];
        let all = street_targets(&pieces, &names, 1, 1, None);
        assert_eq!(
            indices(&all),
            [
                (1, 0, None),
                (1, 1, None),
                (1, 2, None),
                (2, 0, None),
                (2, 1, None)
            ]
        );
        // A tap section would stop at the way boundary; the whole street does not.
        assert_eq!(tap_targets(&pieces, 1, 1, None).len(), 3);
    }
}
