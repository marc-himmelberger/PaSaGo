//! PaSaGo domain logic.
//!
//! Pure Rust without I/O. It runs natively on the server and as WASM in the
//! browser (see ADR 0001). Terms follow `GLOSSARY.md`.

pub mod area_marking;
pub mod border_layout;
pub mod border_route;
pub mod closing;
pub mod history;
pub mod interpretation;
pub mod oplog;
pub mod own_areas;
pub mod position;
pub mod queue;
pub mod range;
pub mod ranking;
pub mod run;
pub mod show;
pub mod simulation;
pub mod street;
pub mod street_drive;
pub mod tap;

/// Streets up to this length are a single piece (PRD FR-2).
pub const SINGLE_PIECE_MAX_LENGTH_M: f64 = 20.0;

/// Target length of a piece on a longer street (PRD FR-2).
pub const TARGET_PIECE_LENGTH_M: f64 = 10.0;

/// Divides a street of the given length into pieces and returns their lengths.
///
/// A street of up to 20 m is one piece. A longer street is divided into equal
/// pieces of about 10 m, without leaving a tiny remainder.
///
/// Returns an empty list for a length that is not positive or not finite.
#[must_use]
pub fn piece_lengths(street_length_m: f64) -> Vec<f64> {
    if !street_length_m.is_finite() || street_length_m <= 0.0 {
        return Vec::new();
    }
    if street_length_m <= SINGLE_PIECE_MAX_LENGTH_M {
        return vec![street_length_m];
    }
    // The count is small and positive here, so the conversion is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (street_length_m / TARGET_PIECE_LENGTH_M).round() as usize;
    #[allow(clippy::cast_precision_loss)]
    let each = street_length_m / count as f64;
    vec![each; count]
}

/// A position on the earth (WGS 84), in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord {
    pub lon: f64,
    pub lat: f64,
}

fn distance_m(a: Coord, b: Coord) -> f64 {
    use geo::{Distance, Haversine, Point};
    Haversine.distance(Point::new(a.lon, a.lat), Point::new(b.lon, b.lat))
}

/// Length of a polyline in metres.
#[must_use]
pub fn polyline_length_m(line: &[Coord]) -> f64 {
    line.windows(2).map(|w| distance_m(w[0], w[1])).sum()
}

/// Divides the geometry of a street into the geometries of its pieces (PRD FR-2).
///
/// The lengths follow [`piece_lengths`]. Consecutive pieces share their end
/// point, bends of the street are kept, and the first piece starts and the last
/// piece ends where the street does. Repeated points are ignored. A street
/// without length (fewer than two distinct points) has no pieces.
#[must_use]
pub fn divide_street(street: &[Coord]) -> Vec<Vec<Coord>> {
    let mut points: Vec<Coord> = Vec::with_capacity(street.len());
    for &p in street {
        if points.last() != Some(&p) {
            points.push(p);
        }
    }
    let total = polyline_length_m(&points);
    let lengths = piece_lengths(total);
    if lengths.is_empty() || points.len() < 2 {
        return Vec::new();
    }
    let count = lengths.len();
    if count == 1 {
        return vec![points];
    }

    let mut pieces = Vec::with_capacity(count);
    let mut segment = 0; // index of the segment (points[segment], points[segment + 1])
    let mut segment_start = 0.0; // distance along the street at points[segment]
    let mut current = vec![points[0]];
    for (i, each) in lengths.iter().enumerate() {
        if i == count - 1 {
            current.extend_from_slice(&points[segment + 1..]);
            pieces.push(current);
            break;
        }
        #[allow(clippy::cast_precision_loss)]
        let boundary = each * (i + 1) as f64;
        loop {
            let segment_end = segment_start + distance_m(points[segment], points[segment + 1]);
            if segment_end >= boundary || segment + 2 >= points.len() {
                let t =
                    ((boundary - segment_start) / (segment_end - segment_start)).clamp(0.0, 1.0);
                let a = points[segment];
                let b = points[segment + 1];
                let cut = Coord {
                    lon: a.lon + (b.lon - a.lon) * t,
                    lat: a.lat + (b.lat - a.lat) * t,
                };
                current.push(cut);
                pieces.push(std::mem::replace(&mut current, vec![cut]));
                break;
            }
            segment += 1;
            segment_start = segment_end;
            current.push(points[segment]);
        }
    }
    pieces
}

/// No piece is shorter than this (metres) because of a junction: a junction that would leave
/// a shorter stretch between two cuts is not cut (PRD FR-2).
pub const MIN_PIECE_LENGTH_M: f64 = 5.0;

