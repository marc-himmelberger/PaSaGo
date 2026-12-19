//! Area layout from two border streets that meet at a roundabout (issue 28, part 5).
//!
//! The two streets divide the surroundings of the roundabout into four sectors; each becomes an
//! area. The boundary follows the streets as they run (over their connected pieces); only where
//! a street has no piece on one side of the roundabout it continues straight. Pieces of the border streets are Border Pieces: their halves go to the areas on their
//! left and right (PRD FR-4). Pure geometry, no I/O.

use crate::Coord;

/// One piece as seen by the layout: its street name and geometry.
#[derive(Debug, Clone, Copy)]
pub struct PieceGeometry<'a> {
    pub street_name: Option<&'a str>,
    pub geometry: &'a [Coord],
}

/// The halves of one border piece (`piece` is an index into the input slice; `left` and `right`
/// index [`BorderLayout::areas`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorderHalves {
    pub piece: usize,
    pub left: usize,
    pub right: usize,
}

/// The derived layout.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderLayout {
    /// The meeting point of the two streets.
    pub roundabout: Coord,
    /// Area names (Südwest, Nordost, Südost, Nordwest) with their polygons.
    pub areas: Vec<(String, Vec<Coord>)>,
    /// Every piece of the two streets, with the areas on its two sides.
    pub halves: Vec<BorderHalves>,
}

/// Streets this far from each other (metres) do not "meet at a roundabout".
const MAX_MEETING_DISTANCE_M: f64 = 150.0;
/// Only street vertices this close to the roundabout give the street's direction.
const DIRECTION_RADIUS_M: f64 = 600.0;
/// The streets must cross at an angle of at least this many degrees.
const MIN_CROSSING_DEG: f64 = 20.0;
const M_PER_DEG: f64 = 111_320.0;

/// Local metric plane around the roundabout.
struct Plane {
    center: Coord,
    cos_lat: f64,
}

impl Plane {
    fn to_xy(&self, c: Coord) -> (f64, f64) {
        (
            (c.lon - self.center.lon) * self.cos_lat * M_PER_DEG,
            (c.lat - self.center.lat) * M_PER_DEG,
        )
    }
    fn to_coord(&self, (x, y): (f64, f64)) -> Coord {
        Coord {
            lon: self.center.lon + x / (self.cos_lat * M_PER_DEG),
            lat: self.center.lat + y / M_PER_DEG,
        }
    }
}

fn vertices<'a>(
    pieces: &'a [PieceGeometry<'a>],
    street: &'a str,
) -> impl Iterator<Item = Coord> + 'a {
    pieces
        .iter()
        .filter(move |p| p.street_name == Some(street))
        .flat_map(|p| p.geometry.iter().copied())
}

