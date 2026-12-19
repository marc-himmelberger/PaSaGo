<script lang="ts">
  // Tap marking (PRD FR-16, FR-24, FR-26): one tap on a street marks the street section in the
  // tapped area as collected, for everyone, live. Which pieces a tap covers is decided by the
  // domain code (WASM); the status of every piece comes from the operation log (ADR 0003).
  // Every marking ends in a toast with a one-tap "Rückgängig" (toast.svelte.ts, undo.ts).
  // Progress and the area list live in the page (Join.svelte, Claims.svelte).
  //
  // Panning and marking: in "Aus" (the default) nothing marks and the map pans. In "Ganze Strasse" a tap marks the
  // whole street (in the tapped area) and a drag pans the map. In "Abschnitte" a one-finger
  // drag that starts on a street marks the pieces under the finger path (the map does not pan then),
  // also across street changes (domain::range::path_targets). Panning stays possible with a drag that
  // starts next to every street, and with two fingers (a second finger cancels the marking drag and
  // MapLibre pans and zooms as usual). The mode is explicit (the switch here), never guessed from a gesture.
  //
  // The yellow highlight shows exactly what will be marked: in "Abschnitte" the pieces under the finger path
  // (as the domain code computes them), in "Ganze Strasse" the whole street once the finger rests on it. A touch
  // that turns out to be a pan highlights nothing.
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import ToolIcon from "./ToolIcon.svelte";
  import { loadDomain } from "./domain";
  import { HIT_LAYER, piecesNear } from "./map";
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
    tool = $bindable("off"),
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
    /** "off": the map only pans (default); "tap" marks the whole street, "drag" sections along the finger (FR-24). */
    tool?: "off" | "tap" | "drag";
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
  let both = $state(false);
  let preview = new Set<string>();
  /** The street under the finger or pointer: highlighted and named before and while it is marked. */
  let candidate = $state<string | undefined>();
  let candidateKeys = new Set<string>();
  let candidateTimer: ReturnType<typeof setTimeout> | undefined;
  let ignoreClicksUntil = 0;

  const TOOLS = [
    { id: "off", label: "Aus" },
    { id: "tap", label: "Ganze Strasse" },
    { id: "drag", label: "Abschnitte" },
  ] as const;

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
    const picked = new Set([...preview, ...candidateKeys]);
    // What is highlighted, for the tests: exactly the pieces that the next marking will cover.
    if (map) {
      const el = map.getContainer();
      el.dataset.highlight = [...picked].sort().join(",");
      el.dataset.collected = Object.entries(known)
        .filter(([, e]) => e.left === "collected" || e.right === "collected")
        .map(([k]) => k)
        .sort()
        .join(",");
    }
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
      street: f.properties.street,
      area_id: f.properties.area_id,
      left_area_id: f.properties.left_area_id,
      right_area_id: f.properties.right_area_id,
    }));
  }

  type Found = { props: Props; side: "left" | "right" | undefined; distance: number };

  /** The street pieces within reach of a screen point, nearest first (each with the side of its line). */
  function pickAll(point: { x: number; y: number }): Found[] {
    if (!map) return [];
    const keys = new Set(
      map.queryRenderedFeatures(point as never, { layers: [HIT_LAYER] }).map((f) => `${f.properties.way}:${f.properties.index}`),
    );
    const candidates = features.filter((f) => keys.has(`${f.properties.way}:${f.properties.index}`));
    const m = map;
    return piecesNear(point, candidates, (p) => m.project(p)).map((n) => {
      const props = n.feature.properties;
      const isBorder = props.left_area_id !== null || props.right_area_id !== null;
      return { props, side: isBorder ? n.side : undefined, distance: n.distance };
    });
  }

  /** The nearest street piece under a screen point (and the side of its line), if any. */
  function pick(point: { x: number; y: number }) {
    return pickAll(point)[0];
  }

  /** Two streets about equally near the tap: the participant says which one was meant. */
  let ask = $state<{ first: Found; second: Found } | undefined>();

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

  /** A tap or drag found these targets: mark them at once. */
  async function chosen(targets: PieceTarget[], label: string) {
    if (targets.length === 0) return;
    await send(targets, label);
  }

  async function tap(event: maplibregl.MapMouseEvent) {
    if (!map || closed || tool !== "tap" || Date.now() < ignoreClicksUntil) return;
    const near = pickAll(event.point);
    if (near.length === 0) {
      clearCandidate();
      ask = undefined;
      showToast({ text: "Keine Strasse getroffen. Tippe näher an die Linie.", testid: "no-street", ms: 2500 });
      return;
    }
    // The domain decides whether one street is clearly meant or the participant has to say which.
    const domain = await loadDomain();
    const choice: { kind: "none" } | { kind: "pick"; way: number; index: number } | { kind: "ask"; first: { way: number; index: number }; second: { way: number; index: number } } =
      JSON.parse(domain.chooseTap(JSON.stringify(near.map((n) => ({ way: n.props.way, index: n.props.index, distance: n.distance })))));
    const same = (n: Found, t: { way: number; index: number }) => n.props.way === t.way && n.props.index === t.index;
    if (choice.kind === "ask") {
      const first = near.find((n) => same(n, choice.first));
      const second = near.find((n) => same(n, choice.second));
      if (first && second) {
        clearCandidate();
        ask = { first, second };
        return;
      }
    }
    ask = undefined;
    await mark(near[0]);
  }

  /** Marks (or selects) the street section of a found piece. */
  async function mark(found: Found) {
    const domain = await loadDomain();
    const { props, side } = found;
    const tapJson = JSON.stringify({ way: props.way, index: props.index, ...(side ? { side } : {}) });
    let targets: PieceTarget[] = JSON.parse(domain.streetTargets(wireJson, tapJson));
    if (both) targets = JSON.parse(domain.bothHalves(JSON.stringify(targets)));
    await chosen(targets, props.street ?? "Strasse");
  }

  function answer(found: Found) {
    ask = undefined;
    void mark(found);
  }

  function clearCandidate() {
    clearTimeout(candidateTimer);
    cancelHold();
    candidate = undefined;
    if (candidateKeys.size > 0) {
      candidateKeys = new Set();
      paint();
    }
  }

  /** The finger or mouse rests on a street ("Ganze Strasse"): highlight and name the street that a tap would mark. */
  let candidateRun = 0;
  async function showCandidate(point: { x: number; y: number }) {
    clearTimeout(candidateTimer);
    const run = ++candidateRun;
    if (closed) return;
    const found = pick(point);
    if (!found) return clearCandidate();
    const domain = await loadDomain();
    if (run !== candidateRun) return; // the touch moved on (a pan) or ended meanwhile
    const tapJson = JSON.stringify({ way: found.props.way, index: found.props.index, ...(found.side ? { side: found.side } : {}) });
    candidate = found.props.street ?? "Strasse ohne Namen";
    candidateKeys = new Set((JSON.parse(domain.streetTargets(wireJson, tapJson)) as PieceTarget[]).map(keyOf));
    paint();
    candidateTimer = setTimeout(clearCandidate, 2500);
  }

  /** A touch rests this long on one spot before it counts as "pointing at a street". */
  const HOLD_MS = 150;
  /** Moving further than this (screen px) turns a touch into a pan or drag: nothing is highlighted then. */
  const MOVE_PX = 5;
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  let touchAt: { x: number; y: number } | undefined;

  function holdStart(point: { x: number; y: number }) {
    cancelHold();
    touchAt = point;
    holdTimer = setTimeout(() => void showCandidate(point), HOLD_MS);
  }

  function cancelHold() {
    clearTimeout(holdTimer);
    holdTimer = undefined;
    candidateRun++; // an answer still on its way is dropped
  }

  // Dragging along the streets (FR-24): only in the drag tool. The finger path is sampled and the
  // domain code decides which pieces it covers, also across street changes.
  let drag: { at: { x: number; y: number }; last: { x: number; y: number }; path: [number, number][] } | undefined;
  let previewAt = 0;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  const PREVIEW_MS = 120;
  /** A street is hit within this many screen px of the finger. */
  const REACH_PX = 24;
  /** The finger path is sampled at least this often (screen px), so no piece under it is skipped. */
  const SAMPLE_PX = 6;

  function dragStart(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    drag = undefined;
    if ("touches" in event.originalEvent && event.originalEvent.touches.length > 1) return endDrag(); // two fingers: pan and zoom
    if (tool === "off" || closed) return;
    if (tool === "tap") return holdStart(event.point);
    // A drag that starts on a street marks along the finger; one that starts beside it pans the map.
    if (!pick(event.point)) return;
    map?.dragPan.disable();
    drag = { at: event.point, last: event.point, path: [[event.lngLat.lng, event.lngLat.lat]] };
  }

  /** Metres that REACH_PX cover on the map right here. */
  function reachMetres(): number {
    if (!map || !drag) return 15;
    const a = map.unproject([drag.at.x, drag.at.y]);
    return a.distanceTo(map.unproject([drag.at.x + REACH_PX, drag.at.y]));
  }

  const pathJson = (started: NonNullable<typeof drag>) =>
    JSON.stringify({ path: started.path, reach_m: reachMetres(), both_halves: both });

  async function pathTargets(started: NonNullable<typeof drag>): Promise<PieceTarget[]> {
    const domain = await loadDomain();
    return JSON.parse(domain.pathTargets(wireJson, pathJson(started)));
  }

  async function showPreview(started: NonNullable<typeof drag>) {
    const targets = await pathTargets(started);
    if (drag !== started) return;
    preview = new Set(targets.map(keyOf));
    paint();
  }

  function dragMove(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if (touchAt && Math.hypot(event.point.x - touchAt.x, event.point.y - touchAt.y) > MOVE_PX) {
      touchAt = undefined;
      clearCandidate(); // it is a pan, not a tap: nothing stays highlighted
    }
    if (!drag || !map) return;
    if ("touches" in event.originalEvent && event.originalEvent.touches.length > 1) return endDrag();
    // Fill in the points between two fast events, so a quick finger leaves no gaps.
    const steps = Math.max(1, Math.ceil(Math.hypot(event.point.x - drag.last.x, event.point.y - drag.last.y) / SAMPLE_PX));
    for (let i = 1; i <= steps; i++) {
      const x = drag.last.x + ((event.point.x - drag.last.x) * i) / steps;
      const y = drag.last.y + ((event.point.y - drag.last.y) * i) / steps;
      const at = map.unproject([x, y]);
      drag.path.push([at.lng, at.lat]);
    }
    drag.last = event.point;
    if (Math.hypot(event.point.x - drag.at.x, event.point.y - drag.at.y) < 6) return;
    // The preview is throttled, but the last position always gets one, so the yellow is what will be marked.
    const started = drag;
    const wait = PREVIEW_MS - (performance.now() - previewAt);
    clearTimeout(previewTimer);
    if (wait <= 0) {
      previewAt = performance.now();
      void showPreview(started);
    } else {
      previewTimer = setTimeout(() => {
        previewAt = performance.now();
        if (drag === started) void showPreview(started);
      }, wait);
    }
  }

  function endDrag() {
    drag = undefined;
    clearTimeout(previewTimer);
    if (preview.size > 0) {
      preview = new Set();
      paint();
    }
    map?.dragPan.enable();
  }

  async function dragStop(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    touchAt = undefined;
    const started = drag;
    endDrag();
    if (!started || !map) return;
    const last = started.last;
    if (Math.hypot(last.x - started.at.x, last.y - started.at.y) < 6) return; // a tap, not a drag
    ignoreClicksUntil = Date.now() + 400;
    const targets = await pathTargets(started);
    const ways = new Set(targets.map((t) => t.way));
    const names = [...ways].map((w) => streetNames[w]).filter(Boolean);
    const label = ways.size > 1 ? `${ways.size} Strassen (Abschnitte)` : `${names[0] ?? "Strasse"} (Abschnitte)`;
    await chosen(targets, label);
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

  // Switching the tool off drops a pending question and a highlighted street.
  $effect(() => {
    if (tool === "off") {
      ask = undefined;
      clearCandidate();
    }
  });
  // Only a closing drops the question. The page reloads the collection every 5 s and hands `closed`
  // down again each time, so this effect re-runs on every reload: it must not clear the question
  // while the collection stays open (it would vanish under the finger).
  $effect(() => {
    if (closed) ask = undefined;
  });
</script>

<section class="marking" data-testid="marking">
  <h2 class="sr-only">Markieren</h2>
  {#if closed}
    <p class="muted">Die Sammlung ist geschlossen. Du kannst nichts mehr markieren.</p>
  {:else}
    <div class="segment" role="radiogroup" aria-label="So markierst du">
      {#each TOOLS as t (t.id)}
        <label class="touch seg" class:on={tool === t.id}>
          <input type="radio" name="tool" value={t.id} bind:group={tool} data-testid="tool-{t.id}" />
          <ToolIcon id={t.id} size={26} />
          <span>{t.label}</span>
        </label>
      {/each}
    </div>
    <p class="muted hint">
      {#if tool === "off"}
        Jetzt verschiebst du nur die Karte: Wähle «Ganze Strasse» oder «Abschnitte», wenn du markieren willst.
      {:else if tool === "tap"}
        Tippe eine Strasse an: Die ganze Strasse in diesem Gebiet wird als gesammelt markiert. Die Karte verschiebst du mit dem Finger.
      {:else}
        Ziehe mit einem Finger über die Stücke, die du markieren willst, auch um Ecken. Die Karte verschiebst du mit zwei Fingern oder mit einem Zug, der neben einer Strasse beginnt.
      {/if}
    </p>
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

{#if ask && !closed}
  <div class="ask" use:portal data-testid="street-ask" role="group" aria-label="Welche Strasse meinst du?">
    <p class="question">
      Meintest du <strong>{ask.first.props.street ?? "Strasse ohne Namen"}</strong> oder
      <strong>{ask.second.props.street ?? "Strasse ohne Namen"}</strong>?
    </p>
    <div class="answers">
      <button type="button" class="primary" data-testid="ask-first" onclick={() => answer(ask!.first)}>{ask.first.props.street ?? "Strasse ohne Namen"}</button>
      <button type="button" class="primary" data-testid="ask-second" onclick={() => answer(ask!.second)}>{ask.second.props.street ?? "Strasse ohne Namen"}</button>
      <button type="button" class="quiet" data-testid="ask-cancel" onclick={() => (ask = undefined)}>Abbrechen</button>
    </div>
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
    grid-template-columns: 1fr 1fr 1fr;
    border: 3px solid #0b5cad;
    border-radius: 14px;
    overflow: hidden;
  }
  .seg {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    min-height: 64px;
    padding: 4px 2px;
    text-align: center;
    font-weight: 700;
    font-size: 0.9375rem;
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
  .ask {
    position: fixed;
    z-index: 45;
    left: 8px;
    right: 64px;
    bottom: calc(var(--dock-h) + var(--lift) + 10px + var(--attr-clear));
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border-radius: 16px;
    background: #fff;
    border: 3px solid #ff9800;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.45);
  }
  .question {
    font-weight: 600;
  }
  .answers {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .answers .quiet {
    flex: 1 1 100%;
    min-height: 44px;
  }
  .answers .primary {
    flex: 1 1 8rem;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .ask {
      left: calc(var(--zone-w) + 8px + env(safe-area-inset-left, 0px));
      right: auto;
      width: min(28rem, calc(100vw - var(--zone-w) - 88px));
      bottom: calc(16px + env(safe-area-inset-bottom, 0px));
    }
  }
</style>
