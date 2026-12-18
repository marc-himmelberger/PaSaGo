//! Area borders drawn along streets (PRD FR-3, FR-4).
//!
//! The Platform Admin draws an area's border as a polyline of points. A point is either
//! *snapped* (it lies on a street and is joined to the next snapped point by the shortest way
//! along the streets) or *free* (joined to the next point by a straight line, as in the open
//! country). The streets a border follows become border streets: their pieces are Border
//! Pieces and get halves for the area on each side (FR-4).
//!
//! The street network is the one of the pieces, connected like the GPS interpretation network
//! ([`crate::interpretation::PieceNetwork`]): pieces are joined where they share a vertex,
//! also in the middle of a piece. Pure geometry, no I/O.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use serde::{Deserialize, Serialize};

use crate::{Coord, PieceAssignment, Side, is_valid_polygon, piece_midpoint};

const M_PER_DEG: f64 = 111_320.0;
/// How far from a border piece's middle the side test looks (metres).
const SIDE_PROBE_M: f64 = 3.0;
/// A way along the streets longer than this many times the straight distance (plus
/// [`DETOUR_SLACK_M`]) is not taken as the border between two snapped points: it is drawn as a
/// straight line instead and the admin adds a point.
pub const MAX_DETOUR_FACTOR: f64 = 4.0;
/// See [`MAX_DETOUR_FACTOR`].
pub const DETOUR_SLACK_M: f64 = 120.0;

#[allow(clippy::cast_possible_truncation)]
fn key(c: Coord) -> (i64, i64) {
    ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64)
}

/// Metres east and north of `origin` (flat approximation, fine for a village).
fn xy(origin: Coord, c: Coord) -> (f64, f64) {
    (
        (c.lon - origin.lon) * origin.lat.to_radians().cos() * M_PER_DEG,
        (c.lat - origin.lat) * M_PER_DEG,
    )
}

/// A piece of the way between two snapped points, and whether the way runs against the
/// direction of the piece's geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RoutePiece {
    /// Index into the pieces the graph was built from.
    pub piece: usize,
    pub reversed: bool,
}

/// A stretch of one piece between two nodes of the network.
struct Edge {
    piece: usize,
    from: usize,
    to: usize,
    length_m: f64,
    /// Points from `from` to `to`, along the piece's geometry.
    coords: Vec<Coord>,
}

/// A position on a street where a border point can snap to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Snap {
    /// The network node the point snaps to (an end or junction of a piece).
    pub lon: f64,
    pub lat: f64,
    /// How far the tapped position was from the street (metres).
    pub distance_m: f64,
}

/// The street network of one street data version, prepared for snapping and routing.
pub struct StreetGraph {
    pieces: Vec<Vec<Coord>>,
    nodes: Vec<Coord>,
    node_of: HashMap<(i64, i64), usize>,
    edges: Vec<Edge>,
    /// Edge indexes at each node.
    at: Vec<Vec<usize>>,
    /// Per piece: its nodes as (vertex index, node).
    piece_nodes: Vec<Vec<(usize, usize)>>,
}