/// Direction (radians, modulo pi) of a street through the origin, from the vertices near it.
fn principal_angle(points: &[(f64, f64)]) -> Option<f64> {
    let near: Vec<_> = points
        .iter()
        .filter(|(x, y)| x.hypot(*y) <= DIRECTION_RADIUS_M)
        .collect();
    if near.len() < 2 {
        return None;
    }
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for (x, y) in near {
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    Some(0.5 * (2.0 * xy).atan2(xx - yy))
}

/// Builds the four-area layout around the place where `streets[0]` and `streets[1]` meet.
/// `None` if a street is missing, they do not meet within 150 m, or they run (nearly) parallel.
#[must_use]
pub fn border_layout(pieces: &[PieceGeometry], streets: [&str; 2]) -> Option<BorderLayout> {
    border_layout_with_hints(pieces, streets, &[])
}

/// A border line given by hand for a side where no named street runs: points from the
/// roundabout outwards, each with whether it is a point on a street (snapped) or free. The
/// snapped points are joined along the streets; the free points, which must come last, are
/// followed in a straight line. A hint that does not fit the data is ignored.
pub type BorderHint = Vec<(Coord, bool)>;

/// [`border_layout`] with hand-drawn border lines for the sides without a named street.
#[must_use]
pub fn border_layout_with_hints(
    pieces: &[PieceGeometry],
    streets: [&str; 2],
    hints: &[BorderHint],
) -> Option<BorderLayout> {
    // First with the borders carried on along continuing streets; if those make polygons that
    // wind back over themselves, with the named streets alone.
    // All rays may take a street, then one ray at a time, then only the carried-on named streets.
    let tries = [
        (true, 0b1111),
        (true, 1),
        (true, 2),
        (true, 4),
        (true, 8),
        (true, 0),
    ];
    for (carry, rays) in tries {
        if let (layout, true) = layout_with(pieces, streets, carry, rays, hints)? {
            return Some(layout);
        }
    }
    layout_with(pieces, streets, false, 0, hints).map(|(layout, _)| layout)
}

/// The layout; `true` if its polygons follow the arms (else they are straight rays).
fn layout_with(
    pieces: &[PieceGeometry],
    streets: [&str; 2],
    carry: bool,
    virtual_rays: u8,
    hints: &[BorderHint],
) -> Option<(BorderLayout, bool)> {
    let a: Vec<Coord> = vertices(pieces, streets[0]).collect();
    let b: Vec<Coord> = vertices(pieces, streets[1]).collect();
    let lat0 = a.first()?.lat.to_radians();
    let rough = Plane {
        center: *a.first()?,
        cos_lat: lat0.cos(),
    };
    // Closest pair of vertices of the two streets.
    let mut best: Option<(f64, Coord, Coord)> = None;
    for &p in &a {
        for &q in &b {
            let (px, py) = rough.to_xy(p);
            let (qx, qy) = rough.to_xy(q);
            let d = (px - qx).hypot(py - qy);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, p, q));
            }
        }
    }
    let (distance, p, q) = best?;
    if distance > MAX_MEETING_DISTANCE_M {
        return None;
    }
    let center = Coord {
        lon: f64::midpoint(p.lon, q.lon),
        lat: f64::midpoint(p.lat, q.lat),
    };
    let plane = Plane {
        center,
        cos_lat: center.lat.to_radians().cos(),
    };
    let xy = |cs: &[Coord]| cs.iter().map(|&c| plane.to_xy(c)).collect::<Vec<_>>();
    let angle_a = principal_angle(&xy(&a))?;
    let angle_b = principal_angle(&xy(&b))?;
    let crossing = (angle_a - angle_b).sin().abs();
    if crossing < MIN_CROSSING_DEG.to_radians().sin() {
        return None;
    }

    // Four rays from the roundabout, sorted by angle; sector i lies between ray i and i + 1.
    // A ray is one half of a border street's line: `side` 1 along its direction, -1 against.
    let tau = std::f64::consts::TAU;
    let mut rays: Vec<Ray> = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)]
        .iter()
        .map(|&(street, side)| {
            let axis = if street == 0 { angle_a } else { angle_b };
            let angle = if side > 0.0 {
                axis
            } else {
                axis + std::f64::consts::PI
            };
            Ray {
                angle: angle.rem_euclid(tau),
                street,
                side,
            }
        })
        .collect();
    rays.sort_by(|x, y| x.angle.total_cmp(&y.angle));
    // The free points lie on a convex outline round the settlement: the hull of the street
    // points near the roundabout, pushed out by a margin. Far outliers (a lone farm road) are
    // left outside, so the points stay near the houses.
    let outline = settlement_outline(
        &pieces
            .iter()
            .flat_map(|p| p.geometry.iter())
            .map(|&c| plane.to_xy(c))
            .collect::<Vec<_>>(),
    );
    let mut names = Vec::new();
    for i in 0..4 {
        let (r0, r1) = (rays[i].angle, rays[(i + 1) % 4].angle);
        let mid = f64::midpoint(r0, if r1 < r0 { r1 + tau } else { r1 }).rem_euclid(tau);
        names.push(match (mid.cos() < 0.0, mid.sin() < 0.0) {
            (true, true) => "Südwest",
            (false, false) => "Nordost",
            (false, true) => "Südost",
            (true, false) => "Nordwest",
        });
    }
    // Keep the polygons (and the names) in the order Südwest, Nordost, Südost, Nordwest.
    let order = ["Südwest", "Nordost", "Südost", "Nordwest"];
    let mut area_of_sector = [0; 4];
    for (slot, name) in order.iter().enumerate() {
        area_of_sector[names.iter().position(|n| n == name)?] = slot;
    }

    // The border streets as they run: from the roundabout outwards over connected pieces.
    let xys: Vec<Vec<(f64, f64)>> = pieces
        .iter()
        .map(|p| p.geometry.iter().map(|&c| plane.to_xy(c)).collect())
        .collect();
    let all: Vec<usize> = (0..pieces.len()).filter(|&i| xys[i].len() >= 2).collect();
    let mut arms: Vec<Arm> = Vec::new();
    for (street, name) in streets.iter().enumerate() {
        let own: Vec<usize> = (0..pieces.len())
            .filter(|&i| pieces[i].street_name == Some(*name) && xys[i].len() >= 2)
            .collect();
        arms.extend(arms_of(
            street,
            &own,
            if carry { &all } else { &[] },
            &xys,
            if street == 0 { angle_a } else { angle_b },
        ));
    }
    // A ray without a named street (the street is not there on that side): the border runs along
    // the street that leaves the roundabout in that direction, so it does not cut across streets.
    let graph = (!hints.is_empty()).then(|| {
        crate::border_route::StreetGraph::new(
            &pieces
                .iter()
                .map(|p| p.geometry.to_vec())
                .collect::<Vec<_>>(),
        )
    });
    for hint in hints {
        let Some(graph) = &graph else { break };
        let Some(arm) = arm_from_hint(graph, &plane, hint) else {
            continue;
        };
        // It takes the side that has no arm yet and lies closest to its direction.
        let end = arm.line.last().copied().unwrap_or((0.0, 0.0));
        let heading = end.1.atan2(end.0);
        let free = rays
            .iter()
            .filter(|r| {
                !arms
                    .iter()
                    .any(|a| a.street == r.street && (a.side - r.side).abs() < 0.5)
            })
            .map(|r| {
                let turn = (r.angle - heading + std::f64::consts::PI).rem_euclid(tau)
                    - std::f64::consts::PI;
                (turn.abs(), r)
            })
            .min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((turn, r)) = free
            && turn <= HINT_TURN_DEG.to_radians()
        {
            arms.push(Arm {
                street: r.street,
                side: r.side,
                ..arm
            });
        }
    }
    for (ray_index, r) in rays.iter().enumerate() {
        let has = arms
            .iter()
            .any(|a| a.street == r.street && (a.side - r.side).abs() < 0.5);
        if virtual_rays & (1 << ray_index) != 0
            && !has
            && let Some(arm) = arm_along_ray(r, &all, &xys)
        {
            arms.push(arm);
        }
    }
    // Per ray, the arm that runs along it (the longest if there are several).
    let arm_of_ray: Vec<Option<&Arm>> = rays
        .iter()
        .map(|r| {
            arms.iter()
                .filter(|a| a.street == r.street && (a.side - r.side).abs() < 0.5)
                .max_by(|x, y| x.length().total_cmp(&y.length()))
        })
        .collect();

    // Polygon of sector i: along the arm of ray i (or its straight extension), round the far
    // end, back along the arm of ray i + 1.
    let ends: Vec<(f64, f64)> = rays
        .iter()
        .zip(&arm_of_ray)
        .map(|(r, arm)| match arm {
            Some(a) => {
                let end = *a.line.last().unwrap_or(&(0.0, 0.0));
                let back = point_back(&a.line, END_DIRECTION_M);
                let (dx, dy) = (end.0 - back.0, end.1 - back.1);
                let n = dx.hypot(dy).max(1e-9);
                (
                    end.0 + dx / n * EDGE_MARGIN_M,
                    end.1 + dy / n * EDGE_MARGIN_M,
                )
            }
            None => outline_at(&outline, r.angle),
        })
        .collect();
    let polygons = |with_arms: bool| -> Vec<Vec<Coord>> {
        (0..4)
            .map(|i| {
                let j = (i + 1) % 4;
                // Two arms that run together from the roundabout (a street used by both) enclose
                // nothing there: the ring starts where they part.
                let shared = match (with_arms, arm_of_ray[i], arm_of_ray[j]) {
                    (true, Some(x), Some(y)) => x
                        .line
                        .iter()
                        .zip(&y.line)
                        .take_while(|(p, q)| d(**p, **q) < 0.5)
                        .count()
                        .saturating_sub(1),
                    _ => 0,
                };
                let mut ring: Vec<(f64, f64)> = vec![(0.0, 0.0)];
                if let (true, Some(a)) = (with_arms, arm_of_ray[i]) {
                    ring.extend(&a.line[shared..]);
                    if shared > 0 {
                        ring.remove(0);
                    }
                }
                ring.push(ends[i]);
                // Round the far side along the outline (the chord between the two ends would cut
                // into the village): out to it, along its corners, back to the other end.
                let far = |p: (f64, f64)| {
                    let at = outline_at(&outline, p.1.atan2(p.0));
                    if at.0.hypot(at.1) > p.0.hypot(p.1) {
                        at
                    } else {
                        p
                    }
                };
                let (a0, a1) = (ends[i].1.atan2(ends[i].0), ends[j].1.atan2(ends[j].0));
                let sweep = (a1 - a0).rem_euclid(tau);
                ring.push(far(ends[i]));
                let mut corners: Vec<(f64, (f64, f64))> = outline
                    .iter()
                    .map(|&c| ((c.1.atan2(c.0) - a0).rem_euclid(tau), c))
                    .filter(|(t, _)| *t > 1e-6 && *t < sweep - 1e-6)
                    .collect();
                corners.sort_by(|x, y| x.0.total_cmp(&y.0));
                ring.extend(corners.into_iter().map(|(_, c)| c));
                ring.push(far(ends[j]));
                ring.push(ends[j]);
                if let (true, Some(a)) = (with_arms, arm_of_ray[j]) {
                    ring.extend(a.line[shared..].iter().rev());
                }
                ring.dedup();
                ring.into_iter().map(|p| plane.to_coord(p)).collect()
            })
            .collect()
    };
    let valid = |rings: &[Vec<Coord>]| {
        use geo::{LineString, Polygon, Validation};
        rings.iter().all(|r| {
            let ring: LineString<f64> = r.iter().map(|c| (c.lon, c.lat)).collect();
            Polygon::new(ring, vec![]).is_valid()
        })
    };
    let mut rings = polygons(true);
    let with_arms = valid(&rings);
    if !with_arms {
        // Arms that wind back over themselves: fall back to the straight rays.
        rings = polygons(false);
    }
    let mut sorted: Vec<(String, Vec<Coord>)> = vec![(String::new(), Vec::new()); 4];
    for (sector, ring) in rings.into_iter().enumerate() {
        let slot = area_of_sector[sector];
        sorted[slot] = (names[sector].to_owned(), ring);
    }

    // Every piece of an arm is a border piece. Along a ray, its sector i is on the left (the
    // counter-clockwise side) and sector i - 1 on the right.
    let mut halves = Vec::new();
    for (ray, arm) in arm_of_ray.iter().enumerate() {
        let Some(arm) = arm else { continue };
        let (counter_clockwise, clockwise) = (ray, (ray + 3) % 4);
        for &(piece, outward) in &arm.pieces {
            let (left, right) = if outward {
                (counter_clockwise, clockwise)
            } else {
                (clockwise, counter_clockwise)
            };
            halves.push(BorderHalves {
                piece,
                left: area_of_sector[left],
                right: area_of_sector[right],
            });
        }
    }
    halves.sort_by_key(|h| h.piece);
    Some((
        BorderLayout {
            roundabout: center,
            areas: sorted,
            halves,
        },
        with_arms,
    ))
}

