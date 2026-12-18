//! GPS interpretation (PRD FR-21): turns the positions of a run into driven
//! shares of the pieces of one street data version.
//!
//! The pieces form a street network. Each position is snapped to a piece within
//! the [`SNAPPING_DISTANCE_M`]; a position that cannot be reached from the
//! previous plausible position at [`MAX_PLAUSIBLE_SPEED_MPS`] along the network
//! (not in a straight line) is ignored; consecutive plausible positions are
//! connected by the shortest way along the network, so gaps between reports
//! leave no holes. A piece counts as driven at [`MIN_DRIVEN_SHARE`].
//!
//! Pure and without I/O. Which pieces are open, which mode is active and
//! whether a run is active is not decided here (FR-22, #21).
//!
//! Known limits: right at an intersection, noise can snap a position onto the
//! crossing street and mark a short piece of it. Positions without any piece
//! within the snapping distance are skipped; if the vehicle reappears on the
//! network, the way in between counts as driven when the elapsed time allows it.

use std::collections::HashMap;

use petgraph::algo::astar;
use petgraph::graph::{NodeIndex, UnGraph};
use petgraph::visit::EdgeRef;
use rstar::primitives::{GeomWithData, Line};
use rstar::{AABB, RTree};

use crate::Coord;
use crate::position::Fix;

/// Largest distance between a position and a piece for snapping (normal GPS
/// error). The one tunable snapping value (PRD §15.1).
pub const SNAPPING_DISTANCE_M: f64 = 25.0;

/// Share of a piece's length that must be driven to mark it (PRD FR-21).
pub const MIN_DRIVEN_SHARE: f64 = 0.5;

/// Maximum plausible speed, 60 km/h (PRD FR-21), in metres per second.
pub const MAX_PLAUSIBLE_SPEED_MPS: f64 = 60.0 / 3.6;

/// Tuning parameter decided during implementation (PRD §15.9), beyond FR-21 and §15.1: a
/// position is implausible if the way along the streets from the previous plausible position
/// is longer than `MAX_PLAUSIBLE_SPEED_MPS * elapsed time + PLAUSIBILITY_TOLERANCE_M`. The
/// tolerance (metres) absorbs normal GPS error between two positions, so that a legitimate
/// drive near the speed limit, or two fixes taken a moment apart, are not rejected.
pub const PLAUSIBILITY_TOLERANCE_M: f64 = 15.0;

/// Tuning parameter decided during implementation (PRD §15.9), beyond FR-21 and §15.1: after
/// this many implausible positions in a row, the interpretation assumes that its reference
/// position was wrong (not the following positions) and starts again at the next snapped
/// position, without marking the way in between. Fewer in a row are ignored one by one
/// (FR-21: single implausible positions are ignored).
pub const IMPLAUSIBLE_BEFORE_RESTART: usize = 5;

const METRES_PER_DEGREE: f64 = 111_320.0;

type Point = [f64; 2];
type SegmentItem = GeomWithData<Line<Point>, (usize, usize)>;

/// One stretch of a piece between two graph nodes (its ends and the vertices it shares with
/// other pieces). `from_m` / `to_m` are the distances along the piece at the edge's source and
/// target node.
#[derive(Debug, Clone, Copy)]
struct EdgeData {
    piece: usize,
    length_m: f64,
    from_m: f64,
    to_m: f64,
}

/// The piece network of one street data version, prepared for snapping and
/// shortest paths. Piece `i` is the `i`-th geometry given to [`new`](Self::new);
/// pieces that share a vertex (the same coordinate) are connected there, also when that vertex
/// is in the middle of a piece (a side street that starts at a vertex of a longer piece).
pub struct PieceNetwork {
    origin: Coord,
    pieces: Vec<PieceShape>,
    tree: RTree<SegmentItem>,
    graph: UnGraph<(), EdgeData>,
}

struct PieceShape {
    points: Vec<Point>,
    /// Distance along the piece at each point.
    cumulative: Vec<f64>,
    length_m: f64,
    /// Graph nodes on the piece in ascending distance along it: both ends and the vertices
    /// shared with other pieces.
    nodes: Vec<(f64, NodeIndex)>,
}