impl StreetGraph {
    /// Builds the network from the pieces' geometries (piece `i` is the `i`-th).
    #[must_use]
    pub fn new(pieces: &[Vec<Coord>]) -> Self {
        let mut users: HashMap<(i64, i64), usize> = HashMap::new();
        for piece in pieces.iter().filter(|p| p.len() >= 2) {
            let mut seen: Vec<_> = piece.iter().map(|&c| key(c)).collect();
            seen.sort_unstable();
            seen.dedup();
            for k in seen {
                *users.entry(k).or_insert(0) += 1;
            }
        }
        let mut graph = Self {
            pieces: pieces.to_vec(),
            nodes: Vec::new(),
            node_of: HashMap::new(),
            edges: Vec::new(),
            at: Vec::new(),
            piece_nodes: vec![Vec::new(); pieces.len()],
        };
        for (index, piece) in pieces.iter().enumerate() {
            if piece.len() < 2 {
                continue;
            }
            let last = piece.len() - 1;
            let mut on_piece: Vec<(usize, usize)> = Vec::new();
            for (i, &c) in piece.iter().enumerate() {
                let junction = i == 0 || i == last || users.get(&key(c)).copied().unwrap_or(0) >= 2;
                if junction {
                    let node = graph.node(c);
                    if on_piece.last().is_none_or(|&(_, n)| n != node) {
                        on_piece.push((i, node));
                    }
                }
            }
            for w in on_piece.windows(2) {
                let coords = piece[w[0].0..=w[1].0].to_vec();
                let length_m = coords
                    .windows(2)
                    .map(|s| {
                        let (a, b) = (xy(coords[0], s[0]), xy(coords[0], s[1]));
                        (b.0 - a.0).hypot(b.1 - a.1)
                    })
                    .sum();
                let edge = graph.edges.len();
                graph.at[w[0].1].push(edge);
                graph.at[w[1].1].push(edge);
                graph.edges.push(Edge {
                    piece: index,
                    from: w[0].1,
                    to: w[1].1,
                    length_m,
                    coords,
                });
            }
            graph.piece_nodes[index] = on_piece;
        }
        graph
    }

