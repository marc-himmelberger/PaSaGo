// The keyboard simulator (PRD FR-41): a PositionSource for a simulated vehicle in demo mode.
// It is steered with W A S D and delivers fixes like a real device; the noise comes from
// the pure domain logic (domain::simulation) through its own WASM bridge, so the same
// seed gives the same inaccuracy. This module only exists in demo builds (PRD FR-43):
// positionSource.ts imports it behind the build-time flag __PASAGO_DEMO__.
import type { PositionSource } from "../positionSource";
import init, { Simulator } from "./wasm/simulator_wasm.js";

export type SimulatorOptions = {
  seed: number;
  /** Standard deviation of the position noise in metres per axis; 0 for exact positions. */
  noiseM: number;
  /** Where the vehicle starts: [lon, lat]. */
  start: [number, number];
  speedMps: number;
  /** How often a fix is delivered, like a device's GPS fix rate. */
  tickMs: number;
};

export const DEFAULT_OPTIONS: SimulatorOptions = {
  seed: 1,
  noiseM: 5,
  start: [8.0, 47.0],
  speedMps: 10,
  tickMs: 500,
};

/** Distance of the keyboard jump (key J), far more than any vehicle can drive in one tick. */
export const JUMP_M = 5000;

const KEYS: Record<string, "w" | "a" | "s" | "d"> = { w: "w", a: "a", s: "s", d: "d" };

/** Reads `?simulator=<seed>&noise=<m>&start=<lon>,<lat>&speed=<m/s>` from the page address. */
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
    ...(start.length === 2 && start.every(Number.isFinite) ? { start: [start[0], start[1]] as [number, number] } : {}),
  };
}

/** A position source steered by keys. `press`, `release` and `jump` are the same inputs for scripts. */
export interface SimulatorSource extends PositionSource {
  press(key: string): void;
  release(key: string): void;
  /** Makes the next fix an implausible jump (an impossible speed). */
  jump(eastM?: number, northM?: number): void;
}

export function simulatorSource(options: SimulatorOptions): SimulatorSource {
  const held = new Set<string>();
  let simulator: Simulator | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;
  let hud: HTMLElement | undefined;
  let running = false;

  const input = (a: string, b: string) => (held.has(a) ? 1 : 0) - (held.has(b) ? 1 : 0);
  const typing = (e: KeyboardEvent) => e.target instanceof HTMLElement && /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
  const onKeyDown = (e: KeyboardEvent) => {
    if (typing(e) || e.ctrlKey || e.metaKey || e.altKey) return;
    const key = e.key.toLowerCase();
    if (key === "j") return source.jump();
    if (key in KEYS) {
      source.press(key);
      e.preventDefault();
    }
  };
  const onKeyUp = (e: KeyboardEvent) => source.release(e.key);

  const source: SimulatorSource = {
    press: (key) => void held.add(key.toLowerCase()),
    release: (key) => void held.delete(key.toLowerCase()),
    jump: (eastM = JUMP_M, northM = 0) => simulator?.jump(eastM, northM),
    start(onFix, onError) {
      if (running) return;
      running = true;
      void init().then(
        () => {
          if (!running) return;
          const sim = new Simulator(options.start[0], options.start[1], options.speedMps, options.seed, options.noiseM);
          simulator = sim;
          window.addEventListener("keydown", onKeyDown);
          window.addEventListener("keyup", onKeyUp);
          hud = document.createElement("div");
          hud.dataset.testid = "simulator-hud";
          hud.style.cssText =
            "position:fixed;bottom:0.5rem;left:0.5rem;background:#fff8c5;border:1px solid #b59f00;padding:0.3rem 0.6rem;font:0.8rem system-ui;z-index:10";
          hud.textContent = `Simulator (Seed ${options.seed}, Rauschen ${options.noiseM} m): W A S D steuern, J Sprung`;
          document.body.append(hud);
          timer = setInterval(() => {
            sim.drive(input("d", "a"), input("w", "s"), options.tickMs / 1000);
            const [lon, lat, accuracy] = sim.fix();
            onFix({ lon, lat, ...(Number.isFinite(accuracy) ? { accuracy_m: accuracy } : {}) });
          }, options.tickMs);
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
      hud = undefined;
      held.clear();
      simulator?.free();
      simulator = undefined;
    },
  };
  return source;
}