/// Like [`divide_street`], but the street is first cut at its inner points where another
/// street meets it (`is_junction`), so that no piece runs across a junction. A stretch between
/// two cuts is then divided as usual. A cut that would leave a stretch shorter than
/// [`MIN_PIECE_LENGTH_M`] is left out.
#[must_use]
pub fn divide_street_at(street: &[Coord], is_junction: &dyn Fn(Coord) -> bool) -> Vec<Vec<Coord>> {
    let mut points: Vec<Coord> = Vec::with_capacity(street.len());
    for &p in street {
        if points.last() != Some(&p) {
            points.push(p);
        }
    }
    if points.len() < 2 {
        return Vec::new();
    }
    // Cut points as indexes into `points`, always with the first and the last point.
    let mut cuts: Vec<usize> = vec![0];
    cuts.extend((1..points.len() - 1).filter(|&i| is_junction(points[i])));
    cuts.push(points.len() - 1);
    let stretch = |cuts: &[usize], k: usize| polyline_length_m(&points[cuts[k]..=cuts[k + 1]]);
    // Drop cuts until every stretch is long enough: the one next to the shorter neighbour.
    while let Some(short) = (0..cuts.len() - 1).find(|&k| stretch(&cuts, k) < MIN_PIECE_LENGTH_M)
        && cuts.len() > 2
    {
        let drop = if short == 0 {
            1
        } else if short == cuts.len() - 2 || stretch(&cuts, short - 1) <= stretch(&cuts, short + 1)
        {
            short
        } else {
            short + 1
        };
        cuts.remove(drop);
    }
    cuts.windows(2)
        .flat_map(|w| divide_street(&points[w[0]..=w[1]]))
        .collect()
}

/// Whether a ring of at least three distinct, finite points can be an area polygon.
/// The ring may be open or closed.
#[must_use]
pub fn is_valid_polygon(ring: &[Coord]) -> bool {
    if ring
        .iter()
        .any(|c| !c.lon.is_finite() || !c.lat.is_finite())
    {
        return false;
    }
    let mut distinct: Vec<Coord> = Vec::new();
    for &c in ring {
        if !distinct.contains(&c) {
            distinct.push(c);
        }
    }
    distinct.len() >= 3
}

/// The point halfway along a piece, measured along its geometry.
#[must_use]
pub fn piece_midpoint(piece: &[Coord]) -> Option<Coord> {
    let first = *piece.first()?;
    let half = polyline_length_m(piece) / 2.0;
    let mut walked = 0.0;
    for w in piece.windows(2) {
        let d = distance_m(w[0], w[1]);
        if d > 0.0 && walked + d >= half {
            let t = (half - walked) / d;
            return Some(Coord {
                lon: w[0].lon + (w[1].lon - w[0].lon) * t,
                lat: w[0].lat + (w[1].lat - w[0].lat) * t,
            });
        }
        walked += d;
    }
    Some(first)
}

/// Whether a piece lies in an area polygon (PRD FR-3): its midpoint is inside.
///
/// A piece that crosses the polygon boundary belongs to the polygon only if
/// more than half of it is inside (by the midpoint); the Platform Admin
/// reassigns such border pieces individually. An invalid polygon contains nothing.
#[must_use]
pub fn piece_in_polygon(piece: &[Coord], polygon: &[Coord]) -> bool {
    use geo::{Contains, LineString, Point, Polygon};
    if !is_valid_polygon(polygon) {
        return false;
    }
    let Some(mid) = piece_midpoint(piece) else {
        return false;
    };
    let ring: LineString<f64> = polygon.iter().map(|c| (c.lon, c.lat)).collect();
    Polygon::new(ring, vec![]).contains(&Point::new(mid.lon, mid.lat))
}

/// The status of a piece (glossary: Status).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceStatus {
    Open,
    Collected,
    Controlled,
    Excluded,
}

impl PieceStatus {
    /// All statuses, in the order Open, Collected, Controlled, Excluded.
    pub const ALL: [Self; 4] = [
        Self::Open,
        Self::Collected,
        Self::Controlled,
        Self::Excluded,
    ];

    /// Stable lowercase name used in storage and in the map data.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Collected => "collected",
            Self::Controlled => "controlled",
            Self::Excluded => "excluded",
        }
    }

    /// Inverse of [`PieceStatus::as_str`].
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }
}

/// Why a piece is excluded (PRD FR-5); stored per area layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Marking {
    /// "no house entrances" (keine Hauseingänge)
    NoEntrances,
    /// "not relevant" (nicht relevant)
    NotRelevant,
    /// "not drivable" (nicht befahrbar)
    NotDrivable,
}

impl Marking {
    /// All markings.
    pub const ALL: [Self; 3] = [Self::NoEntrances, Self::NotRelevant, Self::NotDrivable];