    fn node(&mut self, c: Coord) -> usize {
        let k = key(c);
        if let Some(&n) = self.node_of.get(&k) {
            return n;
        }
        self.nodes.push(c);
        self.at.push(Vec::new());
        self.node_of.insert(k, self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    /// Snaps a position to the street network: the node (end or junction of a piece) next to
    /// the nearest street point within `max_m`. `None` if no street is that close.
    #[must_use]
    pub fn snap(&self, at: Coord, max_m: f64) -> Option<Snap> {
        let p = (0.0, 0.0);
        let mut best: Option<(f64, usize, usize, f64)> = None; // distance, piece, segment, t
        for (index, piece) in self.pieces.iter().enumerate() {
            for (s, w) in piece.windows(2).enumerate() {
                let (a, b) = (xy(at, w[0]), xy(at, w[1]));
                let len2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    (((p.0 - a.0) * (b.0 - a.0) + (p.1 - a.1) * (b.1 - a.1)) / len2).clamp(0.0, 1.0)
                };
                let q = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                let d = q.0.hypot(q.1);
                if d <= max_m && best.is_none_or(|(bd, ..)| d < bd) {
                    best = Some((d, index, s, t));
                }
            }
        }
        let (distance_m, piece, segment, t) = best?;
        // The node nearest to the snapped street point, measured along the piece.
        let geometry = &self.pieces[piece];
        let segment_len = |i: usize| {
            let (a, b) = (
                xy(geometry[i], geometry[i]),
                xy(geometry[i], geometry[i + 1]),
            );
            (b.0 - a.0).hypot(b.1 - a.1)
        };
        let along = |vertex: usize| -> f64 { (0..vertex).map(segment_len).sum() };
        let here = along(segment) + t * segment_len(segment);
        let node = self.piece_nodes[piece]
            .iter()
            .map(|&(vertex, node)| (node, (along(vertex) - here).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        let c = self.nodes[node];
        Some(Snap {
            lon: c.lon,
            lat: c.lat,
            distance_m,
        })
    }

    /// The shortest way along the streets between two snapped points (nodes returned by
    /// [`snap`](Self::snap)): the points to draw (including both ends) and the pieces it
    /// follows, in order. Ties are broken by node and edge order, so the result is stable.
    /// `None` if the points are not nodes, not connected, or the way is a detour (see
    /// [`MAX_DETOUR_FACTOR`]).
    #[must_use]
    pub fn route(&self, from: Coord, to: Coord) -> Option<(Vec<Coord>, Vec<RoutePiece>)> {
        let (&a, &b) = (self.node_of.get(&key(from))?, self.node_of.get(&key(to))?);
        if a == b {
            return Some((vec![self.nodes[a]], Vec::new()));
        }
        let mut cost = vec![f64::INFINITY; self.nodes.len()];
        let mut via: Vec<Option<(usize, usize)>> = vec![None; self.nodes.len()]; // (edge, previous node)
        let mut heap = BinaryHeap::new();
        cost[a] = 0.0;
        heap.push(Queued(0.0, a));
        while let Some(Queued(c, n)) = heap.pop() {
            if n == b {
                break;
            }
            if c > cost[n] {
                continue;
            }
            for &e in &self.at[n] {
                let edge = &self.edges[e];
                let m = if edge.from == n { edge.to } else { edge.from };
                let next = c + edge.length_m;
                if next < cost[m] {
                    cost[m] = next;
                    via[m] = Some((e, n));
                    heap.push(Queued(next, m));
                }
            }
        }
        if !cost[b].is_finite() {
            return None;
        }
        let (pa, pb) = (xy(from, self.nodes[a]), xy(from, self.nodes[b]));
        let straight = (pb.0 - pa.0).hypot(pb.1 - pa.1);
        if cost[b] > straight * MAX_DETOUR_FACTOR + DETOUR_SLACK_M {
            return None;
        }
        let mut steps = Vec::new();
        let mut n = b;
        while let Some((e, previous)) = via[n] {
            steps.push((e, previous));
            n = previous;
        }
        steps.reverse();
        let mut coords = vec![self.nodes[a]];
        let mut pieces: Vec<RoutePiece> = Vec::new();
        for (e, previous) in steps {
            let edge = &self.edges[e];
            let reversed = edge.from != previous;
            if reversed {
                coords.extend(edge.coords.iter().rev().skip(1));
            } else {
                coords.extend(edge.coords.iter().skip(1));
            }
            if !pieces.iter().any(|p| p.piece == edge.piece) {
                pieces.push(RoutePiece {
                    piece: edge.piece,
                    reversed,
                });
            }
        }
        Some((coords, pieces))
    }
}

/// Heap entry ordered by lowest cost, then lowest node (stable ties).
struct Queued(f64, usize);

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Queued {}
impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

/// One point of a drawn border.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BorderVertex {
    pub lon: f64,
    pub lat: f64,
    /// Snapped: on a street, joined to the next snapped point along the streets.
    pub snapped: bool,
}

/// How a segment between two border points is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    /// Along streets: its pieces are border pieces.
    Street,
    /// A straight line.
    Free,
}

/// The line between two consecutive border points.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BorderSegment {
    pub kind: SegmentKind,
    /// Both end points and the street vertices in between.
    pub coords: Vec<[f64; 2]>,
    pub pieces: Vec<RoutePiece>,
}

/// A drawn border resolved against the streets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BorderPlan {
    /// The ring of the area polygon (open: the first point is not repeated at the end).
    pub ring: Vec<[f64; 2]>,
    pub segments: Vec<BorderSegment>,
}

impl BorderPlan {
    /// The pieces the border runs along, once each, with the direction of the first use.
    #[must_use]
    pub fn border_pieces(&self) -> Vec<RoutePiece> {
        let mut out: Vec<RoutePiece> = Vec::new();
        for p in self.segments.iter().flat_map(|s| &s.pieces) {
            if !out.iter().any(|o| o.piece == p.piece) {
                out.push(*p);
            }
        }
        out
    }
}

