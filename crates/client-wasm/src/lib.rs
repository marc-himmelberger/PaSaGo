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

/// The pieces a tap marks for "Ganze Strasse" (see `domain::tap::street_targets`): `pieces_json` as for
/// `tap_targets` plus `street` per piece, `tap_json` is `{"way", "index", "side"?}`; returns the targets as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn street_targets(pieces_json: &str, tap_json: &str) -> Result<String, JsError> {
    domain::tap::street_targets_json(pieces_json, tap_json)
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Which street a tap means (see `domain::tap::choose_tap`): candidates as JSON `[{way, index, distance}]`;
/// returns `{"kind":"none"|"pick"|"ask", ...}` as JSON.
///
/// # Errors
/// If the candidates are not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn choose_tap(candidates_json: &str) -> Result<String, JsError> {
    domain::tap::choose_tap_json(candidates_json).map_err(|e| JsError::new(&e.to_string()))
}

/// The areas each vehicle collected in (see `domain::own_areas`), for the own-area notice:
/// `log_json` is the operation log, `pieces_json` the collection's pieces as for `tap_targets`;
/// returns `{vehicle id: [area id]}` as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn collected_areas(log_json: &str, pieces_json: &str) -> Result<String, JsError> {
    domain::own_areas::collected_areas_json(log_json, pieces_json)
        .map_err(|e| JsError::new(&e.to_string()))
}

/// One run of a vehicle between Start and Stop (see `domain::run`): feed it the positions,
/// it returns the pieces to mark. Holds the interpretation state of this run only.
#[wasm_bindgen]
pub struct GpsRun {
    inner: domain::run::Run,
}