impl PieceShape {
    /// The graph nodes next to a position on the piece: the nearest one at or before it and the
    /// nearest one at or after it (one node twice if the position is exactly on it).
    fn neighbour_nodes(&self, along_m: f64) -> Vec<(f64, NodeIndex)> {
        let before = self.nodes.iter().rev().find(|&&(m, _)| m <= along_m);
        let after = self.nodes.iter().find(|&&(m, _)| m >= along_m);
        let mut out: Vec<(f64, NodeIndex)> = Vec::with_capacity(2);
        for n in [before, after].into_iter().flatten() {
            if !out.contains(n) {
                out.push(*n);
            }
        }
        out
    }
}

impl PieceNetwork {
    /// Builds the network from the geometries of the pieces (`lon`/`lat`).
    /// A piece needs at least two points; others have no length and are never driven.
    #[must_use]
    pub fn new(pieces: &[Vec<Coord>]) -> Self {
        let origin = pieces
            .iter()
            .flatten()
            .next()
            .copied()
            .unwrap_or(Coord { lon: 0.0, lat: 0.0 });
        let mut graph = UnGraph::new_undirected();
        let mut nodes: HashMap<(i64, i64), NodeIndex> = HashMap::new();
        #[allow(clippy::cast_possible_truncation)]
        let key = |c: Coord| ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64);
        // How many pieces use each vertex: a vertex of two or more pieces is a junction.
        let mut users: HashMap<(i64, i64), usize> = HashMap::new();
        for piece in pieces.iter().filter(|p| p.len() >= 2) {
            let mut seen: Vec<(i64, i64)> = piece.iter().map(|&c| key(c)).collect();
            seen.sort_unstable();
            seen.dedup();
            for k in seen {
                *users.entry(k).or_insert(0) += 1;
            }
        }
        let mut shapes = Vec::with_capacity(pieces.len());
        let mut segments = Vec::new();
        for (index, piece) in pieces.iter().enumerate() {
            let points: Vec<Point> = piece.iter().map(|&c| project(origin, c)).collect();
            let mut cumulative = vec![0.0];
            for w in points.windows(2) {
                let last = cumulative.last().copied().unwrap_or(0.0);
                cumulative.push(last + dist(w[0], w[1]));
            }
            let length_m = cumulative.last().copied().unwrap_or(0.0);
            let mut on_piece: Vec<(f64, NodeIndex)> = Vec::new();
            if points.len() >= 2 && length_m > 0.0 {
                let last_vertex = piece.len() - 1;
                for (i, &c) in piece.iter().enumerate() {
                    let k = key(c);
                    let junction =
                        i == 0 || i == last_vertex || users.get(&k).copied().unwrap_or(0) >= 2;
                    if !junction {
                        continue;
                    }
                    let node = *nodes.entry(k).or_insert_with(|| graph.add_node(()));
                    // A piece that touches itself would give a zero-length edge: skip repeats.
                    if on_piece
                        .last()
                        .is_none_or(|&(m, n)| n != node || (cumulative[i] - m).abs() > 0.0)
                    {
                        on_piece.push((cumulative[i], node));
                    }
                }
                for w in on_piece.windows(2) {
                    let length = w[1].0 - w[0].0;
                    if length > 0.0 {
                        graph.add_edge(
                            w[0].1,
                            w[1].1,
                            EdgeData {
                                piece: index,
                                length_m: length,
                                from_m: w[0].0,
                                to_m: w[1].0,
                            },
                        );
                    }
                }
                for (s, w) in points.windows(2).enumerate() {
                    segments.push(GeomWithData::new(Line::new(w[0], w[1]), (index, s)));
                }
            }
            shapes.push(PieceShape {
                points,
                cumulative,
                length_m,
                nodes: on_piece,
            });
        }
        Self {
            origin,
            pieces: shapes,
            tree: RTree::bulk_load(segments),
            graph,
        }
    }

    /// Number of pieces.
    #[must_use]
    pub fn piece_count(&self) -> usize {
        self.pieces.len()
    }

    /// Length of a piece in metres (in the network's own flat projection).
    #[must_use]
    pub fn piece_length_m(&self, piece: usize) -> f64 {
        self.pieces.get(piece).map_or(0.0, |p| p.length_m)
    }

    /// All pieces within the snapping distance of the position, nearest first,
    /// each with the point on it nearest to the position.
    fn snap_candidates(&self, fix: &Fix) -> Vec<Snapped> {
        let p = project(
            self.origin,
            Coord {
                lon: fix.lon,
                lat: fix.lat,
            },
        );
        let d = SNAPPING_DISTANCE_M;
        let envelope = AABB::from_corners([p[0] - d, p[1] - d], [p[0] + d, p[1] + d]);
        let mut best: HashMap<usize, Snapped> = HashMap::new();
        for item in self.tree.locate_in_envelope_intersecting(envelope) {
            let (piece, segment) = item.data;
            let shape = &self.pieces[piece];
            let (a, b) = (shape.points[segment], shape.points[segment + 1]);
            let seg_len = dist(a, b);
            let t = if seg_len == 0.0 {
                0.0
            } else {
                (((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1]))
                    / (seg_len * seg_len))
                    .clamp(0.0, 1.0)
            };
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let distance_m = dist(p, q);
            if distance_m > d {
                continue;
            }
            let candidate = Snapped {
                piece,
                along_m: shape.cumulative[segment] + seg_len * t,
                distance_m,
            };
            best.entry(piece)
                .and_modify(|e| {
                    if candidate.distance_m < e.distance_m {
                        *e = candidate;
                    }
                })
                .or_insert(candidate);
        }
        let mut all: Vec<Snapped> = best.into_values().collect();
        all.sort_by(|a, b| {
            a.distance_m
                .total_cmp(&b.distance_m)
                .then(a.piece.cmp(&b.piece))
        });
        all
    }

    /// The shortest way along the network between two snapped positions, if it
    /// is no longer than `max_m`.
    fn route(&self, from: Snapped, to: Snapped, max_m: f64) -> Option<Route> {
        if from.piece == to.piece {
            let length_m = (to.along_m - from.along_m).abs();
            return (length_m <= max_m).then(|| Route {
                spans: vec![(from.piece, from.along_m, to.along_m)],
            });
        }
        let (a, b) = (&self.pieces[from.piece], &self.pieces[to.piece]);
        let mut best: Option<(f64, Route)> = None;
        // Leave the start piece at the node before or after the position, and enter the target
        // piece at the node before or after it.
        for &(a_at, a_node) in &a.neighbour_nodes(from.along_m) {
            let a_leave = (a_at - from.along_m).abs();
            for &(b_at, b_node) in &b.neighbour_nodes(to.along_m) {
                let b_arrive = (b_at - to.along_m).abs();
                let budget = best.as_ref().map_or(max_m, |(c, _)| c.min(max_m));
                let rest = budget - a_leave - b_arrive;
                if rest < 0.0 {
                    continue;
                }
                let Some((between, nodes)) = astar(
                    &self.graph,
                    a_node,
                    |n| n == b_node,
                    |e| e.weight().length_m,
                    |_| 0.0,
                ) else {
                    continue;
                };
                let total = a_leave + between + b_arrive;
                if between > rest || best.as_ref().is_some_and(|(c, _)| total >= *c) {
                    continue;
                }
                let mut spans = vec![(from.piece, from.along_m, a_at)];
                let mut here = a_node;
                for &next in nodes.iter().skip(1) {
                    if let Some(edge) = self
                        .graph
                        .edges_connecting(here, next)
                        .min_by(|x, y| x.weight().length_m.total_cmp(&y.weight().length_m))
                    {
                        let w = edge.weight();
                        let forward = edge.source() == here;
                        spans.push(if forward {
                            (w.piece, w.from_m, w.to_m)
                        } else {
                            (w.piece, w.to_m, w.from_m)
                        });
                    }
                    here = next;
                }
                spans.push((to.piece, b_at, to.along_m));
                best = Some((total, Route { spans }));
            }
        }
        best.map(|(_, r)| r)
    }
}