/// Resolves a border: between two consecutive snapped points the shortest way along the
/// streets, otherwise a straight line. With `closed` the last point is also joined to the
/// first one.
#[must_use]
pub fn plan_border(graph: &StreetGraph, vertices: &[BorderVertex], closed: bool) -> BorderPlan {
    let at = |v: &BorderVertex| Coord {
        lon: v.lon,
        lat: v.lat,
    };
    let pairs: Vec<(&BorderVertex, &BorderVertex)> = if closed && vertices.len() >= 2 {
        (0..vertices.len())
            .map(|i| (&vertices[i], &vertices[(i + 1) % vertices.len()]))
            .collect()
    } else {
        vertices.windows(2).map(|w| (&w[0], &w[1])).collect()
    };
    let mut segments = Vec::with_capacity(pairs.len());
    for (a, b) in pairs {
        let routed = if a.snapped && b.snapped {
            graph.route(at(a), at(b))
        } else {
            None
        };
        segments.push(match routed {
            Some((coords, pieces)) => BorderSegment {
                kind: SegmentKind::Street,
                coords: coords.iter().map(|c| [c.lon, c.lat]).collect(),
                pieces,
            },
            None => BorderSegment {
                kind: SegmentKind::Free,
                coords: vec![[a.lon, a.lat], [b.lon, b.lat]],
                pieces: Vec::new(),
            },
        });
    }
    let mut ring: Vec<[f64; 2]> = Vec::new();
    for s in &segments {
        for &c in &s.coords {
            if ring.last() != Some(&c) {
                ring.push(c);
            }
        }
    }
    if closed && ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    if segments.is_empty() {
        ring = vertices.iter().map(|v| [v.lon, v.lat]).collect();
    }
    BorderPlan { ring, segments }
}

/// The point `metres` to the given side of the piece, seen from its middle in the direction
/// of its geometry.
fn beside(piece: &[Coord], side: Side, metres: f64) -> Option<Coord> {
    let mid = piece_midpoint(piece)?;
    // The segment the middle lies on: the one nearest to it.
    let (a, b) = piece
        .windows(2)
        .map(|w| (xy(mid, w[0]), xy(mid, w[1]), w))
        .min_by(|x, y| {
            let d = |s: &((f64, f64), (f64, f64), &[Coord])| {
                let (a, b) = (s.0, s.1);
                let len2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    ((-a.0 * (b.0 - a.0) - a.1 * (b.1 - a.1)) / len2).clamp(0.0, 1.0)
                };
                (a.0 + (b.0 - a.0) * t).hypot(a.1 + (b.1 - a.1) * t)
            };
            d(x).total_cmp(&d(y))
        })
        .map(|(a, b, _)| (a, b))?;
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    if len == 0.0 {
        return None;
    }
    let (dx, dy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    // Left of the direction of travel is (-dy, dx).
    let sign = if side == Side::Left { 1.0 } else { -1.0 };
    let (x, y) = (-dy * sign * metres, dx * sign * metres);
    Some(Coord {
        lon: mid.lon + x / (mid.lat.to_radians().cos() * M_PER_DEG),
        lat: mid.lat + y / M_PER_DEG,
    })
}

fn polygon_contains(polygon: &[Coord], c: Coord) -> bool {
    use geo::{Contains, LineString, Point, Polygon};
    if !is_valid_polygon(polygon) {
        return false;
    }
    let ring: LineString<f64> = polygon.iter().map(|c| (c.lon, c.lat)).collect();
    Polygon::new(ring, vec![]).contains(&Point::new(c.lon, c.lat))
}

/// On which side of a piece (seen in the direction of its geometry) the polygon lies, if it
/// lies on exactly one: a border piece runs along the polygon's edge.
#[must_use]
pub fn side_of_polygon(piece: &[Coord], polygon: &[Coord]) -> Option<Side> {
    let inside =
        |side| beside(piece, side, SIDE_PROBE_M).is_some_and(|c| polygon_contains(polygon, c));
    match (inside(Side::Left), inside(Side::Right)) {
        (true, false) => Some(Side::Left),
        (false, true) => Some(Side::Right),
        _ => None,
    }
}

