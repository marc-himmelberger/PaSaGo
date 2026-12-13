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

  /** What a run does (FR-22): collecting turns Open pieces into Collected, controlling Collected into Controlled. */
  type Mode = "collect" | "control";
  const MODE_LABEL: Record<Mode, string> = { collect: "Sammeln", control: "Kontrollieren" };

  let {
    token,
    session,
    me,
    closed,
    sharing,
    share,
    areas = [],
  }: {
    token: string;
    session: () => string;
    /** The participant id of this device. */
    me: number;
    closed: boolean;
    /** Whether the position is shared; Start asks for sharing when it is not. */
    sharing: boolean;
    share: () => void;
    /** The areas of the collection, for the notice about the own area. */
    areas?: { id: number; name: string }[];
  } = $props();

  // The mode is chosen per run, before Start; it cannot change while the run is going.
  let mode = $state<Mode>("collect");
  let runMode = $state<Mode>("collect");
  /** The areas this vehicle collected in, remembered on this device for the own-area notice (FR-28). */
  const ownKey = () => `pasago-own-areas-${token}`;
  let ownAreas = $state<number[]>(JSON.parse(sessionStorage.getItem(ownKey()) ?? "[]"));
  let claimed = $state<number | undefined>(undefined);
  const notice = $derived(
    mode === "control" && claimed !== undefined && ownAreas.includes(claimed)
      ? (areas.find((a) => a.id === claimed)?.name ?? "")
      : undefined,
  );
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

  /** Remembers that the vehicle collected in its claimed area (a run in Collect mode). */
  function rememberOwn(area: number | undefined) {
    if (area === undefined || ownAreas.includes(area)) return;
    ownAreas = [...ownAreas, area];
    sessionStorage.setItem(ownKey(), JSON.stringify(ownAreas));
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
    run = (await loadDomain()).startRun(mode, JSON.stringify(pieces));
    runMode = mode;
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
    if (runMode === "collect") rememberOwn(claim());
    queue = queue.then(async () => {
      const result = await log?.send({
        type: runMode === "control" ? "mark_controlled" : "mark_collected",
        pieces: targets,
      });
      if (!result?.ok) message = "Markieren hat nicht geklappt. Die Fahrt läuft weiter.";
    });
  }

  $effect(() => {
    if (closed && running) stop();
  });

  onMount(() => {
    log = new OperationLog(
      token,
      session,
      (s) => {
        logState = s;
        claimed = claim();
      },
      me,
    );
    log.start();
    return () => {
      log?.stop();
      stop();
    };
  });
</script>

<section class="run" data-testid="run" data-running={running}>
  <div class="modes" role="group" aria-label="Modus" data-testid="run-modes">
    {#each Object.keys(MODE_LABEL) as m (m)}
      <button
        type="button"
        class="mode"
        class:selected={mode === m}
        aria-pressed={mode === m}
        data-testid={`run-mode-${m}`}
        disabled={running || closed}
        onclick={() => (mode = m as Mode)}>{MODE_LABEL[m as Mode]}</button
      >
    {/each}
  </div>
  {#if notice !== undefined}
    <p class="notice" data-testid="own-area-notice">
      Hinweis: {notice ? `«${notice}»` : "Dieses Gebiet"} haben Sie selbst gesammelt. Kontrollieren ist trotzdem erlaubt.
    </p>
  {/if}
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
      {MODE_LABEL[runMode]}: Fahrt läuft, {marked} Stücke markiert.
    {:else}
      Ohne Start wird nichts markiert.
    {/if}
  </p>
  {#if message}<p class="error" data-testid="run-message">{message}</p>{/if}
</section>

<style>
  .run { position: fixed; z-index: 2; bottom: 1rem; left: 50%; transform: translateX(-50%); text-align: center; font-family: system-ui, sans-serif; }
  .modes { display: flex; justify-content: center; gap: 0.4rem; margin-bottom: 0.4rem; }
  .mode { min-height: 2.5rem; padding: 0 1rem; font-size: 1rem; border: 2px solid #2e6f9e; border-radius: 0.6rem; background: white; color: #2e6f9e; }
  .mode.selected { background: #2e6f9e; color: white; }
  .mode:disabled:not(.selected) { opacity: 0.5; }
  .notice { margin: 0 auto 0.4rem; background: #fff3cd; border-radius: 4px; padding: 0.2rem 0.6rem; font-size: 0.85rem; display: inline-block; max-width: 20rem; }
  .toggle { min-width: 12rem; min-height: 4.5rem; font-size: 2rem; font-weight: bold; border: 0; border-radius: 1rem; color: white; background: #2e9e4f; box-shadow: 0 2px 8px rgba(0, 0, 0, 0.5); }
  .toggle.running { background: #b00020; }
  .toggle:disabled { background: #7a8793; }
  .status { margin: 0.4rem auto 0; background: white; border-radius: 4px; padding: 0.2rem 0.6rem; font-size: 0.9rem; display: inline-block; }
  .error { color: #b00020; background: white; font-size: 0.85rem; margin: 0.2rem 0 0; }
</style>
