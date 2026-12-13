<script lang="ts">
  // Start and Stop of a run (PRD FR-21): between them the positions of this device are
  // interpreted as a drive along the streets (domain::run, WASM) and the driven pieces are
  // marked through the operation log, so everyone sees them live. Without Start nothing is
  // marked; Start and Stop do not change whether the position is shared (Positions.svelte).
  // The marking is ordinary mark_collected operations with their own ids, so the offline
  // queue (#23) can resend them safely; the interpretation state exists on this device only.
  import { onMount } from "svelte";
  import { loadDomain, type GpsRun } from "./domain";
  import { OperationLog, type CollectionState, type PieceTarget } from "./oplog";
  import type { Fix } from "./positionSource";

  /** What a run does; control mode (#22) adds `"control"`. */
  type Mode = "collect";
  const MODE_LABEL: Record<Mode, string> = { collect: "Sammeln" };

  let {
    token,
    session,
    me,
    closed,
    sharing,
    share,
  }: {
    token: string;
    session: () => string;
    /** The participant id of this device. */
    me: number;
    closed: boolean;
    /** Whether the position is shared; Start asks for sharing when it is not. */
    sharing: boolean;
    share: () => void;
  } = $props();

  let mode: Mode = "collect";
  let running = $state(false);
  let marked = $state(0);
  let message = $state("");
  let logState: CollectionState | undefined;
  let log: OperationLog | undefined;
  let run: GpsRun | undefined;
  // Marking operations are sent one after the other so they stay in order.
  let queue: Promise<unknown> = Promise.resolve();

  /** The area the vehicle of this participant claims, if any (FR-23). */
  function claim(): number | undefined {
    const vehicle = logState?.vehicles.find((v) => v.members.includes(me));
    return vehicle ? logState?.claims[vehicle.id] : undefined;
  }

  async function start() {
    if (running || closed) return;
    message = "";
    const res = await fetch(`/api/collections/${token}/pieces`, { headers: { "X-Session": session() } });
    if (!res.ok) {
      message = "Die Strassen konnten nicht geladen werden. Bitte nochmals versuchen.";
      return;
    }
    const features: { properties: Record<string, unknown>; geometry: { coordinates: [number, number][] } }[] = (
      await res.json()
    ).features;
    const pieces = features.map((f) => ({ ...f.properties, geometry: f.geometry.coordinates }));
    run = (await loadDomain()).startRun(JSON.stringify(pieces));
    marked = 0;
    running = true;
    if (!sharing) share();
  }

  function stop() {
    running = false;
    run?.free();
    run = undefined;
  }

  /** Takes a fix of the position source; does nothing unless a run is active. */
  export function onFix(fix: Fix) {
    if (!run || closed) return;
    const time = fix.at_s ?? performance.now() / 1000;
    const wire = JSON.stringify({ lon: fix.lon, lat: fix.lat, accuracy_m: fix.accuracy_m });
    const targets: PieceTarget[] = JSON.parse(run.push(time, wire, claim()));
    if (targets.length === 0) return;
    marked += targets.length;
    queue = queue.then(async () => {
      const result = await log?.send({ type: "mark_collected", pieces: targets });
      if (!result?.ok) message = "Markieren hat nicht geklappt. Die Fahrt läuft weiter.";
    });
  }

  $effect(() => {
    if (closed && running) stop();
  });

  onMount(() => {
    log = new OperationLog(token, session, (s) => (logState = s), me);
    log.start();
    return () => {
      log?.stop();
      stop();
    };
  });
</script>

<section class="run" data-testid="run" data-running={running}>
  <button
    type="button"
    class="toggle"
    class:running
    data-testid={running ? "run-stop" : "run-start"}
    disabled={closed}
    onclick={() => (running ? stop() : void start())}
  >
    {running ? "Stop" : "Start"}
  </button>
  <p class="status" data-testid="run-status">
    {#if closed}
      Die Sammlung ist geschlossen.
    {:else if running}
      {MODE_LABEL[mode]}: Fahrt läuft, {marked} Stücke markiert.
    {:else}
      Ohne Start wird nichts markiert.
    {/if}
  </p>
  {#if message}<p class="error" data-testid="run-message">{message}</p>{/if}
</section>

<style>
  .run { position: fixed; z-index: 2; bottom: 1rem; left: 50%; transform: translateX(-50%); text-align: center; font-family: system-ui, sans-serif; }
  .toggle { min-width: 12rem; min-height: 4.5rem; font-size: 2rem; font-weight: bold; border: 0; border-radius: 1rem; color: white; background: #2e9e4f; box-shadow: 0 2px 8px rgba(0, 0, 0, 0.5); }
  .toggle.running { background: #b00020; }
  .toggle:disabled { background: #7a8793; }
  .status { margin: 0.4rem auto 0; background: white; border-radius: 4px; padding: 0.2rem 0.6rem; font-size: 0.9rem; display: inline-block; }
  .error { color: #b00020; background: white; font-size: 0.85rem; margin: 0.2rem 0 0; }
</style>