#[wasm_bindgen]
impl GpsRun {
    /// Starts a run in `mode` (`"collect"` or `"control"`) on the collection's pieces (JSON
    /// list as for `tap_targets`).
    ///
    /// # Errors
    /// If the mode is unknown or the pieces are not valid JSON of the expected shape.
    #[wasm_bindgen(constructor)]
    pub fn new(mode: &str, pieces_json: &str) -> Result<GpsRun, JsError> {
        let mode =
            domain::run::RunMode::parse(mode).ok_or_else(|| JsError::new("unknown run mode"))?;
        let inner = domain::run::run_from_json(mode, pieces_json)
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

/// The pieces a finger path across several streets marks (see `domain::range::path_targets`):
/// `pieces_json` as for `tap_targets`, `path_json` is `{"path": [[lon, lat]], "reach_m",
/// "both_halves"?}`; returns the targets as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn path_targets(pieces_json: &str, path_json: &str) -> Result<String, JsError> {
    domain::range::path_targets_json(pieces_json, path_json)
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

/// What marking a whole area would do (see `domain::area_marking`): `pieces_json` is the list of
/// the collection's pieces with `geometry`, `known_json` the state's `pieces`; returns
/// `{targets, open_m, total_m, open_percent}` as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn area_mark_plan(
    pieces_json: &str,
    known_json: &str,
    area_id: f64,
) -> Result<String, JsError> {
    // Area ids are small integers, exactly representable in a JS number.
    #[allow(clippy::cast_possible_truncation)]
    let area_id = area_id as i64;
    domain::area_marking::plan_json(pieces_json, known_json, area_id)
        .map_err(|e| JsError::new(&e.to_string()))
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

/// The share of the relevant length that is Collected or Controlled, in whole percent
/// (see `domain::Progress::done_percent`).
#[wasm_bindgen]
#[must_use]
pub fn done_percent(controlled_m: f64, collected_m: f64, open_m: f64) -> u32 {
    domain::Progress {
        controlled_m,
        collected_m,
        open_m,
    }
    .done_percent()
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

/// The street sections an action changed (see `domain::history::focus_sections`): the
/// action's changes and the collection's pieces (with street names) as JSON; returns
/// `[{street, length_m, lines}]` as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn history_focus(changes_json: &str, pieces_json: &str) -> Result<String, JsError> {
    domain::history::focus_json(changes_json, pieces_json).map_err(|e| JsError::new(&e.to_string()))
}

/// How many halves of the targeted pieces a marking would change (see
/// `domain::oplog::halves_to_change_json`): 0 means "nothing to do".
///
/// # Errors
/// If an input is not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn halves_to_change(
    pieces_json: &str,
    targets_json: &str,
    controlling: bool,
) -> Result<f64, JsError> {
    // A count of at most a few thousand: exact in a JS number.
    #[allow(clippy::cast_precision_loss)]
    domain::oplog::halves_to_change_json(pieces_json, targets_json, controlling)
        .map(|n| n as f64)
        .map_err(|e| JsError::new(&e.to_string()))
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

/// The street network of a street data version for drawing area borders along streets (see
/// `domain::border_route`): snapping a point to a street and the shortest way along streets.
#[wasm_bindgen]
pub struct BorderGraph {
    inner: domain::border_route::StreetGraph,
}

#[wasm_bindgen]
impl BorderGraph {
    /// Builds the network from a JSON list of pieces `{geometry: [[lon, lat]]}`; piece `i` is
    /// the `i`-th of the list.
    ///
    /// # Errors
    /// If the pieces are not valid JSON of the expected shape.
    #[wasm_bindgen(constructor)]
    pub fn new(pieces_json: &str) -> Result<BorderGraph, JsError> {
        let inner = domain::border_route::graph_from_json(pieces_json)
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(BorderGraph { inner })
    }

    /// The street node a position within `max_m` of a street snaps to, as JSON
    /// `{lon, lat, distance_m}`; `null` if no street is that close.
    ///
    /// # Errors
    /// If the result cannot be serialised.
    pub fn snap(&self, lon: f64, lat: f64, max_m: f64) -> Result<String, JsError> {
        domain::border_route::snap_json(&self.inner, lon, lat, max_m)
            .map_err(|e| JsError::new(&e.to_string()))
    }

    /// The border of JSON vertices `[{lon, lat, snapped}]` resolved against the streets, as
    /// JSON `{ring, segments: [{kind, coords, pieces: [{piece, reversed}]}]}`.
    ///
    /// # Errors
    /// If the vertices are not valid JSON of the expected shape.
    pub fn plan(&self, vertices_json: &str, closed: bool) -> Result<String, JsError> {
        domain::border_route::plan_border_json(&self.inner, vertices_json, closed)
            .map_err(|e| JsError::new(&e.to_string()))
    }

    /// The halves the border would give its border pieces once saved as a new area (id 0 in
    /// the result): JSON `[{piece, left, right}]`. `assignments_json` lists the current
    /// assignment of every piece, `{area_id, left_area_id, right_area_id}`, `areas_json` the
    /// existing areas `{id, polygon}`.
    ///
    /// # Errors
    /// If an argument is not valid JSON of the expected shape.
    pub fn preview(
        &self,
        vertices_json: &str,
        assignments_json: &str,
        areas_json: &str,
    ) -> Result<String, JsError> {
        domain::border_route::preview_json(&self.inner, vertices_json, assignments_json, areas_json)
            .map_err(|e| JsError::new(&e.to_string()))
    }
}

/// The pieces of the street that contains a piece, with their direction relative to it (see
/// `domain::street`): `pieces_json` is a list of `{way, index, street, geometry}`.
///
/// # Errors
/// If the pieces are not valid JSON of the expected shape.
#[wasm_bindgen]
pub fn street_of(pieces_json: &str, way: f64, index: f64) -> Result<String, JsError> {
    // Way ids stay exact as f64 up to 2^53; OSM way ids are far below.
    #[allow(clippy::cast_possible_truncation)]
    domain::street::street_of_json(pieces_json, way as i64, index as i64)
        .map_err(|e| JsError::new(&e.to_string()))
}
