// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, {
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
  area_mark_plan,
} from "./wasm/client_wasm.js";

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
  /** What Mark Area would do (see `domain::area_marking`): pieces as JSON list, the state's `pieces` as JSON, the area id. */
  areaMarkPlan: (piecesJson: string, knownJson: string, areaId: number) => string;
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
    areaMarkPlan: area_mark_plan,
    rankAreas: rank_areas,
    queue: {
      pushOperation: queue_push_operation,
      pushPosition: queue_push_position,
      front: queue_front,
      popFront: queue_pop_front,
    },
  };
}