/// One half of a border street's line, as a ray from the roundabout.
struct Ray {
    angle: f64,
    street: usize,
    side: f64,
}

/// A border street from the roundabout outwards: its pieces (with whether the piece's geometry
/// runs outwards) and the line they make (metres around the roundabout).
struct Arm {
    street: usize,
    /// 1 if the arm lies on the side of the street's direction, -1 against it.
    side: f64,
    pieces: Vec<(usize, bool)>,
    line: Vec<(f64, f64)>,
}

impl Arm {
    fn length(&self) -> f64 {
        self.line
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    }
}

/// Pieces of the street this close to the roundabout start an arm.
const SEED_RADIUS_M: f64 = 60.0;
/// A gap this small between pieces of the street (a roundabout ring of another name) is bridged.
const MAX_GAP_M: f64 = 25.0;
/// Looking back along an arm this far gives its final direction.
const END_DIRECTION_M: f64 = 40.0;
/// An arm goes on over a street of another name that starts this close to its end ...
const CONTINUE_GAP_M: f64 = 8.0;
/// ... and leaves at most this many degrees off its direction ...
const CONTINUE_TURN_DEG: f64 = 35.0;
/// ... for at most this far.
const CONTINUE_MAX_M: f64 = 700.0;
/// A ray without a named street takes a street that leaves the roundabout this close to its direction.
const SEED_TURN_DEG: f64 = 40.0;
/// A hand-drawn border line takes the side it points to within this many degrees.
const HINT_TURN_DEG: f64 = 60.0;
/// A snapped point of a hand-drawn line goes to the street node within this many metres.
const HINT_SNAP_M: f64 = 25.0;
/// Past the end of an arm the border runs on this far (metres) in a straight line, to the edge.
const EDGE_MARGIN_M: f64 = 120.0;
/// The free outline lies this far outside the street points.
const OUTLINE_MARGIN_M: f64 = 200.0;
/// The outline is at least this wide, whatever the street points.
const MIN_OUTLINE_RADIUS_M: f64 = 400.0;

