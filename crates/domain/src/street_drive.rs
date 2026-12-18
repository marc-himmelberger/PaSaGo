//! Street-following steering of a simulated vehicle (demo mode, PRD FR-41, issue #28):
//! the vehicle stays on the geometry of the pieces. Forward/back moves it along the
//! street it is on, across the boundaries of pieces; at a junction the steering
//! (left/right/none) chooses the branch. Pure and deterministic.

use std::collections::HashMap;

use crate::Coord;

const METRES_PER_DEGREE: f64 = 111_320.0;
/// Safety bound for one move across many tiny pieces.
const MAX_STEPS: usize = 10_000;
/// A turn key pressed this far before a junction (or held less) is forgotten.
const TURN_MEMORY_M: f64 = 60.0;
/// A branch at least this far from straight on counts as a turn, not as a bend.
const TURN_MIN_ANGLE: f64 = 20.0 * std::f64::consts::PI / 180.0;

type Point = [f64; 2];

fn node_key(c: Coord) -> (i64, i64) {
    #[allow(clippy::cast_possible_truncation)]
    ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64)
}

#[derive(Debug, Clone)]
struct Edge {
    points: Vec<Point>,
    /// Distance along the edge at each point.
    cumulative: Vec<f64>,
    length_m: f64,
    /// Node at the first and at the last point.
    ends: [usize; 2],
}

/// Where the vehicle is: on `edge`, `along_m` from its first point, facing the last point
/// (`facing` 1) or the first point (`facing` -1).
#[derive(Debug, Clone, Copy)]
struct Spot {
    edge: usize,
    along_m: f64,
    facing: i8,
}

/// The street network a simulated vehicle drives on (the geometries of the pieces; pieces
/// sharing an end point are connected) and the vehicle's place on it.
#[derive(Debug, Clone)]
pub struct StreetFollower {
    origin: Coord,
    edges: Vec<Edge>,
    /// Per node: the edge ends that meet there, as `(edge, end)` with `end` 0 (first point) or 1.
    nodes: Vec<Vec<(usize, usize)>>,
    spot: Option<Spot>,
    /// The last turn key (-1 A, 1 D) not yet used at a junction: a key pressed a moment too
    /// early or late still counts, like an indicator.
    pending_turn: i8,
    /// Distance driven since the pending turn was last pressed.
    turn_age_m: f64,
}

impl StreetFollower {
    /// The network of the given geometries (`lon`/`lat`). Geometries with fewer than two
    /// points are ignored.
    #[must_use]
    pub fn new(geometries: &[Vec<Coord>]) -> Self {
        let origin = geometries
            .iter()
            .flatten()
            .next()
            .copied()
            .unwrap_or(Coord { lon: 0.0, lat: 0.0 });
        // Every geometry without repeated consecutive points.
        let lines: Vec<Vec<Coord>> = geometries
            .iter()
            .map(|g| {
                let mut line: Vec<Coord> = Vec::with_capacity(g.len());
                for &c in g {
                    if line.last().is_none_or(|&l| node_key(l) != node_key(c)) {
                        line.push(c);
                    }
                }
                line
            })
            .filter(|g| g.len() >= 2)
            .collect();
        // A vertex used by two or more geometries (or twice by one) is a junction, also where it
        // lies in the middle of a piece: pieces cut a street at fixed lengths, not at junctions.
        let mut uses: HashMap<(i64, i64), usize> = HashMap::new();
        for line in &lines {
            for &c in line {
                *uses.entry(node_key(c)).or_insert(0) += 1;
            }
        }
        let mut node_ids: HashMap<(i64, i64), usize> = HashMap::new();
        let mut nodes: Vec<Vec<(usize, usize)>> = Vec::new();
        let mut edges = Vec::new();
        for line in &lines {
            let last = line.len() - 1;
            let mut start = 0;
            for i in 1..=last {
                if i < last && uses[&node_key(line[i])] < 2 {
                    continue;
                }
                let geometry = &line[start..=i];
                start = i;
                let points: Vec<Point> = geometry.iter().map(|&c| project(origin, c)).collect();
                let mut cumulative = vec![0.0];
                for w in points.windows(2) {
                    cumulative.push(cumulative[cumulative.len() - 1] + dist(w[0], w[1]));
                }
                let index = edges.len();
                let mut ends = [0, 0];
                for (end, c) in [(0, geometry[0]), (1, geometry[geometry.len() - 1])] {
                    let id = *node_ids.entry(node_key(c)).or_insert_with(|| {
                        nodes.push(Vec::new());
                        nodes.len() - 1
                    });
                    nodes[id].push((index, end));
                    ends[end] = id;
                }
                edges.push(Edge {
                    length_m: cumulative[cumulative.len() - 1],
                    points,
                    cumulative,
                    ends,
                });
            }
        }
        Self {
            origin,
            edges,
            nodes,
            spot: None,
            pending_turn: 0,
            turn_age_m: 0.0,
        }
    }

