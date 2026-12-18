// The keyboard simulator (PRD FR-41): a PositionSource for a simulated vehicle in demo mode.
// It is steered with W A S D and delivers fixes like a real device; the noise comes from
// the pure domain logic (domain::simulation) through its own WASM bridge, so the same
// seed gives the same inaccuracy. This module only exists in demo builds (PRD FR-43):
// positionSource.ts imports it behind the build-time flag __PASAGO_DEMO__.
import type { Fix, PositionSource } from "../positionSource";
import init, { Simulator } from "./wasm/simulator_wasm.js";
import { TRACE_EVENT, type Trace } from "./gpsDots";

export type SimulatorOptions = {
  seed: number;
  /** Standard deviation of the position noise in metres per axis; 0 for exact positions. */
  noiseM: number;
  /** Where the vehicle starts: [lon, lat]. */
  start: [number, number];
  speedMps: number;
  /** How often a fix is delivered, like a device's GPS fix rate. */
  tickMs: number;
  /** Manual ticks: no timer, fixes are only produced by `tick()` (scripts, FR-42), so runs do not depend on the clock. */
  manual: boolean;
  /** Free movement (`?free=1`): W A S D move in the plane instead of along the streets. Key F toggles. */
  free: boolean;
};

export const DEFAULT_OPTIONS: SimulatorOptions = {
  seed: 1,
  noiseM: 5,
  start: [8.0, 47.0],
  speedMps: 10,
  tickMs: 500,
  manual: false,
  free: false,
};

/** Distance of the keyboard jump (key J), far more than any vehicle can drive in one tick. */
export const JUMP_M = 5000;

const KEYS: Record<string, "w" | "a" | "s" | "d"> = { w: "w", a: "a", s: "s", d: "d" };

/** Where a collection's street pieces come from: its join page address `#join/<token>`. */
function tokenFromHash(hash: string): string | undefined {
  return /^#join\/([^/?]+)/.exec(hash)?.[1];
}

/** Reads `?simulator=<seed>&noise=<m>&start=<lon>,<lat>&speed=<m/s>&free=1` from the page address. */
export function optionsFromSearch(search: string): SimulatorOptions {
  const q = new URLSearchParams(search);
  const num = (name: string, fallback: number) => {
    const v = Number(q.get(name));
    return q.has(name) && Number.isFinite(v) ? v : fallback;
  };
  const start = (q.get("start") ?? "").split(",").map(Number);
  return {
    ...DEFAULT_OPTIONS,
    seed: num("simulator", DEFAULT_OPTIONS.seed),
    noiseM: num("noise", DEFAULT_OPTIONS.noiseM),
    speedMps: num("speed", DEFAULT_OPTIONS.speedMps),
    manual: q.get("manual") === "1",
    free: q.get("free") === "1",
    ...(start.length === 2 && start.every(Number.isFinite) ? { start: [start[0], start[1]] as [number, number] } : {}),
  };
}

/** A position source steered by keys. `press`, `release`, `jump` and `tick` are the same inputs for scripts. */
export interface SimulatorSource extends PositionSource {
  /** Every fix of the simulated vehicle is sent; none may be dropped by the send throttle (a single jump must arrive). */
  readonly sendEveryFix: true;
  /** Every fix delivered so far, in order. */
  readonly fixes: readonly Fix[];
  /** Delivers `n` fixes now, one tick each; the same step the timer takes. Only meaningful once started. */
  tick(n?: number): void;
  press(key: string): void;
  release(key: string): void;
  /** Makes the next fix an implausible jump (an impossible speed). */
  jump(eastM?: number, northM?: number): void;
  /** Whether W A S D move freely (true) or along the streets (false). */
  free: boolean;
  /** The true position, without noise: [lon, lat]. */
  truePosition(): [number, number] | undefined;
  /** The direction the simulated vehicle faces, degrees clockwise from north. */
  trueHeading(): number | undefined;
}

let active: SimulatorSource | undefined;
const waiting: ((s: SimulatorSource) => void)[] = [];

/** The running simulator, once it has started (its WASM loads asynchronously). */
export function whenActive(): Promise<SimulatorSource> {
  return active ? Promise.resolve(active) : new Promise((resolve) => waiting.push(resolve));
}

