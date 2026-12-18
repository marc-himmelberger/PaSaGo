//! The street a piece belongs to, for editing a whole street at once (PRD FR-3, FR-4, FR-5).
//!
//! OpenStreetMap splits one named street into several ways (at junctions, bridges, changes of
//! speed limit), so "the street" is not one way: it is the connected chain of pieces with the
//! same street name that contains the piece. Pieces are connected where they share an end
//! point. Along the chain every piece gets its direction relative to the first one, so that a
//! side chosen as "left" for one piece is the same physical side on all pieces, also where the
//! street data runs a way the other direction. Pure geometry, no I/O.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::Coord;

/// A piece as seen by the street search.
#[derive(Debug, Clone, Copy)]
pub struct StreetPiece<'a> {
    pub way: i64,
    pub index: i64,
    pub street_name: Option<&'a str>,
    pub geometry: &'a [Coord],
}

/// A piece of a street. `reversed`: the piece's geometry runs against the direction of the
/// piece the search started from, so its left side is the other physical side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StreetMember {
    pub way: i64,
    pub index: i64,
    pub reversed: bool,
}

#[allow(clippy::cast_possible_truncation)]
fn key(c: Coord) -> (i64, i64) {
    ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64)
}

/// Pieces of the same name whose loose ends are at most this far apart (metres) are one street:
/// a roundabout or a small crossing between two stretches is not the end of the street.
pub const BRIDGE_GAP_M: f64 = 60.0;

type Joint = (i64, i64);

/// Pieces connected through shared end points, each with its direction relative to the first
/// piece of the component.
struct Component {
    members: Vec<(usize, bool)>,
    /// The loose ends: where only one piece of the component ends, with `true` if it is the
    /// end the street runs towards (in this component's own frame).
    loose: Vec<(Coord, bool)>,
}

fn components(
    pieces: &[StreetPiece],
    candidates: &[usize],
    at: &HashMap<Joint, Vec<usize>>,
    first: usize,
) -> Component {
    let ends = |i: usize| -> Option<(Joint, Joint)> {
        let g = pieces[i].geometry;
        Some((key(*g.first()?), key(*g.last()?)))
    };
    let allowed: HashSet<usize> = candidates.iter().copied().collect();
    let mut reversed: HashMap<usize, bool> = HashMap::from([(first, false)]);
    let mut queue = VecDeque::from([first]);
    while let Some(i) = queue.pop_front() {
        let Some((from_key, to_key)) =
            ends(i).map(|(a, b)| if reversed[&i] { (b, a) } else { (a, b) })
        else {
            continue;
        };
        for (joint, at_to) in [(to_key, true), (from_key, false)] {
            for &j in at.get(&joint).into_iter().flatten() {
                if reversed.contains_key(&j) || !allowed.contains(&j) {
                    continue;
                }
                let Some((jf, _)) = ends(j) else { continue };
                // At the street-direction end of `i` the next piece starts (runs the same way);
                // at its start the previous piece ends there. Otherwise it runs against us.
                reversed.insert(j, (jf == joint) != at_to);
                queue.push_back(j);
            }
        }
    }
    let mut used: HashMap<Joint, usize> = HashMap::new();
    for &i in reversed.keys() {
        if let Some((a, b)) = ends(i) {
            *used.entry(a).or_insert(0) += 1;
            if b != a {
                *used.entry(b).or_insert(0) += 1;
            }
        }
    }
    let mut loose = Vec::new();
    for (&i, &r) in &reversed {
        let g = pieces[i].geometry;
        let (Some(&first_c), Some(&last_c)) = (g.first(), g.last()) else {
            continue;
        };
        for (c, is_last) in [(first_c, false), (last_c, true)] {
            if used.get(&key(c)) == Some(&1) {
                // The end the street runs towards: the last point, or the first if reversed.
                loose.push((c, is_last != r));
            }
        }
    }
    let mut members: Vec<(usize, bool)> = reversed.into_iter().collect();
    members.sort_unstable();
    Component { members, loose }
}

fn gap_m(a: Coord, b: Coord) -> f64 {
    let dx = (a.lon - b.lon) * a.lat.to_radians().cos() * 111_320.0;
    let dy = (a.lat - b.lat) * 111_320.0;
    dx.hypot(dy)
}

