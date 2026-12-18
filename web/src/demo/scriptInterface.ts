// The script interface (PRD FR-42): `window.pasagoScript`, for automated tests that play
// through a collection. It drives the same simulator as the keyboard does (press, release,
// jump, and ticks instead of the timer), so scripted and interactive runs give the same
// fixes for the same inputs. Joining, vehicles, claims and the like are the normal page;
// a script operates them like a user. Demo builds only (PRD FR-43).
import { whenActive, type SimulatorSource } from "./simulatorSource";

/** Hold `keys` (some of w a s d) for `ticks` fixes; `jump` injects one implausible fix first. */
export type DriveStep = { keys?: string; ticks: number; jump?: [eastM: number, northM: number] };

export interface PasagoScript {
  /** Resolves with the simulator once it runs, i.e. after the page started sharing the position. */
  simulator(): Promise<SimulatorSource>;
  press(key: string): Promise<void>;
  release(key: string): Promise<void>;
  jump(eastM?: number, northM?: number): Promise<void>;
  /** Delivers `n` fixes now (needs the page address flag `manual=1`; otherwise the timer also delivers). */
  tick(n?: number): Promise<void>;
  /** Plays the steps one after the other; all keys are released at the end. */
  drive(steps: DriveStep[]): Promise<void>;
  /** Switches between steering along the streets (default) and free movement (as `?free=1` / key F). */
  setFree(free: boolean): Promise<void>;
  /** The true position of the simulated vehicle, without noise. */
  truePosition(): Promise<[number, number] | undefined>;
  trueHeading(): Promise<number | undefined>;
  /** All fixes delivered so far. */
  fixes(): Promise<{ lon: number; lat: number; accuracy_m?: number }[]>;
}

export function installScriptInterface(): void {
  const script: PasagoScript = {
    simulator: whenActive,
    press: async (key) => (await whenActive()).press(key),
    release: async (key) => (await whenActive()).release(key),
    jump: async (e, n) => (await whenActive()).jump(e, n),
    tick: async (n) => (await whenActive()).tick(n),
    async drive(steps) {
      const sim = await whenActive();
      for (const step of steps) {
        const keys = [...(step.keys ?? "")];
        keys.forEach((k) => sim.press(k));
        if (step.jump) sim.jump(...step.jump);
        sim.tick(step.ticks);
        keys.forEach((k) => sim.release(k));
      }
    },
    setFree: async (free) => void ((await whenActive()).free = free),
    truePosition: async () => (await whenActive()).truePosition(),
    trueHeading: async () => (await whenActive()).trueHeading(),
    fixes: async () => [...(await whenActive()).fixes],
  };
  (window as unknown as { pasagoScript: PasagoScript }).pasagoScript = script;
}