    /// Stable name used in storage and in the API.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoEntrances => "no_entrances",
            Self::NotRelevant => "not_relevant",
            Self::NotDrivable => "not_drivable",
        }
    }

    /// Inverse of [`Marking::as_str`].
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == name)
    }
}

/// The status a piece has in a layout: a marked piece is Excluded whatever
/// its stored status (PRD FR-5).
#[must_use]
pub fn effective_status(status: PieceStatus, marking: Option<Marking>) -> PieceStatus {
    if marking.is_some() {
        PieceStatus::Excluded
    } else {
        status
    }
}

/// One side of a piece, seen in the direction of the piece's geometry (glossary: Half).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// Stable name used in storage and in the API.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Inverse of [`Side::as_str`].
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Which area(s) a piece belongs to in a layout (PRD FR-3, FR-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceAssignment {
    /// Belongs to no area.
    Unassigned,
    /// Belongs entirely to one area.
    Whole(i64),
    /// A border street: each half belongs to its own area (or to none).
    Halves {
        left: Option<i64>,
        right: Option<i64>,
    },
}

impl PieceAssignment {
    /// The share of the piece's length (0, 0.5 or 1) that counts for the area.
    #[must_use]
    pub fn share_for(self, area_id: i64) -> f64 {
        match self {
            Self::Unassigned => 0.0,
            Self::Whole(a) => f64::from(u8::from(a == area_id)),
            Self::Halves { left, right } => {
                0.5 * f64::from(u8::from(left == Some(area_id)))
                    + 0.5 * f64::from(u8::from(right == Some(area_id)))
            }
        }
    }

    /// The areas a change of `side` (`None`: both halves) of the piece touches.
    #[must_use]
    pub fn areas_of(self, side: Option<Side>) -> Vec<i64> {
        match (self, side) {
            (Self::Unassigned, _) => Vec::new(),
            (Self::Whole(a), _) => vec![a],
            (Self::Halves { left, .. }, Some(Side::Left)) => left.into_iter().collect(),
            (Self::Halves { right, .. }, Some(Side::Right)) => right.into_iter().collect(),
            (Self::Halves { left, right }, None) => {
                let mut areas: Vec<i64> = left.into_iter().chain(right).collect();
                areas.dedup();
                areas
            }
        }
    }

    /// Whether marking `side` of the piece (`None`: the whole piece) touches only the area:
    /// a whole piece must belong to it, a half its own half; a whole mark of a border piece
    /// needs both halves in the area. Used to check what a Mark Area operation names.
    #[must_use]
    pub fn contains_only(self, area_id: i64, side: Option<Side>) -> bool {
        let mine = Some(area_id);
        match (self, side) {
            (Self::Unassigned, _) => false,
            (Self::Whole(a), _) => a == area_id,
            (Self::Halves { left, .. }, Some(Side::Left)) => left == mine,
            (Self::Halves { right, .. }, Some(Side::Right)) => right == mine,
            (Self::Halves { left, right }, None) => left == mine && right == mine,
        }
    }
}

/// Relevant street length in metres per status (PRD FR-17).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    pub controlled_m: f64,
    pub collected_m: f64,
    pub open_m: f64,
}

impl Progress {
    /// The Collected plus Controlled share of the relevant length in whole percent (what the
    /// progress bar says). Never 0 while something is done and never 100 while something is
    /// open, so a nearly empty or nearly finished area is not shown as empty or finished.
    #[must_use]
    pub fn done_percent(&self) -> u32 {
        let total = self.total_m();
        let done = self.controlled_m + self.collected_m;
        if total <= 0.0 || done <= 0.0 {
            return 0;
        }
        if self.open_m <= 0.0 {
            return 100;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = (done / total * 100.0).round() as u32;
        whole.clamp(1, 99)
    }

    /// Total relevant length; Excluded length is not part of it.
    #[must_use]
    pub fn total_m(&self) -> f64 {
        self.controlled_m + self.collected_m + self.open_m
    }

    /// Adds a length with the given status; Excluded length is ignored.
    pub fn add(&mut self, length_m: f64, status: PieceStatus) {
        match status {
            PieceStatus::Open => self.open_m += length_m,
            PieceStatus::Collected => self.collected_m += length_m,
            PieceStatus::Controlled => self.controlled_m += length_m,
            PieceStatus::Excluded => {}
        }
    }
}

/// A piece as needed for progress in one area layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressPiece {
    pub length_m: f64,
    /// The status of the whole piece; for a piece with halves, the status of the left half.
    pub status: PieceStatus,
    /// The status of the right half of a piece with halves; `None` means the same as `status`.
    pub right_status: Option<PieceStatus>,
    pub marking: Option<Marking>,
    pub assignment: PieceAssignment,
}

