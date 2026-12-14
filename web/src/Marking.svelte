<script lang="ts">
  // Tap marking (PRD FR-16, FR-24, FR-26): one tap on a street marks the street section in the
  // tapped area as collected, for everyone, live. Which pieces a tap covers is decided by the
  // domain code (WASM); the status of every piece comes from the operation log (ADR 0003).
  // Every marking ends in a toast with a one-tap "Rückgängig" (toast.svelte.ts, undo.ts).
  // Progress and the area list live in the page (Join.svelte, Claims.svelte).
  //
  // Panning and marking: in "Antippen" a tap marks and a drag pans the map. In "Ziehen" a drag that
  // starts on a street marks the range along it (the map does not pan then), a drag that starts
  // next to every street still pans. The mode is explicit (a button on the map and a switch here),
  // never guessed from a gesture.
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import { loadDomain } from "./domain";
  import { HIT_LAYER, nearestPiece } from "./map";
  import { showToast } from "./toast.svelte";
  import { portal } from "./portal";
  import { markedToast } from "./undo";
  import { getLog, type CollectionState, type PieceTarget } from "./oplog";

  let {
    token,
    session,
    map,
    closed,
    me,
    tool = $bindable("tap"),
    streetNames = $bindable({}),
    onMarked,
    onState,
  }: {
    token: string;
    session: () => string;
    map: maplibregl.Map | undefined;
    closed: boolean;
    /** The participant's id: marks waiting in the offline queue show at once. */
    me: number;
    /** Tap a section or drag a range (FR-24). */
    tool?: "tap" | "drag";
    /** Street names by OSM way id, for the History. */
    streetNames?: Record<number, string>;
    /** Called after something was marked by hand. */
    onMarked?: () => void;
    /** Called with every new state of the operation log. */
    onState?: (state: CollectionState) => void;
  } = $props();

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

  let logState = $state<CollectionState | undefined>();
  let features: Feature[] = [];
  let wireJson = "[]";
  const log = $derived(getLog(token, session, me));
  let multi = $state(false);
  let both = $state(false);
  let selection = $state<{ label: string; targets: PieceTarget[] }[]>([]);
  let preview = new Set<string>();
  /** The street under the finger or pointer: highlighted and named before and while it is marked. */
  let candidate = $state<string | undefined>();
  let candidateKeys = new Set<string>();
  let candidateTimer: ReturnType<typeof setTimeout> | undefined;
  let ignoreClicksUntil = 0;

  const headers = () => ({ "X-Session": session() });

  /** The collection's pieces as loaded (Mark Area and the run need them). */
  export function pieces() {
    return features;
  }

  /** Draws the statuses from the log over the pieces as loaded. */
  function paint() {
    const source = map?.getSource("pieces") as maplibregl.GeoJSONSource | undefined;
    if (!source || features.length === 0) return;
    const known = logState?.pieces ?? {};
    const picked = new Set([...selection.flatMap((g) => g.targets.map(keyOf)), ...preview, ...candidateKeys]);
    const painted = features.map((f) => {
      const key = `${f.properties.way}:${f.properties.index}`;
      const entry = known[key];
      const selected = picked.has(key);
      if (!entry || f.properties.status === "excluded") return { ...f, properties: { ...f.properties, selected } };
      return { ...f, properties: { ...f.properties, status: entry.left, status_right: entry.right, selected } };
    });
    source.setData({ type: "FeatureCollection", features: painted } as never);
  }

  function stateChanged(next: CollectionState) {
    logState = next;
    paint();
    onState?.(next);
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
    // Marking what is already marked changes nothing: say so, offer no Rückgängig (the domain decides).
    const domain = await loadDomain();
    if (domain.halvesToChange(JSON.stringify(log.state.pieces), JSON.stringify(targets), false) === 0) {
      showToast({ text: `${what}: nichts geändert, schon gesammelt oder kontrolliert.`, testid: "mark-noop", ms: 4000 });
      return;
    }
    const result = await log.send({ type: "mark_collected", pieces: targets });
    if (result.ok) {
      markedToast(log, `${what} markiert`, result.id, result.queued);
      onMarked?.();
    } else {
      showToast({ text: "Markieren hat nicht geklappt. Versuche es nochmals.", error: true });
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
    if (!found) {
      clearCandidate();
      showToast({ text: "Keine Strasse getroffen. Tippe näher an die Linie.", testid: "no-street", ms: 2500 });
      return;
    }
    const { props, side } = found;
    const domain = await loadDomain();
    const tapJson = JSON.stringify({ way: props.way, index: props.index, ...(side ? { side } : {}) });
    let targets: PieceTarget[] = JSON.parse(domain.tapTargets(wireJson, tapJson));
    if (both) targets = JSON.parse(domain.bothHalves(JSON.stringify(targets)));
    await chosen(targets, props.street ?? "Strasse");
  }

  function clearCandidate() {
    clearTimeout(candidateTimer);
    candidate = undefined;
    if (candidateKeys.size > 0) {
      candidateKeys = new Set();
      paint();
    }
  }

  /** On touch or press: highlights the nearest street and names it, before the tap marks it. */
  async function showCandidate(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    clearTimeout(candidateTimer);
    if (closed) return;
    const found = pick(event.point);
    if (!found) return clearCandidate();
    candidate = found.props.street ?? "Strasse ohne Namen";
    const domain = await loadDomain();
    const tapJson = JSON.stringify({ way: found.props.way, index: found.props.index, ...(found.side ? { side: found.side } : {}) });
    candidateKeys = new Set((JSON.parse(domain.tapTargets(wireJson, tapJson)) as PieceTarget[]).map(keyOf));
    paint();
    candidateTimer = setTimeout(clearCandidate, 2500);
  }

  // Dragging along a street (FR-24): only in the drag tool.
  let drag: { way: number; side?: "left" | "right"; street: string; from: [number, number]; at: { x: number; y: number } } | undefined;
  let dragEnd: [number, number] | undefined;
  let previewAt = 0;

  function dragStart(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    drag = undefined;
    void showCandidate(event);
    if (tool !== "drag" || closed) return;
    const found = pick(event.point);
    // A drag that starts on a street marks the range; one that starts beside it pans the map.
    if (!found) return;
    map?.dragPan.disable();
    drag = {
      way: found.props.way,
      side: found.side,
      street: found.props.street ?? "Strasse",
      from: [event.lngLat.lng, event.lngLat.lat],
      at: event.point,
    };
    dragEnd = undefined;
  }

  const rangeJson = (started: NonNullable<typeof drag>, end: [number, number]) =>
    JSON.stringify({
      way: started.way,
      from: started.from,
      to: end,
      ...(started.side ? { side: started.side } : {}),
      both_halves: both,
    });

  async function showPreview(started: NonNullable<typeof drag>, end: [number, number]) {
    const domain = await loadDomain();
    if (drag !== started) return;
    const targets: PieceTarget[] = JSON.parse(domain.rangeTargets(wireJson, rangeJson(started, end)));
    preview = new Set(targets.map(keyOf));
    paint();
  }

  function dragMove(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if (!drag) return;
    dragEnd = [event.lngLat.lng, event.lngLat.lat];
    const now = performance.now();
    if (now - previewAt > 120 && Math.hypot(event.point.x - drag.at.x, event.point.y - drag.at.y) >= 6) {
      previewAt = now;
      void showPreview(drag, dragEnd);
    }
  }

  function endDrag() {
    drag = undefined;
    if (preview.size > 0) {
      preview = new Set();
      paint();
    }
    map?.dragPan.enable();
  }

  async function dragStop(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    const started = drag;
    endDrag();
    if (!started || !map) return;
    const end = event.type === "touchend" ? dragEnd : ([event.lngLat.lng, event.lngLat.lat] as [number, number]);
    if (!end || Math.hypot(event.point.x - started.at.x, event.point.y - started.at.y) < 6) return; // a tap, not a drag
    ignoreClicksUntil = Date.now() + 400;
    const domain = await loadDomain();
    const targets: PieceTarget[] = JSON.parse(domain.rangeTargets(wireJson, rangeJson(started, end)));
    await chosen(targets, `${started.street} (Bereich)`);
  }

  onMount(() => {
    const unsubscribe = log.subscribe(stateChanged);
    return unsubscribe;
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
      wireJson = JSON.stringify(wirePieces());
      streetNames = Object.fromEntries(features.filter((f) => f.properties.street).map((f) => [f.properties.way, f.properties.street as string]));
      paint();
    })();
    m.on("click", handler);
    m.on("movestart", clearCandidate);
    m.on("mousedown", dragStart);
    m.on("touchstart", dragStart);
    m.on("mousemove", dragMove);
    m.on("touchmove", dragMove);
    m.on("mouseup", dragStop);
    m.on("touchend", dragStop);
    // A finger or button released outside the map must not leave the map unpannable.
    const reenablePan = () => m.dragPan.enable();
    window.addEventListener("pointerup", reenablePan);
    window.addEventListener("pointercancel", reenablePan);
    const pointer = () => (m.getCanvas().style.cursor = "pointer");
    const normal = () => (m.getCanvas().style.cursor = "");
    m.on("mouseenter", HIT_LAYER, pointer);
    m.on("mouseleave", HIT_LAYER, normal);
    return () => {
      active = false;
      m.off("click", handler);
      m.off("movestart", clearCandidate);
      clearTimeout(candidateTimer);
      m.off("mousedown", dragStart);
      m.off("touchstart", dragStart);
      m.off("mousemove", dragMove);
      m.off("touchmove", dragMove);
      m.off("mouseup", dragStop);
      m.off("touchend", dragStop);
      window.removeEventListener("pointerup", reenablePan);
      window.removeEventListener("pointercancel", reenablePan);
      m.off("mouseenter", HIT_LAYER, pointer);
      m.off("mouseleave", HIT_LAYER, normal);
      m.dragPan.enable();
    };
  });

  $effect(() => {
    if (!multi && selection.length > 0) clearSelection();
  });
