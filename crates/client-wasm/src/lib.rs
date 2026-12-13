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

/// The state derived from the log with the operations of the stored offline queue applied on
/// top (see `domain::queue`), as the participant `author` made them.
///
/// # Errors
/// If the log is not valid.
#[wasm_bindgen]
pub fn derive_state_with_pending(
    log_json: &str,
    queue_json: &str,
    author: f64,
) -> Result<String, JsError> {
    // Participant ids are small integers; JavaScript numbers carry them exactly.
    #[allow(clippy::cast_possible_truncation)]
    let author = author as i64;
    domain::queue::state_with_pending_json(log_json, queue_json, author)
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Offline queue (`domain::queue`): the stored queue plus an operation, as the new queue.
#[wasm_bindgen]
#[must_use]
pub fn queue_push_operation(queue_json: &str, operation_json: &str) -> String {
    domain::queue::json::push_operation(queue_json, operation_json)
}

/// Offline queue: the stored queue plus a position recorded at `recorded_ms` (Unix ms).
#[wasm_bindgen]
#[must_use]
pub fn queue_push_position(queue_json: &str, fix_json: &str, recorded_ms: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    domain::queue::json::push_position(queue_json, fix_json, recorded_ms as i64)
}

/// Offline queue: the next entry to send as JSON, `null` if there is none.
#[wasm_bindgen]
#[must_use]
pub fn queue_front(queue_json: &str) -> String {
    domain::queue::json::front(queue_json)
}

/// Offline queue: the queue without its front entry.
#[wasm_bindgen]
#[must_use]
pub fn queue_pop_front(queue_json: &str) -> String {
    domain::queue::json::pop_front(queue_json)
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

/// The pieces a drag along one street marks (see `domain::range`): `pieces_json` as for
/// `tap_targets`, `range_json` is `{"way", "from": [lon, lat], "to": [lon, lat], "side"?,
/// "both_halves"?}`; returns the targets as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn range_targets(pieces_json: &str, range_json: &str) -> Result<String, JsError> {
    domain::range::range_targets_json(pieces_json, range_json)
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Turns half targets into whole pieces (both halves of a border piece; see `domain::range`).
///
/// # Errors
/// If the targets are not valid JSON.
#[wasm_bindgen]
pub fn both_halves(targets_json: &str) -> Result<String, JsError> {
    domain::range::both_halves_json(targets_json).map_err(|e| JsError::new(&e.to_string()))
}

/// The union of several target lists (a multi-street selection; see `domain::range`).
///
/// # Errors
/// If the lists are not valid JSON.
#[wasm_bindgen]
pub fn merge_targets(lists_json: &str) -> Result<String, JsError> {
    domain::range::merge_targets_json(lists_json).map_err(|e| JsError::new(&e.to_string()))
}

/// The area ranking (see `domain::ranking`): `areas_json` is `[{area_id, controlled_m,
/// collected_m, open_m}]`, `claims_json` is the state's `claims`; returns the ranked areas.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn rank_areas(areas_json: &str, claims_json: &str) -> Result<String, JsError> {
    domain::ranking::rank_areas_json(areas_json, claims_json)
        .map_err(|e| JsError::new(&e.to_string()))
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