/// Progress of one area (PRD FR-4, FR-5, FR-17): by length, only the part of each piece
/// that belongs to the area, and without marked or Excluded pieces.
#[must_use]
pub fn area_progress(pieces: &[ProgressPiece], area_id: i64) -> Progress {
    let mut progress = Progress::default();
    for piece in pieces {
        if let PieceAssignment::Halves { left, right } = piece.assignment {
            let right_status = piece.right_status.unwrap_or(piece.status);
            for (owner, status) in [(left, piece.status), (right, right_status)] {
                if owner == Some(area_id) {
                    progress.add(
                        piece.length_m * 0.5,
                        effective_status(status, piece.marking),
                    );
                }
            }
            continue;
        }
        let share = piece.assignment.share_for(area_id);
        if share > 0.0 {
            progress.add(
                piece.length_m * share,
                effective_status(piece.status, piece.marking),
            );
        }
    }
    progress
}

/// Progress of a whole collection (PRD FR-18): the sum over the given areas. Pieces that belong
/// to no area are not part of any area and are not counted.
#[must_use]
pub fn overall_progress(pieces: &[ProgressPiece], area_ids: &[i64]) -> Progress {
    let mut total = Progress::default();
    for area_id in area_ids {
        let p = area_progress(pieces, *area_id);
        total.controlled_m += p.controlled_m;
        total.collected_m += p.collected_m;
        total.open_m += p.open_m;
    }
    total
}

/// How far (in metres) the shape and length of a piece may differ between two
/// street data versions for it to still count as the same piece. It absorbs
/// rounding of coordinates, not real changes of a street.
pub const PIECE_MATCH_TOLERANCE_M: f64 = 1.0;

/// A piece as far as matching across street data versions needs it. Piece ids
/// are not stable across versions, so the street name and geometry decide.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceShape {
    pub street_name: Option<String>,
    pub geometry: Vec<Coord>,
}

/// The counterpart of an old piece in the new version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceMatch {
    /// Index into the list of new pieces.
    pub index: usize,
    /// The new piece runs in the opposite direction, so its left and right
    /// halves are the old piece's right and left halves.
    pub reversed: bool,
}

/// Metres per degree of latitude (and of longitude at the equator).
const METRES_PER_DEGREE: f64 = 111_194.93;

