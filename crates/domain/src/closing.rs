//! When a collection closes (PRD FR-9): at the end of its day in Swiss time
//! (Europe/Zurich), unless the Platform Admin set another closing time.
//!
//! Pure date arithmetic, no I/O and no wall clock: the current time always
//! comes in through a [`Clock`], so tests can fix it.

/// Seconds since 1970-01-01 00:00:00 UTC.
pub type UnixSeconds = i64;

/// Source of the current time. The server uses the system clock; tests use [`FixedClock`].
pub trait Clock: Send + Sync {
    fn now(&self) -> UnixSeconds;
}

/// A clock that always shows the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(pub UnixSeconds);

impl Clock for FixedClock {
    fn now(&self) -> UnixSeconds {
        self.0
    }
}

const DAY: i64 = 86_400;

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`]: `(year, month, day)`.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Parses `YYYY-MM-DD` into `(year, month, day)`; `None` unless it is a real calendar date.
#[must_use]
pub fn parse_day(text: &str) -> Option<(i64, i64, i64)> {
    let mut parts = text.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    if !text.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let year: i64 = y.parse().ok()?;
    let month: i64 = m.parse().ok()?;
    let day: i64 = d.parse().ok()?;
    let length = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => return None,
    };
    (1..=length).contains(&day).then_some((year, month, day))
}

/// Unix time of 01:00 UTC on the last Sunday of the month (EU switch to/from summer time).
fn last_sunday_switch(year: i64, month: i64) -> UnixSeconds {
    let last = days_from_civil(year, month, 31);
    // 1970-01-01 was a Thursday; (days + 4) % 7 == 0 is Sunday.
    let back = (last + 4).rem_euclid(7);
    (last - back) * DAY + 3600
}

/// Swiss offset from UTC at this instant: 3600 s in winter, 7200 s in summer time.
#[must_use]
pub fn swiss_offset_seconds(at: UnixSeconds) -> i64 {
    let (year, _, _) = civil_from_days(at.div_euclid(DAY));
    if (last_sunday_switch(year, 3)..last_sunday_switch(year, 10)).contains(&at) {
        7200
    } else {
        3600
    }
}

/// The instant a collection day ends: midnight at the end of `day` (`YYYY-MM-DD`) in Swiss time.
/// `None` if `day` is not a valid date.
#[must_use]
pub fn end_of_day(day: &str) -> Option<UnixSeconds> {
    let (y, m, d) = parse_day(day)?;
    let local_midnight = (days_from_civil(y, m, d) + 1) * DAY;
    // Offsets change only at 01:00 UTC, never near local midnight, so the
    // offset one hour before the naive instant is the right one.
    Some(local_midnight - swiss_offset_seconds(local_midnight - 3600))
}

/// The `YYYY-MM-DD` Swiss calendar day an instant falls on.
#[must_use]
pub fn swiss_day(at: UnixSeconds) -> String {
    let (y, m, d) = civil_from_days((at + swiss_offset_seconds(at)).div_euclid(DAY));
    format!("{y:04}-{m:02}-{d:02}")
}

/// When a collection of `day` closes: the admin's `closes_at` if set, else the end of its day.
/// `None` only for an invalid `day` without override.
#[must_use]
pub fn closing_time(day: &str, admin_closes_at: Option<UnixSeconds>) -> Option<UnixSeconds> {
    admin_closes_at.or_else(|| end_of_day(day))
}

/// Whether a collection is closed (read-only) at `now`. A collection whose day is invalid stays open.
#[must_use]
pub fn is_closed(day: &str, admin_closes_at: Option<UnixSeconds>, now: UnixSeconds) -> bool {
    closing_time(day, admin_closes_at).is_some_and(|t| now >= t)
}

/// Whether `day` (`YYYY-MM-DD`) lies before the Swiss calendar day of `now`. A collection created
/// for such a day would be closed at once. `false` for an invalid `day`.
#[must_use]
pub fn is_past_day(day: &str, now: UnixSeconds) -> bool {
    parse_day(day).is_some() && day < swiss_day(now).as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2027-05-08 00:00 UTC.
    const MAY_8_UTC: i64 = 1_809_734_400;

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2027, 5, 8) * DAY, MAY_8_UTC);
        for days in [-1000, 0, 59, 60, 11_000, 20_000, 50_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn days_are_real_calendar_dates() {
        assert_eq!(parse_day("2027-05-08"), Some((2027, 5, 8)));
        assert_eq!(parse_day("2028-02-29"), Some((2028, 2, 29)));
        for bad in [
            "",
            "tomorrow",
            "2027-5-8",
            "2027-13-01",
            "2027-00-10",
            "2027-05-32",
            "27-05-08",
            "2027-02-29",
            "2027-04-31",
            "2027-05-08-1",
            "+027-05-08",
            "2027-+5-08",
        ] {
            assert_eq!(parse_day(bad), None, "{bad}");
        }
    }

    #[test]
    fn summer_time_runs_from_last_sunday_of_march_to_last_sunday_of_october() {
        // 2027: 28 March and 31 October, both 01:00 UTC.
        let start = days_from_civil(2027, 3, 28) * DAY + 3600;
        let end = days_from_civil(2027, 10, 31) * DAY + 3600;
        assert_eq!(swiss_offset_seconds(start - 1), 3600);
        assert_eq!(swiss_offset_seconds(start), 7200);
        assert_eq!(swiss_offset_seconds(end - 1), 7200);
        assert_eq!(swiss_offset_seconds(end), 3600);
    }

    #[test]
    fn a_summer_day_ends_at_22_utc() {
        assert_eq!(end_of_day("2027-05-08"), Some(MAY_8_UTC + DAY - 7200));
    }

    #[test]
    fn a_winter_day_ends_at_23_utc() {
        let jan_8 = days_from_civil(2027, 1, 8) * DAY;
        assert_eq!(end_of_day("2027-01-08"), Some(jan_8 + DAY - 3600));
    }

    #[test]
    fn days_around_the_switches_have_23_and_25_hours() {
        let length =
            |day: &str, previous: &str| end_of_day(day).unwrap() - end_of_day(previous).unwrap();
        assert_eq!(length("2027-03-28", "2027-03-27"), 23 * 3600);
        assert_eq!(length("2027-10-31", "2027-10-30"), 25 * 3600);
        assert_eq!(length("2027-10-30", "2027-10-29"), 24 * 3600);
    }

    #[test]
    fn invalid_days_have_no_end() {
        assert_eq!(end_of_day("2027-02-30"), None);
    }

    #[test]
    fn swiss_day_follows_local_midnight() {
        let end = end_of_day("2027-05-08").unwrap();
        assert_eq!(swiss_day(end - 1), "2027-05-08");
        assert_eq!(swiss_day(end), "2027-05-09");
    }

    #[test]
    fn closes_automatically_at_the_end_of_its_day() {
        let end = end_of_day("2027-05-08").unwrap();
        assert!(!is_closed("2027-05-08", None, end - 1));
        assert!(is_closed("2027-05-08", None, end));
        assert!(is_closed("2027-05-08", None, end + 10 * DAY));
    }

    #[test]
    fn the_admin_can_close_earlier_or_later() {
        let end = end_of_day("2027-05-08").unwrap();
        assert!(is_closed("2027-05-08", Some(end - 3600), end - 3600));
        assert!(!is_closed("2027-05-08", Some(end - 3600), end - 3601));
        assert!(!is_closed("2027-05-08", Some(end + 3600), end));
        assert!(is_closed("2027-05-08", Some(end + 3600), end + 3600));
    }

    #[test]
    fn a_fixed_clock_shows_its_time() {
        assert_eq!(FixedClock(42).now(), 42);
    }

    #[test]
    fn a_day_is_past_from_local_midnight_on_not_from_utc_midnight() {
        let end = end_of_day("2027-05-08").unwrap();
        // 00:30 on 9 May in Switzerland is still 8 May in UTC.
        let half_past_midnight = end + 1800;
        assert!(is_past_day("2027-05-08", half_past_midnight));
        assert!(!is_past_day("2027-05-09", half_past_midnight));
        assert!(!is_past_day("2027-05-08", end - 1));
        assert!(!is_past_day("2027-12-31", end));
        assert!(!is_past_day("not a day", end));
    }
}