#[derive(Debug, Clone, Copy)]
struct Snapped {
    piece: usize,
    along_m: f64,
    distance_m: f64,
}

/// Driven spans: `(piece, from_m, to_m)`, in driving order.
struct Route {
    spans: Vec<(usize, f64, f64)>,
}

/// What happened to a reported position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Snapped and plausible; the way from the previous position counts as driven.
    Accepted,
    /// Snapped, but the interpretation (re)started here: nothing was marked.
    Started,
    /// Not a valid position or time.
    Invalid,
    /// No piece within the snapping distance.
    NotSnapped,
    /// Implausible speed along the network; ignored.
    Implausible,
}

/// The interpretation of one run. Feed it the positions in order.
#[derive(Debug, Clone, Default)]
pub struct TrackInterpreter {
    last: Option<(f64, Snappedpos)>,
    implausible_in_a_row: usize,
    /// Driven spans per piece, sorted and non-overlapping.
    driven: HashMap<usize, Vec<(f64, f64)>>,
}

#[derive(Debug, Clone, Copy)]
struct Snappedpos {
    piece: usize,
    along_m: f64,
}

impl From<Snapped> for Snappedpos {
    fn from(s: Snapped) -> Self {
        Self {
            piece: s.piece,
            along_m: s.along_m,
        }
    }
}

