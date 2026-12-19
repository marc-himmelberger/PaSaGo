// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, {
  GpsRun,
  derive_state,
  collected_areas,
  derive_state_with_pending,
  history,
  history_focus,
  piece_lengths,
  queue_front,
  queue_pop_front,
  queue_push_operation,
  queue_push_position,
  rank_areas,
  tap_targets,
  street_targets,
  choose_tap,
  range_targets,
  path_targets,
  both_halves,
  merge_targets,
  area_mark_plan,
  done_percent,
  halves_to_change,
} from "./wasm/client_wasm.js";

/** One run between Start and Stop (see `domain::run`). */
export type { GpsRun };

export async function loadDomain(): Promise<{
  pieceLengths: (streetLengthM: number) => number[];
  /** The collection state derived from an operation log (see `domain::oplog`). */
  deriveState: (logJson: string) => string;
  /** The state with the operations waiting in the offline queue applied (see `domain::queue`). */
  deriveStateWithPending: (logJson: string, queueJson: string, author: number) => string;
  /** The History of a participant from a log (see `domain::history`). */
  history: (logJson: string, participant: number) => string;
  /** The street sections an action changed, named and measured (see `domain::history::focus_sections`): the action's changes and the pieces (with `street`, `geometry`) as JSON; `[{street, length_m, lines}]` out. */
  historyFocus: (changesJson: string, piecesJson: string) => string;
  /** The areas each vehicle collected in, `{vehicleId: areaId[]}` as JSON (see `domain::own_areas`): log, pieces. */
  collectedAreas: (logJson: string, piecesJson: string) => string;
  /** The pieces a tap marks (see `domain::tap`): pieces as JSON list, tap as `{way, index, side?}`. */
  tapTargets: (piecesJson: string, tapJson: string) => string;
  /** The pieces of the whole street in the tapped area ("Ganze Strasse"); pieces carry `street`. */
  streetTargets: (piecesJson: string, tapJson: string) => string;
  /** Which street a tap means (see `domain::tap::choose_tap`): `[{way, index, distance}]` in, `{kind: "none"|"pick"|"ask", ...}` out. */
  chooseTap: (candidatesJson: string) => string;
  /** Starts a run in `"collect"` or `"control"` mode on the collection's pieces (JSON, as for `tapTargets`). */
  startRun: (mode: string, piecesJson: string) => GpsRun;
  /** The pieces a drag along a street marks (see `domain::range`): `{way, from, to, side?, both_halves?}`. */
  rangeTargets: (piecesJson: string, rangeJson: string) => string;
  /** The pieces a finger path across several streets marks (see `domain::range::path_targets`): `{path: [[lon, lat]], reach_m, both_halves?}`. */
  pathTargets: (piecesJson: string, pathJson: string) => string;
  /** Half targets as whole pieces (both halves of a border piece). */
  bothHalves: (targetsJson: string) => string;
  /** The union of several target lists as JSON `[[target]]`: a multi-street selection. */
  mergeTargets: (listsJson: string) => string;
  /** What Mark Area would do (see `domain::area_marking`): pieces as JSON list, the state's `pieces` as JSON, the area id. */
  areaMarkPlan: (piecesJson: string, knownJson: string, areaId: number) => string;
  /** The area ranking (see `domain::ranking`): areas' progress as JSON list, the state's `claims` as JSON. */
  rankAreas: (areasJson: string, claimsJson: string) => string;
  /** The Collected plus Controlled share of the relevant length in whole percent (see `domain::Progress::done_percent`). */
  donePercent: (controlledM: number, collectedM: number, openM: number) => number;
  /** How many halves a marking of these targets would change (see `domain::oplog::halves_to_change_json`): the state's `pieces`, the targets, whether it is a control marking. 0: nothing to do. */
  halvesToChange: (piecesJson: string, targetsJson: string, controlling: boolean) => number;
  /** Offline queue operations (see `domain::queue`): each takes the stored queue and returns the new one. */
  queue: {
    pushOperation: (queueJson: string, operationJson: string) => string;
    pushPosition: (queueJson: string, fixJson: string, recordedMs: number) => string;
    /** The next entry to send as JSON, `null` when empty. */
    front: (queueJson: string) => string;
    popFront: (queueJson: string) => string;
  };
}> {
  await init();
  return {
    pieceLengths: (m) => Array.from(piece_lengths(m)),
    deriveState: derive_state,
    deriveStateWithPending: derive_state_with_pending,
    history,
    historyFocus: history_focus,
    collectedAreas: collected_areas,
    tapTargets: tap_targets,
    streetTargets: street_targets,
    chooseTap: choose_tap,
    rangeTargets: range_targets,
    pathTargets: path_targets,
    bothHalves: both_halves,
    mergeTargets: merge_targets,
    areaMarkPlan: area_mark_plan,
    rankAreas: rank_areas,
    donePercent: done_percent,
    halvesToChange: halves_to_change,
    startRun: (mode, json) => new GpsRun(mode, json),
    queue: {
      pushOperation: queue_push_operation,
      pushPosition: queue_push_position,
      front: queue_front,
      popFront: queue_pop_front,
    },
  };
}