fn d(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The arms of one street (at most two): from the pieces nearest the roundabout outwards,
/// over pieces whose ends meet (within a small gap).
fn arms_of(
    street: usize,
    own: &[usize],
    all: &[usize],
    xys: &[Vec<(f64, f64)>],
    axis: f64,
) -> Vec<Arm> {
    let near = |i: usize| {
        xys[i]
            .iter()
            .map(|&p| d(p, (0.0, 0.0)))
            .fold(f64::INFINITY, f64::min)
    };
    let mut seeds: Vec<usize> = own
        .iter()
        .copied()
        .filter(|&i| near(i) <= SEED_RADIUS_M)
        .collect();
    seeds.sort_by(|&x, &y| near(x).total_cmp(&near(y)));
    let mut used: Vec<usize> = Vec::new();
    let mut arms: Vec<Arm> = Vec::new();
    for seed in seeds {
        if used.contains(&seed) || arms.len() >= 2 {
            continue;
        }
        let g = &xys[seed];
        let first_far = d(g[0], (0.0, 0.0)) > d(g[g.len() - 1], (0.0, 0.0));
        let mut line: Vec<(f64, f64)> = if first_far {
            g.iter().rev().copied().collect()
        } else {
            g.clone()
        };
        let mut pieces = vec![(seed, !first_far)];
        used.push(seed);
        loop {
            let end = *line.last().unwrap_or(&(0.0, 0.0));
            // The nearest unused piece of the street that starts (or ends) at the arm's end.
            let mut best: Option<(f64, usize, bool)> = None;
            for &q in own {
                if used.contains(&q) {
                    continue;
                }
                let h = &xys[q];
                for (at_start, p) in [(true, h[0]), (false, h[h.len() - 1])] {
                    let gap = d(end, p);
                    if gap <= MAX_GAP_M && best.is_none_or(|(b, _, _)| gap < b) {
                        best = Some((gap, q, at_start));
                    }
                }
            }
            let Some((_, q, outward)) = best else { break };
            used.push(q);
            pieces.push((q, outward));
            if outward {
                line.extend(&xys[q]);
            } else {
                line.extend(xys[q].iter().rev());
            }
        }
        continue_arm(&mut line, &mut pieces, &mut used, all, xys);
        line.dedup();
        let mean: f64 = line
            .iter()
            .map(|p| p.0 * axis.cos() + p.1 * axis.sin())
            .sum::<f64>()
            / line.len() as f64;
        arms.push(Arm {
            street,
            side: if mean >= 0.0 { 1.0 } else { -1.0 },
            pieces,
            line,
        });
    }
    arms
}

/// Where the named street ends, the border goes on along the street that continues it (another
/// name, the same direction) instead of cutting straight across the land.
fn continue_arm(
    line: &mut Vec<(f64, f64)>,
    pieces: &mut Vec<(usize, bool)>,
    used: &mut Vec<usize>,
    all: &[usize],
    xys: &[Vec<(f64, f64)>],
) {
    let mut extended = 0.0;
    while extended < CONTINUE_MAX_M {
        let end = *line.last().unwrap_or(&(0.0, 0.0));
        let back = point_back(line, END_DIRECTION_M);
        let heading = (end.1 - back.1).atan2(end.0 - back.0);
        let mut best: Option<(f64, usize, bool)> = None;
        for &q in all {
            if used.contains(&q) || xys[q].len() < 2 {
                continue;
            }
            let h = &xys[q];
            for (at_start, p) in [(true, h[0]), (false, h[h.len() - 1])] {
                if d(end, p) > CONTINUE_GAP_M {
                    continue;
                }
                let along: Vec<(f64, f64)> = if at_start {
                    h.clone()
                } else {
                    h.iter().rev().copied().collect()
                };
                let tip = point_along(&along, END_DIRECTION_M);
                let turn = ((tip.1 - p.1).atan2(tip.0 - p.0) - heading + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                if turn.abs() <= CONTINUE_TURN_DEG.to_radians()
                    && best.is_none_or(|(b, _, _)| turn.abs() < b)
                {
                    best = Some((turn.abs(), q, at_start));
                }
            }
        }
        let Some((_, q, outward)) = best else { break };
        used.push(q);
        pieces.push((q, outward));
        let before = line.len();
        if outward {
            line.extend(&xys[q]);
        } else {
            line.extend(xys[q].iter().rev());
        }
        extended += line[before - 1..]
            .windows(2)
            .map(|w| d(w[0], w[1]))
            .sum::<f64>();
    }
}

/// The convex outline round a settlement (metres around the roundabout): the hull of the street
/// points that are not far outliers, plus the roundabout, pushed out by [`OUTLINE_MARGIN_M`].
fn settlement_outline(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut dist: Vec<f64> = points.iter().map(|p| p.0.hypot(p.1)).collect();
    dist.sort_by(f64::total_cmp);
    let p90 = dist
        .get(dist.len().saturating_sub(1) * 9 / 10)
        .copied()
        .unwrap_or(0.0);
    let cut = (p90 * 1.2).max(MIN_OUTLINE_RADIUS_M);
    let mut near: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|p| p.0.hypot(p.1) <= cut)
        .collect();
    near.push((0.0, 0.0));
    let hull = convex_hull(near);
    let n = hull.len().max(1) as f64;
    let centre = (
        hull.iter().map(|p| p.0).sum::<f64>() / n,
        hull.iter().map(|p| p.1).sum::<f64>() / n,
    );
    hull.into_iter()
        .map(|p| {
            let (dx, dy) = (p.0 - centre.0, p.1 - centre.1);
            let len = dx.hypot(dy).max(1e-9);
            (
                p.0 + dx / len * OUTLINE_MARGIN_M,
                p.1 + dy / len * OUTLINE_MARGIN_M,
            )
        })
        .collect()
}

/// Convex hull (counter-clockwise) by Andrew's monotone chain.
fn convex_hull(mut points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut hull: Vec<(f64, f64)> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &(f64, f64)>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in iter {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Where the ray from the roundabout at `angle` leaves the outline.
fn outline_at(outline: &[(f64, f64)], angle: f64) -> (f64, f64) {
    let dir = (angle.cos(), angle.sin());
    let mut best = 0.0_f64;
    for (k, &a) in outline.iter().enumerate() {
        let b = outline[(k + 1) % outline.len()];
        let edge = (b.0 - a.0, b.1 - a.1);
        let denom = dir.0 * edge.1 - dir.1 * edge.0;
        if denom.abs() < 1e-12 {
            continue;
        }
        let t = (a.0 * edge.1 - a.1 * edge.0) / denom;
        let u = (a.0 * dir.1 - a.1 * dir.0) / denom;
        if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
            best = best.max(t);
        }
    }
    (dir.0 * best, dir.1 * best)
}

/// The arm of a hand-drawn border line: along the streets between its snapped points, then
/// straight over its free points. `None` if the points are not on connected streets.
fn arm_from_hint(
    graph: &crate::border_route::StreetGraph,
    plane: &Plane,
    hint: &BorderHint,
) -> Option<Arm> {
    let start = graph.snap(plane.center, SEED_RADIUS_M);
    let start = start?;
    let mut at = Coord {
        lon: start.lon,
        lat: start.lat,
    };
    let mut line = vec![plane.to_xy(at)];
    let mut pieces = Vec::new();
    for &(point, snapped) in hint {
        if snapped {
            // The nearest street node (the data may be cut differently than when it was drawn).
            let node = graph.snap(point, HINT_SNAP_M)?;
            let point = Coord {
                lon: node.lon,
                lat: node.lat,
            };
            let (coords, route) = graph.route(at, point)?;
            line.extend(coords.iter().skip(1).map(|&c| plane.to_xy(c)));
            pieces.extend(route.iter().map(|r| (r.piece, !r.reversed)));
            at = point;
        } else {
            line.push(plane.to_xy(point));
        }
    }
    line.dedup();
    (line.len() > 1).then_some(Arm {
        street: 0,
        side: 1.0,
        pieces,
        line,
    })
}

/// The arm along a ray from a street of any name that leaves the roundabout within
/// [`SEED_TURN_DEG`] of the ray, carried on like any arm.
fn arm_along_ray(ray: &Ray, all: &[usize], xys: &[Vec<(f64, f64)>]) -> Option<Arm> {
    let mut best: Option<(f64, usize, bool)> = None;
    for &q in all {
        let h = &xys[q];
        for (at_start, p) in [(true, h[0]), (false, h[h.len() - 1])] {
            if d(p, (0.0, 0.0)) > SEED_RADIUS_M {
                continue;
            }
            let along: Vec<(f64, f64)> = if at_start {
                h.clone()
            } else {
                h.iter().rev().copied().collect()
            };
            let tip = point_along(&along, END_DIRECTION_M);
            let turn = ((tip.1 - p.1).atan2(tip.0 - p.0) - ray.angle + std::f64::consts::PI)
                .rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            if turn.abs() <= SEED_TURN_DEG.to_radians()
                && best.is_none_or(|(b, _, _)| turn.abs() < b)
            {
                best = Some((turn.abs(), q, at_start));
            }
        }
    }
    let (_, seed, outward) = best?;
    let mut line: Vec<(f64, f64)> = if outward {
        xys[seed].clone()
    } else {
        xys[seed].iter().rev().copied().collect()
    };
    let mut pieces = vec![(seed, outward)];
    let mut used = vec![seed];
    continue_arm(&mut line, &mut pieces, &mut used, all, xys);
    line.dedup();
    Some(Arm {
        street: ray.street,
        side: ray.side,
        pieces,
        line,
    })
}

/// The point `along_m` metres from the start of the line (its end if it is shorter).
fn point_along(line: &[(f64, f64)], along_m: f64) -> (f64, f64) {
    let mut walked = 0.0;
    for w in line.windows(2) {
        let len = d(w[0], w[1]);
        if walked + len >= along_m && len > 0.0 {
            let t = (along_m - walked) / len;
            return (
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
        }
        walked += len;
    }
    line.last().copied().unwrap_or((0.0, 0.0))
}

/// The point `back_m` metres before the end of the line (the start if it is shorter).
fn point_back(line: &[(f64, f64)], back_m: f64) -> (f64, f64) {
    let mut walked = 0.0;
    for w in line.windows(2).rev() {
        let len = d(w[0], w[1]);
        if walked + len >= back_m && len > 0.0 {
            let t = (back_m - walked) / len;
            return (
                w[1].0 + (w[0].0 - w[1].0) * t,
                w[1].1 + (w[0].1 - w[1].1) * t,
            );
        }
        walked += len;
    }
    line.first().copied().unwrap_or((0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: Coord = Coord {
        lon: 8.3,
        lat: 47.4,
    };
    /// A point `east` and `north` metres from the fictional roundabout.
    fn at(east: f64, north: f64) -> Coord {
        Coord {
            lon: O.lon + east / (O.lat.to_radians().cos() * M_PER_DEG),
            lat: O.lat + north / M_PER_DEG,
        }
    }
    fn street<'a>(name: &'a str, line: &'a [Coord]) -> PieceGeometry<'a> {
        PieceGeometry {
            street_name: Some(name),
            geometry: line,
        }
    }

    /// Hauptstrasse runs west to east, Bahnhofstrasse south to north; they meet at O.
    fn cross() -> [Vec<Coord>; 5] {
        [
            vec![at(-200.0, 0.0), at(-100.0, 0.0), at(0.0, 0.0)],
            vec![at(0.0, 0.0), at(100.0, 0.0), at(200.0, 0.0)],
            vec![at(0.0, -200.0), at(0.0, -100.0), at(0.0, 0.0)],
            vec![at(0.0, 0.0), at(0.0, 100.0), at(0.0, 200.0)],
            vec![at(300.0, 300.0), at(320.0, 300.0)],
        ]
    }

    #[test]
    fn four_areas_and_halves_on_the_border_pieces() {
        let [hw, he, bs, bn, other] = cross();
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &bn),
            street("Gartenweg", &other),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        let names: Vec<_> = layout.areas.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Südwest", "Nordost", "Südost", "Nordwest"]);
        // East of the roundabout, driving east: left is north (Nordost), right is south (Südost).
        let east = layout.halves.iter().find(|h| h.piece == 1).unwrap();
        assert_eq!((east.left, east.right), (1, 2));
        // The west piece also runs west to east: left is north (Nordwest), right is south (Südwest).
        let west = layout.halves.iter().find(|h| h.piece == 0).unwrap();
        assert_eq!((west.left, west.right), (3, 0));
        // Four border pieces have halves; the other street has none.
        assert_eq!(layout.halves.len(), 4);
        // The roundabout is where the streets meet.
        assert!((layout.roundabout.lon - O.lon).abs() < 1e-6);
    }

    #[test]
    fn polygons_hold_the_pieces_beside_the_streets() {
        let [hw, he, bs, bn, _] = cross();
        let ne_piece = [at(300.0, 300.0), at(320.0, 300.0)];
        let sw_piece = [at(-300.0, -300.0), at(-320.0, -300.0)];
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &bn),
            street("Gartenweg", &ne_piece),
            street("Gartenweg", &sw_piece),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        assert!(crate::piece_in_polygon(&ne_piece, &layout.areas[1].1));
        assert!(!crate::piece_in_polygon(&ne_piece, &layout.areas[0].1));
        assert!(crate::piece_in_polygon(&sw_piece, &layout.areas[0].1));
    }

    #[test]
    fn a_stretch_of_the_street_far_from_its_line_is_no_border_piece() {
        let [hw, he, bs, bn, _] = cross();
        let elsewhere = [at(-900.0, -900.0), at(-880.0, -900.0)];
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &bn),
            street("Hauptstrasse", &elsewhere),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        assert_eq!(layout.halves.len(), 4);
        assert!(layout.halves.iter().all(|h| h.piece != 4));
    }

    #[test]
    fn a_street_that_bends_keeps_halves_on_the_same_two_areas() {
        // Bahnhofstrasse north of the roundabout bends 100 m east; its halves stay Nordwest/Nordost.
        let [hw, he, bs, _, _] = cross();
        let bent = [at(0.0, 0.0), at(0.0, 100.0), at(100.0, 150.0)];
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &bent),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        let h = layout.halves.iter().find(|h| h.piece == 3).unwrap();
        assert_eq!((h.left, h.right), (3, 1));
    }

    fn area_of(layout: &BorderLayout, piece: &[Coord]) -> Vec<usize> {
        (0..4)
            .filter(|&i| crate::piece_in_polygon(piece, &layout.areas[i].1))
            .collect()
    }

    #[test]
    fn the_boundary_follows_a_bent_border_street_not_its_straight_line() {
        // Bahnhofstrasse north of the roundabout bends east: (0,100) -> (100,150).
        let [hw, he, bs, _, _] = cross();
        let bent = [at(0.0, 0.0), at(0.0, 100.0), at(100.0, 150.0)];
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &bent),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        // Order of the areas: Südwest, Nordost, Südost, Nordwest.
        // Above the bend (x = 50: the street is at y = 125): west side of the street.
        let above = [at(40.0, 135.0), at(60.0, 135.0)];
        assert_eq!(area_of(&layout, &above), [3]);
        // Below the bend: east side.
        let below = [at(40.0, 105.0), at(60.0, 115.0)];
        assert_eq!(area_of(&layout, &below), [1]);
    }

    #[test]
    fn two_arms_only_still_make_four_areas_that_tile_the_plane() {
        // As in the data of a real municipality: the streets are found on one side of the
        // roundabout only (Hauptstrasse west, Bahnhofstrasse south), the rest is extension.
        let [_, _, bs, ..] = cross();
        let hw_bent = [at(-200.0, 0.0), at(-100.0, 30.0), at(0.0, 0.0)];
        let pieces = [
            street("Hauptstrasse", &hw_bent),
            street("Bahnhofstrasse", &bs),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        assert_eq!(layout.halves.len(), 2);
        for east in (-5..=5).map(|i| f64::from(i) * 20.0 + 7.0) {
            for north in (-5..=5).map(|i| f64::from(i) * 20.0 + 3.0) {
                let probe = [at(east, north), at(east + 1.0, north)];
                assert_eq!(
                    area_of(&layout, &probe).len(),
                    1,
                    "({east}, {north}) is in none or several areas"
                );
            }
        }
        // North of the bent street west of the roundabout is Nordwest, south of it Südwest.
        assert_eq!(area_of(&layout, &[at(-100.0, 40.0), at(-90.0, 40.0)]), [3]);
        assert_eq!(area_of(&layout, &[at(-100.0, 20.0), at(-90.0, 20.0)]), [0]);
    }

    #[test]
    fn pieces_of_the_border_street_over_a_small_gap_still_belong_to_its_arm() {
        // A short gap (a roundabout ring of another name) between two pieces of the street.
        let [hw, he, bs, ..] = cross();
        let north_a = [at(0.0, 0.0), at(0.0, 50.0)];
        let north_b = [at(5.0, 62.0), at(30.0, 200.0)];
        let pieces = [
            street("Hauptstrasse", &hw),
            street("Hauptstrasse", &he),
            street("Bahnhofstrasse", &bs),
            street("Bahnhofstrasse", &north_a),
            street("Bahnhofstrasse", &north_b),
        ];
        let layout = border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).unwrap();
        assert!(layout.halves.iter().any(|h| h.piece == 4));
    }

    #[test]
    fn a_missing_street_gives_no_layout() {
        let [hw, ..] = cross();
        let pieces = [street("Hauptstrasse", &hw)];
        assert!(border_layout(&pieces, ["Hauptstrasse", "Bahnhofstrasse"]).is_none());
    }

    #[test]
    fn streets_far_apart_or_parallel_give_no_layout() {
        let a = [at(0.0, 0.0), at(200.0, 0.0)];
        let far = [at(0.0, 1000.0), at(200.0, 1000.0)];
        let near_parallel = [at(0.0, 30.0), at(200.0, 30.0)];
        let ap = |b: &[Coord]| border_layout(&[street("A", &a), street("B", b)], ["A", "B"]);
        assert!(ap(&far).is_none());
        assert!(ap(&near_parallel).is_none());
    }

    #[test]
    fn diagonal_streets_give_no_layout_because_the_names_do_not_fit() {
        // Streets crossing at 45 degrees from the axes: sectors are N, E, S, W; no usable names.
        let a = [at(-100.0, -100.0), at(0.0, 0.0), at(100.0, 100.0)];
        let b = [at(-100.0, 100.0), at(0.0, 0.0), at(100.0, -100.0)];
        let layout = border_layout(&[street("A", &a), street("B", &b)], ["A", "B"]);
        // The sectors are N/E/S/W, which the quadrant names cannot express.
        assert!(layout.is_none());
    }
}
