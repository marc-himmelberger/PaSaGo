// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, { derive_state, piece_lengths } from "./wasm/client_wasm.js";

export async function loadDomain(): Promise<{
  pieceLengths: (streetLengthM: number) => number[];
  /** The collection state derived from an operation log (see `domain::oplog`). */
  deriveState: (logJson: string) => string;
}> {
  await init();
  return { pieceLengths: (m) => Array.from(piece_lengths(m)), deriveState: derive_state };
}
