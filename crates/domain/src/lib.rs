//! PaSaGo domain logic.
//!
//! Pure Rust without I/O. It runs natively on the server and as WASM in the
//! browser (see ADR 0001). Terms follow `GLOSSARY.md`.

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

/// The status of a piece (glossary: Status).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
