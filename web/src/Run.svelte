<script lang="ts">
  // Start and Stop of a run (PRD FR-21), docked at the bottom of the screen in the thumb zone:
  // between them the positions of this device are interpreted as a drive along the streets
  // (domain::run, WASM) and the driven pieces are marked through the operation log, so everyone
  // sees them live. Without Start nothing is marked by GPS (tapping a street still marks). Start waits for the first position (or the
  // refusal): with the position blocked it says so and does not start, so the page never pretends
  // to record. The marking is ordinary mark_collected operations with their own ids, so the
  // offline queue (#23) can resend them safely; the interpretation state exists on this device only.
  import { onMount } from "svelte";
  import { loadDomain, type GpsRun } from "./domain";
  import { getLog, type CollectionState, type PieceTarget } from "./oplog";
  import type { Fix } from "./positionSource";
  import { SHARE_ERRORS, type ShareResult } from "./shareErrors";
  import { showToast } from "./toast.svelte";
  import type { Area } from "./types";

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
    ownAreaNotice = $bindable(undefined),
    running = $bindable(false),
    onNeedVehicle,
  }: {
    token: string;
    session: () => string;
    /** The participant id of this device. */
    me: number;
    closed: boolean;
    /** Whether the position is shared; Start asks for sharing when it is not. */
    sharing: boolean;
    share: () => Promise<ShareResult> | undefined;
    /** The areas of the collection, for the notice about the own area. */
    areas?: Area[];
    /** The name of the own area when the next run controls it (FR-28), or undefined. */
    ownAreaNotice?: string | undefined;
    /** Whether a run is going (between Start and Stop). */
    running?: boolean;
    /** Asks the page to show the vehicle step. */
    onNeedVehicle?: () => void;
  } = $props();

  type PieceFeature = { properties: Record<string, unknown>; geometry: { coordinates: [number, number][] } };

  // The mode is chosen per run, before Start; it cannot change while the run is going.
  let selectedMode = $state<Mode>("collect");
  let runMode = $state<Mode>("collect");
  /**
   * The areas this vehicle collected in. The domain derives them from the operation log (FR-28),
   * so they are the same after a reload and on every device of the vehicle.
   */
  let ownAreas = $state<number[]>([]);
  let claimed = $state<number | undefined>(undefined);
  $effect(() => {
    ownAreaNotice =
      selectedMode === "control" && claimed !== undefined && ownAreas.includes(claimed)
        ? (areas.find((a) => a.id === claimed)?.name ?? "")
        : undefined;
  });
  let waiting = $state(false);
  let marked = $state(0);
  let logState: CollectionState | undefined;
  const log = $derived(getLog(token, session, me));
  let run: GpsRun | undefined;
  /** The collection's pieces as the domain wants them, loaded once (Start and the notice need them). */
  let piecesJson: Promise<string | undefined> | undefined;
  // Marking operations are sent one after the other so they stay in order.
  let queue: Promise<unknown> = Promise.resolve();

  /** The vehicle of this participant, if any. */
  function myVehicle() {
    return logState?.vehicles.find((v) => v.members.includes(me));
  }

  /** The area the vehicle of this participant claims, if any (FR-23). */
  function claim(): number | undefined {
    const vehicle = myVehicle();
    return vehicle ? logState?.claims[vehicle.id] : undefined;
  }

  function loadPieces(): Promise<string | undefined> {
    piecesJson ??= (async () => {
      const res = await fetch(`/api/collections/${token}/pieces`, { headers: { "X-Session": session() } });
      if (!res.ok) return undefined;
      const features: PieceFeature[] = (await res.json()).features;
      return JSON.stringify(features.map((f) => ({ ...f.properties, geometry: f.geometry.coordinates })));
    })();
    void piecesJson.then((json) => {
      if (!json) piecesJson = undefined; // try again at the next Start
    });
    return piecesJson;
  }

  let refreshing = 0;
  /** Asks the domain which areas the own vehicle collected in (from the log, FR-28). */
  async function refreshOwnAreas() {
    const id = ++refreshing;
    const [domain, pieces] = await Promise.all([loadDomain(), loadPieces()]);
    const vehicle = myVehicle();
    if (id !== refreshing || !pieces || !vehicle) {
      if (id === refreshing && !vehicle) ownAreas = [];
      return;
    }
    const byVehicle: Record<string, number[]> = JSON.parse(domain.collectedAreas(log.entriesJson(), pieces));
    ownAreas = byVehicle[vehicle.id] ?? [];
  }

  function fail(text: string, action?: { label: string; run: () => void }) {
    showToast({ text, error: true, testid: "run-message", ...(action ? { action } : {}) });
  }

  async function start() {
    if (running || waiting || closed) return;
    if (!myVehicle()) {
      return fail(SHARE_ERRORS.no_vehicle, onNeedVehicle ? { label: "Fahrzeug", run: onNeedVehicle } : undefined);
    }
    const pieces = await loadPieces();
    if (!pieces) return fail("Die Strassen konnten nicht geladen werden. Versuche es nochmals.");
    // The first position (or the refusal) decides: no run without positions.
    waiting = true;
    const result = (await share()) ?? "unavailable";
    waiting = false;
    if (result !== "ok") return fail(SHARE_ERRORS[result]);
    run = (await loadDomain()).startRun(selectedMode, pieces);
    runMode = selectedMode;
    marked = 0;
    running = true;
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
      const result = await log.send({
        type: runMode === "control" ? "mark_controlled" : "mark_collected",
        pieces: targets,
      });
      if (!result?.ok) fail("Markieren hat nicht geklappt. Die Fahrt läuft weiter.");
    });
  }

  $effect(() => {
    if (closed && running) stop();
  });

  // Without a position the run records nothing: end it and say so.
  $effect(() => {
    if (running && !sharing) {
      stop();
      fail("Die Position wird nicht mehr geteilt. Die Fahrt wurde beendet.");
    }
  });

  onMount(() => {
    const unsubscribe = log.subscribe((s) => {
      logState = s;
      claimed = claim();
      void refreshOwnAreas();
    });
    return () => {
      unsubscribe();
      stop();
    };
  });

  const status = $derived(
    closed
      ? "Die Sammlung ist geschlossen."
      : waiting
        ? "Position wird gesucht …"
        : running
          ? `${MODE_LABEL[runMode]}: Fahrt läuft, ${marked} ${marked === 1 ? "Stück" : "Stücke"} markiert.`
          : "Ohne Start markiert die Fahrt nicht automatisch.",
  );
