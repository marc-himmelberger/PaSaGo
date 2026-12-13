// The position source interface (AGENTS.md): the only way the app gets positions.
// Implementations: the real device location (geolocationSource.ts, the one place
// that uses the browser location APIs), later the keyboard simulator and a script
// source (#13) and a native wrapper. Everything else only sees this interface.
import { geolocationSource } from "./geolocationSource";

/** One reported location of the device (WGS 84), as `domain::position::Fix`. */
export type Fix = { lon: number; lat: number; accuracy_m?: number };

/** Why a source cannot deliver positions. */
export type PositionSourceError = "denied" | "unavailable" | "unsupported";

export interface PositionSource {
  /** Starts delivering fixes. `onFix` is called on every new fix, `onError` when the source fails. */
  start(onFix: (fix: Fix) => void, onError: (error: PositionSourceError) => void): void;
  /** Stops delivering fixes and releases everything the source holds (e.g. wake lock). */
  stop(): void;
}

/** The source the app uses. Demo and simulator sources (#13) are chosen here. */
export function createPositionSource(): PositionSource {
  return geolocationSource();
}