    /// Whether there is no street to drive on.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }

    /// Puts the vehicle on the street point nearest to `lon`/`lat`, facing the direction of
    /// the piece's geometry. Returns `false` if there is no street.
    pub fn place(&mut self, lon: f64, lat: f64) -> bool {
        let target = project(self.origin, Coord { lon, lat });
        let mut best: Option<(f64, Spot)> = None;
        for (index, edge) in self.edges.iter().enumerate() {
            for (i, w) in edge.points.windows(2).enumerate() {
                let (t, d) = nearest_on_segment(w[0], w[1], target);
                if best.is_none_or(|(b, _)| d < b) {
                    let seg_len = edge.cumulative[i + 1] - edge.cumulative[i];
                    best = Some((
                        d,
                        Spot {
                            edge: index,
                            along_m: edge.cumulative[i] + t * seg_len,
                            facing: 1,
                        },
                    ));
                }
            }
        }
        self.spot = best.map(|(_, s)| s);
        self.spot.is_some()
    }

    /// Takes the vehicle off the network (it was moved freely); the next `place` starts again.
    pub fn leave(&mut self) {
        self.spot = None;
    }

    /// Whether the vehicle is on the network.
    #[must_use]
    pub fn is_placed(&self) -> bool {
        self.spot.is_some()
    }

    /// The vehicle's position (`lon`, `lat`), if it is on the network.
    #[must_use]
    pub fn position(&self) -> Option<(f64, f64)> {
        let s = self.spot?;
        let p = point_at(&self.edges[s.edge], s.along_m);
        let c = unproject(self.origin, p);
        Some((c.lon, c.lat))
    }

    /// The direction the vehicle faces, in degrees clockwise from north (0 to 360), if it is on
    /// the network. It keeps facing that way while backing up (S).
    #[must_use]
    pub fn heading_deg(&self) -> Option<f64> {
        let s = self.spot?;
        let edge = &self.edges[s.edge];
        let i = edge
            .cumulative
            .windows(2)
            .position(|w| s.along_m <= w[1])
            .unwrap_or(edge.points.len().saturating_sub(2));
        let (a, b) = (edge.points[i], edge.points[i + 1]);
        let (east, north) = (
            f64::from(s.facing) * (b[0] - a[0]),
            f64::from(s.facing) * (b[1] - a[1]),
        );
        Some(east.atan2(north).to_degrees().rem_euclid(360.0))
    }

    /// Drives `distance_m` metres. `forward` is 1 (W) to drive on in the facing direction,
    /// -1 (S) to back up, 0 to stand. At a junction `turn` -1 (A) takes the leftmost branch,
    /// 1 (D) the rightmost, 0 the straightest; at a dead end the vehicle stops.
    pub fn drive(&mut self, forward: i8, turn: i8, distance_m: f64) {
        let forward = forward.signum();
        let turn = turn.signum();
        let Some(mut spot) = self.spot else { return };
        if turn != 0 {
            self.pending_turn = turn;
            self.turn_age_m = 0.0;
        }
        if forward == 0 || !distance_m.is_finite() || distance_m <= 0.0 {
            return;
        }
        let mut remaining = distance_m;
        for _ in 0..MAX_STEPS {
            let edge = &self.edges[spot.edge];
            let dir = spot.facing * forward;
            let (end, target) = if dir > 0 {
                (1, edge.length_m)
            } else {
                (0, 0.0)
            };
            let room = (target - spot.along_m).abs();
            if remaining <= room {
                spot.along_m += f64::from(dir) * remaining;
                break;
            }
            spot.along_m = target;
            remaining -= room;
            let arrival = arrival_vector(edge, dir);
            let Some((next, next_end)) =
                self.branch(edge.ends[end], (spot.edge, end), arrival, self.pending_turn)
            else {
                break;
            };
            // Only a real junction uses the turn; the ends of pieces are not.
            if self.nodes[edge.ends[end]].len() >= 3 {
                self.pending_turn = 0;
            }
            let enter_dir: i8 = if next_end == 0 { 1 } else { -1 };
            spot = Spot {
                edge: next,
                along_m: if next_end == 0 {
                    0.0
                } else {
                    self.edges[next].length_m
                },
                facing: enter_dir * forward,
            };
        }
        self.spot = Some(spot);
        self.turn_age_m += distance_m;
        if self.turn_age_m > TURN_MEMORY_M {
            self.pending_turn = 0;
        }
    }