impl TrackInterpreter {
    /// A fresh interpretation (a run just started).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the next position, reported at `time_s` (seconds, any epoch).
    pub fn push(&mut self, network: &PieceNetwork, time_s: f64, fix: &Fix) -> Outcome {
        if !time_s.is_finite() || fix.validate().is_err() {
            return Outcome::Invalid;
        }
        let candidates = network.snap_candidates(fix);
        let Some(&nearest) = candidates.first() else {
            return Outcome::NotSnapped;
        };
        let Some((last_time, last)) = self.last else {
            return self.start_at(time_s, nearest);
        };
        let allowed =
            MAX_PLAUSIBLE_SPEED_MPS * (time_s - last_time).max(0.0) + PLAUSIBILITY_TOLERANCE_M;
        let from = Snapped {
            piece: last.piece,
            along_m: last.along_m,
            distance_m: 0.0,
        };
        for candidate in candidates {
            if let Some(route) = network.route(from, candidate, allowed) {
                self.implausible_in_a_row = 0;
                for (piece, a, b) in route.spans {
                    self.add_span(piece, a.min(b), a.max(b));
                }
                self.last = Some((time_s, candidate.into()));
                return Outcome::Accepted;
            }
        }
        self.implausible_in_a_row += 1;
        if self.implausible_in_a_row >= IMPLAUSIBLE_BEFORE_RESTART {
            return self.start_at(time_s, nearest);
        }
        Outcome::Implausible
    }

    fn start_at(&mut self, time_s: f64, at: Snapped) -> Outcome {
        self.implausible_in_a_row = 0;
        self.last = Some((time_s, at.into()));
        Outcome::Started
    }

    fn add_span(&mut self, piece: usize, from_m: f64, to_m: f64) {
        let spans = self.driven.entry(piece).or_default();
        spans.push((from_m, to_m));
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
        for &(a, b) in spans.iter() {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        *spans = merged;
    }

    /// The share (0 to 1) of the piece's length driven so far.
    #[must_use]
    pub fn driven_share(&self, network: &PieceNetwork, piece: usize) -> f64 {
        let length = network.piece_length_m(piece);
        if length <= 0.0 {
            return 0.0;
        }
        let driven: f64 = self
            .driven
            .get(&piece)
            .map_or(0.0, |s| s.iter().map(|(a, b)| b - a).sum());
        (driven / length).min(1.0)
    }

    /// The pieces with at least [`MIN_DRIVEN_SHARE`] driven, in ascending order.
    #[must_use]
    pub fn driven_pieces(&self, network: &PieceNetwork) -> Vec<usize> {
        let mut pieces: Vec<usize> = self
            .driven
            .keys()
            .copied()
            // A tiny tolerance keeps exactly half from failing on rounding.
            .filter(|&p| self.driven_share(network, p) >= MIN_DRIVEN_SHARE - 1e-9)
            .collect();
        pieces.sort_unstable();
        pieces
    }
}

/// Interprets a whole run: positions as `(time_s, fix)` in order. Returns the
/// pieces driven at least [`MIN_DRIVEN_SHARE`], ascending.
#[must_use]
pub fn interpret_track(network: &PieceNetwork, fixes: &[(f64, Fix)]) -> Vec<usize> {
    let mut interpreter = TrackInterpreter::new();
    for (time_s, fix) in fixes {
        interpreter.push(network, *time_s, fix);
    }
    interpreter.driven_pieces(network)
}

fn project(origin: Coord, c: Coord) -> Point {
    let east = (c.lon - origin.lon) * METRES_PER_DEGREE * origin.lat.to_radians().cos();
    let north = (c.lat - origin.lat) * METRES_PER_DEGREE;
    [east, north]
}

fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divide_street;
    use crate::simulation::{PositionNoise, SimulatedVehicle, offset};

