//! The simulated vehicle of demo mode (PRD FR-41): a true position moved by
//! steering input, reported with reproducible random inaccuracy
//! ([`PositionNoise`]) and optional implausible [`jump`](SimulatedVehicle::jump)s.
//! Pure and deterministic, so the browser simulator and unit tests share it.

use crate::Coord;
use crate::position::Fix;
use crate::street_drive::StreetFollower;

/// Metres per degree of latitude (WGS 84, close enough for a simulator).
const METRES_PER_DEGREE: f64 = 111_320.0;

/// Seeded random numbers (`SplitMix64`): the same seed gives the same sequence.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in (0, 1].
    #[allow(clippy::cast_precision_loss)]
    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }

    /// Standard normal (Box-Muller).
    fn gaussian(&mut self) -> f64 {
        let (a, b) = (self.unit(), self.unit());
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }
}

/// Random GPS inaccuracy: a normally distributed offset in metres per axis.
#[derive(Debug, Clone)]
pub struct PositionNoise {
    rng: Rng,
    sigma_m: f64,
}

impl PositionNoise {
    /// Noise with the standard deviation `sigma_m` (metres per axis; `0` means exact positions).
    #[must_use]
    pub fn new(seed: u64, sigma_m: f64) -> Self {
        Self {
            rng: Rng(seed),
            sigma_m: if sigma_m.is_finite() {
                sigma_m.max(0.0)
            } else {
                0.0
            },
        }
    }

    /// The next offset `(east_m, north_m)`.
    pub fn next_offset(&mut self) -> (f64, f64) {
        if self.sigma_m == 0.0 {
            return (0.0, 0.0);
        }
        (
            self.rng.gaussian() * self.sigma_m,
            self.rng.gaussian() * self.sigma_m,
        )
    }

    /// The accuracy radius a device with this noise would report.
    #[must_use]
    pub fn accuracy_m(&self) -> f64 {
        (self.sigma_m * 2.0).max(5.0)
    }
}

/// Moves a position by metres east and north.
#[must_use]
pub fn offset(lon: f64, lat: f64, east_m: f64, north_m: f64) -> (f64, f64) {
    let dlat = north_m / METRES_PER_DEGREE;
    let dlon = east_m / (METRES_PER_DEGREE * lat.to_radians().cos());
    (lon + dlon, lat + dlat)
}

/// A vehicle that exists only in the simulator.
#[derive(Debug, Clone)]
pub struct SimulatedVehicle {
    lon: f64,
    lat: f64,
    speed_mps: f64,
    noise: PositionNoise,
    pending_jump: Option<(f64, f64)>,
    streets: Option<StreetFollower>,
    /// Degrees clockwise from north; north until the vehicle first moves.
    heading_deg: f64,
}

impl SimulatedVehicle {
    /// A vehicle standing at `lon`/`lat` that drives `speed_mps` metres per second.
    #[must_use]
    pub fn new(lon: f64, lat: f64, speed_mps: f64, noise: PositionNoise) -> Self {
        Self {
            lon,
            lat,
            speed_mps,
            noise,
            pending_jump: None,
            streets: None,
            heading_deg: 0.0,
        }
    }

    /// Gives the vehicle streets to follow with [`drive_on_streets`](Self::drive_on_streets).
    pub fn set_streets(&mut self, streets: &[Vec<Coord>]) {
        self.streets = Some(StreetFollower::new(streets));
    }

    /// Drives for `secs` seconds. `east` and `north` are the steering inputs
    /// (-1, 0 or 1, e.g. from A/D and S/W); diagonals are not faster.
    pub fn drive(&mut self, east: i8, north: i8, secs: f64) {
        let (e, n) = (f64::from(east.signum()), f64::from(north.signum()));
        let length = e.hypot(n);
        if length == 0.0 || !secs.is_finite() || secs <= 0.0 {
            return;
        }
        let distance = self.speed_mps * secs;
        self.heading_deg = e.atan2(n).to_degrees().rem_euclid(360.0);
        // Free movement leaves the street; street steering snaps back on first use.
        if let Some(streets) = &mut self.streets {
            streets.leave();
        }
        (self.lon, self.lat) = offset(
            self.lon,
            self.lat,
            e / length * distance,
            n / length * distance,
        );
    }