export function simulatorSource(options: SimulatorOptions): SimulatorSource {
  const held = new Set<string>();
  let simulator: Simulator | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;
  let hud: HTMLElement | undefined;
  let running = false;
  let freeMode = options.free;
  let hasStreets = false;
  const fixes: Fix[] = [];
  let deliver: ((fix: Fix) => void) | undefined;

  const input = (a: string, b: string) => (held.has(a) ? 1 : 0) - (held.has(b) ? 1 : 0);
  const typing = (e: KeyboardEvent) => e.target instanceof HTMLElement && /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
  const onKeyDown = (e: KeyboardEvent) => {
    if (typing(e) || e.ctrlKey || e.metaKey || e.altKey) return;
    const key = e.key.toLowerCase();
    if (key === "j") return source.jump();
    if (key === "f") {
      source.free = !source.free;
      return;
    }
    if (key in KEYS) {
      source.press(key);
      e.preventDefault();
    }
  };
  const onKeyUp = (e: KeyboardEvent) => source.release(e.key);

  const renderHud = () => {
    if (!hud) return;
    hud.textContent = `Simulator (Seed ${options.seed}): ${
      freeMode ? "frei, W A S D bewegen" : "Strasse, W/S fahren, A/D abbiegen"
    }, F wechselt, J Sprung`;
  };

  /** The street pieces of the collection (as the page loads them), so the vehicle can follow them. */
  async function loadStreets(sim: Simulator): Promise<void> {
    const token = tokenFromHash(location.hash);
    if (!token) return;
    try {
      const session = localStorage.getItem(`pasago-session-${token}`) ?? "";
      const res = await fetch(`/api/collections/${token}/pieces`, { headers: { "X-Session": session } });
      if (!res.ok) return;
      const lines: number[][][] = (await res.json()).features.map(
        (f: { geometry: { coordinates: number[][] } }) => f.geometry.coordinates,
      );
      hasStreets = sim.set_streets(JSON.stringify(lines));
    } catch {
      // No streets: the vehicle moves freely.
    }
  }

  const tickOnce = () => {
    const sim = simulator;
    if (!sim || !deliver) return;
    const secs = options.tickMs / 1000;
    // Along the streets W/S go forward/back and A/D choose at a junction; free, they move in the plane.
    if (freeMode || !hasStreets || !sim.drive_on_streets(input("w", "s"), input("d", "a"), secs)) {
      sim.drive(input("d", "a"), input("w", "s"), secs);
    }
    const [lon, lat, accuracy] = sim.fix();
    // The simulator's own clock (one tick per fix), so scripted runs do not depend on real time.
    const at_s = ((fixes.length + 1) * options.tickMs) / 1000;
    const fix: Fix = { lon, lat, ...(Number.isFinite(accuracy) ? { accuracy_m: accuracy } : {}), at_s };
    fixes.push(fix);
    const [tlon, tlat] = sim.true_position();
    window.dispatchEvent(
      new CustomEvent<Trace>(TRACE_EVENT, { detail: { truth: [tlon, tlat], fix: [lon, lat], heading: sim.true_heading() } }),
    );
    deliver(fix);
  };

  const source: SimulatorSource = {
    sendEveryFix: true,
    fixes,
    tick(n = 1) {
      for (let i = 0; i < n; i++) tickOnce();
    },
    press: (key) => void held.add(key.toLowerCase()),
    release: (key) => void held.delete(key.toLowerCase()),
    jump: (eastM = JUMP_M, northM = 0) => simulator?.jump(eastM, northM),
    get free() {
      return freeMode;
    },
    set free(value: boolean) {
      freeMode = value;
      renderHud();
    },
    trueHeading: () => simulator?.true_heading(),
    truePosition() {
      const p = simulator?.true_position();
      return p ? [p[0], p[1]] : undefined;
    },
    start(onFix, onError) {
      if (running) return;
      running = true;
      deliver = onFix;
      void init().then(
        async () => {
          if (!running) return;
          const sim = new Simulator(options.start[0], options.start[1], options.speedMps, options.seed, options.noiseM);
          // Ready only with the streets loaded, so scripts steer along them from the first tick.
          await loadStreets(sim);
          if (!running) {
            sim.free();
            return;
          }
          simulator = sim;
          window.addEventListener("keydown", onKeyDown);
          window.addEventListener("keyup", onKeyUp);
          hud = document.createElement("div");
          hud.dataset.testid = "simulator-hud";
          hud.style.cssText =
            "position:fixed;top:calc(60px + env(safe-area-inset-top, 0px));left:0;right:0;background:#fff8c5;border-bottom:1px solid #b59f00;padding:0.1rem 0.5rem;font:0.7rem system-ui;z-index:14;pointer-events:none;text-align:center;white-space:nowrap;overflow:hidden;text-overflow:ellipsis";
          renderHud();
          document.body.append(hud);
          // The banners under the top bar make room for the strip.
          document.documentElement.style.setProperty("--sim-h", "22px");
          if (!options.manual) timer = setInterval(tickOnce, options.tickMs);
          active = source;
          for (const resolve of waiting.splice(0)) resolve(source);
        },
        () => onError("unavailable"),
      );
    },
    stop() {
      running = false;
      clearInterval(timer);
      timer = undefined;
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      hud?.remove();
      document.documentElement.style.removeProperty("--sim-h");
      hud = undefined;
      held.clear();
      deliver = undefined;
      if (active === source) active = undefined;
      simulator?.free();
      simulator = undefined;
    },
  };
  return source;
}
