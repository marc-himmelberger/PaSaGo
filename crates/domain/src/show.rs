//! The planner of Show Mode (glossary): simulated vehicles carry out a whole collection by
//! themselves. They leave the Collection Point, drive to the nearest open street of their area,
//! collect slowly with frequent stops, unload at the Collection Point when full, help in other
//! areas once their own is collected, control what others mainly collected and finally meet at
//! the Collection Point again.
//!
//! Pure and deterministic. What gets marked comes from the real GPS interpretation
//! ([`crate::run::Run`]) fed with the vehicles' noisy positions; the planner only decides where
//! to drive. Time is simulated: [`Show::step`] advances it by as much as the caller likes.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use serde::Serialize;

use crate::oplog::{OperationKind, PieceTarget};
use crate::position::Fix;
use crate::run::{Run, RunMode, RunPiece, target_for};
use crate::simulation::PositionNoise;
use crate::{Coord, PieceAssignment, Side, polyline_length_m};

const METRES_PER_DEGREE: f64 = 111_320.0;
/// Simulated time is advanced in steps of at most this many seconds, one position each.
const SUBSTEP_S: f64 = 1.0;
/// A way to the next street longer than this is a drive without collecting (Stop, then Start).
const TRANSIT_M: f64 = 40.0;
/// Vehicles avoid streets this close to another vehicle's target while there is other work.
const SPREAD_M: f64 = 60.0;
/// How much farther than the nearest street a vehicle goes to keep that distance.
const SPREAD_DETOUR_M: f64 = 300.0;
/// A building farther than this from every street is nobody's to collect from.
const HOUSE_REACH_M: f64 = 40.0;
/// Longest stop for a single building, however large.
const HOUSE_STOP_MAX_S: f64 = 300.0;
/// Pause before a vehicle with nothing to do looks again.
const IDLE_S: f64 = 30.0;

/// How the simulated vehicles behave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShowConfig {
    /// Speed while collecting (30 km/h).
    pub collect_mps: f64,
    /// Speed between places and while controlling (50 km/h).
    pub drive_mps: f64,
    /// Stop at a building of median size; larger ones take proportionally longer.
    pub house_stop_s: f64,
    /// Without any buildings: distance collected between two stops.
    pub stop_every_m: f64,
    pub stop_s: f64,
    /// Newly collected street length that fills a vehicle.
    pub capacity_m: f64,
    pub unload_s: f64,
    /// Time between the departures of two vehicles.
    pub depart_gap_s: f64,
    /// Standard deviation of the position noise per axis.
    pub noise_m: f64,
}

impl Default for ShowConfig {
    fn default() -> Self {
        Self {
            collect_mps: 30.0 / 3.6,
            drive_mps: 50.0 / 3.6,
            house_stop_s: 30.0,
            stop_every_m: 15.0,
            stop_s: 30.0,
            capacity_m: 600.0,
            unload_s: 600.0,
            depart_gap_s: 20.0,
            noise_m: 2.0,
        }
    }
}

/// What a vehicle is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    /// Waiting at the Collection Point (before leaving, or for work).
    Waiting,
    Driving,
    Collecting,
    /// Standing still to load paper.
    Loading,
    Returning,
    Unloading,
    Controlling,
    /// Back at the Collection Point, everything done.
    Finished,
}

/// Something the simulated team does that goes into the operation log.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShowEvent {
    /// Index of the vehicle.
    pub vehicle: usize,
    pub operation: OperationKind,
}

/// One vehicle as the page draws it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct VehicleView {
    pub lon: f64,
    pub lat: f64,
    /// Degrees clockwise from north.
    pub heading: f64,
    pub activity: Activity,
    pub area_id: Option<i64>,
    /// How full the vehicle is, 0 to 1.
    pub load: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Open,
    Collected,
    Controlled,
}

/// A piece, or one half of a border piece, that has to be collected and controlled.
#[derive(Debug, Clone)]
struct Item {
    side: Option<Side>,
    area: i64,
    length_m: f64,
    status: Status,
    collector: Option<usize>,
    /// Time it takes to load the paper of the buildings here.
    load_s: f64,
}

struct Edge {
    ends: [usize; 2],
    length_m: f64,
}

/// The ways a vehicle can drive: the pieces, cut at shared vertices, and straight links
/// between parts of the network that do not touch.
struct Roads {
    nodes: Vec<Coord>,
    edges: Vec<Edge>,
    adjacent: Vec<Vec<usize>>,
    /// Per piece: its nodes in the order of its geometry.
    piece_nodes: Vec<Vec<usize>>,
    /// Per node: the pieces that pass it.
    node_pieces: Vec<Vec<usize>>,
}

fn metres(a: Coord, b: Coord) -> f64 {
    let east = (b.lon - a.lon) * METRES_PER_DEGREE * a.lat.to_radians().cos();
    east.hypot((b.lat - a.lat) * METRES_PER_DEGREE)
}

fn node_key(c: Coord) -> (i64, i64) {
    #[allow(clippy::cast_possible_truncation)]
    ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64)
}