    /// Drives for `secs` seconds along the streets: `forward` is 1 (W) or -1 (S), `turn` -1 (A)
    /// or 1 (D) chooses the branch at a junction. The vehicle stays on the street geometry; if it
    /// is not on a street yet it is put on the nearest one first. Returns `false` (and does
    /// nothing) if there are no streets, so the caller can fall back to free movement.
    pub fn drive_on_streets(&mut self, forward: i8, turn: i8, secs: f64) -> bool {
        let Some(streets) = &mut self.streets else {
            return false;
        };
        if !streets.is_placed() && !streets.place(self.lon, self.lat) {
            return false;
        }
        if secs.is_finite() && secs > 0.0 {
            streets.drive(forward, turn, self.speed_mps * secs);
        }
        if let Some((lon, lat)) = streets.position() {
            (self.lon, self.lat) = (lon, lat);
        }
        if let Some(h) = streets.heading_deg() {
            self.heading_deg = h;
        }
        true
    }

    /// Injects an implausible position: the next [`fix`](Self::fix) is displaced
    /// by this many metres, once. The true position does not change.
    pub fn jump(&mut self, east_m: f64, north_m: f64) {
        self.pending_jump = Some((east_m, north_m));
    }

    /// The true position, without noise.
    #[must_use]
    pub fn true_position(&self) -> (f64, f64) {
        (self.lon, self.lat)
    }

    /// The direction the vehicle faces, degrees clockwise from north.
    #[must_use]
    pub fn heading_deg(&self) -> f64 {
        self.heading_deg
    }