/// All pieces of the street that contains the piece `(way, index)`, ordered by way and index,
/// with their direction relative to that piece. Empty if the piece does not exist.
///
/// Pieces belong to one street if they have the same street name and are connected, directly
/// through shared end points or over a gap of at most [`BRIDGE_GAP_M`] (a roundabout); the
/// pieces of one way always belong together, named or not.
#[must_use]
pub fn street_of(pieces: &[StreetPiece], way: i64, index: i64) -> Vec<StreetMember> {
    let Some(start) = pieces.iter().position(|p| p.way == way && p.index == index) else {
        return Vec::new();
    };
    let mut at: HashMap<Joint, Vec<usize>> = HashMap::new();
    for (i, p) in pieces.iter().enumerate() {
        if let (Some(&a), Some(&b)) = (p.geometry.first(), p.geometry.last()) {
            at.entry(key(a)).or_default().push(i);
            if key(b) != key(a) {
                at.entry(key(b)).or_default().push(i);
            }
        }
    }
    // Pieces that can belong to the street: the same name (or the same way, for unnamed ones).
    let name = pieces[start].street_name;
    let candidates: Vec<usize> = (0..pieces.len())
        .filter(|&i| {
            pieces[i].way == pieces[start].way || (name.is_some() && pieces[i].street_name == name)
        })
        .collect();
    // Chains joined at shared end points; the one with the start piece is placed first, the
    // others join it over gaps, nearest first.
    let mut taken: HashSet<usize> = HashSet::new();
    let mut chains: Vec<Component> = Vec::new();
    let mut ordered = vec![start];
    ordered.extend(candidates.iter().copied().filter(|&i| i != start));
    for first in ordered {
        if taken.contains(&first) {
            continue;
        }
        let rest: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|i| !taken.contains(i))
            .collect();
        let chain = components(pieces, &rest, &at, first);
        taken.extend(chain.members.iter().map(|m| m.0));
        chains.push(chain);
    }
    let mut placed: Vec<(usize, bool)> = vec![(0, false)]; // (chain, flipped)
    let mut open: Vec<usize> = (1..chains.len()).collect();
    loop {
        let mut best: Option<(f64, usize, bool)> = None;
        for &c in &open {
            for &(ce, ckind) in &chains[c].loose {
                for &(pc, flipped) in &placed {
                    for &(pe, pkind) in &chains[pc].loose {
                        let d = gap_m(ce, pe);
                        if d <= BRIDGE_GAP_M && best.is_none_or(|(bd, ..)| d < bd) {
                            // Joined at an end the street runs towards on both: it runs against us.
                            best = Some((d, c, ckind == (pkind != flipped)));
                        }
                    }
                }
            }
        }
        let Some((_, c, flip)) = best else { break };
        placed.push((c, flip));
        open.retain(|&o| o != c);
    }
    let mut members: Vec<StreetMember> = placed
        .iter()
        .flat_map(|&(c, flip)| chains[c].members.iter().map(move |&(i, r)| (i, r != flip)))
        .map(|(i, reversed)| StreetMember {
            way: pieces[i].way,
            index: pieces[i].index,
            reversed,
        })
        .collect();
    members.sort_by_key(|m| (m.way, m.index));
    members
}

#[derive(Deserialize)]
struct WirePiece {
    way: i64,
    index: i64,
    street: Option<String>,
    geometry: Vec<[f64; 2]>,
}

