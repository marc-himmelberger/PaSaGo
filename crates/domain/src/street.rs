//! The street a piece belongs to, for editing a whole street at once (PRD FR-3, FR-4, FR-5).
//!
//! OpenStreetMap splits one named street into several ways (at junctions, bridges, changes of
//! speed limit), so "the street" is not one way: it is the connected chain of pieces with the
//! same street name that contains the piece. Pieces are connected where they share an end
//! point. Along the chain every piece gets its direction relative to the first one, so that a
//! side chosen as "left" for one piece is the same physical side on all pieces, also where the
//! street data runs a way the other direction. Pure geometry, no I/O.

use std::collections::{HashMap, VecDeque};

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

/// All pieces of the street that contains the piece `(way, index)`, ordered by way and index,
/// with their direction relative to that piece. Empty if the piece does not exist.
///
/// Pieces belong to one street if they are connected through shared end points and have the
/// same street name; the pieces of one way always belong together, named or not.
#[must_use]
pub fn street_of(pieces: &[StreetPiece], way: i64, index: i64) -> Vec<StreetMember> {
    let Some(start) = pieces.iter().position(|p| p.way == way && p.index == index) else {
        return Vec::new();
    };
    let ends = |p: &StreetPiece| -> Option<((i64, i64), (i64, i64))> {
        Some((key(*p.geometry.first()?), key(*p.geometry.last()?)))
    };
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in pieces.iter().enumerate() {
        if let Some((a, b)) = ends(p) {
            at.entry(a).or_default().push(i);
            if b != a {
                at.entry(b).or_default().push(i);
            }
        }
    }
    let same_street = |a: &StreetPiece, b: &StreetPiece| {
        a.way == b.way || (a.street_name.is_some() && a.street_name == b.street_name)
    };
    let mut reversed: HashMap<usize, bool> = HashMap::from([(start, false)]);
    let mut queue = VecDeque::from([start]);
    while let Some(i) = queue.pop_front() {
        let Some((first, last)) = ends(&pieces[i]) else {
            continue;
        };
        let flipped = reversed[&i];
        // The ends of the piece in the direction of the street.
        let (from, to) = if flipped {
            (last, first)
        } else {
            (first, last)
        };
        for (joint, at_to) in [(to, true), (from, false)] {
            for &j in at.get(&joint).into_iter().flatten() {
                if reversed.contains_key(&j) || !same_street(&pieces[i], &pieces[j]) {
                    continue;
                }
                let Some((jf, _)) = ends(&pieces[j]) else {
                    continue;
                };
                // At the street-direction end of `i` the next piece starts (runs the same way);
                // at its start the previous piece ends there. Otherwise it runs against us.
                let starts_here = jf == joint;
                let same_way = starts_here == at_to;
                reversed.insert(j, !same_way);
                queue.push_back(j);
            }
        }
    }
    let mut members: Vec<StreetMember> = reversed
        .into_iter()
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
    fn an_unknown_piece_has_no_street() {
        assert!(run(&[], 1, 0).is_empty());
    }
}
