<script lang="ts">
  // Tap marking and progress (PRD FR-16 to FR-18, FR-24, FR-26): one tap on a street marks the
  // street section in the tapped area as collected, for everyone, live. Which pieces a tap
  // covers is decided by the domain code (WASM); the status of every piece comes from the
  // operation log (ADR 0003); progress by length comes from the server (domain::area_progress).
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import { loadDomain } from "./domain";
  import { HIT_LAYER, nearestPiece } from "./map";
  import History from "./History.svelte";
  import MarkArea from "./MarkArea.svelte";
  import { OperationLog, type CollectionState, type PieceTarget } from "./oplog";

  let {
    token,
    session,
    map,
    closed,
    areas,
    me,
  }: {
    token: string;
    session: () => string;
    map: maplibregl.Map | undefined;
    closed: boolean;
    areas: { id: number; name: string }[];
    /** The participant's id: marks waiting in the offline queue show at once. */
    me: number;
  } = $props();

  type Measure = { controlled_m: number; collected_m: number; open_m: number; total_m: number };
  type Progress = { overall: Measure; areas: (Measure & { area_id: number; name: string })[] };
  type Props = {
    way: number;
    index: number;
    street: string | null;
    status: string;
    status_right: string;
    area_id: number | null;
    left_area_id: number | null;
    right_area_id: number | null;
  };
  type Feature = {
    type: "Feature";
    properties: Props;
    geometry: { type: "LineString"; coordinates: [number, number][] };
  };

  let progress = $state<Progress | null>(null);
  let message = $state("");
  let failed = $state(false);
  let logState = $state<CollectionState | undefined>();
  let streetNames = $state<Record<number, string>>({});
  let features: Feature[] = [];
  let log = $state<OperationLog | undefined>();
  let lastSeqShown = -1;
  let loadingProgress = false;
  let reload = false;
  // Tools of FR-23/FR-24: tap a section or drag a range; collect several into one selection.
  let tool = $state<"tap" | "drag">("tap");
  let multi = $state(false);
  let both = $state(false);
  let selection = $state<{ label: string; targets: PieceTarget[] }[]>([]);
  let ignoreClicksUntil = 0;

  const headers = () => ({ "X-Session": session() });

  async function loadProgress() {
    if (loadingProgress) {
      reload = true;
      return;
    }
    loadingProgress = true;
    try {
      do {
        reload = false;
        const res = await fetch(`/api/collections/${token}/progress`, { headers: headers() });
        if (res.ok) progress = await res.json();
      } while (reload);
    } finally {
      loadingProgress = false;
    }
  }

  /** Draws the statuses from the log over the pieces as loaded. */
  function paint() {
    const source = map?.getSource("pieces") as maplibregl.GeoJSONSource | undefined;
    if (!source || features.length === 0) return;
    const known = logState?.pieces ?? {};
    const picked = new Set(selection.flatMap((g) => g.targets.map(keyOf)));
    const painted = features.map((f) => {
      const key = `${f.properties.way}:${f.properties.index}`;
      const entry = known[key];
      const selected = picked.has(key);
      if (!entry || f.properties.status === "excluded") return { ...f, properties: { ...f.properties, selected } };
      return { ...f, properties: { ...f.properties, status: entry.left, status_right: entry.right, selected } };
    });
    source.setData({ type: "FeatureCollection", features: painted } as never);
  }

  function onState(next: CollectionState) {
    logState = next;
    paint();
    if (next.last_seq !== lastSeqShown) {
      lastSeqShown = next.last_seq;
      void loadProgress();
    }
  }

  /** The pieces as the domain code wants them. */
  function wirePieces() {
    return features.map((f) => ({
      way: f.properties.way,
      index: f.properties.index,
      geometry: f.geometry.coordinates,
      area_id: f.properties.area_id,
      left_area_id: f.properties.left_area_id,
      right_area_id: f.properties.right_area_id,
    }));
  }

  /** The street piece under a screen point (and the side of its line), if any. */
  function pick(point: { x: number; y: number }) {
    if (!map) return undefined;
    const keys = new Set(
      map.queryRenderedFeatures(point as never, { layers: [HIT_LAYER] }).map((f) => `${f.properties.way}:${f.properties.index}`),
    );
    const candidates = features.filter((f) => keys.has(`${f.properties.way}:${f.properties.index}`));
    const m = map;
    const found = nearestPiece(point, candidates, (p) => m.project(p));
    if (!found) return undefined;
    const props = found.feature.properties;
    const isBorder = props.left_area_id !== null || props.right_area_id !== null;
    return { props, side: isBorder ? found.side : undefined };
  }

  async function send(targets: PieceTarget[], what: string) {
    failed = false;
    const result = await log!.send({ type: "mark_collected", pieces: targets });
    if (result.ok) {
      message = `${what} markiert`;
      if (result.queued) message += " (gespeichert, wird bei Verbindung gesendet)";
    } else {
      failed = true;
      message = "Markieren hat nicht geklappt. Bitte nochmals versuchen.";
    }
  }

  const keyOf = (t: PieceTarget) => `${t.way}:${t.index}`;

  /** A tap or drag found these targets: mark them at once, or add them to the selection (FR-24). */
  async function chosen(targets: PieceTarget[], label: string) {
    if (targets.length === 0) return;
    if (!multi) return send(targets, label);
    const touched = new Set(targets.map(keyOf));
    if (selection.some((g) => g.targets.some((t) => touched.has(keyOf(t))))) {
      // Choosing a selected street again takes it out of the selection.
      selection = selection.filter((g) => !g.targets.some((t) => touched.has(keyOf(t))));
    } else {
      selection = [...selection, { label, targets }];
    }
    paint();
  }

  /** The whole selection as ONE operation: one history entry, undone as a whole. */
  async function confirmSelection() {
    if (selection.length === 0) return;
    const domain = await loadDomain();
    const targets: PieceTarget[] = JSON.parse(domain.mergeTargets(JSON.stringify(selection.map((g) => g.targets))));
    const what = selection.length === 1 ? selection[0].label : `${selection.length} Strassen`;
    selection = [];
    paint();
    await send(targets, what);
  }

  function clearSelection() {
    selection = [];
    paint();
  }

  async function tap(event: maplibregl.MapMouseEvent) {
    if (!map || closed || Date.now() < ignoreClicksUntil) return;
    const found = pick(event.point);
    if (!found) return;
    const { props, side } = found;
    const domain = await loadDomain();
    const tapJson = JSON.stringify({ way: props.way, index: props.index, ...(side ? { side } : {}) });
    let targets: PieceTarget[] = JSON.parse(domain.tapTargets(JSON.stringify(wirePieces()), tapJson));
    if (both) targets = JSON.parse(domain.bothHalves(JSON.stringify(targets)));
    await chosen(targets, props.street ?? "Strasse");
  }

  // Dragging along a street (FR-24): only in the drag tool, where the map does not pan.
  let drag: { way: number; side?: "left" | "right"; street: string; from: [number, number]; at: { x: number; y: number } } | undefined;
  let dragEnd: [number, number] | undefined;

  function dragStart(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if (tool !== "drag" || closed) return;
    const found = pick(event.point);
    if (!found) return;
    drag = {
      way: found.props.way,
      side: found.side,
      street: found.props.street ?? "Strasse",
      from: [event.lngLat.lng, event.lngLat.lat],
      at: event.point,
    };
    dragEnd = undefined;
  }

  function dragMove(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if (drag) dragEnd = [event.lngLat.lng, event.lngLat.lat];
  }

  async function dragStop(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    const started = drag;
    drag = undefined;
    if (!started || !map) return;
    const end = event.type === "touchend" ? dragEnd : ([event.lngLat.lng, event.lngLat.lat] as [number, number]);
    if (!end || Math.hypot(event.point.x - started.at.x, event.point.y - started.at.y) < 6) return; // a tap, not a drag
    ignoreClicksUntil = Date.now() + 400;
    const domain = await loadDomain();
    const rangeJson = JSON.stringify({
      way: started.way,
      from: started.from,
      to: end,
      ...(started.side ? { side: started.side } : {}),
      both_halves: both,
    });
    const targets: PieceTarget[] = JSON.parse(domain.rangeTargets(JSON.stringify(wirePieces()), rangeJson));
    await chosen(targets, `${started.street} (Bereich)`);
  }

  onMount(() => {
    log = new OperationLog(token, session, onState, me);
    log.start();
    void loadProgress();
    return () => log?.stop();
  });

  // Once the map is there: load the pieces, draw them and listen for taps.
  $effect(() => {
    const m = map;
    if (!m) return;
    let active = true;
    const handler = (event: maplibregl.MapMouseEvent) => void tap(event);
    (async () => {
      const res = await fetch(`/api/collections/${token}/pieces`, { headers: headers() });
      if (!res.ok || !active) return;
      features = (await res.json()).features;
      streetNames = Object.fromEntries(features.filter((f) => f.properties.street).map((f) => [f.properties.way, f.properties.street as string]));
      paint();
    })();
    m.on("click", handler);
    m.on("mousedown", dragStart);
    m.on("touchstart", dragStart);
    m.on("mousemove", dragMove);
    m.on("touchmove", dragMove);
    m.on("mouseup", dragStop);
    m.on("touchend", dragStop);
    const pointer = () => (m.getCanvas().style.cursor = "pointer");
    const normal = () => (m.getCanvas().style.cursor = "");
    m.on("mouseenter", HIT_LAYER, pointer);
    m.on("mouseleave", HIT_LAYER, normal);
    return () => {
      active = false;
      m.off("click", handler);
      m.off("mousedown", dragStart);
      m.off("touchstart", dragStart);
      m.off("mousemove", dragMove);
      m.off("touchmove", dragMove);
      m.off("mouseup", dragStop);
      m.off("touchend", dragStop);
      m.off("mouseenter", HIT_LAYER, pointer);
      m.off("mouseleave", HIT_LAYER, normal);
    };
  });

  // In the drag tool a drag starting on a street marks a range, so the map must not pan then.
  $effect(() => {
    const m = map;
    if (!m) return;
    if (tool === "drag" && !closed) m.dragPan.disable();
    else m.dragPan.enable();
    return () => m.dragPan.enable();
  });

  $effect(() => {
    if (!multi && selection.length > 0) clearSelection();
  });

  const part = (m: Measure, key: "controlled_m" | "collected_m" | "open_m") => (m.total_m > 0 ? (m[key] / m.total_m) * 100 : 0);
  const metres = (value: number) => Math.round(value).toLocaleString("de-CH");