    /// What the simulated device reports now: the true position with noise,
    /// plus a pending jump.
    pub fn fix(&mut self) -> Fix {
        let (mut east, mut north) = self.noise.next_offset();
        if let Some((e, n)) = self.pending_jump.take() {
            east += e;
            north += n;
        }
        let (lon, lat) = offset(self.lon, self.lat, east, north);
        Fix {
            lon,
            lat,
            accuracy_m: Some(self.noise.accuracy_m()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: (f64, f64) = (8.0, 47.0);

    fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
        let north = (b.1 - a.1) * METRES_PER_DEGREE;
        let east = (b.0 - a.0) * METRES_PER_DEGREE * a.1.to_radians().cos();
        east.hypot(north)
    }

    fn vehicle(seed: u64, sigma_m: f64) -> SimulatedVehicle {
        SimulatedVehicle::new(START.0, START.1, 10.0, PositionNoise::new(seed, sigma_m))
    }

    fn fixes(seed: u64, n: usize) -> Vec<Fix> {
        let mut v = vehicle(seed, 5.0);
        (0..n).map(|_| v.fix()).collect()
    }

    #[test]
    fn the_same_seed_gives_the_same_noise() {
        assert_eq!(fixes(42, 20), fixes(42, 20));
    }

    #[test]
    fn another_seed_gives_other_noise() {
        assert_ne!(fixes(42, 20), fixes(43, 20));
    }

    #[test]
    fn without_noise_the_fix_is_the_true_position() {
        let fix = vehicle(1, 0.0).fix();
        assert_eq!((fix.lon, fix.lat), START);
    }

    #[test]
    fn noise_is_about_as_large_as_asked() {
        let mut v = vehicle(7, 5.0);
        let errors: Vec<f64> = (0..2000)
            .map(|_| {
                let f = v.fix();
                distance_m(START, (f.lon, f.lat))
            })
            .collect();
        let mean = errors.iter().sum::<f64>() / 2000.0;
        // The mean of a 2D normal distance (Rayleigh) is sigma * sqrt(pi / 2) = 6.27 m.
        assert!((5.5..7.0).contains(&mean), "mean error {mean}");
        assert!(errors.iter().all(|e| *e < 40.0));
    }

    #[test]
    fn a_fix_with_noise_reports_a_plausible_accuracy() {
        assert_eq!(vehicle(1, 5.0).fix().accuracy_m, Some(10.0));
        assert_eq!(vehicle(1, 0.0).fix().accuracy_m, Some(5.0));
    }

    #[test]
    fn driving_north_moves_the_vehicle_by_speed_times_time() {
        let mut v = vehicle(1, 0.0);
        v.drive(0, 1, 10.0);
        let d = distance_m(START, v.true_position());
        assert!((d - 100.0).abs() < 0.5, "moved {d} m");
        assert!(v.true_position().1 > START.1);
        assert!((v.true_position().0 - START.0).abs() < 1e-9);
    }

    #[test]
    fn driving_diagonally_is_not_faster_and_no_input_stands_still() {
        let mut v = vehicle(1, 0.0);
        v.drive(1, 1, 10.0);
        let d = distance_m(START, v.true_position());
        assert!((d - 100.0).abs() < 0.5, "moved {d} m");
        let mut still = vehicle(1, 0.0);
        still.drive(0, 0, 10.0);
        assert_eq!(still.true_position(), START);
    }

    #[test]
    fn a_jump_displaces_exactly_one_fix() {
        let mut v = vehicle(1, 0.0);
        v.jump(5000.0, 0.0);
        let jumped = v.fix();
        assert!((distance_m(START, (jumped.lon, jumped.lat)) - 5000.0).abs() < 1.0);
        let after = v.fix();
        assert_eq!((after.lon, after.lat), START);
    }

    fn north_street() -> Vec<Vec<Coord>> {
        vec![vec![
            Coord {
                lon: 8.0,
                lat: 47.0,
            },
            Coord {
                lon: 8.0,
                lat: 47.005,
            },
        ]]
    }

    #[test]
    fn on_streets_the_true_position_stays_on_the_street_and_noise_stays_the_same() {
        let mut free = vehicle(9, 5.0);
        // Starting 30 m west of the street: snapped onto it, then 100 m north.
        let (lon, lat) = offset(START.0, START.1, -30.0, 0.0);
        let mut on_street = SimulatedVehicle::new(lon, lat, 10.0, PositionNoise::new(9, 5.0));
        on_street.set_streets(&north_street());
        assert!(on_street.drive_on_streets(1, 0, 10.0));
        let (tlon, tlat) = on_street.true_position();
        assert!((tlon - 8.0).abs() < 1e-9);
        assert!((distance_m(START, (tlon, tlat)) - 100.0).abs() < 0.5);
        // The noise comes from the same seeded sequence as in free mode.
        let (f, g) = (free.fix(), on_street.fix());
        let (e1, e2) = (
            distance_m(START, (f.lon, f.lat)),
            distance_m((tlon, tlat), (g.lon, g.lat)),
        );
        assert!((e1 - e2).abs() < 0.01);
    }

    #[test]
    fn without_streets_street_driving_does_nothing_and_free_driving_leaves_the_street() {
        let mut v = vehicle(1, 0.0);
        assert!(!v.drive_on_streets(1, 0, 10.0));
        assert_eq!(v.true_position(), START);
        v.set_streets(&north_street());
        assert!(v.drive_on_streets(1, 0, 10.0));
        v.drive(1, 0, 10.0); // 100 m east, free
        assert!(v.true_position().0 > 8.001);
        // Back on the street at the nearest point, not where it was before.
        assert!(v.drive_on_streets(0, 0, 1.0));
        assert!((v.true_position().0 - 8.0).abs() < 1e-9);
        assert!((distance_m(START, v.true_position()) - 100.0).abs() < 1.0);
    }

    #[test]
    fn fixes_are_valid_positions() {
        assert!(vehicle(3, 5.0).fix().validate().is_ok());
    }
}
