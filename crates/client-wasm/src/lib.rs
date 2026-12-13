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

/// The History of one participant (see `domain::history`): `log_json` is `[LogEntry]`; returns
/// the entries as JSON, newest first.
///
/// # Errors
/// If the log is not valid.
#[wasm_bindgen]
pub fn history(log_json: &str, participant: f64) -> Result<String, JsError> {
    // Participant ids are small integers, exactly representable in a JS number.
    #[allow(clippy::cast_possible_truncation)]
    let participant = participant as i64;
    domain::history::history_json(log_json, participant).map_err(|e| JsError::new(&e.to_string()))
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
