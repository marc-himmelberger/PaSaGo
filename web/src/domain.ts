// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, { derive_state, piece_lengths, rank_areas, tap_targets } from "./wasm/client_wasm.js";

export async function loadDomain(): Promise<{
  pieceLengths: (streetLengthM: number) => number[];
  /** The collection state derived from an operation log (see `domain::oplog`). */
  deriveState: (logJson: string) => string;
  /** The pieces a tap marks (see `domain::tap`): pieces as JSON list, tap as `{way, index, side?}`. */
  tapTargets: (piecesJson: string, tapJson: string) => string;
  /** The area ranking (see `domain::ranking`): areas' progress as JSON list, the state's `claims` as JSON. */
  rankAreas: (areasJson: string, claimsJson: string) => string;
}> {
  await init();
  return {
    pieceLengths: (m) => Array.from(piece_lengths(m)),
    deriveState: derive_state,
    tapTargets: tap_targets,
    rankAreas: rank_areas,
  };
}