/// Distance in metres from `p` to the polyline, on a local flat projection
/// (accurate enough for pieces of a few metres to a few hundred metres).
fn distance_to_polyline_m(p: Coord, line: &[Coord]) -> f64 {
    let kx = METRES_PER_DEGREE * p.lat.to_radians().cos();
    let project = |c: Coord| ((c.lon - p.lon) * kx, (c.lat - p.lat) * METRES_PER_DEGREE);
    let mut best = f64::INFINITY;
    for pair in line.windows(2) {
        let (ax, ay) = project(pair[0]);
        let (bx, by) = project(pair[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            ((-ax * dx - ay * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        best = best.min((ax + t * dx).hypot(ay + t * dy));
    }
    if line.len() == 1 {
        let (x, y) = project(line[0]);
        best = x.hypot(y);
    }
    best
}

fn within_tolerance(a: &[Coord], b: &[Coord]) -> bool {
    a.iter()
        .all(|&p| distance_to_polyline_m(p, b) <= PIECE_MATCH_TOLERANCE_M)
}

/// Finds, for each old piece, its counterpart among the new pieces (PRD FR-1a).
///
/// Two pieces are the same if they have the same street name, their lengths
/// differ by at most [`PIECE_MATCH_TOLERANCE_M`] and every point of each lies
/// within that distance of the other, in either direction. A new piece is the
/// counterpart of at most one old piece. Old pieces without counterpart (the
/// result is `None`) are the changed pieces.
#[must_use]
pub fn match_pieces(old: &[PieceShape], new: &[PieceShape]) -> Vec<Option<PieceMatch>> {
    use std::collections::HashMap;
    let mut by_name: HashMap<Option<&str>, Vec<usize>> = HashMap::new();
    for (i, piece) in new.iter().enumerate() {
        by_name
            .entry(piece.street_name.as_deref())
            .or_default()
            .push(i);
    }
    let lengths: Vec<f64> = new.iter().map(|p| polyline_length_m(&p.geometry)).collect();
    let mut taken = vec![false; new.len()];
    old.iter()
        .map(|o| {
            let (&first, &last) = (o.geometry.first()?, o.geometry.last()?);
            let length = polyline_length_m(&o.geometry);
            let candidates = by_name.get(&o.street_name.as_deref())?;
            let index = candidates.iter().copied().find(|&i| {
                !taken[i]
                    && (lengths[i] - length).abs() <= PIECE_MATCH_TOLERANCE_M
                    && within_tolerance(&o.geometry, &new[i].geometry)
                    && within_tolerance(&new[i].geometry, &o.geometry)
            })?;
            taken[index] = true;
            let n = &new[index].geometry;
            let reversed = n.first().zip(n.last()).is_some_and(|(&nf, &nl)| {
                distance_m(first, nl) + distance_m(last, nf)
                    < distance_m(first, nf) + distance_m(last, nl)
            });
            Some(PieceMatch { index, reversed })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn done_percent_counts_collected_and_controlled_and_never_rounds_to_the_extremes() {
        let p = |controlled_m, collected_m, open_m| {
            super::Progress {
                controlled_m,
                collected_m,
                open_m,
            }
            .done_percent()
        };
        assert_eq!(p(0.0, 0.0, 0.0), 0);
        assert_eq!(p(0.0, 0.0, 120.0), 0);
        assert_eq!(p(20.0, 30.0, 50.0), 50);
        assert_eq!(p(0.0, 1.0, 999.0), 1);
        assert_eq!(p(0.0, 999.0, 1.0), 99);
        assert_eq!(p(10.0, 90.0, 0.0), 100);
    }

    use super::*;

    fn shape(name: Option<&str>, points: &[(f64, f64)]) -> PieceShape {
        PieceShape {
            street_name: name.map(str::to_owned),
            geometry: points
                .iter()
                .map(|&(lon, lat)| Coord { lon, lat })
                .collect(),
        }
    }

    const SPAN: f64 = 0.0000899; // about 10 m of latitude

    #[test]
    fn a_piece_with_the_same_street_and_geometry_is_found_even_at_another_index() {
        let at = |n: f64| {
            shape(
                Some("Hauptstrasse"),
                &[(8.0, 47.0 + n * SPAN), (8.0, 47.0 + (n + 1.0) * SPAN)],
            )
        };
        let old = [at(6.0)];
        let new = [at(0.0), at(6.0)];
        assert_eq!(
            match_pieces(&old, &new),
            vec![Some(PieceMatch {
                index: 1,
                reversed: false
            })]
        );
    }

    #[test]
    fn a_renamed_moved_or_resized_piece_has_no_counterpart() {
        let line = [(8.0, 47.0), (8.0, 47.0 + SPAN)];
        let old = [shape(Some("Kurzgasse"), &line)];
        let renamed = [shape(Some("Kurzweg"), &line)];
        let unnamed = [shape(None, &line)];
        let moved = [shape(
            Some("Kurzgasse"),
            &[(8.0003, 47.0), (8.0003, 47.0 + SPAN)],
        )];
        let longer = [shape(
            Some("Kurzgasse"),
            &[(8.0, 47.0), (8.0, 47.0 + 2.0 * SPAN)],
        )];
        for new in [renamed, unnamed, moved, longer] {
            assert_eq!(match_pieces(&old, &new), vec![None]);
        }
        assert_eq!(match_pieces(&old, &[]), vec![None]);
    }

    #[test]
    fn small_coordinate_differences_do_not_count_as_a_change() {
        let old = [shape(Some("A"), &[(8.0, 47.0), (8.0, 47.0 + SPAN)])];
        let new = [shape(
            Some("A"),
            &[(8.000_002, 47.000_000_3), (8.000_002, 47.0 + SPAN)],
        )];
        assert!(match_pieces(&old, &new)[0].is_some());
    }

    #[test]
    fn a_reversed_piece_is_found_and_flagged() {
        let old = [shape(Some("A"), &[(8.0, 47.0), (8.0, 47.0 + SPAN)])];
        let new = [shape(Some("A"), &[(8.0, 47.0 + SPAN), (8.0, 47.0)])];
        assert_eq!(
            match_pieces(&old, &new),
            vec![Some(PieceMatch {
                index: 0,
                reversed: true
            })]
        );
    }

    #[test]
    fn a_new_piece_is_the_counterpart_of_only_one_old_piece() {
        let line = [(8.0, 47.0), (8.0, 47.0 + SPAN)];
        let old = [shape(Some("A"), &line), shape(Some("A"), &line)];
        let new = [shape(Some("A"), &line)];
        let m = match_pieces(&old, &new);
        assert_eq!(m.iter().filter(|m| m.is_some()).count(), 1);
    }

    #[test]
    fn a_piece_without_geometry_has_no_counterpart() {
        let old = [shape(Some("A"), &[])];
        let new = [shape(Some("A"), &[(8.0, 47.0), (8.0, 47.0 + SPAN)])];
        assert_eq!(match_pieces(&old, &new), vec![None]);
    }

    fn progress_piece(
        length_m: f64,
        status: PieceStatus,
        marking: Option<Marking>,
        assignment: PieceAssignment,
    ) -> ProgressPiece {
        ProgressPiece {
            length_m,
            status,
            right_status: None,
            marking,
            assignment,
        }
    }

    #[test]
    fn the_halves_of_a_border_street_count_only_for_their_own_area() {
        let border = progress_piece(
            10.0,
            PieceStatus::Collected,
            None,
            PieceAssignment::Halves {
                left: Some(1),
                right: Some(2),
            },
        );
        let whole_a = progress_piece(10.0, PieceStatus::Open, None, PieceAssignment::Whole(1));
        let pieces = [border, whole_a];
        let a = area_progress(&pieces, 1);
        assert_eq!((a.collected_m, a.open_m), (5.0, 10.0));
        let b = area_progress(&pieces, 2);
        assert_eq!((b.collected_m, b.open_m, b.total_m()), (5.0, 0.0, 5.0));
        assert!(area_progress(&pieces, 3).total_m().abs() < 1e-9);
    }

    #[test]
    fn overall_progress_adds_up_the_areas_and_skips_pieces_without_area() {
        let pieces = [
            progress_piece(
                10.0,
                PieceStatus::Collected,
                None,
                PieceAssignment::Whole(1),
            ),
            progress_piece(20.0, PieceStatus::Open, None, PieceAssignment::Whole(2)),
            progress_piece(30.0, PieceStatus::Open, None, PieceAssignment::Unassigned),
            progress_piece(
                8.0,
                PieceStatus::Controlled,
                None,
                PieceAssignment::Halves {
                    left: Some(1),
                    right: Some(2),
                },
            ),
        ];
        let all = overall_progress(&pieces, &[1, 2]);
        assert_eq!(
            (all.controlled_m, all.collected_m, all.open_m),
            (8.0, 10.0, 20.0)
        );
    }

    #[test]
    fn each_half_counts_with_its_own_status() {
        let mut border = progress_piece(
            10.0,
            PieceStatus::Collected,
            None,
            PieceAssignment::Halves {
                left: Some(1),
                right: Some(2),
            },
        );
        border.right_status = Some(PieceStatus::Open);
        let pieces = [border];
        let a = area_progress(&pieces, 1);
        assert_eq!((a.collected_m, a.open_m), (5.0, 0.0));
        let b = area_progress(&pieces, 2);
        assert_eq!((b.collected_m, b.open_m), (0.0, 5.0));
    }

    #[test]
    fn both_halves_in_one_area_count_fully_and_a_missing_half_counts_for_nobody() {
        let same = PieceAssignment::Halves {
            left: Some(1),
            right: Some(1),
        };
        assert!((same.share_for(1) - 1.0).abs() < 1e-9);
        let one = PieceAssignment::Halves {
            left: Some(1),
            right: None,
        };
        assert!((one.share_for(1) - 0.5).abs() < 1e-9);
        assert!(one.share_for(2).abs() < 1e-9);
    }

    #[test]
    fn a_target_belongs_to_an_area_only_if_everything_it_marks_does() {
        assert!(PieceAssignment::Whole(1).contains_only(1, None));
        assert!(!PieceAssignment::Whole(2).contains_only(1, None));
        assert!(!PieceAssignment::Unassigned.contains_only(1, None));
        let border = PieceAssignment::Halves {
            left: Some(1),
            right: Some(2),
        };
        assert!(border.contains_only(1, Some(Side::Left)));
        assert!(!border.contains_only(1, Some(Side::Right)));
        assert!(border.contains_only(2, Some(Side::Right)));
        // A whole mark would also touch the other half.
        assert!(!border.contains_only(1, None));
        let same = PieceAssignment::Halves {
            left: Some(1),
            right: Some(1),
        };
        assert!(same.contains_only(1, None));
    }

    #[test]
    fn marked_and_excluded_pieces_are_not_counted_and_lengths_weigh_by_metres() {
        let pieces = [
            progress_piece(
                10.0,
                PieceStatus::Controlled,
                None,
                PieceAssignment::Whole(1),
            ),
            progress_piece(2.0, PieceStatus::Open, None, PieceAssignment::Whole(1)),
            progress_piece(
                50.0,
                PieceStatus::Collected,
                Some(Marking::NotDrivable),
                PieceAssignment::Whole(1),
            ),
            progress_piece(7.0, PieceStatus::Excluded, None, PieceAssignment::Whole(1)),
        ];
        let p = area_progress(&pieces, 1);
        assert_eq!((p.controlled_m, p.collected_m, p.open_m), (10.0, 0.0, 2.0));
        assert_eq!(p.total_m(), 12.0);
        assert_eq!(
            effective_status(PieceStatus::Open, Some(Marking::NoEntrances)),
            PieceStatus::Excluded
        );
        assert_eq!(effective_status(PieceStatus::Open, None), PieceStatus::Open);
    }

    #[test]
    fn marking_and_side_names_round_trip() {
        for m in Marking::ALL {
            assert_eq!(Marking::parse(m.as_str()), Some(m));
        }
        assert_eq!(Marking::parse("x"), None);
        for s in [Side::Left, Side::Right] {
            assert_eq!(Side::parse(s.as_str()), Some(s));
        }
        assert_eq!(Side::parse("up"), None);
    }

    #[test]
    fn status_names_round_trip_and_unknown_names_are_rejected() {
        for status in PieceStatus::ALL {
            assert_eq!(PieceStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(PieceStatus::parse("open"), Some(PieceStatus::Open));
        assert_eq!(PieceStatus::parse("done"), None);
    }

    fn north(meters: f64) -> Coord {
        // One degree of latitude is about 111 195 m on the mean earth sphere.
        Coord {
            lon: 8.0,
            lat: 47.0 + meters / 111_195.0,
        }
    }

    fn straight_street(length_m: f64) -> Vec<Coord> {
        vec![north(0.0), north(length_m)]
    }

    fn piece_length(piece: &[Coord]) -> f64 {
        polyline_length_m(piece)
    }

    #[test]
    fn a_100_m_street_is_divided_into_ten_pieces_of_equal_length() {
        let pieces = divide_street(&straight_street(100.0));
        assert_eq!(pieces.len(), 10);
        for piece in &pieces {
            assert!((piece_length(piece) - 10.0).abs() < 0.05);
        }
    }

    #[test]
    fn an_18_m_street_is_one_piece_with_its_whole_geometry() {
        let street = straight_street(18.0);
        assert_eq!(divide_street(&street), vec![street]);
    }

    #[test]
    fn pieces_of_a_bent_street_follow_the_bend_and_join_up() {
        let corner = north(45.0);
        let end = Coord {
            lon: corner.lon + 45.0 / 75_900.0,
            lat: corner.lat,
        };
        let street = vec![north(0.0), corner, end];
        let pieces = divide_street(&street);
        let total: f64 = pieces.iter().map(|p| piece_length(p)).sum();
        assert!((total - polyline_length_m(&street)).abs() < 0.01);
        assert!(pieces.len() >= 8);
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].last(), pair[1].first());
        }
        assert_eq!(pieces.first().unwrap().first(), street.first());
        assert_eq!(pieces.last().unwrap().last(), street.last());
        // One piece contains the corner as an inner point.
        assert!(pieces.iter().any(|p| p.contains(&corner)));
    }

    #[test]
    fn degenerate_streets_have_no_pieces() {
        assert!(divide_street(&[]).is_empty());
        assert!(divide_street(&[north(0.0)]).is_empty());
        assert!(divide_street(&[north(0.0), north(0.0)]).is_empty());
    }

    #[test]
    fn repeated_points_do_not_change_the_division() {
        let mut street = straight_street(100.0);
        street.insert(1, north(0.0));
        assert_eq!(divide_street(&street).len(), 10);
    }

    fn square(west: f64, south: f64, east: f64, north: f64) -> Vec<Coord> {
        [(west, south), (east, south), (east, north), (west, north)]
            .map(|(lon, lat)| Coord { lon, lat })
            .to_vec()
    }

    #[test]
    fn a_piece_inside_a_polygon_belongs_to_it_and_one_outside_does_not() {
        let piece = vec![north(10.0), north(20.0)];
        let around = square(7.999, 46.999, 8.001, 47.001);
        let elsewhere = square(8.01, 46.999, 8.02, 47.001);
        assert!(piece_in_polygon(&piece, &around));
        assert!(!piece_in_polygon(&piece, &elsewhere));
    }

    #[test]
    fn a_piece_crossing_the_boundary_belongs_by_its_midpoint() {
        // The boundary is at 12 m; the piece spans 10 to 30 m, midpoint 20 m.
        let piece = vec![north(10.0), north(30.0)];
        let south_part = square(7.999, 46.999, 8.001, 47.0 + 12.0 / 111_195.0);
        let north_part = square(7.999, 47.0 + 12.0 / 111_195.0, 8.001, 47.01);
        assert!(!piece_in_polygon(&piece, &south_part));
        assert!(piece_in_polygon(&piece, &north_part));
    }

    #[test]
    fn the_midpoint_follows_a_bent_piece() {
        let corner = north(10.0);
        let end = Coord {
            lon: corner.lon + 10.0 / 75_900.0,
            lat: corner.lat,
        };
        let mid = piece_midpoint(&[north(0.0), corner, end]).unwrap();
        assert!((mid.lat - corner.lat).abs() < 1e-6);
        assert!((mid.lon - corner.lon).abs() < 1e-6);
    }

    #[test]
    fn degenerate_polygons_and_pieces_contain_nothing() {
        let piece = vec![north(10.0), north(20.0)];
        assert!(!piece_in_polygon(&piece, &[]));
        assert!(!piece_in_polygon(&piece, &square(8.0, 47.0, 8.0, 47.0)));
        assert!(!is_valid_polygon(&[north(0.0), north(1.0)]));
        assert!(!is_valid_polygon(&[
            north(0.0),
            north(1.0),
            Coord {
                lon: f64::NAN,
                lat: 47.0
            }
        ]));
        assert!(!piece_in_polygon(&[], &square(7.0, 46.0, 9.0, 48.0)));
        assert!(is_valid_polygon(&square(7.0, 46.0, 9.0, 48.0)));
    }

    fn total(lengths: &[f64]) -> f64 {
        lengths.iter().sum()
    }

    #[test]
    fn a_100_m_street_has_ten_equal_pieces() {
        let pieces = piece_lengths(100.0);
        assert_eq!(pieces.len(), 10);
        assert!(pieces.iter().all(|p| (p - 10.0).abs() < 1e-9));
    }

    #[test]
    fn an_18_m_street_is_one_piece() {
        assert_eq!(piece_lengths(18.0), vec![18.0]);
    }

    #[test]
    fn a_20_m_street_is_still_one_piece() {
        assert_eq!(piece_lengths(20.0), vec![20.0]);
    }

    #[test]
    fn a_25_m_street_has_equal_pieces_of_roughly_10_m() {
        let pieces = piece_lengths(25.0);
        assert!(pieces.len() >= 2);
        let first = pieces[0];
        assert!(pieces.iter().all(|p| (p - first).abs() < 1e-9));
        assert!((8.0..=13.0).contains(&first), "piece length was {first}");
        assert!((total(&pieces) - 25.0).abs() < 1e-9);
    }

    #[test]
    fn pieces_always_add_up_to_the_street_length() {
        for length in [20.1, 31.0, 47.3, 99.9, 1234.5] {
            assert!((total(&piece_lengths(length)) - length).abs() < 1e-9);
        }
    }

    #[test]
    fn invalid_lengths_have_no_pieces() {
        assert!(piece_lengths(0.0).is_empty());
        assert!(piece_lengths(-5.0).is_empty());
        assert!(piece_lengths(f64::NAN).is_empty());
        assert!(piece_lengths(f64::INFINITY).is_empty());
    }

    #[test]
    fn a_street_is_cut_at_a_junction_and_each_stretch_divided_on_its_own() {
        // 100 m with a junction at 30 m: 30 m -> 3 pieces, 70 m -> 7 pieces.
        let street = vec![north(0.0), north(30.0), north(100.0)];
        let at_30 = |c: Coord| (c.lat - north(30.0).lat).abs() < 1e-9;
        let pieces = divide_street_at(&street, &at_30);
        assert_eq!(pieces.len(), 10);
        assert!(pieces.iter().any(|p| p.last() == Some(&north(30.0))));
        // Pieces share their ends, so the street stays connected.
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].last(), pair[1].first());
        }
    }

    #[test]
    fn a_junction_that_would_leave_less_than_five_metres_is_not_cut() {
        // Junction 3 m from the start: not cut, the street is divided as a whole (10 pieces).
        let street = vec![north(0.0), north(3.0), north(100.0)];
        let near = |c: Coord| (c.lat - north(3.0).lat).abs() < 1e-9;
        assert_eq!(divide_street_at(&street, &near).len(), 10);
        // Two junctions 4 m apart: one of them goes, no stretch is shorter than 5 m.
        let street = vec![north(0.0), north(40.0), north(44.0), north(100.0)];
        let two = |c: Coord| c != north(0.0) && c != north(100.0);
        let pieces = divide_street_at(&street, &two);
        assert!(
            pieces
                .iter()
                .all(|p| polyline_length_m(p) >= MIN_PIECE_LENGTH_M)
        );
    }

    #[test]
    fn without_a_junction_the_division_is_the_same() {
        let street = straight_street(100.0);
        assert_eq!(
            divide_street_at(&street, &|_| false),
            divide_street(&street)
        );
    }
}