    const BASE: (f64, f64) = (8.0, 47.0);

    fn at(x: f64, y: f64) -> Coord {
        let (lon, lat) = offset(BASE.0, BASE.1, x, y);
        Coord { lon, lat }
    }

    fn fix_at(x: f64, y: f64) -> Fix {
        let c = at(x, y);
        Fix {
            lon: c.lon,
            lat: c.lat,
            accuracy_m: None,
        }
    }

    /// Streets given in metres east/north; returns the network and, per street,
    /// the range of its piece indices.
    fn network(streets: &[&[(f64, f64)]]) -> (PieceNetwork, Vec<std::ops::Range<usize>>) {
        let mut pieces = Vec::new();
        let mut ranges = Vec::new();
        for street in streets {
            let line: Vec<Coord> = street.iter().map(|&(x, y)| at(x, y)).collect();
            let start = pieces.len();
            pieces.extend(divide_street(&line));
            ranges.push(start..pieces.len());
        }
        (PieceNetwork::new(&pieces), ranges)
    }

    fn run(net: &PieceNetwork, fixes: &[(f64, f64, f64)]) -> Vec<usize> {
        let fixes: Vec<(f64, Fix)> = fixes.iter().map(|&(t, x, y)| (t, fix_at(x, y))).collect();
        interpret_track(net, &fixes)
    }

    /// A vehicle driving east along y = 0 from x = 0 at 10 m/s, one fix per second.
    fn drive_east(seed: u64, sigma_m: f64, metres: usize) -> Vec<(f64, Fix)> {
        let mut v = SimulatedVehicle::new(
            at(0.0, 0.0).lon,
            at(0.0, 0.0).lat,
            10.0,
            PositionNoise::new(seed, sigma_m),
        );
        (0..=metres / 10)
            .map(|i| {
                let f = v.fix();
                v.drive(1, 0, 1.0);
                (i as f64, f)
            })
            .collect()
    }

    const EAST_200: &[(f64, f64)] = &[(0.0, 0.0), (200.0, 0.0)];

    /// A side street that starts at a vertex in the middle of a main street piece (as OSM
    /// junctions do: the pieces are cut every ~10 m, not at the junctions).
    #[test]
    fn turning_into_a_side_street_marks_the_side_street() {
        let (net, ranges) = network(&[
            &[(0.0, 0.0), (45.0, 0.0), (100.0, 0.0)],
            &[(45.0, 0.0), (45.0, 60.0)],
        ]);
        let (main, side) = (ranges[0].clone(), ranges[1].clone());
        let mut fixes = Vec::new();
        // East along the main street at 10 m/s up to the junction, then north into the side street.
        for i in 0..=4 {
            fixes.push((f64::from(i), fix_at(f64::from(i) * 10.0, 0.0)));
        }
        for i in 1..=5 {
            fixes.push((4.5 + f64::from(i), fix_at(45.0, f64::from(i) * 10.0)));
        }
        let marked = interpret_track(&net, &fixes);
        assert!(
            side.clone().any(|p| marked.contains(&p)),
            "the side street is not marked: {marked:?}, main {main:?}, side {side:?}"
        );
    }

    #[test]
    fn turning_with_noisy_fixes_still_marks_the_side_street() {
        let (net, ranges) = network(&[
            &[(0.0, 0.0), (45.0, 0.0), (100.0, 0.0)],
            &[(45.0, 0.0), (45.0, 100.0)],
        ]);
        let side = ranges[1].clone();
        for seed in 1..=20 {
            let mut v = SimulatedVehicle::new(
                at(0.0, 0.0).lon,
                at(0.0, 0.0).lat,
                10.0,
                PositionNoise::new(seed, 5.0),
            );
            let mut i = TrackInterpreter::new();
            // 45 m east (4.5 s), then north: the true position turns on the spot.
            for t in 0..16 {
                let f = v.fix();
                i.push(&net, f64::from(t), &f);
                match t {
                    0..=3 => v.drive(1, 0, 1.0),
                    // The last 5 m to the junction, then north.
                    4 => {
                        v.drive(1, 0, 0.5);
                        v.drive(0, 1, 0.5);
                    }
                    _ => v.drive(0, 1, 1.0),
                }
            }
            let marked = i.driven_pieces(&net);
            let on_side = side.clone().filter(|p| marked.contains(p)).count();
            assert!(
                on_side >= 5,
                "seed {seed}: {on_side} side pieces, marked {marked:?}"
            );
        }
    }

