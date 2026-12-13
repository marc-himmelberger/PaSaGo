//! Vehicle positions (PRD FR-30, FR-31). Positions are not operations: they
//! arrive every few seconds and must not bloat the operation log (see
//! `docs/collections.md`). The rules (what a valid position is, when it is
//! outdated) live here so server and browser share them.

use serde::{Deserialize, Serialize};

/// A position older than this many seconds is an Outdated Position (FR-31).
pub const OUTDATED_AFTER_SECS: i64 = 30;

/// Largest accepted accuracy radius; anything worse is not a usable fix.
pub const MAX_ACCURACY_M: f64 = 10_000.0;

/// What a position source reports: where the device is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub lon: f64,
    pub lat: f64,
    /// Radius of uncertainty in metres, if known.
    #[serde(default)]
    pub accuracy_m: Option<f64>,
}

/// Why a fix is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixError {
    /// Longitude or latitude is not a finite number in range.
    OutOfRange,
    /// The accuracy is negative, not finite or above [`MAX_ACCURACY_M`].
    InvalidAccuracy,
}

impl Fix {
    /// Checks the fix.
    ///
    /// # Errors
    /// [`FixError`] when a value is out of range.
    pub fn validate(&self) -> Result<(), FixError> {
        let in_range = |v: f64, max: f64| v.is_finite() && v.abs() <= max;
        if !in_range(self.lon, 180.0) || !in_range(self.lat, 90.0) {
            return Err(FixError::OutOfRange);
        }
        match self.accuracy_m {
            Some(a) if !a.is_finite() || !(0.0..=MAX_ACCURACY_M).contains(&a) => {
                Err(FixError::InvalidAccuracy)
            }
            _ => Ok(()),
        }
    }
}

/// Whether a position received `age_secs` ago is outdated. A clock that ran
/// backwards (negative age) counts as fresh.
#[must_use]
pub fn is_outdated(age_secs: i64) -> bool {
    age_secs > OUTDATED_AFTER_SECS
}

/// Positions recorded offline are sent later with their age; older than this they are kept
/// with this age (a device that was away for days is not trusted with history).
pub const MAX_RECORDED_AGE_SECS: i64 = 48 * 3600;

/// When a position was recorded, given the server's `now` and the age the device reports
/// (seconds since it recorded the fix; devices send an age, not a time, so a wrong device
/// clock does no harm). A missing, negative or absurd age means "just now" or the maximum.
#[must_use]
pub fn recorded_at(now: i64, age_secs: Option<i64>) -> i64 {
    now - age_secs.unwrap_or(0).clamp(0, MAX_RECORDED_AGE_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_age_gives_the_original_time_within_limits() {
        assert_eq!(recorded_at(1000, None), 1000);
        assert_eq!(recorded_at(1000, Some(90)), 910);
        assert_eq!(recorded_at(1000, Some(-5)), 1000);
        assert_eq!(
            recorded_at(1_000_000, Some(i64::MAX)),
            1_000_000 - MAX_RECORDED_AGE_SECS
        );
    }

    fn fix(lon: f64, lat: f64, accuracy_m: Option<f64>) -> Fix {
        Fix {
            lon,
            lat,
            accuracy_m,
        }
    }

    #[test]
    fn a_fix_in_switzerland_is_valid() {
        assert_eq!(fix(8.54, 47.37, Some(12.0)).validate(), Ok(()));
        assert_eq!(fix(8.54, 47.37, None).validate(), Ok(()));
    }

    #[test]
    fn out_of_range_or_non_finite_coordinates_are_refused() {
        for (lon, lat) in [
            (181.0, 0.0),
            (0.0, 91.0),
            (f64::NAN, 0.0),
            (0.0, f64::INFINITY),
        ] {
            assert_eq!(fix(lon, lat, None).validate(), Err(FixError::OutOfRange));
        }
    }

    #[test]
    fn unusable_accuracy_is_refused() {
        for a in [-1.0, f64::NAN, 10_001.0] {
            assert_eq!(
                fix(8.0, 47.0, Some(a)).validate(),
                Err(FixError::InvalidAccuracy)
            );
        }
    }

    #[test]
    fn a_position_becomes_outdated_after_thirty_seconds() {
        assert!(!is_outdated(30));
        assert!(is_outdated(31));
        assert!(!is_outdated(-5));
    }
}
