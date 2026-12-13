// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, { GpsRun, derive_state, piece_lengths, tap_targets } from "./wasm/client_wasm.js";

/** One run between Start and Stop (see `domain::run`). */
export type { GpsRun };

export async function loadDomain(): Promise<{
  pieceLengths: (streetLengthM: number) => number[];
  /** The collection state derived from an operation log (see `domain::oplog`). */
  deriveState: (logJson: string) => string;
  /** The pieces a tap marks (see `domain::tap`): pieces as JSON list, tap as `{way, index, side?}`. */
  tapTargets: (piecesJson: string, tapJson: string) => string;
  /** Starts a run in collect mode on the collection's pieces (JSON, as for `tapTargets`). */
  startRun: (piecesJson: string) => GpsRun;
}> {
  await init();
  return { pieceLengths: (m) => Array.from(piece_lengths(m)), deriveState: derive_state, tapTargets: tap_targets, startRun: (json) => new GpsRun(json) };
}