</script>

{#snippet bar(m: Measure, testid: string)}
  <div class="bar" data-testid={testid} data-controlled-m={m.controlled_m} data-collected-m={m.collected_m} data-open-m={m.open_m}>
    <span class="controlled" style="width: {part(m, 'controlled_m')}%"></span>
    <span class="collected" style="width: {part(m, 'collected_m')}%"></span>
    <span class="open" style="width: {part(m, 'open_m')}%"></span>
  </div>
  <p class="figures" data-testid="{testid}-figures">
    kontrolliert {metres(m.controlled_m)} m · gesammelt {metres(m.collected_m)} m · offen {metres(m.open_m)} m
  </p>
{/snippet}

{#if progress}
  <div class="overall" data-testid="overall-progress-box">
    <strong>Fortschritt</strong>
    {@render bar(progress.overall, "overall-progress")}
  </div>
{/if}

<section class="marking" data-testid="marking">
  <h2>Markieren</h2>
  {#if closed}
    <p class="hint">Die Sammlung ist geschlossen.</p>
  {:else}
    <p class="hint">
      {#if tool === "tap"}
        Tippe eine Strasse an, um den Abschnitt als gesammelt zu markieren.
      {:else}
        Ziehe entlang einer Strasse, um nur diesen Bereich als gesammelt zu markieren. Die Karte lässt sich in diesem Modus nicht verschieben.
      {/if}
    </p>
    <div class="tools" role="group" aria-label="Markierwerkzeug">
      <label><input type="radio" name="tool" value="tap" bind:group={tool} data-testid="tool-tap" /> Abschnitt antippen</label>
      <label><input type="radio" name="tool" value="drag" bind:group={tool} data-testid="tool-drag" /> Bereich ziehen</label>
      <label><input type="checkbox" bind:checked={multi} data-testid="multi-toggle" /> Mehrere Strassen auswählen</label>
      <label><input type="checkbox" bind:checked={both} data-testid="both-halves-toggle" /> Beide Strassenseiten markieren</label>
    </div>
    {#if multi}
      <div class="selection" data-testid="selection" data-count={selection.length}>
        <span data-testid="selection-count">{selection.length === 0 ? "Noch nichts ausgewählt" : `${selection.length} ausgewählt: ${selection.map((g) => g.label).join(", ")}`}</span>
        <button type="button" disabled={selection.length === 0} onclick={confirmSelection} data-testid="selection-confirm">Auswahl bestätigen</button>
        <button type="button" disabled={selection.length === 0} onclick={clearSelection} data-testid="selection-clear">Verwerfen</button>
      </div>
    {/if}
  {/if}
  <p class="feedback" class:error={failed} data-testid="mark-feedback">{message}</p>
  {#if progress}
    <ul>
      {#each progress.areas as a (a.area_id)}
        <li data-testid="area-progress" data-area={areas.find((x) => x.id === a.area_id)?.name ?? a.name}>
          <span class="name">{a.name}</span>
          {@render bar(a, "area-bar")}
          <MarkArea
            area={{ id: a.area_id, name: areas.find((x) => x.id === a.area_id)?.name ?? a.name }}
            {log}
            {logState}
            {closed}
            pieces={() => features}
            done={(text, error) => {
              message = text;
              failed = error;
            }}
          />
        </li>
      {/each}
    </ul>
  {/if}
</section>

<History {log} {logState} {me} {closed} {streetNames} />

<style>
  .overall { position: fixed; z-index: 1; left: 0.5rem; top: 0.5rem; width: min(22rem, calc(100vw - 19rem)); background: white; padding: 0.4rem 0.8rem; border-radius: 4px; font-family: system-ui, sans-serif; }
  .bar { display: flex; height: 0.9rem; background: #ddd; border-radius: 3px; overflow: hidden; }
  .bar .controlled { background: #1b5fd1; }
  .bar .collected { background: #2e9e4f; }
  .bar .open { background: #7a8793; }
  .figures { font-size: 0.75rem; margin: 0.15rem 0 0.3rem; color: #333; }
  .marking h2 { font-size: 1rem; margin: 0.5rem 0 0.2rem; }
  ul { list-style: none; padding: 0 !important; margin: 0.3rem 0 0; }
  li .name { font-weight: bold; font-size: 0.9rem; }
  .tools { display: flex; flex-direction: column; gap: 0.15rem; font-size: 0.85rem; margin: 0.3rem 0; }
  .selection { font-size: 0.85rem; display: flex; flex-direction: column; gap: 0.3rem; margin: 0.3rem 0; }
  .hint { font-size: 0.85rem; margin: 0.3rem 0 0; }
  .feedback { min-height: 1.2em; font-size: 0.85rem; margin: 0.2rem 0 0; }
  .feedback.error { color: #b00020; }
</style>
