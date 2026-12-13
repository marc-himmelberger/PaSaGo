// Thin loader for the WASM bridge. Contains no domain logic (ADR 0001).
import init, { piece_lengths } from "./wasm/client_wasm.js";

export async function loadDomain(): Promise<{ pieceLengths: (streetLengthM: number) => number[] }> {
  await init();
  return { pieceLengths: (m) => Array.from(piece_lengths(m)) };
}