impl Roads {
    fn new(pieces: &[RunPiece]) -> Self {
        let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
        let mut roads = Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            adjacent: Vec::new(),
            piece_nodes: Vec::new(),
            node_pieces: Vec::new(),
        };
        // Every vertex is a node: that also connects side streets that start mid-piece.
        for (index, piece) in pieces.iter().enumerate() {
            let mut on_piece: Vec<usize> = Vec::new();
            for &c in &piece.geometry {
                let id = *ids.entry(node_key(c)).or_insert_with(|| {
                    roads.nodes.push(c);
                    roads.adjacent.push(Vec::new());
                    roads.node_pieces.push(Vec::new());
                    roads.nodes.len() - 1
                });
                if on_piece.last() != Some(&id) {
                    if let Some(&before) = on_piece.last() {
                        roads.link(before, id);
                    }
                    on_piece.push(id);
                    if roads.node_pieces[id].last() != Some(&index) {
                        roads.node_pieces[id].push(index);
                    }
                }
            }
            roads.piece_nodes.push(on_piece);
        }
        roads.connect_parts();
        roads
    }

    fn link(&mut self, a: usize, b: usize) {
        let edge = self.edges.len();
        self.edges.push(Edge {
            ends: [a, b],
            length_m: metres(self.nodes[a], self.nodes[b]),
        });
        self.adjacent[a].push(edge);
        self.adjacent[b].push(edge);
    }

    /// Links every separate part to the first one by the shortest straight line.
    fn connect_parts(&mut self) {
        loop {
            let reached = self.distances(0);
            let (inside, outside): (Vec<usize>, Vec<usize>) =
                (0..self.nodes.len()).partition(|&n| reached[n].is_finite());
            let Some(&start) = outside.first() else {
                return;
            };
            let part = self.distances(start);
            let link = outside
                .iter()
                .filter(|&&n| part[n].is_finite())
                .flat_map(|&a| inside.iter().map(move |&b| (a, b)))
                .min_by(|x, y| {
                    metres(self.nodes[x.0], self.nodes[x.1])
                        .total_cmp(&metres(self.nodes[y.0], self.nodes[y.1]))
                });
            let Some((a, b)) = link else {
                return;
            };
            self.link(a, b);
        }
    }

    fn distances(&self, from: usize) -> Vec<f64> {
        let mut out = vec![f64::INFINITY; self.nodes.len()];
        if from < out.len() {
            self.search(from, |node, distance, _| {
                out[node] = distance;
                false
            });
        }
        out
    }

    /// Visits the nodes in ascending distance from `from` until `visit` returns true. `visit`
    /// also gets the node each one is reached from.
    fn search(&self, from: usize, mut visit: impl FnMut(usize, f64, &[usize]) -> bool) {
        // Distances in millimetres, so the queue can order them.
        let mut best = vec![u64::MAX; self.nodes.len()];
        let mut before = vec![usize::MAX; self.nodes.len()];
        let mut queue = BinaryHeap::from([Reverse((0_u64, from))]);
        best[from] = 0;
        while let Some(Reverse((d, node))) = queue.pop() {
            if d > best[node] {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            if visit(node, d as f64 / 1000.0, &before) {
                return;
            }
            for &e in &self.adjacent[node] {
                let edge = &self.edges[e];
                let next = if edge.ends[0] == node {
                    edge.ends[1]
                } else {
                    edge.ends[0]
                };
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let through = d + (edge.length_m * 1000.0).round() as u64;
                if through < best[next] {
                    best[next] = through;
                    before[next] = node;
                    queue.push(Reverse((through, next)));
                }
            }
        }
    }

    /// The shortest way from `from` to `to`, both included.
    fn path(&self, from: usize, to: usize) -> Vec<usize> {
        let mut path = vec![to];
        self.search(from, |node, _, before| {
            if node != to {
                return false;
            }
            let mut at = to;
            while at != from && before[at] != usize::MAX {
                at = before[at];
                path.push(at);
            }
            true
        });
        path.reverse();
        path
    }

    fn length(&self, path: &[usize]) -> f64 {
        path.windows(2)
            .map(|w| metres(self.nodes[w[0]], self.nodes[w[1]]))
            .sum()
    }
}

/// A way to drive: at `speed`, collecting or controlling if `run` is set.
struct Leg {
    /// Points still ahead.
    points: Vec<Coord>,
    next: usize,
    speed_mps: f64,
    run: Option<RunMode>,
    activity: Activity,
    /// The piece this leg is for; it counts as driven when the leg ends.
    target: Option<usize>,
}

struct Vehicle {
    at: Coord,
    node: usize,
    heading: f64,
    legs: Vec<Leg>,
    pause_s: f64,
    activity: Activity,
    area: Option<i64>,
    load_m: f64,
    since_stop_m: f64,
    run: Run,
    /// The mode of the run that is going, if any.
    running: Option<RunMode>,
    target: Option<usize>,
    noise: PositionNoise,
    returning: bool,
    done: bool,
}

/// A whole simulated collection.
pub struct Show {
    config: ShowConfig,
    pieces: Vec<RunPiece>,
    by_key: HashMap<(i64, i64), usize>,
    roads: Roads,
    items: Vec<Item>,
    piece_items: Vec<Vec<usize>>,
    areas: Vec<i64>,
    home: usize,
    vehicles: Vec<Vehicle>,
    clock_s: f64,
    /// Whether the stops follow the buildings ([`Show::add_buildings`]).
    houses: bool,
}

