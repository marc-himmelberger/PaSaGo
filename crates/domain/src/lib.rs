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

#[cfg(test)]
mod tests {
    use super::*;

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