    #[test]
    fn driving_along_a_street_marks_all_its_pieces() {
        let (net, ranges) = network(&[EAST_200]);
        let marked = interpret_track(&net, &drive_east(1, 0.0, 200));
        assert_eq!(marked, ranges[0].clone().collect::<Vec<_>>());
    }

    #[test]
    fn a_gap_between_two_reports_still_marks_the_pieces_between() {
        let (net, _) = network(&[&[(0.0, 0.0), (100.0, 0.0)]]);
        // 10 pieces of 10 m; 8 s between the reports.
        let marked = run(&net, &[(0.0, 4.0, 0.0), (8.0, 86.0, 0.0)]);
        assert_eq!(marked, (0..=8).collect::<Vec<_>>());
    }

    #[test]
    fn the_first_and_last_piece_count_by_the_share_driven() {
        let (net, _) = network(&[&[(0.0, 0.0), (100.0, 0.0)]]);
        // Begins 6 m into piece 0 (40 % driven), ends 4 m into piece 7 (40 %).
        let marked = run(&net, &[(0.0, 6.0, 0.0), (7.0, 74.0, 0.0)]);
        assert_eq!(marked, (1..=6).collect::<Vec<_>>());
        // Begins 4 m into piece 0 (60 %), ends 6 m into piece 7 (60 %).
        let marked = run(&net, &[(0.0, 4.0, 0.0), (7.0, 76.0, 0.0)]);
        assert_eq!(marked, (0..=7).collect::<Vec<_>>());
    }

    #[test]
    fn driven_shares_are_reported_per_piece() {
        let (net, _) = network(&[&[(0.0, 0.0), (100.0, 0.0)]]);
        let mut i = TrackInterpreter::new();
        i.push(&net, 0.0, &fix_at(6.0, 0.0));
        i.push(&net, 5.0, &fix_at(35.0, 0.0));
        assert!((i.driven_share(&net, 0) - 0.4).abs() < 0.01);
        assert!((i.driven_share(&net, 1) - 1.0).abs() < 0.01);
        assert!((i.driven_share(&net, 3) - 0.5).abs() < 0.01);
        assert!(i.driven_share(&net, 4).abs() < 0.01);
    }

    #[test]
    fn a_jump_along_the_street_is_ignored() {
        let (net, ranges) = network(&[&[(0.0, 0.0), (500.0, 0.0)]]);
        let mut v = SimulatedVehicle::new(
            at(0.0, 0.0).lon,
            at(0.0, 0.0).lat,
            10.0,
            PositionNoise::new(1, 0.0),
        );
        let mut i = TrackInterpreter::new();
        for t in 0..10 {
            if t == 5 {
                v.jump(300.0, 0.0);
            }
            let f = v.fix();
            let outcome = i.push(&net, f64::from(t), &f);
            assert_eq!(outcome == Outcome::Implausible, t == 5, "t = {t}");
            v.drive(1, 0, 1.0);
        }
        // Driven about 90 m: pieces up to x = 90, nothing near x = 300 + 50.
        let marked = i.driven_pieces(&net);
        assert!(marked.iter().all(|p| *p < 10), "{marked:?} of {ranges:?}");
        assert!(marked.len() >= 8);
    }

    #[test]
    fn a_position_that_is_close_in_a_straight_line_but_far_along_the_street_is_ignored() {
        // A U: 100 m along, 20 m sideways, 100 m back.
        let (net, ranges) = network(&[
            &[(0.0, 0.0), (100.0, 0.0)],
            &[(100.0, 0.0), (100.0, 20.0)],
            &[(100.0, 20.0), (0.0, 20.0)],
        ]);
        let mut i = TrackInterpreter::new();
        assert_eq!(i.push(&net, 0.0, &fix_at(0.0, 0.0)), Outcome::Started);
        // 20 m away in a straight line, 220 m along the streets, 5 s later.
        let out = i.push(&net, 5.0, &fix_at(0.0, 20.0));
        // It does not count on the far street; it may only snap back to the near one.
        assert_ne!(out, Outcome::Started);
        let marked = i.driven_pieces(&net);
        assert!(marked.iter().all(|p| !ranges[2].contains(p)), "{marked:?}");
        assert!(marked.is_empty());
    }