/// The assignment of a border piece once `new_area` (with `polygon`) is drawn along it: the
/// side facing the polygon belongs to the new area; the other side keeps what the piece
/// had there (its half, or the whole area it belonged to), else the first of `others` whose
/// polygon covers that side. `None` if the polygon lies on neither or both sides.
#[must_use]
pub fn border_assignment(
    piece: &[Coord],
    previous: PieceAssignment,
    new_area: i64,
    polygon: &[Coord],
    others: &[(i64, &[Coord])],
) -> Option<PieceAssignment> {
    let side = side_of_polygon(piece, polygon)?;
    let other = match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    };
    let kept = match previous {
        PieceAssignment::Whole(a) => Some(a),
        PieceAssignment::Halves { left, right } => {
            if other == Side::Left {
                left
            } else {
                right
            }
        }
        PieceAssignment::Unassigned => None,
    }
    .filter(|&a| a != new_area)
    .or_else(|| {
        let probe = beside(piece, other, SIDE_PROBE_M)?;
        others
            .iter()
            .find(|(id, ring)| *id != new_area && polygon_contains(ring, probe))
            .map(|&(id, _)| id)
    });
    Some(if side == Side::Left {
        PieceAssignment::Halves {
            left: Some(new_area),
            right: kept,
        }
    } else {
        PieceAssignment::Halves {
            left: kept,
            right: Some(new_area),
        }
    })
}

#[derive(Deserialize)]
struct WirePiece {
    geometry: Vec<[f64; 2]>,
}

/// For the browser and the server: a street graph from a JSON list of `{geometry: [[lon, lat]]}`.
///
/// # Errors
/// If the JSON is not of the expected shape.
pub fn graph_from_json(pieces_json: &str) -> Result<StreetGraph, serde_json::Error> {
    let wire: Vec<WirePiece> = serde_json::from_str(pieces_json)?;
    let pieces: Vec<Vec<Coord>> = wire
        .into_iter()
        .map(|p| {
            p.geometry
                .into_iter()
                .map(|[lon, lat]| Coord { lon, lat })
                .collect()
        })
        .collect();
    Ok(StreetGraph::new(&pieces))
}

/// [`StreetGraph::snap`] with JSON out (`null` if nothing is near).
///
/// # Errors
/// If the result cannot be serialised.
pub fn snap_json(
    graph: &StreetGraph,
    lon: f64,
    lat: f64,
    max_m: f64,
) -> Result<String, serde_json::Error> {
    serde_json::to_string(&graph.snap(Coord { lon, lat }, max_m))
}

/// [`plan_border`] on a JSON list of vertices, with JSON out.
///
/// # Errors
/// If the vertices are not valid JSON of the expected shape.
pub fn plan_border_json(
    graph: &StreetGraph,
    vertices_json: &str,
    closed: bool,
) -> Result<String, serde_json::Error> {
    let vertices: Vec<BorderVertex> = serde_json::from_str(vertices_json)?;
    serde_json::to_string(&plan_border(graph, &vertices, closed))
}

#[derive(Deserialize)]
struct WireAssignment {
    area_id: Option<i64>,
    left_area_id: Option<i64>,
    right_area_id: Option<i64>,
}

#[derive(Deserialize)]
struct WireArea {
    id: i64,
    polygon: Vec<[f64; 2]>,
}

#[derive(Serialize)]
struct PreviewHalves {
    piece: usize,
    left: Option<i64>,
    right: Option<i64>,
}