    /// The edge end to continue on at `node`, arriving over `from` with travel vector `arrival`.
    fn branch(
        &self,
        node: usize,
        from: (usize, usize),
        arrival: Point,
        turn: i8,
    ) -> Option<(usize, usize)> {
        let mut options: Vec<(f64, (usize, usize))> = Vec::new();
        for &(edge, end) in &self.nodes[node] {
            if (edge, end) == from {
                continue;
            }
            let leaving = leaving_vector(&self.edges[edge], end);
            // Positive: to the left of the travel direction.
            let angle = (arrival[0] * leaving[1] - arrival[1] * leaving[0])
                .atan2(arrival[0] * leaving[0] + arrival[1] * leaving[1]);
            options.push((angle, (edge, end)));
        }
        let by = |score: &dyn Fn(f64) -> f64, keep: &dyn Fn(f64) -> bool| {
            options
                .iter()
                .filter(|(a, _)| keep(*a))
                .min_by(|x, y| score(x.0).total_cmp(&score(y.0)))
                .map(|&(_, e)| e)
        };
        if turn != 0 {
            // A is left (positive angle), D right.
            let side = -f64::from(turn);
            let on_side = |a: f64| a * side > 0.0;
            // A real turn if there is one on that side, else the gentle bend that way.
            let turned = by(&|a| a.abs(), &|a| on_side(a) && a.abs() >= TURN_MIN_ANGLE)
                .or_else(|| by(&|a| -a.abs(), &|a| on_side(a)));
            if turned.is_some() {
                return turned;
            }
        }
        by(&f64::abs, &|_| true)
    }
}

/// Parses the geometries as JSON: a list of lines, each a list of `[lon, lat]`.
///
/// # Errors
/// If the text is not JSON of that shape.
pub fn streets_from_json(json: &str) -> Result<Vec<Vec<Coord>>, serde_json::Error> {
    let lines: Vec<Vec<[f64; 2]>> = serde_json::from_str(json)?;
    Ok(lines
        .into_iter()
        .map(|l| l.into_iter().map(|[lon, lat]| Coord { lon, lat }).collect())
        .collect())
}

fn project(origin: Coord, c: Coord) -> Point {
    [
        (c.lon - origin.lon) * METRES_PER_DEGREE * origin.lat.to_radians().cos(),
        (c.lat - origin.lat) * METRES_PER_DEGREE,
    ]
}

fn unproject(origin: Coord, p: Point) -> Coord {
    Coord {
        lon: origin.lon + p[0] / (METRES_PER_DEGREE * origin.lat.to_radians().cos()),
        lat: origin.lat + p[1] / METRES_PER_DEGREE,
    }
}