/// For the browser: [`street_of`] on a JSON list of pieces (`{way, index, street, geometry}`
/// with `[lon, lat]` points); returns the members as JSON.
///
/// # Errors
/// If the pieces are not valid JSON of the expected shape.
pub fn street_of_json(
    pieces_json: &str,
    way: i64,
    index: i64,
) -> Result<String, serde_json::Error> {
    let wire: Vec<WirePiece> = serde_json::from_str(pieces_json)?;
    let geometries: Vec<Vec<Coord>> = wire
        .iter()
        .map(|p| {
            p.geometry
                .iter()
                .map(|&[lon, lat]| Coord { lon, lat })
                .collect()
        })
        .collect();
    let pieces: Vec<StreetPiece> = wire
        .iter()
        .zip(&geometries)
        .map(|(p, g)| StreetPiece {
            way: p.way,
            index: p.index,
            street_name: p.street.as_deref(),
            geometry: g,
        })
        .collect();
    serde_json::to_string(&street_of(&pieces, way, index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(east: f64, north: f64) -> Coord {
        Coord {
            lon: 8.0 + east / 75_900.0,
            lat: 47.0 + north / 111_195.0,
        }
    }

    struct P {
        way: i64,
        index: i64,
        name: Option<&'static str>,
        line: Vec<Coord>,
    }

    fn run(ps: &[P], way: i64, index: i64) -> Vec<(i64, i64, bool)> {
        let pieces: Vec<StreetPiece> = ps
            .iter()
            .map(|p| StreetPiece {
                way: p.way,
                index: p.index,
                street_name: p.name,
                geometry: &p.line,
            })
            .collect();
        street_of(&pieces, way, index)
            .into_iter()
            .map(|m| (m.way, m.index, m.reversed))
            .collect()
    }

    fn p(way: i64, index: i64, name: Option<&'static str>, line: Vec<Coord>) -> P {
        P {
            way,
            index,
            name,
            line,
        }
    }

    #[test]
    fn a_street_split_into_ways_is_one_street() {
        // Way 1 runs east, way 2 continues it, way 3 is another street at the same junction.
        let ps = [
            p(
                1,
                0,
                Some("Mellingerstrasse"),
                vec![c(0.0, 0.0), c(10.0, 0.0)],
            ),
            p(
                1,
                1,
                Some("Mellingerstrasse"),
                vec![c(10.0, 0.0), c(20.0, 0.0)],
            ),
            p(
                2,
                0,
                Some("Mellingerstrasse"),
                vec![c(20.0, 0.0), c(30.0, 0.0)],
            ),
            p(3, 0, Some("Seeweg"), vec![c(20.0, 0.0), c(20.0, 10.0)]),
        ];
        assert_eq!(
            run(&ps, 1, 0),
            [(1, 0, false), (1, 1, false), (2, 0, false)]
        );
        assert_eq!(run(&ps, 3, 0), [(3, 0, false)]);
    }

    #[test]
    fn a_way_that_runs_the_other_direction_is_reversed() {
        let ps = [
            p(1, 0, Some("A"), vec![c(0.0, 0.0), c(10.0, 0.0)]),
            // The same street, digitised the other way: from the east towards the junction at x = 10.
            p(2, 0, Some("A"), vec![c(30.0, 0.0), c(20.0, 0.0)]),
            p(2, 1, Some("A"), vec![c(20.0, 0.0), c(10.0, 0.0)]),
        ];
        assert_eq!(run(&ps, 1, 0), [(1, 0, false), (2, 0, true), (2, 1, true)]);
        // Starting from the other way flips everything relative to it.
        assert_eq!(run(&ps, 2, 0), [(1, 0, true), (2, 0, false), (2, 1, false)]);
    }

    #[test]
    fn same_name_far_apart_is_not_the_same_street() {
        let ps = [
            p(1, 0, Some("Dorfstrasse"), vec![c(0.0, 0.0), c(10.0, 0.0)]),
            p(
                2,
                0,
                Some("Dorfstrasse"),
                vec![c(500.0, 0.0), c(510.0, 0.0)],
            ),
        ];
        assert_eq!(run(&ps, 1, 0), [(1, 0, false)]);
    }

    #[test]
    fn unnamed_pieces_form_a_street_only_within_their_way() {
        let ps = [
            p(1, 0, None, vec![c(0.0, 0.0), c(10.0, 0.0)]),
            p(1, 1, None, vec![c(10.0, 0.0), c(20.0, 0.0)]),
            p(2, 0, None, vec![c(20.0, 0.0), c(30.0, 0.0)]),
        ];
        assert_eq!(run(&ps, 1, 1), [(1, 0, false), (1, 1, false)]);
    }

    #[test]
    fn a_roundabout_between_two_stretches_does_not_split_the_street() {
        // Mellingerstrasse arrives from the west and leaves to the east; the roundabout (unnamed
        // or another name) lies between, and the two arms end 25 m apart.
        let ps = [
            p(
                1,
                0,
                Some("Mellingerstrasse"),
                vec![c(0.0, 0.0), c(10.0, 0.0)],
            ),
            p(
                2,
                0,
                Some("Roundabout"),
                vec![c(10.0, 0.0), c(18.0, 8.0), c(35.0, 0.0)],
            ),
            p(
                3,
                0,
                Some("Mellingerstrasse"),
                vec![c(35.0, 0.0), c(45.0, 0.0)],
            ),
            // The same street digitised the other way, beyond.
            p(
                4,
                0,
                Some("Mellingerstrasse"),
                vec![c(65.0, 0.0), c(45.0, 0.0)],
            ),
        ];
        assert_eq!(run(&ps, 1, 0), [(1, 0, false), (3, 0, false), (4, 0, true)]);
        assert_eq!(run(&ps, 4, 0), [(1, 0, true), (3, 0, true), (4, 0, false)]);
    }

    #[test]
    fn a_gap_that_is_too_wide_or_a_gap_to_another_street_does_not_join() {
        let ps = [
            p(1, 0, Some("A"), vec![c(0.0, 0.0), c(10.0, 0.0)]),
            p(2, 0, Some("A"), vec![c(100.0, 0.0), c(110.0, 0.0)]),
            p(3, 0, Some("B"), vec![c(15.0, 0.0), c(25.0, 0.0)]),
        ];
        assert_eq!(run(&ps, 1, 0), [(1, 0, false)]);
    }

    #[test]
    fn an_unknown_piece_has_no_street() {
        assert!(run(&[], 1, 0).is_empty());
    }
}