    #[test]
    fn positions_with_normal_inaccuracy_are_snapped_and_mark_the_pieces() {
        let (net, _) = network(&[EAST_200]);
        for seed in 1..=10 {
            let marked = interpret_track(&net, &drive_east(seed, 4.0, 200));
            // Pieces 1..=18 are driven in full; the ends depend on the noise.
            for p in 1..19 {
                assert!(marked.contains(&p), "seed {seed}: piece {p} in {marked:?}");
            }
        }
    }

    #[test]
    fn passing_a_parallel_street_marks_nothing_there() {
        let (net, ranges) = network(&[EAST_200, &[(0.0, 30.0), (200.0, 30.0)]]);
        for seed in 1..=10 {
            let marked = interpret_track(&net, &drive_east(seed, 4.0, 200));
            assert!(
                marked.iter().all(|p| !ranges[1].contains(p)),
                "seed {seed}: {marked:?}"
            );
            assert!(marked.len() >= 18);
        }
    }

    #[test]
    fn a_parallel_street_joined_far_away_is_not_marked_either() {
        let (net, ranges) = network(&[
            EAST_200,
            &[(200.0, 0.0), (200.0, 20.0)],
            &[(200.0, 20.0), (0.0, 20.0)],
        ]);
        for seed in 1..=10 {
            let marked = interpret_track(&net, &drive_east(seed, 3.0, 200));
            assert!(
                marked.iter().all(|p| !ranges[2].contains(p)),
                "seed {seed}: {marked:?}"
            );
        }
    }

    #[test]
    fn positions_beyond_the_snapping_distance_mark_nothing() {
        let (net, _) = network(&[&[(0.0, 0.0), (100.0, 0.0)]]);
        let near = SNAPPING_DISTANCE_M - 1.0;
        let far = SNAPPING_DISTANCE_M + 1.0;
        let mut i = TrackInterpreter::new();
        assert_eq!(i.push(&net, 0.0, &fix_at(10.0, near)), Outcome::Started);
        assert_eq!(i.push(&net, 1.0, &fix_at(20.0, far)), Outcome::NotSnapped);
    }

    #[test]
    fn the_interpretation_restarts_when_its_reference_position_was_wrong() {
        // Two streets that are not connected; the first position is on the wrong one.
        let (net, ranges) =
            network(&[&[(0.0, 500.0), (100.0, 500.0)], &[(0.0, 0.0), (200.0, 0.0)]]);
        let mut i = TrackInterpreter::new();
        i.push(&net, 0.0, &fix_at(50.0, 500.0));
        for t in 1..=12 {
            i.push(&net, f64::from(t), &fix_at(f64::from(t) * 10.0, 0.0));
        }
        let marked = i.driven_pieces(&net);
        assert!(marked.iter().all(|p| ranges[1].contains(p)));
        assert!(marked.len() >= 3, "{marked:?}");
    }

    #[test]
    fn invalid_positions_and_times_are_ignored() {
        let (net, _) = network(&[EAST_200]);
        let mut i = TrackInterpreter::new();
        let bad = Fix {
            lon: f64::NAN,
            lat: 0.0,
            accuracy_m: None,
        };
        assert_eq!(i.push(&net, 0.0, &bad), Outcome::Invalid);
        assert_eq!(i.push(&net, f64::NAN, &fix_at(0.0, 0.0)), Outcome::Invalid);
        assert!(i.driven_pieces(&net).is_empty());
    }

    #[test]
    fn crossing_streets_connect_and_a_turn_marks_both_streets() {
        let (net, ranges) =
            network(&[&[(0.0, 0.0), (100.0, 0.0)], &[(100.0, 0.0), (100.0, 100.0)]]);
        let marked = run(&net, &[(0.0, 0.0, 0.0), (12.0, 100.0, 100.0)]);
        assert_eq!(marked.len(), ranges[0].len() + ranges[1].len());
    }
}
