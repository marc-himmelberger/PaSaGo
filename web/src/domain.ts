// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, {
  GpsRun,
  derive_state,
  derive_state_with_pending,
  history,
  piece_lengths,
  queue_front,
  queue_pop_front,
  queue_push_operation,
  queue_push_position,
  rank_areas,
  tap_targets,
  range_targets,
  both_halves,
  merge_targets,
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
  /** The pieces a tap marks (see `domain::tap`): pieces as JSON list, tap as `{way, index, side?}`. */
  tapTargets: (piecesJson: string, tapJson: string) => string;
  /** Starts a run in `"collect"` or `"control"` mode on the collection's pieces (JSON, as for `tapTargets`). */
  startRun: (mode: string, piecesJson: string) => GpsRun;
  /** The pieces a drag along a street marks (see `domain::range`): `{way, from, to, side?, both_halves?}`. */
  rangeTargets: (piecesJson: string, rangeJson: string) => string;
  /** Half targets as whole pieces (both halves of a border piece). */
  bothHalves: (targetsJson: string) => string;
  /** The union of several target lists as JSON `[[target]]`: a multi-street selection. */
  mergeTargets: (listsJson: string) => string;
  /** The area ranking (see `domain::ranking`): areas' progress as JSON list, the state's `claims` as JSON. */
  rankAreas: (areasJson: string, claimsJson: string) => string;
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
    tapTargets: tap_targets,
    rangeTargets: range_targets,
    bothHalves: both_halves,
    mergeTargets: merge_targets,
    rankAreas: rank_areas,
    startRun: (mode, json) => new GpsRun(mode, json),
    queue: {
      pushOperation: queue_push_operation,
      pushPosition: queue_push_position,
      front: queue_front,
      popFront: queue_pop_front,
    },
  };
}
