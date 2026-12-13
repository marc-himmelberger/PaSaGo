//! WASM bridge for the browser shell. Contains no domain logic of its own.

use wasm_bindgen::prelude::*;

/// Lengths of the pieces of a street of the given length (see `domain::piece_lengths`).
#[wasm_bindgen]
#[must_use]
pub fn piece_lengths(street_length_m: f64) -> Vec<f64> {
    domain::piece_lengths(street_length_m)
}

/// Derives the collection state from the operation log (JSON `[LogEntry]`, see
/// `domain::oplog`); returns the state as JSON. The server derives it with the same code.
///
/// # Errors
/// If the log is not valid.
#[wasm_bindgen]
pub fn derive_state(log_json: &str) -> Result<String, JsError> {
    domain::oplog::state_from_json(log_json).map_err(|e| JsError::new(&e.to_string()))
}

/// The pieces a tap marks (see `domain::tap`): `pieces_json` is the list of the collection's
/// pieces, `tap_json` is `{"way", "index", "side"?}`; returns the targets as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn tap_targets(pieces_json: &str, tap_json: &str) -> Result<String, JsError> {
    domain::tap::tap_targets_json(pieces_json, tap_json).map_err(|e| JsError::new(&e.to_string()))
}

/// One run of a vehicle between Start and Stop (see `domain::run`): feed it the positions,
/// it returns the pieces to mark. Holds the interpretation state of this run only.
#[wasm_bindgen]
pub struct GpsRun {
    inner: domain::run::Run,
}

#[wasm_bindgen]
impl GpsRun {
    /// Starts a run in collect mode on the collection's pieces (JSON list as for `tap_targets`).
    ///
    /// # Errors
    /// If the pieces are not valid JSON of the expected shape.
    #[wasm_bindgen(constructor)]
    pub fn new(pieces_json: &str) -> Result<GpsRun, JsError> {
        let inner = domain::run::run_from_json(domain::run::RunMode::Collect, pieces_json)
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(GpsRun { inner })
    }

    /// Takes the next position (`{"lon","lat","accuracy_m"?}` at `time_s` seconds) and returns
    /// the targets to mark as JSON (`[{way, index, side?}]`, possibly empty). `claim_area` is
    /// the area the vehicle claims, or `undefined`.
    ///
    /// # Errors
    /// If the fix is not valid JSON of the expected shape.
    pub fn push(
        &mut self,
        time_s: f64,
        fix_json: &str,
        claim_area: Option<f64>,
    ) -> Result<String, JsError> {
        // Area ids are small integers, exactly representable as f64.
        #[allow(clippy::cast_possible_truncation)]
        let claim = claim_area.map(|a| a as i64);
        domain::run::push_json(&mut self.inner, time_s, fix_json, claim)
            .map_err(|e| JsError::new(&e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bridge_matches_the_domain() {
        assert_eq!(super::piece_lengths(100.0).len(), 10);
    }

    #[test]
    fn the_bridge_derives_state_from_a_log() {
        let log = r#"[{"seq":1,"id":"v","author":1,"type":"create_vehicle","team_name":"A","icon":"owl"}]"#;
        let state = super::derive_state(log).unwrap_or_default();
        assert!(state.contains(r#""team_name":"A""#));
    }
}
