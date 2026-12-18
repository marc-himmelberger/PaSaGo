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

    /// Gives the vehicle streets to follow: JSON, a list of lines of `[lon, lat]`. False if invalid.
    pub fn set_streets(&mut self, json: &str) -> bool {
        match domain::street_drive::streets_from_json(json) {
            Ok(streets) => {
                self.0.set_streets(&streets);
                true
            }
            Err(_) => false,
        }
    }

    /// Drives along the streets (`forward` -1/0/1 for S/W, `turn` -1/0/1 for A/D). False if the
    /// vehicle has no streets; then nothing moved and the caller drives freely.
    pub fn drive_on_streets(&mut self, forward: i8, turn: i8, secs: f64) -> bool {
        self.0.drive_on_streets(forward, turn, secs)
    }

    /// The true position without noise as `[lon, lat]`.
    pub fn true_position(&self) -> Vec<f64> {
        let (lon, lat) = self.0.true_position();
        vec![lon, lat]
    }

    /// The direction the vehicle faces, degrees clockwise from north.
    pub fn true_heading(&self) -> f64 {
        self.0.heading_deg()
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