</script>

<section class="dock" class:closed data-testid="run" data-running={running}>
  {#if closed}
    <p class="closed-text" data-testid="run-status">{status}</p>
  {:else}
    <div class="modes" role="group" aria-label="Was machst du?" data-testid="run-modes">
      {#each Object.keys(MODE_LABEL) as m (m)}
        <button
          type="button"
          class="mode"
          class:selected={selectedMode === m}
          aria-pressed={selectedMode === m}
          data-testid={`run-mode-${m}`}
          disabled={running || waiting}
          onclick={() => (selectedMode = m as Mode)}>{MODE_LABEL[m as Mode]}</button
        >
      {/each}
    </div>
    <button
      type="button"
      class="toggle"
      class:running
      class:control={!running && selectedMode === "control"}
      data-testid={running ? "run-stop" : "run-start"}
      disabled={waiting}
      onclick={() => (running ? stop() : void start())}
    >
      <span class="label">{running ? "Stop" : "Start"}</span>
      <span class="sub" data-testid="run-status" role="status">{status}</span>
    </button>
  {/if}
</section>

<style>
  .dock {
    position: fixed;
    z-index: 20;
    bottom: 0;
    left: 0;
    right: 0;
    height: var(--dock-h);
    display: flex;
    gap: 8px;
    padding: 8px 8px calc(8px + env(safe-area-inset-bottom, 0px));
    background: #fff;
    border-top: 2px solid #14202b;
    box-shadow: 0 -2px 10px rgba(0, 0, 0, 0.25);
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .dock {
      right: auto;
      left: env(safe-area-inset-left, 0px);
      width: var(--zone-w);
    }
  }
  .closed-text {
    margin: auto;
    font-weight: 700;
  }
  .modes {
    flex: none;
    width: 8.75rem;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .mode {
    flex: 1;
    min-height: 44px;
    padding: 0 8px;
    font-size: 1rem;
    border-width: 3px;
  }
  .mode.selected {
    background: #0b5cad;
    border-color: #0b5cad;
    color: #fff;
  }
  .mode:disabled:not(.selected) {
    background: #eef2f5;
  }
  .mode:disabled.selected {
    background: #0b5cad;
    color: #fff;
    opacity: 0.85;
  }
  .toggle {
    flex: 1;
    min-width: 0;
    min-height: 76px;
    flex-direction: column;
    gap: 2px;
    border: 0;
    border-radius: 16px;
    color: #fff;
    background: #17692f;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4);
  }
  .toggle.control {
    background: #0b5cad;
  }
  .toggle.running {
    background: #b3001b;
  }
  .toggle:disabled {
    background: #5d6a75;
    color: #fff;
  }
  .label {
    font-size: 1.875rem;
    line-height: 1.1;
    font-weight: 800;
  }
  .sub {
    font-size: 0.8125rem;
    font-weight: 600;
    line-height: 1.2;
    padding: 0 6px;
    text-align: center;
  }
  /* A landscape phone has little height: the two modes sit side by side and Start is 60 px high. */
  @media (max-height: 700px) {
    .modes {
      width: auto;
      flex-direction: row;
      align-items: center;
      gap: 6px;
    }
    .mode {
      flex: none;
      padding: 0 10px;
      font-size: 0.9375rem;
    }
    .toggle {
      min-height: 60px;
    }
    .toggle {
      gap: 0;
    }
    .label {
      font-size: 1.25rem;
      line-height: 1;
    }
    .sub {
      font-size: 0.6875rem;
      line-height: 1.1;
      display: -webkit-box;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      -webkit-box-orient: vertical;
      overflow: hidden;
    }
    .toggle:not(.running) .sub {
      display: none;
    }
  }
  /* In the left column of a wide screen there is no room for side-by-side modes: stack them. */
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .modes {
      width: 8.75rem;
      flex-direction: column;
      align-items: stretch;
      gap: 4px;
    }
    .mode {
      flex: 1;
      padding: 0 8px;
      font-size: 1rem;
    }
    .toggle {
      min-height: 76px;
      gap: 2px;
    }
    .label {
      font-size: 1.875rem;
      line-height: 1.1;
    }
    .sub {
      font-size: 0.8125rem;
      line-height: 1.2;
      display: block;
    }
    .toggle:not(.running) .sub {
      display: block;
    }
  }
</style>