impl Show {
    /// A show on `pieces` (`excluded[i]`: piece `i` needs no work), the areas of the layout,
    /// the Collection Point and `vehicles` vehicles, one per area and the rest sharing from the
    /// first area on.
    #[must_use]
    pub fn new(
        pieces: Vec<RunPiece>,
        excluded: &[bool],
        areas: Vec<i64>,
        collection_point: Coord,
        vehicles: usize,
        config: ShowConfig,
        seed: u64,
    ) -> Self {
        let roads = Roads::new(&pieces);
        let mut items = Vec::new();
        let mut piece_items = vec![Vec::new(); pieces.len()];
        let mut by_key = HashMap::new();
        for (index, piece) in pieces.iter().enumerate() {
            by_key.insert((piece.way, piece.index), index);
            if excluded.get(index).copied().unwrap_or(false) || piece.geometry.len() < 2 {
                continue;
            }
            let length = polyline_length_m(&piece.geometry);
            let parts = match piece.assignment {
                PieceAssignment::Unassigned => vec![],
                PieceAssignment::Whole(area) => vec![(None, area, length)],
                PieceAssignment::Halves { left, right } => {
                    [(Side::Left, left), (Side::Right, right)]
                        .into_iter()
                        .filter_map(|(side, area)| area.map(|a| (Some(side), a, length / 2.0)))
                        .collect()
                }
            };
            for (side, area, length_m) in parts {
                piece_items[index].push(items.len());
                items.push(Item {
                    side,
                    area,
                    length_m,
                    status: Status::Open,
                    collector: None,
                    load_s: 0.0,
                });
            }
        }
        let home = (0..roads.nodes.len())
            .min_by(|&a, &b| {
                metres(collection_point, roads.nodes[a])
                    .total_cmp(&metres(collection_point, roads.nodes[b]))
            })
            .unwrap_or(0);
        let start = roads.nodes.get(home).copied().unwrap_or(collection_point);
        let vehicles = (0..vehicles)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let wait = config.depart_gap_s * i as f64;
                Vehicle {
                    at: start,
                    node: home,
                    heading: 0.0,
                    legs: Vec::new(),
                    pause_s: wait,
                    activity: Activity::Waiting,
                    area: None,
                    load_m: 0.0,
                    since_stop_m: 0.0,
                    run: Run::new(RunMode::Collect, pieces.clone()),
                    running: None,
                    target: None,
                    noise: PositionNoise::new(seed.wrapping_add(i as u64), config.noise_m),
                    returning: false,
                    done: false,
                }
            })
            .collect();
        Self {
            config,
            pieces,
            by_key,
            roads,
            items,
            piece_items,
            areas,
            home,
            vehicles,
            clock_s: 0.0,
            houses: false,
        }
    }

    /// Lets the stops follow the buildings (their outlines): every building belongs to the
    /// nearest street, on its side of a border street, and the vehicle that collects there
    /// stops for it. A building of median size takes [`ShowConfig::house_stop_s`], others in
    /// proportion to their area.
    pub fn add_buildings(&mut self, outlines: &[Vec<Coord>]) {
        let cell = |c: Coord| {
            #[allow(clippy::cast_possible_truncation)]
            (
                (c.lon * 1000.0).floor() as i64,
                (c.lat * 1000.0).floor() as i64,
            )
        };
        // The pieces with work by the cells (about 100 m) their points lie in.
        let mut near: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, piece) in self.pieces.iter().enumerate() {
            if self.piece_items[index].is_empty() {
                continue;
            }
            for &c in &piece.geometry {
                let list = near.entry(cell(c)).or_default();
                if list.last() != Some(&index) {
                    list.push(index);
                }
            }
        }
        let mut houses: Vec<(usize, f64)> = Vec::new();
        for outline in outlines {
            let Some((middle, area_m2)) = centre_and_area(outline) else {
                continue;
            };
            let (x, y) = cell(middle);
            let best = (-1..=1)
                .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
                .filter_map(|key| near.get(&key))
                .flatten()
                .map(|&p| (p, beside(&self.pieces[p].geometry, middle)))
                .min_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.0.cmp(&b.0)));
            let Some((piece, (distance, side))) = best else {
                continue;
            };
            if distance > HOUSE_REACH_M {
                continue;
            }
            let items = &self.piece_items[piece];
            let item = items
                .iter()
                .find(|&&i| self.items[i].side == Some(side))
                .unwrap_or(&items[0]);
            houses.push((*item, area_m2));
        }
        if houses.is_empty() {
            return;
        }
        let mut sizes: Vec<f64> = houses.iter().map(|h| h.1).collect();
        sizes.sort_by(f64::total_cmp);
        let median = f64::midpoint(sizes[(sizes.len() - 1) / 2], sizes[sizes.len() / 2]);
        for (item, area_m2) in houses {
            self.items[item].load_s +=
                (self.config.house_stop_s * area_m2 / median).min(HOUSE_STOP_MAX_S);
        }
        self.houses = true;
    }

    /// Advances the simulated time and returns what the teams did, in order.
    pub fn step(&mut self, seconds: f64) -> Vec<ShowEvent> {
        let mut events = Vec::new();
        let mut left = if seconds.is_finite() { seconds } else { 0.0 };
        while left > 1e-9 && !self.finished() {
            let dt = left.min(SUBSTEP_S);
            left -= dt;
            self.clock_s += dt;
            for v in 0..self.vehicles.len() {
                self.advance(v, dt, &mut events);
            }
        }
        events
    }

    /// Whether every vehicle is back at the Collection Point with nothing left to do.
    #[must_use]
    pub fn finished(&self) -> bool {
        self.vehicles.iter().all(|v| v.done) || self.items.is_empty()
    }

    /// Simulated seconds since the start.
    #[must_use]
    pub fn clock_s(&self) -> f64 {
        self.clock_s
    }

    #[must_use]
    pub fn vehicles(&self) -> Vec<VehicleView> {
        self.vehicles
            .iter()
            .map(|v| VehicleView {
                lon: v.at.lon,
                lat: v.at.lat,
                heading: v.heading,
                activity: v.activity,
                area_id: v.area,
                load: (v.load_m / self.config.capacity_m).clamp(0.0, 1.0),
            })
            .collect()
    }

    fn advance(&mut self, v: usize, dt: f64, events: &mut Vec<ShowEvent>) {
        if self.vehicles[v].done {
            return;
        }
        if self.vehicles[v].pause_s > 0.0 {
            self.vehicles[v].pause_s -= dt;
            return;
        }
        if self.vehicles[v].legs.is_empty() {
            self.decide(v, events);
            if self.vehicles[v].legs.is_empty() {
                return;
            }
        }
        self.drive(v, dt, events);
    }

    /// Moves a vehicle along its first leg for `dt` seconds.
    fn drive(&mut self, v: usize, dt: f64, events: &mut Vec<ShowEvent>) {
        let mode = self.vehicles[v].legs[0].run;
        if self.vehicles[v].running != mode {
            if let Some(mode) = mode {
                // Start: the drive here must not count.
                self.vehicles[v].run.restart(mode);
                self.vehicles[v].running = Some(mode);
                self.report(v, events);
            } else {
                self.vehicles[v].running = None;
            }
        }
        let vehicle = &mut self.vehicles[v];
        let leg = &mut vehicle.legs[0];
        vehicle.activity = leg.activity;
        let mut budget = leg.speed_mps * dt;
        let mut moved = 0.0;
        while budget > 1e-9 && leg.next < leg.points.len() {
            let to = leg.points[leg.next];
            let d = metres(vehicle.at, to);
            if d > 1e-6 {
                let east = (to.lon - vehicle.at.lon) * vehicle.at.lat.to_radians().cos();
                vehicle.heading = east
                    .atan2(to.lat - vehicle.at.lat)
                    .to_degrees()
                    .rem_euclid(360.0);
            }
            if d <= budget {
                vehicle.at = to;
                leg.next += 1;
                budget -= d;
                moved += d;
            } else {
                let t = budget / d;
                vehicle.at = Coord {
                    lon: vehicle.at.lon + (to.lon - vehicle.at.lon) * t,
                    lat: vehicle.at.lat + (to.lat - vehicle.at.lat) * t,
                };
                moved += budget;
                budget = 0.0;
            }
        }
        let arrived = leg.next >= leg.points.len();
        let target = leg.target;
        if mode.is_some() {
            self.report(v, events);
        }
        if mode == Some(RunMode::Collect) && !self.houses {
            let vehicle = &mut self.vehicles[v];
            vehicle.since_stop_m += moved;
            if vehicle.since_stop_m >= self.config.stop_every_m {
                vehicle.since_stop_m = 0.0;
                vehicle.pause_s = self.config.stop_s;
                vehicle.activity = Activity::Loading;
            }
        }
        if arrived {
            self.vehicles[v].legs.remove(0);
            // What the positions did not mark (noise, very short pieces), the team taps.
            if let (Some(piece), Some(mode)) = (target, mode) {
                let tap = target_for(&self.pieces[piece], self.vehicles[v].area);
                self.apply(v, mode, vec![tap], events);
                self.vehicles[v].target = None;
            }
        }
    }

    /// Feeds the vehicle's noisy position to its run and applies what that marks.
    fn report(&mut self, v: usize, events: &mut Vec<ShowEvent>) {
        let vehicle = &mut self.vehicles[v];
        let Some(mode) = vehicle.running else {
            return;
        };
        let (east, north) = vehicle.noise.next_offset();
        let fix = Fix {
            lon: vehicle.at.lon + east / (METRES_PER_DEGREE * vehicle.at.lat.to_radians().cos()),
            lat: vehicle.at.lat + north / METRES_PER_DEGREE,
            accuracy_m: None,
        };
        let targets = vehicle.run.push(self.clock_s, &fix, vehicle.area);
        if !targets.is_empty() {
            self.apply(v, mode, targets, events);
        }
    }

    /// Records the marking and passes on the targets that changed something.
    fn apply(
        &mut self,
        v: usize,
        mode: RunMode,
        targets: Vec<PieceTarget>,
        events: &mut Vec<ShowEvent>,
    ) {
        let (from, to) = match mode {
            RunMode::Collect => (Status::Open, Status::Collected),
            RunMode::Control => (Status::Collected, Status::Controlled),
        };
        let mut changed = Vec::new();
        for target in targets {
            let Some(&piece) = self.by_key.get(&(target.way, target.index)) else {
                continue;
            };
            let mut any = false;
            for &i in &self.piece_items[piece] {
                let item = &mut self.items[i];
                if item.status != from || (target.side.is_some() && target.side != item.side) {
                    continue;
                }
                item.status = to;
                any = true;
                if mode == RunMode::Collect {
                    item.collector = Some(v);
                    let vehicle = &mut self.vehicles[v];
                    vehicle.load_m += item.length_m;
                    if item.load_s > 0.0 {
                        vehicle.pause_s = vehicle.pause_s.max(0.0) + item.load_s;
                        vehicle.activity = Activity::Loading;
                    }
                }
            }
            if any {
                changed.push(target);
            }
        }
        if !changed.is_empty() {
            events.push(ShowEvent {
                vehicle: v,
                operation: mode.operation(changed),
            });
        }
    }

    /// What a vehicle without a way does next.
    fn decide(&mut self, v: usize, events: &mut Vec<ShowEvent>) {
        let home = self.home;
        if self.vehicles[v].returning && self.vehicles[v].node == home {
            let vehicle = &mut self.vehicles[v];
            vehicle.returning = false;
            if vehicle.load_m > 0.0 {
                vehicle.load_m = 0.0;
                vehicle.pause_s = self.config.unload_s;
                vehicle.activity = Activity::Unloading;
                return;
            }
        }
        let open = self.items.iter().any(|i| i.status == Status::Open);
        let uncontrolled = self.items.iter().any(|i| i.status == Status::Collected);
        if self.vehicles[v].load_m >= self.config.capacity_m
            || (!open && self.vehicles[v].load_m > 0.0)
        {
            return self.go_home(v);
        }
        if !open && !uncontrolled {
            if self.vehicles[v].node != home {
                return self.go_home(v);
            }
            let vehicle = &mut self.vehicles[v];
            vehicle.done = true;
            vehicle.activity = Activity::Finished;
            return;
        }
        // Whoever has nothing left in their area controls, once there is something to control,
        // and helps collecting otherwise.
        let busy = self.vehicles[v]
            .area
            .is_some_and(|a| self.length_in(a, Status::Open) > 0.0);
        let control = if busy { None } else { self.control_area(v) };
        if control.is_some() && self.vehicles[v].load_m > 0.0 {
            // Unload before the control drive.
            return self.go_home(v);
        }
        let (mode, area) = match control {
            Some(area) => (RunMode::Control, Some(area)),
            None if open => (RunMode::Collect, self.collect_area(v)),
            None => (RunMode::Control, None),
        };
        let Some(area) = area else {
            return self.wait(v);
        };
        if self.vehicles[v].area != Some(area) {
            self.vehicles[v].area = Some(area);
            events.push(ShowEvent {
                vehicle: v,
                operation: OperationKind::ClaimArea { area_id: area },
            });
        }
        let wanted = match mode {
            RunMode::Collect => Status::Open,
            RunMode::Control => Status::Collected,
        };
        match self.nearest(v, area, wanted) {
            Some((piece, entry)) => self.head_for(v, mode, piece, entry),
            None => self.wait(v),
        }
    }

    fn wait(&mut self, v: usize) {
        if self.vehicles[v].node != self.home {
            return self.go_home(v);
        }
        self.vehicles[v].pause_s = IDLE_S;
        self.vehicles[v].activity = Activity::Waiting;
    }

    fn length_in(&self, area: i64, status: Status) -> f64 {
        self.items
            .iter()
            .filter(|i| i.area == area && i.status == status)
            .map(|i| i.length_m)
            .sum()
    }

    fn others_in(&self, v: usize, area: i64) -> usize {
        self.vehicles
            .iter()
            .enumerate()
            .filter(|&(i, other)| i != v && other.area == Some(area) && !other.done)
            .count()
    }

    /// The area to collect in: the own one, else an untouched one, else where most is open.
    fn collect_area(&self, v: usize) -> Option<i64> {
        let has_work = |a: i64| self.length_in(a, Status::Open) > 0.0;
        let Some(own) = self.vehicles[v].area else {
            let first = *self.areas.get(v % self.areas.len().max(1))?;
            if has_work(first) {
                return Some(first);
            }
            return self.most(Status::Open, &self.areas);
        };
        if has_work(own) {
            return Some(own);
        }
        let untouched: Vec<i64> = self
            .areas
            .iter()
            .copied()
            .filter(|&a| has_work(a) && self.others_in(v, a) == 0)
            .collect();
        if untouched.is_empty() {
            self.most(Status::Open, &self.areas)
        } else {
            self.most(Status::Open, &untouched)
        }
    }

    fn most(&self, status: Status, areas: &[i64]) -> Option<i64> {
        areas
            .iter()
            .copied()
            .map(|a| (a, self.length_in(a, status)))
            .filter(|&(_, length)| length > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(a, _)| a)
    }

    /// The vehicle that collected most of the area.
    fn main_collector(&self, area: i64) -> Option<usize> {
        let mut by_vehicle: BTreeMap<usize, f64> = BTreeMap::new();
        for item in self.items.iter().filter(|i| i.area == area) {
            if let Some(v) = item.collector {
                *by_vehicle.entry(v).or_insert(0.0) += item.length_m;
            }
        }
        by_vehicle
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(v, _)| v)
    }

    /// The area to control: a fully collected one that another vehicle mainly collected, the
    /// one with the fewest vehicles first. Controlling starts once two areas are collected.
    fn control_area(&self, v: usize) -> Option<i64> {
        let collected = |a: i64| self.length_in(a, Status::Open) <= 0.0;
        let done = self.areas.iter().filter(|&&a| collected(a)).count();
        if done < self.areas.len().min(2) {
            return None;
        }
        let allowed: Vec<i64> = self
            .areas
            .iter()
            .copied()
            .filter(|&a| {
                collected(a)
                    && self.length_in(a, Status::Collected) > 0.0
                    && (self.vehicles.len() < 2 || self.main_collector(a) != Some(v))
            })
            .collect();
        if let Some(own) = self.vehicles[v].area
            && allowed.contains(&own)
        {
            return Some(own);
        }
        let fewest = allowed.iter().map(|&a| self.others_in(v, a)).min()?;
        let quiet: Vec<i64> = allowed
            .into_iter()
            .filter(|&a| self.others_in(v, a) == fewest)
            .collect();
        self.most(Status::Collected, &quiet)
    }

    /// The nearest piece of the area with work in state `wanted`, and the node it is reached
    /// at. Pieces other vehicles head for are not taken, and their neighbourhood is avoided
    /// while something else is not much farther.
    fn nearest(&self, v: usize, area: i64, wanted: Status) -> Option<(usize, usize)> {
        let taken: Vec<usize> = self
            .vehicles
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != v)
            .filter_map(|(_, other)| other.target)
            .collect();
        let middle = |p: usize| {
            let g = &self.pieces[p].geometry;
            g[g.len() / 2]
        };
        let mut crowded: Option<(usize, usize, f64)> = None;
        let mut free = None;
        self.roads
            .search(self.vehicles[v].node, |node, distance, _| {
                if crowded.is_some_and(|(_, _, d)| distance > d + SPREAD_DETOUR_M) {
                    return true;
                }
                for &piece in &self.roads.node_pieces[node] {
                    let wanted_here = self.piece_items[piece]
                        .iter()
                        .any(|&i| self.items[i].area == area && self.items[i].status == wanted);
                    if !wanted_here || taken.contains(&piece) {
                        continue;
                    }
                    if taken
                        .iter()
                        .all(|&other| metres(middle(piece), middle(other)) > SPREAD_M)
                    {
                        free = Some((piece, node));
                        return true;
                    }
                    crowded.get_or_insert((piece, node, distance));
                }
                false
            });
        free.or(crowded.map(|(piece, node, _)| (piece, node)))
    }

    /// Plans the way to `piece` (reached at node `entry`) and along it.
    fn head_for(&mut self, v: usize, mode: RunMode, piece: usize, entry: usize) {
        let nodes = &self.roads.piece_nodes[piece];
        let at = nodes.iter().position(|&n| n == entry).unwrap_or(0);
        // To the nearer end first, then along the whole piece.
        let along: Vec<usize> = if at == 0 {
            nodes.clone()
        } else if at + 1 == nodes.len() {
            nodes.iter().rev().copied().collect()
        } else {
            nodes[..=at]
                .iter()
                .rev()
                .chain(&nodes[1..])
                .copied()
                .collect()
        };
        let end = along.last().copied().unwrap_or(entry);
        let approach = self.roads.path(self.vehicles[v].node, entry);
        let points =
            |path: &[usize]| -> Vec<Coord> { path.iter().map(|&n| self.roads.nodes[n]).collect() };
        let (speed, activity) = match mode {
            RunMode::Collect => (self.config.collect_mps, Activity::Collecting),
            RunMode::Control => (self.config.drive_mps, Activity::Controlling),
        };
        let mut work = points(&approach);
        let mut legs = Vec::new();
        if self.roads.length(&approach) > TRANSIT_M || self.vehicles[v].running != Some(mode) {
            legs.push(Leg {
                points: work,
                next: 0,
                speed_mps: self.config.drive_mps,
                run: None,
                activity: Activity::Driving,
                target: None,
            });
            work = Vec::new();
        }
        work.extend(points(&along));
        legs.push(Leg {
            points: work,
            next: 0,
            speed_mps: speed,
            run: Some(mode),
            activity,
            target: Some(piece),
        });
        let vehicle = &mut self.vehicles[v];
        vehicle.legs = legs;
        vehicle.node = end;
        vehicle.target = Some(piece);
    }

    fn go_home(&mut self, v: usize) {
        let path = self.roads.path(self.vehicles[v].node, self.home);
        let points = path.iter().map(|&n| self.roads.nodes[n]).collect();
        let vehicle = &mut self.vehicles[v];
        vehicle.legs = vec![Leg {
            points,
            next: 0,
            speed_mps: self.config.drive_mps,
            run: None,
            activity: Activity::Returning,
            target: None,
        }];
        vehicle.node = self.home;
        vehicle.returning = true;
    }
}

