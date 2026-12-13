//! WASM bridge of the keyboard simulator (PRD FR-41). Built only for demo
//! builds of the web page (PRD FR-43); the production bundle does not contain
//! it. Contains no logic of its own: see `domain::simulation`.

use domain::simulation::{PositionNoise, SimulatedVehicle};
use wasm_bindgen::prelude::*;

/// A simulated vehicle with seeded position noise.
#[wasm_bindgen]
pub struct Simulator(SimulatedVehicle);

#[wasm_bindgen]
impl Simulator {
    /// A vehicle at `lon`/`lat`. The same `seed` gives the same noise (`noise_sigma_m` metres per axis).
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(lon: f64, lat: f64, speed_mps: f64, seed: u32, noise_sigma_m: f64) -> Simulator {
        Simulator(SimulatedVehicle::new(
            lon,
            lat,
            speed_mps,
            PositionNoise::new(u64::from(seed), noise_sigma_m),
        ))
    }

    /// Drives for `secs` seconds; `east` and `north` are -1, 0 or 1.
    pub fn drive(&mut self, east: i8, north: i8, secs: f64) {
        self.0.drive(east, north, secs);
    }

    /// Makes the next fix an implausible jump by the given metres.
    pub fn jump(&mut self, east_m: f64, north_m: f64) {
        self.0.jump(east_m, north_m);
    }

    /// The reported position now as `[lon, lat, accuracy_m]`.
    pub fn fix(&mut self) -> Vec<f64> {
        let fix = self.0.fix();
        vec![fix.lon, fix.lat, fix.accuracy_m.unwrap_or(f64::NAN)]
    }
}

#[cfg(test)]
mod tests {
    use super::Simulator;

    #[test]
    fn the_bridge_reports_a_fix_near_the_start() {
        let mut s = Simulator::new(8.0, 47.0, 10.0, 1, 0.0);
        s.drive(0, 1, 10.0);
        let fix = s.fix();
        assert!((fix[1] - 47.0009).abs() < 0.0001);
    }
}