</script>

<section class="marking" data-testid="marking">
  <h2 class="sr-only">Markieren</h2>
  {#if closed}
    <p class="muted">Die Sammlung ist geschlossen. Du kannst nichts mehr markieren.</p>
  {:else}
    <div class="segment" role="radiogroup" aria-label="So markierst du">
      <label class="touch seg" class:on={tool === "tap"}>
        <input type="radio" name="tool" value="tap" bind:group={tool} data-testid="tool-tap" />
        <span>Antippen</span>
      </label>
      <label class="touch seg" class:on={tool === "drag"}>
        <input type="radio" name="tool" value="drag" bind:group={tool} data-testid="tool-drag" />
        <span>Ziehen</span>
      </label>
    </div>
    <p class="muted hint">
      {#if tool === "tap"}
        Tippe eine Strasse an, um den Abschnitt als gesammelt zu markieren. Die Karte verschiebst du mit dem Finger.
      {:else}
        Ziehe mit dem Finger auf einer Strasse entlang, um nur diesen Bereich zu markieren. Ziehst du neben einer Strasse, verschiebst du die Karte.
      {/if}
    </p>
    <label class="touch choice">
      <input type="checkbox" bind:checked={multi} data-testid="multi-toggle" />
      <span class="switch"></span>
      <span>Mehrere Strassen auswählen</span>
    </label>
    <label class="touch choice">
      <input type="checkbox" bind:checked={both} data-testid="both-halves-toggle" />
      <span class="switch"></span>
      <span>Beide Strassenseiten markieren</span>
    </label>
  {/if}
</section>

{#if candidate && !closed}
  <p class="candidate" data-testid="street-chip" role="status" use:portal>{candidate}</p>
{/if}

<!-- Outside the sheet: its content is inert while the sheet is closed, and the bar must work then (US 27). -->
{#if multi && !closed}
  <div class="selection" use:portal data-testid="selection" data-count={selection.length} role="status">
    <span class="count" data-testid="selection-count">
      {selection.length === 0 ? "Tippe Strassen an" : selection.length === 1 ? "1 Strasse" : `${selection.length} Strassen`}
    </span>
    <button type="button" class="primary" disabled={selection.length === 0} onclick={confirmSelection} data-testid="selection-confirm">Bestätigen</button>
    <button type="button" disabled={selection.length === 0} onclick={clearSelection} data-testid="selection-clear">Verwerfen</button>
  </div>
{/if}

<style>
  .marking {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 10px;
  }
  .segment {
    display: grid;
    grid-template-columns: 1fr 1fr;
    border: 3px solid #0b5cad;
    border-radius: 14px;
    overflow: hidden;
  }
  .seg {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 52px;
    font-weight: 700;
    font-size: 1.0625rem;
    color: #08437f;
    background: #fff;
  }
  .seg + .seg {
    border-left: 3px solid #0b5cad;
  }
  .seg.on {
    background: #0b5cad;
    color: #fff;
  }
  .seg input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .hint {
    font-size: 0.9375rem;
    padding: 2px 2px 6px;
  }
  .selection {
    position: fixed;
    z-index: 31;
    left: 8px;
    right: 64px;
    bottom: calc(var(--dock-h) + var(--lift) + 10px);
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px;
    border-radius: 16px;
    background: #fff;
    border: 3px solid #ff9800;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.45);
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .selection {
      left: calc(var(--zone-w) + 8px + env(safe-area-inset-left, 0px));
      right: auto;
      width: min(28rem, calc(100vw - var(--zone-w) - 88px));
      bottom: calc(16px + env(safe-area-inset-bottom, 0px));
    }
  }
  .candidate {
    position: fixed;
    z-index: 29;
    left: 50%;
    transform: translateX(-50%);
    bottom: calc(var(--dock-h) + var(--lift) + 76px);
    max-width: calc(100vw - 80px);
    margin: 0;
    padding: 6px 14px;
    border-radius: 18px;
    background: #fff;
    border: 2px solid #ff9800;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
    font-weight: 700;
    pointer-events: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .candidate {
      left: calc(var(--zone-w) + 16px);
      transform: none;
      bottom: calc(80px + env(safe-area-inset-bottom, 0px));
    }
  }
  .count {
    flex: 1;
    font-weight: 700;
    padding-left: 6px;
  }
</style>