fn dist(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The point at `along_m` on the edge.
fn point_at(edge: &Edge, along_m: f64) -> Point {
    let along = along_m.clamp(0.0, edge.length_m);
    let i = edge
        .cumulative
        .partition_point(|&c| c <= along)
        .clamp(1, edge.points.len() - 1);
    let (a, b) = (edge.points[i - 1], edge.points[i]);
    let seg = edge.cumulative[i] - edge.cumulative[i - 1];
    let t = if seg > 0.0 {
        (along - edge.cumulative[i - 1]) / seg
    } else {
        0.0
    };
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Direction of travel when arriving at the end of the edge that `dir` heads for (`dir` 1:
/// last point, -1: first point): the last segment travelled. Not normalised.
fn arrival_vector(edge: &Edge, dir: i8) -> Point {
    let n = edge.points.len();
    let (a, b) = if dir > 0 {
        (edge.points[n - 2], edge.points[n - 1])
    } else {
        (edge.points[1], edge.points[0])
    };
    [b[0] - a[0], b[1] - a[1]]
}

/// Direction of travel when leaving the edge at `end` (0: first point, 1: last point)
/// into it: the first segment travelled. Not normalised.
fn leaving_vector(edge: &Edge, end: usize) -> Point {
    let n = edge.points.len();
    let (a, b) = if end == 0 {
        (edge.points[0], edge.points[1])
    } else {
        (edge.points[n - 1], edge.points[n - 2])
    };
    [b[0] - a[0], b[1] - a[1]]
}

/// Parameter (0..=1) and distance of the point of segment `a`-`b` nearest to `p`.
fn nearest_on_segment(a: Point, b: Point, p: Point) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (t, dist([a[0] + dx * t, a[1] + dy * t], p))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LON: f64 = 8.0;
    const LAT: f64 = 47.0;
    /// 0.001 degrees of latitude in metres: 111.32 m.
    const STEP: f64 = 0.001;

    fn c(east: f64, north: f64) -> Coord {
        Coord {
            lon: LON + east * STEP,
            lat: LAT + north * STEP,
        }
    }

    fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
        let north = (b.1 - a.1) * METRES_PER_DEGREE;
        let east = (b.0 - a.0) * METRES_PER_DEGREE * LAT.to_radians().cos();
        east.hypot(north)
    }

    /// A street going north in two pieces, with a street crossing it east-west in the middle.
    fn crossing() -> StreetFollower {
        StreetFollower::new(&[
            vec![c(0.0, 0.0), c(0.0, 1.0)],
            vec![c(0.0, 1.0), c(0.0, 2.0)],
            vec![c(-1.0, 1.0), c(0.0, 1.0)],
            vec![c(0.0, 1.0), c(1.0, 1.0)],
        ])
    }

    fn started(mut f: StreetFollower) -> StreetFollower {
        assert!(f.place(LON, LAT));
        f
    }

    #[test]
    fn forward_follows_the_street_by_the_distance() {
        let mut f = started(crossing());
        f.drive(1, 0, 50.0);
        let p = f.position().unwrap();
        assert!(metres(p, (LON, LAT)) > 49.9 && metres(p, (LON, LAT)) < 50.1);
        assert!((p.0 - LON).abs() < 1e-9, "left the street");
    }

    #[test]
    fn straight_on_at_a_crossing_without_steering() {
        let mut f = started(crossing());
        f.drive(1, 0, 150.0);
        let p = f.position().unwrap();
        assert!((p.0 - LON).abs() < 1e-9, "left the street");
        assert!(p.1 > LAT + STEP, "did not pass the crossing");
    }

    #[test]
    fn a_turn_key_chooses_the_branch_at_a_crossing() {
        // 111 m to the crossing, then 50 m on.
        let mut left = started(crossing());
        left.drive(1, -1, 111.32 + 50.0);
        let (lon, lat) = left.position().unwrap();
        assert!(lon < LON, "A did not turn west");
        assert!((lat - (LAT + STEP)).abs() < 1e-9);

        let mut right = started(crossing());
        right.drive(1, 1, 111.32 + 50.0);
        assert!(right.position().unwrap().0 > LON, "D did not turn east");
    }

    #[test]
    fn the_heading_follows_the_street_and_the_turns() {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        let mut f = started(crossing());
        assert!(near(f.heading_deg().unwrap(), 0.0), "north at the start");
        // A at the crossing turns left: west (270 degrees), D right: east (90 degrees).
        f.drive(1, -1, 111.32 + 20.0);
        assert!(
            near(f.heading_deg().unwrap(), 270.0),
            "{:?}",
            f.heading_deg()
        );
        // Backing up keeps facing the same way.
        f.drive(-1, 0, 10.0);
        assert!(near(f.heading_deg().unwrap(), 270.0));
        let mut g = started(crossing());
        g.drive(1, 1, 111.32 + 20.0);
        assert!(
            near(g.heading_deg().unwrap(), 90.0),
            "{:?}",
            g.heading_deg()
        );
    }

    #[test]
    fn a_and_d_stay_left_and_right_of_the_car_after_turning_before() {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        // Main street north at x 0; a street west at y 1 meets a second street (x -1) there.
        let grid = || {
            StreetFollower::new(&[
                vec![c(0.0, 0.0), c(0.0, 1.0)],
                vec![c(0.0, 1.0), c(0.0, 2.0)],
                vec![c(-1.0, 1.0), c(0.0, 1.0)],
                vec![c(0.0, 1.0), c(1.0, 1.0)],
                vec![c(-1.0, 0.0), c(-1.0, 1.0)],
                vec![c(-1.0, 1.0), c(-1.0, 2.0)],
            ])
        };
        // A (left) at the first crossing: west. A again at the second: south (left of west).
        let mut f = started(grid());
        f.drive(1, -1, 111.32 + 20.0);
        assert!(near(f.heading_deg().unwrap(), 270.0));
        f.drive(1, -1, 111.32);
        assert!(
            near(f.heading_deg().unwrap(), 180.0),
            "{:?}",
            f.heading_deg()
        );
        // D (right) at the first crossing: east. D at the second would go south (right of east),
        // and after A then D the car faces north again (west, then right of west is north).
        let mut g = started(grid());
        g.drive(1, -1, 111.32 + 20.0);
        g.drive(1, 1, 111.32);
        assert!(near(g.heading_deg().unwrap(), 0.0), "{:?}", g.heading_deg());
    }

    #[test]
    fn backwards_returns_along_the_street_and_stops_at_the_dead_end() {
        let mut f = started(crossing());
        f.drive(1, 0, 60.0);
        f.drive(-1, 0, 20.0);
        let p = f.position().unwrap();
        assert!((metres(p, (LON, LAT)) - 40.0).abs() < 0.1);
        f.drive(-1, 0, 1000.0);
        assert!(
            metres(f.position().unwrap(), (LON, LAT)) < 0.01,
            "passed the dead end"
        );
        f.drive(1, 0, 1000.0);
        assert!(
            (f.position().unwrap().1 - (LAT + 2.0 * STEP)).abs() < 1e-9,
            "passed the other end"
        );
    }

    #[test]
    fn a_turn_when_backing_up_is_seen_from_the_travel_direction() {
        let mut f = started(crossing());
        f.drive(1, 0, 222.64);
        // Facing north at the top; backing south, the east branch lies to the left.
        f.drive(-1, -1, 111.32 + 30.0);
        assert!(
            f.position().unwrap().0 > LON,
            "A while backing south should go east"
        );
    }

    #[test]
    fn placing_snaps_to_the_nearest_street_and_standing_does_not_move() {
        let mut f = crossing();
        assert!(f.place(LON + 0.00001, LAT + STEP * 1.5));
        let before = f.position().unwrap();
        assert!((before.0 - LON).abs() < 1e-9);
        f.drive(0, 1, 100.0);
        assert_eq!(f.position().unwrap(), before);
    }

    #[test]
    fn the_branch_is_judged_by_its_first_segment_not_its_last() {
        // Branch A leaves to the east but ends up far north; branch B leaves to the north.
        let mut f = StreetFollower::new(&[
            vec![c(0.0, 0.0), c(0.0, 1.0)],
            vec![c(0.0, 1.0), c(1.0, 1.0), c(1.0, 3.0), c(0.0, 3.0)],
            vec![c(0.0, 1.0), c(-1.0, 1.0)],
        ]);
        assert!(f.place(LON, LAT));
        // Right turn: the east-leaving branch although its last segment runs west.
        f.drive(1, 1, 111.32 + 50.0);
        assert!(f.position().unwrap().0 > LON);
    }

    /// One long piece going north through (0,1), a side street ending at its middle vertex.
    fn t_junction() -> StreetFollower {
        StreetFollower::new(&[
            vec![c(0.0, 0.0), c(0.0, 1.0), c(0.0, 2.0)],
            vec![c(1.0, 1.0), c(0.0, 1.0)],
        ])
    }

    #[test]
    fn a_street_ending_at_a_middle_vertex_of_a_piece_is_a_junction() {
        let mut f = started(t_junction());
        f.drive(1, 1, 111.32 + 50.0);
        let (lon, lat) = f.position().unwrap();
        assert!(lon > LON, "D did not turn east into the side street");
        assert!((lat - (LAT + STEP)).abs() < 1e-9);
    }

    #[test]
    fn a_crossing_inside_two_pieces_is_a_junction() {
        let mut f = StreetFollower::new(&[
            vec![c(0.0, 0.0), c(0.0, 1.0), c(0.0, 2.0)],
            vec![c(-1.0, 1.0), c(0.0, 1.0), c(1.0, 1.0)],
        ]);
        assert!(f.place(LON, LAT));
        f.drive(1, -1, 111.32 + 50.0);
        assert!(f.position().unwrap().0 < LON, "A did not turn west");
    }

    #[test]
    fn a_turn_key_pressed_shortly_before_the_junction_still_turns() {
        let mut f = started(t_junction());
        f.drive(1, 0, 100.0);
        // The key is held only after most of the way; the next junction takes it.
        f.drive(1, 1, 5.0);
        f.drive(1, 0, 50.0);
        assert!(
            f.position().unwrap().0 > LON,
            "the pressed turn was forgotten"
        );
    }

    #[test]
    fn a_turn_to_the_other_side_replaces_a_pending_one_and_straight_on_is_kept_without_one() {
        let mut f = started(t_junction());
        f.drive(1, 1, 5.0);
        f.drive(1, -1, 5.0);
        // Left is not offered here: straight on.
        f.drive(1, 0, 120.0);
        let (lon, lat) = f.position().unwrap();
        assert!((lon - LON).abs() < 1e-9 && lat > LAT + STEP);
    }

    #[test]
    fn a_turn_key_picks_the_side_even_when_a_gentle_bend_is_straighter() {
        // The street bends slightly left; the side street goes right. D must take the side street,
        // A the bend.
        let build = || {
            started(StreetFollower::new(&[
                vec![c(0.0, 0.0), c(0.0, 1.0)],
                vec![c(0.0, 1.0), c(-0.1, 2.0)],
                vec![c(0.0, 1.0), c(1.0, 1.0)],
            ]))
        };
        let mut right = build();
        right.drive(1, 1, 111.32 + 50.0);
        assert!(right.position().unwrap().0 > LON);
        let mut left = build();
        left.drive(1, -1, 111.32 + 50.0);
        assert!(left.position().unwrap().0 < LON);
        assert!(left.position().unwrap().1 > LAT + STEP);
    }

    #[test]
    fn a_turn_key_tapped_while_standing_counts_at_the_next_junction() {
        let mut f = started(t_junction());
        f.drive(1, 0, 90.0);
        f.drive(0, 1, 2.5);
        f.drive(1, 0, 40.0);
        assert!(
            f.position().unwrap().0 > LON,
            "the tapped turn was forgotten"
        );
    }

    #[test]
    fn a_turn_key_is_not_used_up_at_the_ends_of_pieces() {
        // The side street is 55 m on; the street is cut into pieces of 11 m before.
        let pieces: Vec<Vec<Coord>> = (0..11)
            .map(|i| vec![c(0.0, f64::from(i) * 0.1), c(0.0, f64::from(i + 1) * 0.1)])
            .collect();
        let mut all = pieces;
        all.push(vec![c(0.0, 0.5), c(1.0, 0.5)]);
        let mut f = started(StreetFollower::new(&all));
        f.drive(1, 1, 20.0);
        f.drive(1, 0, 40.0);
        assert!(
            f.position().unwrap().0 > LON,
            "the turn was used up on a piece end"
        );
    }

    #[test]
    fn no_streets_means_no_placing() {
        let mut f = StreetFollower::new(&[]);
        assert!(f.is_empty());
        assert!(!f.place(LON, LAT));
        assert_eq!(f.position(), None);
    }

    #[test]
    fn streets_are_read_from_json() {
        let s = streets_from_json("[[[8.0,47.0],[8.0,47.001]]]").unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(
            s[0][1],
            Coord {
                lon: 8.0,
                lat: 47.001
            }
        );
        assert!(streets_from_json("nope").is_err());
    }
}
