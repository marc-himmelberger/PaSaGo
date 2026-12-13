// The position source interface (AGENTS.md): the only way the app gets positions.
// Implementations: the real device location (geolocationSource.ts, the one place
// that uses the browser location APIs), the keyboard simulator (demo/simulatorSource.ts,
// demo builds only) and later a script source (#14) and a native wrapper. Everything
// else only sees this interface.
import { geolocationSource } from "./geolocationSource";

/** One reported location of the device (WGS 84), as `domain::position::Fix`. */
export type Fix = {
  lon: number;
  lat: number;
  accuracy_m?: number;
  /** When the device measured it, in seconds (any epoch). The run interpretation needs the time between fixes; a simulator uses its own clock. */
  at_s?: number;
};

/** Why a source cannot deliver positions. */
export type PositionSourceError = "denied" | "unavailable" | "unsupported";

export interface PositionSource {
  /** Starts delivering fixes. `onFix` is called on every new fix, `onError` when the source fails. */
  start(onFix: (fix: Fix) => void, onError: (error: PositionSourceError) => void): void;
  /** Stops delivering fixes and releases everything the source holds (e.g. wake lock). */
  stop(): void;
  /** Simulated sources: every fix is sent, none is dropped by the send throttle (a single jump must arrive). */
  readonly sendEveryFix?: boolean;
}

/**
 * The source the app uses: the real device location. In the demo flavour of the build
 * (`__PASAGO_DEMO__`, PRD FR-43) the page address `?simulator=<seed>` selects the keyboard
 * simulator instead. The flag is a build-time constant: production bundles do not contain
 * the simulator at all.
 */
export function createPositionSource(): PositionSource {
  if (__PASAGO_DEMO__ && new URLSearchParams(location.search).has("simulator")) return lazySimulator();
  return geolocationSource();
}

// Only reachable in demo builds; the dynamic import keeps the simulator in its own chunk.
function lazySimulator(): PositionSource {
  let inner: PositionSource | undefined;
  let stopped = false;
  return {
    sendEveryFix: true,
    start(onFix, onError) {
      stopped = false;
      void import("./demo/simulatorSource").then(({ simulatorSource, optionsFromSearch }) => {
        if (stopped) return;
        inner = simulatorSource(optionsFromSearch(location.search));
        inner.start(onFix, onError);
      });
    },
    stop() {
      stopped = true;
      inner?.stop();
      inner = undefined;
    },
  };
}