/// The middle and the area in square metres of an outline; `None` if it encloses nothing.
fn centre_and_area(outline: &[Coord]) -> Option<(Coord, f64)> {
    let first = *outline.first()?;
    let east_m = METRES_PER_DEGREE * first.lat.to_radians().cos();
    let at = |c: &Coord| {
        (
            (c.lon - first.lon) * east_m,
            (c.lat - first.lat) * METRES_PER_DEGREE,
        )
    };
    let (mut twice, mut x, mut y) = (0.0, 0.0, 0.0);
    for (i, a) in outline.iter().enumerate() {
        let (a, b) = (at(a), at(&outline[(i + 1) % outline.len()]));
        let cross = a.0 * b.1 - b.0 * a.1;
        twice += cross;
        x += (a.0 + b.0) * cross;
        y += (a.1 + b.1) * cross;
    }
    if twice.abs() < 1.0 {
        return None;
    }
    let middle = Coord {
        lon: first.lon + x / (3.0 * twice) / east_m,
        lat: first.lat + y / (3.0 * twice) / METRES_PER_DEGREE,
    };
    Some((middle, twice.abs() / 2.0))
}

/// How far `point` is from the line, and on which side of it, seen in its direction.
fn beside(line: &[Coord], point: Coord) -> (f64, Side) {
    let east_m = METRES_PER_DEGREE * point.lat.to_radians().cos();
    let at = |c: Coord| {
        (
            (c.lon - point.lon) * east_m,
            (c.lat - point.lat) * METRES_PER_DEGREE,
        )
    };
    let mut best = (f64::INFINITY, Side::Left);
    for w in line.windows(2) {
        let (a, b) = (at(w[0]), at(w[1]));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length2 = dx * dx + dy * dy;
        let t = if length2 > 0.0 {
            (-(a.0 * dx + a.1 * dy) / length2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance = (a.0 + t * dx).hypot(a.1 + t * dy);
        if distance < best.0 {
            // The point is at the origin: left of a→b when a × b is positive.
            let side = if a.0 * b.1 - a.1 * b.0 > 0.0 {
                Side::Left
            } else {
                Side::Right
            };
            best = (distance, side);
        }
    }
    best
}

#[derive(serde::Deserialize)]
struct WireStatus {
    status: String,
}

/// For the browser: a [`Show`] on the collection's pieces (their properties plus `geometry`,
/// as for the tap) with the default behaviour; `buildings_json` holds the outlines of the
/// buildings (`[[[lon, lat]]]`).
///
/// # Errors
/// If the pieces, the areas (`[id]`) or the buildings are not valid JSON of the expected shape.
pub fn show_from_json(
    pieces_json: &str,
    areas_json: &str,
    buildings_json: &str,
    collection_point: Coord,
    vehicles: usize,
    seed: u64,
) -> Result<Show, serde_json::Error> {
    let wire: Vec<crate::tap::WirePiece> = serde_json::from_str(pieces_json)?;
    let excluded: Vec<bool> = serde_json::from_str::<Vec<WireStatus>>(pieces_json)?
        .iter()
        .map(|p| p.status == "excluded")
        .collect();
    let buildings: Vec<Vec<[f64; 2]>> = serde_json::from_str(buildings_json)?;
    let mut show = Show::new(
        wire.into_iter().map(RunPiece::from).collect(),
        &excluded,
        serde_json::from_str(areas_json)?,
        collection_point,
        vehicles,
        ShowConfig::default(),
        seed,
    );
    let outlines: Vec<Vec<Coord>> = buildings
        .into_iter()
        .map(|ring| {
            ring.into_iter()
                .map(|[lon, lat]| Coord { lon, lat })
                .collect()
        })
        .collect();
    show.add_buildings(&outlines);
    Ok(show)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divide_street;
    use crate::oplog::{Operation, State};
    use crate::simulation::offset;

    fn at(x: f64, y: f64) -> Coord {
        let (lon, lat) = offset(8.0, 47.0, x, y);
        Coord { lon, lat }
    }

    /// A ladder of streets: three west-east streets (areas 1, 2, 3; the middle one a border
    /// street with halves), two cross streets, and a lone street that touches nothing.
    fn town() -> Vec<RunPiece> {
        let halves = PieceAssignment::Halves {
            left: Some(1),
            right: Some(2),
        };
        let streets = [
            ((0.0, 0.0), (300.0, 0.0), PieceAssignment::Whole(1)),
            ((0.0, 100.0), (300.0, 100.0), halves),
            ((0.0, 200.0), (300.0, 200.0), PieceAssignment::Whole(2)),
            ((0.0, 0.0), (0.0, 200.0), PieceAssignment::Whole(3)),
            ((300.0, 0.0), (300.0, 200.0), PieceAssignment::Whole(3)),
            ((500.0, 50.0), (560.0, 50.0), PieceAssignment::Whole(3)),
        ];
        let mut pieces = Vec::new();
        for (way, (a, b, assignment)) in (1..).zip(streets) {
            // Cross streets are cut where they meet the others.
            let line = if a.0 == b.0 {
                vec![at(a.0, a.1), at(a.0, 100.0), at(b.0, b.1)]
            } else {
                vec![at(a.0, a.1), at(b.0, b.1)]
            };
            let mut index = 0;
            for part in line.windows(2) {
                for geometry in divide_street(part) {
                    pieces.push(RunPiece {
                        way,
                        index,
                        geometry,
                        assignment,
                    });
                    index += 1;
                }
            }
        }
        pieces
    }

    /// Plays a whole show in small steps; returns the events.
    fn play(show: &mut Show) -> Vec<ShowEvent> {
        let mut events = Vec::new();
        for _ in 0..100_000 {
            if show.finished() {
                break;
            }
            events.extend(show.step(6.0));
        }
        events
    }

    fn town_show(vehicles: usize) -> Show {
        let pieces = town();
        let excluded = vec![false; pieces.len()];
        Show::new(
            pieces,
            &excluded,
            vec![1, 2, 3],
            at(0.0, 0.0),
            vehicles,
            ShowConfig {
                capacity_m: 200.0,
                ..ShowConfig::default()
            },
            1,
        )
    }

    #[test]
    fn everything_is_controlled_and_all_vehicles_meet_again() {
        for vehicles in [1, 4] {
            let mut show = town_show(vehicles);
            play(&mut show);
            assert!(show.finished(), "{vehicles} vehicles");
            assert!(show.items.iter().all(|i| i.status == Status::Controlled));
            for v in show.vehicles() {
                assert_eq!(v.activity, Activity::Finished);
                assert!(
                    metres(
                        at(0.0, 0.0),
                        Coord {
                            lon: v.lon,
                            lat: v.lat
                        }
                    ) < 1.0
                );
            }
        }
    }

    #[test]
    fn the_operation_log_accepts_every_event_and_reaches_the_same_state() {
        let mut show = town_show(4);
        let events = play(&mut show);
        let mut state = State::default();
        let apply = |state: &mut State, id: String, author, kind| {
            state.apply(&Operation { id, author, kind });
        };
        for v in 0..4 {
            apply(
                &mut state,
                format!("vehicle-{v}"),
                v,
                OperationKind::CreateVehicle {
                    team_name: format!("Team {v}"),
                    icon: crate::oplog::VehicleIcon::ALL[usize::try_from(v).unwrap()],
                },
            );
        }
        for (n, e) in events.into_iter().enumerate() {
            let author = i64::try_from(e.vehicle).unwrap();
            apply(&mut state, n.to_string(), author, e.operation);
        }
        let controlled = serde_json::to_string(&state).unwrap();
        assert!(controlled.contains("controlled"));
        assert!(
            !controlled.contains("\"collected\""),
            "nothing left to control"
        );
    }

    #[test]
    fn vehicles_stop_to_load_and_unload_at_the_collection_point() {
        let mut show = town_show(1);
        let mut seen = Vec::new();
        for _ in 0..100_000 {
            if show.finished() {
                break;
            }
            show.step(1.0);
            let v = show.vehicles()[0];
            if v.activity == Activity::Unloading {
                assert!(
                    metres(
                        at(0.0, 0.0),
                        Coord {
                            lon: v.lon,
                            lat: v.lat
                        }
                    ) < 1.0
                );
            }
            seen.push(v.activity);
        }
        for activity in [
            Activity::Driving,
            Activity::Collecting,
            Activity::Loading,
            Activity::Returning,
            Activity::Unloading,
            Activity::Controlling,
        ] {
            assert!(seen.contains(&activity), "{activity:?} never happened");
        }
    }

    /// A square building with sides of `side_m`, its middle at `x`/`y`.
    fn house(x: f64, y: f64, side_m: f64) -> Vec<Coord> {
        let h = side_m / 2.0;
        vec![
            at(x - h, y - h),
            at(x + h, y - h),
            at(x + h, y + h),
            at(x - h, y + h),
        ]
    }

    #[test]
    fn buildings_make_the_stops_in_proportion_to_their_area() {
        let mut show = town_show(1);
        // Median 100 m²: 30 s. Four times as large: 120 s. Far from any street: none.
        show.add_buildings(&[
            house(55.0, 10.0, 10.0),
            house(105.0, 10.0, 10.0),
            house(155.0, 10.0, 20.0),
            house(150.0, 160.0, 90.0),
        ]);
        let mut stops: Vec<f64> = show
            .items
            .iter()
            .map(|i| i.load_s.round())
            .filter(|&s| s > 0.0)
            .collect();
        stops.sort_by(f64::total_cmp);
        assert_eq!(stops, [30.0, 30.0, 120.0]);
        let mut loading = 0;
        for _ in 0..100_000 {
            if show.finished() {
                break;
            }
            show.step(1.0);
            loading += u32::from(show.vehicles()[0].activity == Activity::Loading);
        }
        assert!((178..=184).contains(&loading), "{loading} s of loading");
    }

    #[test]
    fn a_building_on_a_border_street_belongs_to_the_half_on_its_side() {
        let mut show = town_show(1);
        // The middle street runs east; its left (north) half is area 1, the right one area 2.
        show.add_buildings(&[house(55.0, 110.0, 10.0)]);
        let item = show.items.iter().find(|i| i.load_s > 0.0).unwrap();
        assert_eq!((item.side, item.area), (Some(Side::Left), 1));
    }

    #[test]
    fn controlling_starts_when_two_areas_are_collected() {
        let mut show = town_show(4);
        let mut while_open = false;
        for _ in 0..100_000 {
            if show.finished() {
                break;
            }
            for event in show.step(1.0) {
                if matches!(event.operation, OperationKind::MarkControlled { .. }) {
                    let collected = [1, 2, 3]
                        .iter()
                        .filter(|&&a| show.length_in(a, Status::Open) <= 0.0)
                        .count();
                    assert!(collected >= 2);
                    while_open |= collected < 3;
                }
            }
        }
        assert!(
            while_open,
            "control drives only began after everything was collected"
        );
    }

    #[test]
    fn the_same_seed_plays_the_same_show() {
        assert_eq!(play(&mut town_show(4)), play(&mut town_show(4)));
    }
}
