<script lang="ts">
  // Show Mode (glossary, /#demo/show): simulated vehicles carry out a whole demo collection by
  // themselves, in a loop. Every vehicle is a real participant: it sends its operations and
  // positions to the server, where the progress on screen comes from. The pieces are painted at
  // once, without waiting for the server.
  // Where the vehicles drive and what they mark is decided by the domain (`domain::show`, WASM).
  // Demo builds only (PRD FR-43).
  //
  // Address: ?municipality=<id>&layout=<id>&speed=<factor>&seed=<n>&manual=1. With `manual=1` no
  // time passes by itself; `window.pasagoShow.step(seconds)` advances it (tests).
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import { loadMaplibre } from "../maplibre";
  import { areaColor, baseMapStyle, collectionPieceLayers, loadTilesUrl, streetLabelLayer } from "../map";
  import { VEHICLE_ICONS, type OperationKind, type PieceTarget } from "../oplog";
  import { iconSvg } from "../vehicleIcons";
  import ProgressBar from "../ProgressBar.svelte";
  import init, { ShowSim } from "./wasm/simulator_wasm.js";
  import { buildingOutlines } from "./buildings";

  type Activity = "waiting" | "driving" | "collecting" | "loading" | "returning" | "unloading" | "controlling" | "finished";
  type VehicleView = { lon: number; lat: number; heading: number; activity: Activity; area_id: number | null; load: number };
  type Step = { events: { vehicle: number; operation: OperationKind }[]; vehicles: VehicleView[]; finished: boolean; clock_s: number };
  type Area = { id: number; name: string; polygon: [number, number][] };
  type Measure = { controlled_m: number; collected_m: number; open_m: number; total_m: number };
  type Progress = { overall: Measure; areas: (Measure & { area_id: number; name: string })[] };
  type Piece = {
    type: "Feature";
    properties: { way: number; index: number; status: string; status_right?: string };
    geometry: { type: "LineString"; coordinates: [number, number][] };
  };

  const ACTIVITY: Record<Activity, string> = {
    waiting: "wartet",
    driving: "fährt",
    collecting: "sammelt",
    loading: "lädt ein",
    returning: "fährt zum Sammelplatz",
    unloading: "lädt ab",
    controlling: "kontrolliert",
    finished: "fertig",
  };
  const SPEEDS = [10, 20, 60, 200];
  const SEND_MS = 1000;
  const PAINT_MS = 100;
  const AUTO_MS = 8000;
  const HOLD_MS = 10_000;
  /** The following camera closes most of the gap to its vehicle in about this many seconds. */
  const CAMERA_LAG_S = 0.8;
  /** A followed vehicle stays this close to the centre, as a share of the shorter side of the map. */
  const CAMERA_REACH = 0.3;
  /** Most pieces in one marking operation. */
  const CHUNK = 400;

  const params = new URLSearchParams(location.hash.split("?")[1] ?? "");
  const manual = params.get("manual") === "1";
  const seed = Number(params.get("seed") ?? 1) || 1;

  let mapElement: HTMLDivElement;
  let speed = $state(Number(params.get("speed")) || 60);
  let paused = $state(false);
  let message = $state("");
  let ready = $state(false);
  let finished = $state(false);
  let round = $state(1);
  let clock = $state(0);
  let areas = $state<Area[]>([]);
  let vehicles = $state<VehicleView[]>([]);
  let progress = $state<Progress | null>(null);
  /** -2: the user moved the map; -1: overview; 0…n-1: following that vehicle. */
  let camera = $state(-1);
  let auto = $state(false);
  /** The vehicle or overview the automatic camera shows. */
  let autoView = $state(-1);
  const shown = $derived(auto ? autoView : camera);

  let map: maplibregl.Map | undefined;
  let bounds: [[number, number], [number, number]] | undefined;
  let lib: typeof maplibregl;
  // Everything of the current collection; replaced for the next round.
  let sim: ShowSim | undefined;
  let token = "";
  let sessions: string[] = [];
  let pieces: Piece[] = [];
  let markers: maplibregl.Marker[] = [];
  let byKey = new Map<string, number>();
  let changed = new Map<number, { status?: string; status_right?: string }>();
  let generation = 0;
  let operationNumber = 0;
  let pending: { collect: PieceTarget[][]; control: PieceTarget[][]; claims: (number | undefined)[] } = { collect: [], control: [], claims: [] };
  let flushing: Promise<void> = Promise.resolve();
  let holdUntil: number | undefined;

  const name = (i: number) => `Team ${VEHICLE_ICONS[i].label}`;
  const areaName = (id: number | null) => areas.find((a) => a.id === id)?.name ?? "";

  async function api(path: string, session?: string, body?: unknown): Promise<any> {
    const res = await fetch(`/api${path}`, {
      method: body === undefined ? "GET" : "POST",
      headers: { "Content-Type": "application/json", ...(session ? { "X-Session": session } : {}) },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
    if (!res.ok) throw new Error(`${path}: ${res.status}`);
    return res.json();
  }

  const send = (vehicle: number, kind: OperationKind) =>
    api(`/collections/${token}/operations`, sessions[vehicle], { id: `show-${token.slice(0, 8)}-${++operationNumber}`, ...kind });

  /** Sends what happened since the last time: claims, then collected, then controlled pieces. */
  function flush(): Promise<void> {
    const mine = generation;
    flushing = flushing.then(async () => {
      if (mine !== generation || !sim) return;
      const batch = pending;
      pending = { collect: [], control: [], claims: [] };
      try {
        for (const [v, area] of batch.claims.entries()) if (area !== undefined) await send(v, { type: "claim_area", area_id: area });
        for (const type of ["collected", "controlled"] as const) {
          for (const [v, targets] of (type === "collected" ? batch.collect : batch.control).entries()) {
            for (let i = 0; i < (targets?.length ?? 0); i += CHUNK) {
              await send(v, { type: `mark_${type}`, pieces: targets.slice(i, i + CHUNK) });
            }
          }
        }
        await Promise.all(
          vehicles.map((v, i) => api(`/collections/${token}/positions`, sessions[i], { lon: v.lon, lat: v.lat })),
        );
        const next: Progress = await api(`/collections/${token}/progress`, sessions[0]);
        if (mine === generation) progress = next;
        message = "";
      } catch {
        message = "Der Server antwortet nicht. «Neu starten» versucht es nochmals.";
      }
    });
    return flushing;
  }

  function advance(seconds: number) {
    if (!sim || finished) return;
    const step: Step = JSON.parse(sim.step(seconds));
    for (const { vehicle, operation } of step.events) {
      paint(operation);
      if (operation.type === "claim_area") pending.claims[vehicle] = operation.area_id;
      else if (operation.type === "mark_collected") (pending.collect[vehicle] ??= []).push(...operation.pieces);
      else if (operation.type === "mark_controlled") (pending.control[vehicle] ??= []).push(...operation.pieces);
    }
    vehicles = step.vehicles;
    clock = step.clock_s;
    finished = step.finished;
    moveMarkers();
  }

  function moveMarkers() {
    vehicles.forEach((v, i) => {
      markers[i]?.setLngLat([v.lon, v.lat]);
      const element = markers[i]?.getElement();
      if (element) element.dataset.activity = v.activity;
    });
  }

  /** Lets the camera glide after the followed vehicle, which stops and starts all the time. */
  function glide(seconds: number) {
    const followed = vehicles[shown];
    if (!followed || !map || map.isEasing()) return;
    const size = map.getContainer();
    const middle = { x: size.clientWidth / 2, y: size.clientHeight / 2 };
    const at = map.project([followed.lon, followed.lat]);
    const [dx, dy] = [at.x - middle.x, at.y - middle.y];
    const distance = Math.hypot(dx, dy);
    if (distance < 0.5) return;
    const reach = CAMERA_REACH * Math.min(size.clientWidth, size.clientHeight);
    // At least so far that the vehicle does not leave the middle of the map at high speeds.
    const share = Math.max(1 - Math.exp(-seconds / CAMERA_LAG_S), 1 - reach / distance);
    map.jumpTo({ center: map.unproject([middle.x + dx * share, middle.y + dy * share]) });
  }

  /** Moves the camera to what is now to be shown. */
  function aim(view: number) {
    if (!map || view === -2) return;
    const followed = vehicles[view];
    if (followed) map.easeTo({ center: [followed.lon, followed.lat], zoom: 17, duration: 700 });
    else if (bounds) map.fitBounds(bounds, { padding: 32, duration: 700 });
  }

  /** Overview → each vehicle in turn → automatic → overview. */
  function nextCamera() {
    if (auto) {
      auto = false;
      camera = -1;
    } else if (camera === vehicles.length - 1) {
      auto = true;
      autoView = 0;
    } else camera = camera === -2 ? -1 : camera + 1;
    aim(shown);
  }

  const cameraLabel = $derived(
    auto ? "Automatisch" : camera === -1 ? "Übersicht" : camera === -2 ? "Freie Ansicht" : name(camera),
  );

  /** Shows what the vehicles just drove at once; the server gets it a moment later. */
  function paint(operation: OperationKind) {
    if (operation.type !== "mark_collected" && operation.type !== "mark_controlled") return;
    const [from, to] = operation.type === "mark_collected" ? ["open", "collected"] : ["collected", "controlled"];
    for (const target of operation.pieces) {
      const id = byKey.get(`${target.way}:${target.index}`);
      if (id === undefined) continue;
      const properties = pieces[id].properties;
      const change = changed.get(id) ?? {};
      if (target.side !== "right" && properties.status === from) properties.status = change.status = to;
      if (target.side !== "left" && properties.status_right === from) properties.status_right = change.status_right = to;
      changed.set(id, change);
    }
  }

  /** Puts the changed pieces on the map. */
  function repaint() {
    const source = map?.getSource("pieces") as maplibregl.GeoJSONSource | undefined;
    if (!source || changed.size === 0) return;
    void source.updateData({
      update: [...changed].map(([id, change]) => ({
        id,
        addOrUpdateProperties: Object.entries(change).map(([key, value]) => ({ key, value })),
      })),
    });
    changed = new Map();
  }

  function clear() {
    generation += 1;
    changed = new Map();
    markers.forEach((m) => m.remove());
    markers = [];
    sim?.free();
    sim = undefined;
    pending = { collect: [], control: [], claims: [] };
    holdUntil = undefined;
  }

  /** A new demo collection with its vehicles, at the start. */
  async function setUp() {
    clear();
    const mine = generation;
    ready = false;
    finished = false;
    message = "";
    progress = null;
    const municipality = Number(params.get("municipality")) || undefined;
    const layout = Number(params.get("layout")) || undefined;
    const created = await api("/demo/collections", undefined, { ...(municipality ? { municipality } : {}), ...(layout ? { layout } : {}) });
    token = created.token;
    const join = async (nickname: string): Promise<string> => (await api(`/join/${token}`, undefined, { nickname })).session;
    const first = await join("CPU 1");
    const view = await api(`/collections/${token}`, first);
    if (view.areas.length === 0) throw new Error("no areas");
    // One vehicle more than there are areas, as far as there are vehicle icons.
    const count = Math.min(view.areas.length + 1, VEHICLE_ICONS.length);
    const joined = [first];
    for (let i = 1; i < count; i++) joined.push(await join(`CPU ${i + 1}`));
    if (mine !== generation) return;
    sessions = joined;
    for (let i = 0; i < count; i++) await send(i, { type: "create_vehicle", team_name: name(i), icon: VEHICLE_ICONS[i].id });
    const collection = await api(`/collections/${token}/pieces`, first);
    await init();
    if (mine !== generation || !map) return;
    areas = view.areas;
    pieces = collection.features;
    for (const f of pieces) f.properties.status_right ??= f.properties.status;
    const point = view.collection_point;
    // The overview shows the streets there is work on.
    const all = pieces.filter((f) => f.properties.status !== "excluded").flatMap((f) => f.geometry.coordinates);
    bounds = [
      [Math.min(...all.map((c) => c[0])), Math.min(...all.map((c) => c[1]))],
      [Math.max(...all.map((c) => c[0])), Math.max(...all.map((c) => c[1]))],
    ];
    const buildings = await buildingOutlines(await loadTilesUrl(), bounds);
    if (mine !== generation) return;
    sim = new ShowSim(
      JSON.stringify(pieces.map((f) => ({ ...f.properties, geometry: f.geometry.coordinates }))),
      JSON.stringify(areas.map((a) => a.id)),
      JSON.stringify(buildings),
      point.lon,
      point.lat,
      count,
      seed + round - 1,
    );

    (map.getSource("areas") as maplibregl.GeoJSONSource).setData({
      type: "FeatureCollection",
      features: areas.map((a, i) => ({
        type: "Feature",
        properties: { color: areaColor(i) },
        geometry: { type: "Polygon", coordinates: [[...a.polygon, a.polygon[0]]] },
      })),
    } as never);
    byKey = new Map(pieces.map((f, id) => [`${f.properties.way}:${f.properties.index}`, id]));
    (map.getSource("pieces") as maplibregl.GeoJSONSource).setData({
      type: "FeatureCollection",
      features: pieces.map((f, id) => ({ ...f, id })),
    } as never);

    const home = document.createElement("div");
    home.className = "show-home";
    home.textContent = "Sammelplatz";
    const vehicleMarkers = Array.from({ length: count }, (_, i) => {
      const element = document.createElement("div");
      element.className = "show-vehicle";
      element.dataset.testid = "show-vehicle";
      element.title = name(i);
      element.innerHTML = iconSvg(VEHICLE_ICONS[i].id, 30);
      return new lib.Marker({ element }).setLngLat([point.lon, point.lat]).addTo(map!);
    });
    markers = [...vehicleMarkers, new lib.Marker({ element: home, anchor: "top" }).setLngLat([point.lon, point.lat]).addTo(map)];

    advance(0);
    aim(shown);
    await flush();
    if (mine === generation) ready = true;
  }

  function restart() {
    setUp().catch(() => (message = "Die Simulation konnte nicht gestartet werden. Ist der Demo-Modus eingeschaltet?"));
  }

  function back() {
    location.assign("/#demo");
    location.reload();
  }

  onMount(() => {
    let destroyed = false;
    let frame = 0;
    let last = performance.now();
    let sent = 0;
    let painted = 0;
    let switched = 0;
    document.documentElement.lang = "de-CH";

    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      // A hidden tab gives no frames; do not jump ahead afterwards.
      const elapsed = Math.min((now - last) / 1000, 0.25);
      last = now;
      if (!ready) return;
      if (!manual && !paused) advance(elapsed * speed);
      glide(elapsed);
      if (now - painted >= PAINT_MS) {
        painted = now;
        repaint();
      }
      if (now - sent >= SEND_MS) {
        sent = now;
        if (!manual && !paused) void flush();
      }
      if (auto && !paused && now - switched >= AUTO_MS) {
        switched = now;
        autoView = autoView === vehicles.length - 1 ? -1 : autoView + 1;
        aim(autoView);
      }
      // Everyone is back: show the result for a moment, then the next collection.
      if (finished && !manual && !paused) {
        holdUntil ??= now + HOLD_MS;
        if (now >= holdUntil) {
          round += 1;
          restart();
        }
      }
    };

    void (async () => {
      const [maplibre, { Protocol }] = await Promise.all([loadMaplibre(), import("pmtiles")]);
      const tiles = await loadTilesUrl();
      if (destroyed) return;
      lib = maplibre;
      lib.addProtocol("pmtiles", new Protocol().tile);
      const m = new lib.Map({
        container: mapElement,
        style: baseMapStyle(tiles),
        canvasContextAttributes: { antialias: true },
        center: [8.3, 47.4],
        zoom: 13,
        maxZoom: 20,
        dragRotate: false,
        pitchWithRotate: false,
        maxPitch: 0,
        attributionControl: { compact: true },
      });
      m.touchZoomRotate.disableRotation();
      m.touchPitch.disable();
      m.on("dragstart", () => {
        auto = false;
        camera = -2;
      });
      // The lists under the map change its size; the overview stays complete.
      m.on("resize", () => {
        if (shown === -1 && bounds) m.fitBounds(bounds, { padding: 32, duration: 0 });
      });
      m.on("load", () => {
        const empty = { type: "FeatureCollection" as const, features: [] };
        m.addSource("areas", { type: "geojson", data: empty });
        m.addLayer({ id: "areas-fill", type: "fill", source: "areas", paint: { "fill-color": ["get", "color"], "fill-opacity": 0.14 } });
        m.addSource("pieces", { type: "geojson", data: empty });
        for (const layer of collectionPieceLayers()) m.addLayer(layer);
        m.addLayer(streetLabelLayer());
        map = m;
        restart();
        frame = requestAnimationFrame(tick);
      });
    })();

    // For tests: advance the simulated time and wait until the server has it.
    (window as unknown as { pasagoShow: unknown }).pasagoShow = {
      async step(seconds: number) {
        advance(seconds);
        repaint();
        await flush();
      },
    };

    return () => {
      destroyed = true;
      cancelAnimationFrame(frame);
      clear();
      map?.remove();
    };
  });

  const time = $derived(`${Math.floor(clock / 3600)}:${String(Math.floor(clock / 60) % 60).padStart(2, "0")} h`);
</script>

<div class="show" data-testid="show" data-ready={ready} data-finished={finished}>
  <header>
    <div class="title">
      <button type="button" data-testid="show-back" onclick={back}>Zurück</button>
      <h1>Schaumodus</h1>
      <span data-testid="show-clock" title="Simulierte Zeit seit dem Start">nach {time}</span>
    </div>
    {#if progress}
      <ProgressBar measure={progress.overall} testid="show-progress" caption="short" />
    {/if}
    {#if message}<p class="error" role="alert">{message}</p>{/if}
  </header>

  <div class="middle">
    <div class="map" bind:this={mapElement} data-testid="show-map"></div>
    <button type="button" class="camera" data-testid="show-camera" aria-label="Ansicht wechseln, jetzt: {cameraLabel}" onclick={nextCamera}>
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><circle cx="12" cy="12" r="4" fill="currentColor" /><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="2.4" /><path d="M12 1v4M12 19v4M1 12h4M19 12h4" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" /></svg>
      {cameraLabel}
    </button>
  </div>

  <footer>
    <div class="controls">
      <button type="button" data-testid="show-pause" aria-pressed={paused} onclick={() => (paused = !paused)}>{paused ? "Weiter" : "Pause"}</button>
      <div class="speeds" role="group" aria-label="Tempo">
        {#each SPEEDS as s (s)}
          <button type="button" class:selected={speed === s} aria-pressed={speed === s} data-testid="show-speed-{s}" onclick={() => (speed = s)}>{s}×</button>
        {/each}
      </div>
      <button type="button" data-testid="show-restart" disabled={!ready && !message} onclick={restart}>Neu starten</button>
    </div>
    <div class="lists">
      <ul data-testid="show-vehicles">
        {#each vehicles as v, i (i)}
          <li class:followed={shown === i} data-activity={v.activity}>
            <span class="icon">{@html iconSvg(VEHICLE_ICONS[i].id, 22)}</span>
            <span><strong>{name(i)}</strong> {ACTIVITY[v.activity]}{v.area_id !== null ? ` · ${areaName(v.area_id)}` : ""}</span>
            <meter min="0" max="1" value={v.load} aria-label="Ladung {name(i)}"></meter>
          </li>
        {/each}
      </ul>
      {#if progress}
        <ul>
          {#each progress.areas as a, i (a.area_id)}
            <li class="area">
              <span class="swatch" style="background: {areaColor(i)}"></span>
              <span class="area-name">{a.name}</span>
              <ProgressBar measure={a} testid="show-area-{a.area_id}" caption="none" height={10} />
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </footer>
</div>

<style>
  :global(body) {
    margin: 0;
  }
  .show {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    font-family: system-ui, sans-serif;
    color: #14202b;
    background: #fff;
  }
  header,
  footer {
    flex: none;
    padding: 6px 8px;
  }
  .title,
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  h1 {
    flex: 1;
    font-size: 1.1rem;
    margin: 0;
  }
  .error {
    color: #b00020;
    margin: 4px 0 0;
  }
  button {
    min-height: 44px;
    padding: 0 12px;
    font: inherit;
    font-weight: 600;
    color: #14202b;
    background: #fff;
    border: 2px solid #14202b;
    border-radius: 10px;
  }
  .speeds {
    display: flex;
    gap: 4px;
  }
  .speeds button.selected {
    background: #0b5cad;
    border-color: #0b5cad;
    color: #fff;
  }
  .middle {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .map {
    position: absolute;
    inset: 0;
  }
  .camera {
    position: absolute;
    top: 8px;
    right: 8px;
    display: flex;
    align-items: center;
    gap: 6px;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4);
  }
  footer {
    max-height: 40dvh;
    overflow-y: auto;
    border-top: 2px solid #14202b;
  }
  .lists {
    display: flex;
    flex-wrap: wrap;
    gap: 0 24px;
  }
  ul {
    flex: 1 1 18rem;
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
    font-size: 0.875rem;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
  }
  li.followed {
    background: #e3eefb;
  }
  li meter {
    margin-left: auto;
    width: 4rem;
    flex: none;
  }
  .icon {
    display: flex;
  }
  .swatch {
    width: 12px;
    height: 12px;
    flex: none;
  }
  .area-name {
    width: 6rem;
    flex: none;
  }
  .area :global(> :last-child) {
    flex: 1;
  }
  :global(.show-vehicle) {
    display: flex;
    padding: 2px;
    background: #fff;
    border: 2px solid #14202b;
    border-radius: 50%;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
    z-index: 2;
  }
  :global(.show-vehicle[data-activity="controlling"]) {
    border-color: #1f78d1;
  }
  :global(.show-vehicle[data-activity="collecting"]),
  :global(.show-vehicle[data-activity="loading"]) {
    border-color: #17692f;
  }
  :global(.show-home) {
    background: #14202b;
    color: #fff;
    font: 700 0.8rem system-ui;
    padding: 2px 6px;
    border-radius: 6px;
  }
</style>
