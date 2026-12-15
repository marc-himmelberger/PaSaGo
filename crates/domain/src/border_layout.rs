//! Area layout from two border streets that meet at a roundabout (issue 28, part 5).
//!
//! The two streets divide the surroundings of the roundabout into four sectors; each becomes an
//! area. Pieces of the border streets are Border Pieces: their halves go to the areas on their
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
/// A piece of a border street further than this from the line of its street (it is another
/// stretch of a street with the same name) is no border piece.
const MAX_OFF_LINE_M: f64 = 150.0;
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
    let tau = std::f64::consts::TAU;
    let mut rays: Vec<f64> = [
        angle_a,
        angle_a + std::f64::consts::PI,
        angle_b,
        angle_b + std::f64::consts::PI,
    ]
    .iter()
    .map(|a| a.rem_euclid(tau))
    .collect();
    rays.sort_by(f64::total_cmp);
    // Reach far beyond every street vertex, so the triangles cover the whole municipality.
    let reach = 4.0
        * pieces
            .iter()
            .flat_map(|p| p.geometry.iter())
            .map(|&c| {
                let (x, y) = plane.to_xy(c);
                x.hypot(y)
            })
            .fold(1000.0, f64::max);
    let far = |angle: f64| plane.to_coord((reach * angle.cos(), reach * angle.sin()));
    let mut areas: Vec<(usize, String, Vec<Coord>)> = Vec::new();
    for i in 0..4 {
        let (r0, r1) = (rays[i], rays[(i + 1) % 4]);
        let mut mid = f64::midpoint(r0, if r1 < r0 { r1 + tau } else { r1 });
        mid = mid.rem_euclid(tau);
        let name = match (mid.cos() < 0.0, mid.sin() < 0.0) {
            (true, true) => "Südwest",
            (false, false) => "Nordost",
            (false, true) => "Südost",
            (true, false) => "Nordwest",
        };
        areas.push((i, name.to_owned(), vec![center, far(r0), far(r1)]));
    }
    // Keep the polygons (and the names) in the order Südwest, Nordost, Südost, Nordwest.
    let order = ["Südwest", "Nordost", "Südost", "Nordwest"];
    let mut sorted = Vec::new();
    for name in order {
        let found = areas.iter().find(|(_, n, _)| n == name)?;
        sorted.push(found.clone());
    }
    let area_index = |sector: usize| sorted.iter().position(|(s, _, _)| *s == sector);

    // A border piece lies on the ray of its street on the side of the roundabout it is on. The
    // two sectors next to that ray are its sides, however far the street bends from its line.
    let ray_index = |angle: f64| {
        (0..4)
            .min_by(|&i, &j| {
                let gap = |k: usize| {
                    let d = (rays[k] - angle.rem_euclid(tau)).abs();
                    d.min(tau - d)
                };
                gap(i).total_cmp(&gap(j))
            })
            .unwrap_or(0)
    };
    let mut halves = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        let Some(street) = streets.iter().position(|s| piece.street_name == Some(*s)) else {
            continue;
        };
        let g = piece.geometry;
        if g.len() < 2 {
            continue;
        }
        let s = (g.len() - 1) / 2;
        let (x0, y0) = plane.to_xy(g[s]);
        let (x1, y1) = plane.to_xy(g[s + 1]);
        if (x1 - x0).hypot(y1 - y0) == 0.0 {
            continue;
        }
        let angle = if street == 0 { angle_a } else { angle_b };
        let (ux, uy) = (angle.cos(), angle.sin());
        let (mx, my) = (f64::midpoint(x0, x1), f64::midpoint(y0, y1));
        if (my * ux - mx * uy).abs() > MAX_OFF_LINE_M {
            continue;
        }
        // Outward direction of the ray this piece is on.
        let side = if mx * ux + my * uy < 0.0 { -1.0 } else { 1.0 };
        let ray = ray_index(if side < 0.0 {
            angle + std::f64::consts::PI
        } else {
            angle
        });
        let (counter_clockwise, clockwise) = (ray, (ray + 3) % 4);
        let outward = (x1 - x0) * ux * side + (y1 - y0) * uy * side > 0.0;
        let (left, right) = if outward {
            (counter_clockwise, clockwise)
        } else {
            (clockwise, counter_clockwise)
        };
        halves.push(BorderHalves {
            piece: index,
            left: area_index(left)?,
            right: area_index(right)?,
        });
    }
    Some(BorderLayout {
        roundabout: center,
        areas: sorted.into_iter().map(|(_, n, p)| (n, p)).collect(),
        halves,
    })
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