/// The halves a closed border would give its border pieces as a new area (id 0), for the
/// editor's preview: the same decision the server takes when the area is saved. Pieces are
/// those of the graph; `assignments_json` is `[{area_id, left_area_id, right_area_id}]` per
/// piece and `areas_json` is `[{id, polygon}]`.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn preview_json(
    graph: &StreetGraph,
    vertices_json: &str,
    assignments_json: &str,
    areas_json: &str,
) -> Result<String, serde_json::Error> {
    let vertices: Vec<BorderVertex> = serde_json::from_str(vertices_json)?;
    let assignments: Vec<WireAssignment> = serde_json::from_str(assignments_json)?;
    let areas: Vec<WireArea> = serde_json::from_str(areas_json)?;
    let rings: Vec<(i64, Vec<Coord>)> = areas
        .into_iter()
        .map(|a| {
            let ring = a
                .polygon
                .into_iter()
                .map(|[lon, lat]| Coord { lon, lat })
                .collect();
            (a.id, ring)
        })
        .collect();
    let others: Vec<(i64, &[Coord])> = rings.iter().map(|(id, r)| (*id, r.as_slice())).collect();
    let plan = plan_border(graph, &vertices, true);
    let polygon: Vec<Coord> = plan
        .ring
        .iter()
        .map(|&[lon, lat]| Coord { lon, lat })
        .collect();
    let halves: Vec<PreviewHalves> = plan
        .border_pieces()
        .iter()
        .filter_map(|r| {
            let a = assignments.get(r.piece)?;
            let previous = if a.left_area_id.is_some() || a.right_area_id.is_some() {
                PieceAssignment::Halves {
                    left: a.left_area_id,
                    right: a.right_area_id,
                }
            } else {
                a.area_id
                    .map_or(PieceAssignment::Unassigned, PieceAssignment::Whole)
            };
            match border_assignment(&graph.pieces[r.piece], previous, 0, &polygon, &others)? {
                PieceAssignment::Halves { left, right } => Some(PreviewHalves {
                    piece: r.piece,
                    left,
                    right,
                }),
                _ => None,
            }
        })
        .collect();
    serde_json::to_string(&halves)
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

    fn line(points: &[(f64, f64)]) -> Vec<Coord> {
        points.iter().map(|&(e, n)| c(e, n)).collect()
    }

    /// A main street east-west (x 0..60, y 0) in six 10 m pieces, a side street north from
    /// x = 30 to (30, 30), and a parallel lane at y = 30 from (0, 30) to (60, 30) that joins
    /// the main street through the side street and two connectors at both ends.
    fn village() -> Vec<Vec<Coord>> {
        let mut pieces: Vec<Vec<Coord>> = (0..6)
            .map(|i| line(&[(f64::from(i) * 10.0, 0.0), (f64::from(i + 1) * 10.0, 0.0)]))
            .collect();
        pieces.push(line(&[(30.0, 0.0), (30.0, 30.0)])); // 6: side street
        pieces.push(line(&[(0.0, 30.0), (30.0, 30.0), (60.0, 30.0)])); // 7: lane, bends at the side street
        pieces.push(line(&[(0.0, 0.0), (0.0, 30.0)])); // 8: west connector
        pieces.push(line(&[(60.0, 0.0), (60.0, 30.0)])); // 9: east connector
        pieces
    }

    fn v(e: f64, n: f64, snapped: bool) -> BorderVertex {
        let p = c(e, n);
        BorderVertex {
            lon: p.lon,
            lat: p.lat,
            snapped,
        }
    }

    #[test]
    fn a_position_near_a_street_snaps_to_its_nearest_node() {
        let g = StreetGraph::new(&village());
        let s = g.snap(c(41.0, 6.0), 10.0).unwrap();
        assert_eq!(
            (key(Coord {
                lon: s.lon,
                lat: s.lat
            })),
            key(c(40.0, 0.0))
        );
        assert!((s.distance_m - 6.0).abs() < 0.2);
        // Too far from every street.
        assert!(g.snap(c(15.0, 15.0), 10.0).is_none());
    }

    #[test]
    fn the_route_follows_the_shortest_way_along_the_streets() {
        let g = StreetGraph::new(&village());
        let (coords, pieces) = g.route(c(10.0, 0.0), c(40.0, 0.0)).unwrap();
        assert_eq!(coords.len(), 4);
        assert_eq!(
            pieces.iter().map(|p| p.piece).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert!(pieces.iter().all(|p| !p.reversed));
        // The other direction runs against the pieces' geometry.
        let (_, back) = g.route(c(40.0, 0.0), c(10.0, 0.0)).unwrap();
        assert_eq!(back.iter().map(|p| p.piece).collect::<Vec<_>>(), [3, 2, 1]);
        assert!(back.iter().all(|p| p.reversed));
    }

    #[test]
    fn a_side_street_joined_at_a_shared_vertex_is_reachable_mid_piece() {
        // The lane (piece 7) bends at (30, 30) where the side street ends: it is a node.
        let g = StreetGraph::new(&village());
        let (_, pieces) = g.route(c(30.0, 0.0), c(60.0, 30.0)).unwrap();
        // Up the side street, then along the lane (partly) to the east end.
        assert_eq!(pieces.iter().map(|p| p.piece).collect::<Vec<_>>(), [6, 7]);
    }

    #[test]
    fn the_shorter_of_two_ways_wins_and_ties_are_stable() {
        let g = StreetGraph::new(&village());
        // (0,0) to (60,0): straight along the main street (60 m), not around by the lane (120 m).
        let (_, pieces) = g.route(c(0.0, 0.0), c(60.0, 0.0)).unwrap();
        assert_eq!(pieces.len(), 6);
        // (0,30) to (60,0): two equally long ways (30+30+... via the main street or the lane):
        // the same one every time.
        let first = g.route(c(0.0, 30.0), c(60.0, 0.0)).unwrap().1;
        for _ in 0..5 {
            assert_eq!(g.route(c(0.0, 30.0), c(60.0, 0.0)).unwrap().1, first);
        }
    }

    #[test]
    fn unconnected_or_unsnapped_points_have_no_route() {
        let mut pieces = village();
        pieces.push(line(&[(500.0, 0.0), (510.0, 0.0)]));
        let g = StreetGraph::new(&pieces);
        assert!(g.route(c(0.0, 0.0), c(510.0, 0.0)).is_none());
        assert!(
            g.route(c(0.0, 0.0), c(5.0, 0.0)).is_none(),
            "5 m is not a node"
        );
    }

    #[test]
    fn a_long_detour_is_not_a_route() {
        // Two parallel streets 20 m apart joined only 600 m away.
        let g = StreetGraph::new(&[
            line(&[(0.0, 0.0), (600.0, 0.0)]),
            line(&[(0.0, 20.0), (600.0, 20.0)]),
            line(&[(600.0, 0.0), (600.0, 20.0)]),
        ]);
        assert!(g.route(c(0.0, 0.0), c(0.0, 20.0)).is_none());
    }

    #[test]
    fn a_border_mixes_street_routes_and_free_lines() {
        let g = StreetGraph::new(&village());
        let vertices = [
            v(-40.0, 0.0, false),
            v(0.0, 0.0, true),
            v(30.0, 0.0, true),
            v(30.0, -50.0, false),
        ];
        let plan = plan_border(&g, &vertices, false);
        let kinds: Vec<_> = plan.segments.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [SegmentKind::Free, SegmentKind::Street, SegmentKind::Free]
        );
        // The snapped stretch runs over three pieces; the ring has the street vertices.
        assert_eq!(
            plan.border_pieces()
                .iter()
                .map(|p| p.piece)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(plan.ring.len(), 6);
    }

    #[test]
    fn closing_joins_the_last_point_to_the_first() {
        let g = StreetGraph::new(&village());
        let vertices = [
            v(0.0, 0.0, true),
            v(60.0, 0.0, true),
            v(60.0, 30.0, true),
            v(0.0, 30.0, true),
        ];
        let plan = plan_border(&g, &vertices, true);
        assert_eq!(plan.segments.len(), 4);
        assert!(plan.segments.iter().all(|s| s.kind == SegmentKind::Street));
        // Round the block by streets: main street, east connector, lane, west connector.
        assert_eq!(plan.border_pieces().len(), 6 + 1 + 1 + 1);
        assert_ne!(plan.ring.first(), plan.ring.last());
        assert!(is_valid_polygon(
            &plan
                .ring
                .iter()
                .map(|&[lon, lat]| Coord { lon, lat })
                .collect::<Vec<_>>()
        ));
    }

    #[test]
    fn a_street_that_cannot_be_routed_is_drawn_free() {
        let g = StreetGraph::new(&village());
        let plan = plan_border(&g, &[v(0.0, 0.0, true), v(7.0, 0.0, true)], false);
        assert_eq!(plan.segments[0].kind, SegmentKind::Free);
    }

    fn polygon_north_of_main_street() -> Vec<Coord> {
        line(&[(-20.0, 0.0), (80.0, 0.0), (80.0, 100.0), (-20.0, 100.0)])
    }

    #[test]
    fn the_polygon_side_of_a_piece_is_found_in_the_pieces_own_direction() {
        let poly = polygon_north_of_main_street();
        // Running east, north is left; running west, north is right.
        let east = line(&[(10.0, 0.0), (20.0, 0.0)]);
        let west = line(&[(20.0, 0.0), (10.0, 0.0)]);
        assert_eq!(side_of_polygon(&east, &poly), Some(Side::Left));
        assert_eq!(side_of_polygon(&west, &poly), Some(Side::Right));
        // A piece far inside has the polygon on both sides.
        assert_eq!(
            side_of_polygon(&line(&[(10.0, 50.0), (20.0, 50.0)]), &poly),
            None
        );
    }

    #[test]
    fn the_new_area_gets_the_polygon_side_and_the_other_side_keeps_its_area() {
        let poly = polygon_north_of_main_street();
        let south = line(&[(-20.0, -100.0), (80.0, -100.0), (80.0, 0.0), (-20.0, 0.0)]);
        let piece = line(&[(10.0, 0.0), (20.0, 0.0)]);
        let new = |previous, others: &[(i64, &[Coord])]| {
            border_assignment(&piece, previous, 7, &poly, others)
        };
        let halves = |left, right| Some(PieceAssignment::Halves { left, right });
        // Previously whole in area 3: it stays on the south (right) side.
        assert_eq!(
            new(PieceAssignment::Whole(3), &[]),
            halves(Some(7), Some(3))
        );
        // Unassigned, but area 4's polygon covers the south side.
        assert_eq!(
            new(PieceAssignment::Unassigned, &[(4, &south)]),
            halves(Some(7), Some(4))
        );
        // Unassigned and nothing south: the other half stays free.
        assert_eq!(new(PieceAssignment::Unassigned, &[]), halves(Some(7), None));
        // Already has halves from an earlier area: the free side is filled, the old half stays.
        assert_eq!(
            new(
                PieceAssignment::Halves {
                    left: None,
                    right: Some(5)
                },
                &[]
            ),
            halves(Some(7), Some(5))
        );
        // A piece that is not on the polygon's edge is no border piece.
        let inner = line(&[(10.0, 50.0), (20.0, 50.0)]);
        assert_eq!(
            border_assignment(&inner, PieceAssignment::Unassigned, 7, &poly, &[]),
            None
        );
    }

    #[test]
    fn the_preview_gives_the_halves_the_server_will_save() {
        let pieces = village();
        let g = StreetGraph::new(&pieces);
        // North of the main street, closed over open country.
        let vertices = serde_json::to_string(&[
            v(0.0, 0.0, true),
            v(60.0, 0.0, true),
            v(60.0, 80.0, false),
            v(0.0, 80.0, false),
        ])
        .unwrap();
        let none = serde_json::to_string(&vec![
            serde_json::json!({"area_id": null, "left_area_id": null, "right_area_id": null});
            pieces.len()
        ])
        .unwrap();
        let out = preview_json(&g, &vertices, &none, "[]").unwrap();
        let halves: serde_json::Value = serde_json::from_str(&out).unwrap();
        let halves = halves.as_array().unwrap();
        assert_eq!(halves.len(), 6);
        // The main street runs east: north is left, the new area is 0.
        assert!(
            halves
                .iter()
                .all(|h| h["left"] == 0 && h["right"].is_null())
        );
    }
}
