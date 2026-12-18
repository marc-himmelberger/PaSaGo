<script lang="ts">
  // Participant page (PRD FR-11, FR-13, FR-32), reachable at /#join/<token>: join with a nickname,
  // no account, then work on the map. The screen is the map; on top of it a slim top bar
  // (progress, sync status, menu), a bottom sheet (vehicle, areas, tools) and the docked
  // Start/Stop bar. Nothing of it overlaps another part: the sheet lives between the bars.
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import { loadMaplibre } from "./maplibre";
  import { preloadBaseMap } from "./mapCache";
  import { areaColor, baseMapStyle, collectionPieceLayers, loadTilesUrl, streetLabelLayer } from "./map";
  import type { Area as CollectionArea } from "./types";
  import { getLog, VEHICLE_ICONS, type CollectionState } from "./oplog";
  import { getSync, type SyncStatus as SyncState } from "./sync";
  import { hideToast, showToast } from "./toast.svelte";
  import JoinForm from "./JoinForm.svelte";
  import Vehicles from "./Vehicles.svelte";
  import VehicleIcon from "./VehicleIcon.svelte";
  import Positions from "./Positions.svelte";
  import PositionStep from "./PositionStep.svelte";
  import Claims from "./Claims.svelte";
  import Marking from "./Marking.svelte";
  import Run from "./Run.svelte";
  import SyncStatus from "./SyncStatus.svelte";
  import OverflowMenu from "./OverflowMenu.svelte";
  import Ranking from "./Ranking.svelte";
  import History from "./History.svelte";
  import HistoryFocus from "./HistoryFocus.svelte";
  import type { Focus } from "./historyFocus";
  import ProgressBar from "./ProgressBar.svelte";
  import MapTools from "./MapTools.svelte";
  import Sheet, { type Snap } from "./Sheet.svelte";
  import Toast from "./Toast.svelte";
  import { TAP_HINT } from "./hints";

  // Entries of the overflow menu (PRD FR-20); each id is handled in `menuContent` below.
  const menuItems = [
    { id: "history", label: "Verlauf" },
    { id: "ranking", label: "Rangliste" },
    { id: "about", label: "Info und Karte" },
  ];

  let { token }: { token: string } = $props();

  type Info = { municipality: string; layout_name: string; day: string; closed: boolean };
  type Participant = { id: number; nickname: string; at_collection_point: boolean };
  type Area = CollectionArea & { polygon: [number, number][] };
  type View = {
    municipality: string;
    day: string;
    closed: boolean;
    collection_point: { lon: number; lat: number };
    me: { id: number; nickname: string };
    areas: Area[];
    participants: Participant[];
  };
  type Measure = { controlled_m: number; collected_m: number; open_m: number; total_m: number };
  type Progress = { overall: Measure; areas: (Measure & { area_id: number; name: string })[] };

  // The session is kept per collection in this browser (localStorage), so a discarded tab, a link
  // opened from a messenger or a restarted browser does not lock the participant out of their own
  // nickname. It is still no account: it identifies this browser on this collection, nothing more.
  // Browsers that refuse storage (private mode) fall back to this page's memory.
  const sessionKey = $derived(`pasago-session-${token}`);
  let memorySession = "";
  function readSession(): string {
    try {
      return localStorage.getItem(sessionKey) ?? sessionStorage.getItem(sessionKey) ?? memorySession;
    } catch {
      return memorySession;
    }
  }
  function writeSession(value: string) {
    memorySession = value;
    try {
      if (value) localStorage.setItem(sessionKey, value);
      else {
        localStorage.removeItem(sessionKey);
        sessionStorage.removeItem(sessionKey);
      }
    } catch {
      // Memory only.
    }
  }

  let info = $state<Info | null>(null);
  let unknown = $state(false);
  // Demo builds prefill the dialogs (the participant still confirms them).
  let nickname = $state(__PASAGO_DEMO__ ? "Demo" : "");
  let error = $state("");
  let busy = $state(false);
  let view = $state<View | null>(null);
  let mapElement = $state<HTMLDivElement>();
  let mapReady = $state(false);
  let pieceCount = $state(0);
  // Test hooks: whether the base map was preloaded, and what the map did since.
  let basemap = $state("network");
  let idle = $state(0);
  let mapErrors = $state(0);
  let roads = $state(0);
  let padding = $state({ top: 0, bottom: 0, left: 0 });
  let map: maplibregl.Map | undefined;
  // Set once the map has loaded, so the position markers can be added.
  let readyMap = $state<maplibregl.Map>();
  let drawing = false;
  let destroyed = false;
  // The position switch and the run: the run reads the fixes of the same position source.
  let positions = $state<ReturnType<typeof Positions>>();
  let run = $state<ReturnType<typeof Run>>();
  let marking = $state<ReturnType<typeof Marking>>();
  let sharing = $state(false);
  let ownAreaNotice = $state<string | undefined>(undefined);
  let noticeDismissed = $state("");
  // "off" (default): the map only pans; "tap"/"drag" mark. Opening any other tab switches it off again.
  let tool = $state<"off" | "tap" | "drag">("off");
  let multi = $state(false);
  $effect(() => {
    if (tab !== "tools") tool = "off";
  });
  let selected = $state(0);
  // The map follows the own vehicle while a position is shared; a manual pan pauses it.
  let follow = $state(false);
  let runActive = $state(false);
  let streetNames = $state<Record<number, string>>({});
  // The History shows one action on the big map (outline, fitted view, street names).
  let focus = $state<Focus | undefined>();
  // The History page stays open (hidden) behind the focus; closing the focus brings it back and flashes the entry.
  let historySuspended = $state(false);
  let flashId = $state<string | undefined>();
  let flashTimer: ReturnType<typeof setTimeout> | undefined;
  function closeFocus() {
    if (!focus) return;
    flashId = focus.entryId;
    focus = undefined;
    historySuspended = false;
    clearTimeout(flashTimer);
    flashTimer = setTimeout(() => (flashId = undefined), 1800);
  }
  let progress = $state<Progress | null>(null);
  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  let syncState = $state<SyncState>("online");
  let hintShown = $state(false);
  let hintTimedOut = $state(false);

  // The sheet: which page and how far it is open. It opens by itself while a next step is open.
  type Tab = "vehicle" | "areas" | "tools";
  const TABS: Tab[] = ["vehicle", "areas", "tools"];
  let tab = $state<Tab>("vehicle");
  let snap = $state<Snap>("peek");
  let sheetPx = $state(0);
  let zoneHeight = $state(0);
  let wide = $state(false);
  // Until the first state of the log is there, the sheet starts open on the vehicle step.
  let provisional = true;
  let opened = false;
  // Set by the first touch or key: from then on the participant steers the sheet, not the first state.
  let interacted = false;

  const session = () => readSession();
  const headers = () => ({ "X-Session": session() });
  const hintKey = "pasago-hint-tap";
  const log = $derived(view ? getLog(token, session, view.me.id) : undefined);
  const myVehicle = $derived(view ? current.vehicles.find((v) => v.members.includes(view!.me.id)) : undefined);
  const myClaim = $derived(myVehicle ? current.claims[myVehicle.id] : undefined);
  const myArea = $derived(view?.areas.find((a) => a.id === myClaim));
  // The position step (between vehicle and area) is on the vehicle page. The choice is UI flow
  // state only: remembered per collection on this device, like the session.
  const positionKey = $derived(`pasago-position-${token}`);
  let positionChoice = $state<"shared" | "skipped" | undefined>(undefined);
  // While the step itself waits for the first position, sharing is on but the step is still open.
  let stepBusy = $state(false);
  const positionDecided = $derived(positionChoice !== undefined || (sharing && !stepBusy));
  const positionPending = $derived(!!myVehicle && !positionDecided && !!view && !view.closed);
  const steps = $derived(view && view.areas.length > 0 ? 3 : 2);
  const nextStep = $derived<Tab | null>(
    !view || view.closed
      ? null
      : !myVehicle || positionPending
        ? "vehicle"
        : view.areas.length > 0 && myClaim === undefined
          ? "areas"
          : null,
  );
  // Map buttons, toasts and the selection bar sit above the sheet; over a full sheet the toast sits on its bottom edge.
  const lift = $derived(wide || snap === "full" ? 0 : Math.max(0, Math.min(sheetPx, zoneHeight - 72)));
  // A guided step is only as tall as its card (and the first area in step 2), so the map keeps its share.
  const fitTo = $derived(
    nextStep === "vehicle" && tab === "vehicle"
      ? positionPending
        ? '[data-testid="next-step-position"]'
        : '[data-testid="next-step-vehicle"]'
      : nextStep === "areas" && tab === "areas"
        ? '[data-testid="claim-area"]'
        : undefined,
  );
  const toolsHidden = $derived(!wide && snap !== "peek");

  async function loadView(): Promise<boolean> {
    if (!session()) return false;
    const res = await fetch(`/api/collections/${token}`, { headers: headers() });
    if (res.status === 401) {
      // The session is not valid any more (another server, or it was removed): start again.
      writeSession("");
      view = null;
      error = "Du bist nicht mehr angemeldet. Gib deinen Spitznamen ein, um wieder beizutreten.";
      return false;
    }
    if (!res.ok) return false;
    view = await res.json();
    return true;
  }

  async function join(event: Event) {
    event.preventDefault();
    if (busy) return;
    error = "";
    busy = true;
    try {
      const res = await fetch(`/api/join/${token}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ nickname }),
      });
      if (res.status === 403) return (error = "Diese Sammlung ist geschlossen. Beitreten ist nicht mehr möglich.");
      if (res.status === 409) {
        return (error =
          "Dieser Spitzname ist schon vergeben. Wähle einen anderen, z. B. «Anna K.». Bist du das selbst? Öffne den Beitrittslink im Browser, mit dem du beigetreten bist.");
      }
      if (!res.ok) return (error = "Gib einen Spitznamen mit 1 bis 40 Zeichen ein.");
      writeSession((await res.json()).session);
      await loadView();
    } catch {
      error = "Kein Netz. Prüfe deine Verbindung und versuche es nochmals.";
    } finally {
      busy = false;
    }
  }

  function polygonFeature(area: Area, index: number) {
    return {
      type: "Feature",
      properties: { color: areaColor(index) },
      geometry: { type: "Polygon", coordinates: [[...area.polygon, area.polygon[0]]] },
    };
  }

  /** The collection point as a labelled pin, so it means something on the map. */
  function collectionPointElement(): HTMLElement {
    const el = document.createElement("div");
    el.className = "collection-point";
    el.dataset.testid = "collection-point";
    el.innerHTML = '<span class="pin"></span><span class="name">Sammelplatz</span>';
    return el;
  }

  async function drawMap(current: View) {
    const [maplibregl, { Protocol }] = await Promise.all([loadMaplibre(), import("pmtiles")]);
    if (destroyed) return;
    const protocol = new Protocol();
    maplibregl.addProtocol("pmtiles", protocol.tile);
    // After joining, the base map is loaded in advance (FR-37).
    const tilesUrl = await loadTilesUrl();
    const archive = await preloadBaseMap(tilesUrl);
    if (archive) {
      protocol.add(archive);
      basemap = "preloaded";
    }
    const m = new maplibregl.Map({
      container: mapElement!,
      style: baseMapStyle(tilesUrl),
      center: [current.collection_point.lon, current.collection_point.lat],
      zoom: 15,
      maxZoom: 22,
      // Marking needs a stable, north-up map: no rotation, no tilt (two fingers only zoom).
      dragRotate: false,
      pitchWithRotate: false,
      maxPitch: 0,
      attributionControl: false,
    });
    m.touchZoomRotate.disableRotation();
    m.touchPitch.disable();
    m.addControl(new maplibregl.AttributionControl({ compact: true }), "bottom-left");
    // The free map is the part between the top bar and the closed sheet (phone), or right of the
    // left column (wide screens): centre there, so the collection point is not under a bar.
    const hud = document.querySelector('[data-testid="hud"]')?.getBoundingClientRect();
    const dock = document.querySelector('[data-testid="run"]')?.getBoundingClientRect();
    if (hud && dock) {
      padding = wide
        ? { top: Math.round(hud.bottom), bottom: 0, left: Math.round(dock.right) }
        : { top: Math.round(hud.bottom), bottom: Math.round(window.innerHeight - dock.top) + 96, left: 0 };
      m.setPadding({ top: padding.top, bottom: padding.bottom, left: padding.left, right: 0 });
      m.jumpTo({ center: [current.collection_point.lon, current.collection_point.lat] });
    }
    map = m;
    m.on("error", () => (mapErrors += 1));
    m.on("idle", () => {
      idle += 1;
      roads = m.queryRenderedFeatures({ layers: ["roads"] }).length;
    });
    m.on("load", async () => {
      // The attribution starts open; keep it closed until somebody asks for it.
      m.getContainer().querySelector(".maplibregl-ctrl-attrib")?.classList.remove("maplibregl-compact-show");
      m.getContainer().querySelector("details.maplibregl-ctrl-attrib")?.removeAttribute("open");
      const pieces = await (
        await fetch(`/api/collections/${token}/pieces`, { headers: headers() })
      ).json();
      m.addSource("areas", {
        type: "geojson",
        data: { type: "FeatureCollection", features: current.areas.map(polygonFeature) } as never,
      });
      m.addLayer({
        id: "areas-fill",
        type: "fill",
        source: "areas",
        paint: { "fill-color": ["get", "color"], "fill-opacity": 0.12 },
      });
      m.addSource("pieces", { type: "geojson", data: pieces });
      for (const layer of collectionPieceLayers()) m.addLayer(layer);
      m.addLayer(streetLabelLayer());
      new maplibregl.Marker({ element: collectionPointElement(), anchor: "top" })
        .setLngLat([current.collection_point.lon, current.collection_point.lat])
        .addTo(m);
      pieceCount = pieces.features.length;
      m.on("dragstart", () => (follow = false));
      mapReady = true;
      readyMap = m;
    });
  }

  let loadingProgress = false;
  let reloadProgress = false;
  let lastSeqShown = -1;
  async function loadProgress() {
    if (loadingProgress) {
      reloadProgress = true;
      return;
    }
    loadingProgress = true;
    try {
      do {
        reloadProgress = false;
        const res = await fetch(`/api/collections/${token}/progress`, { headers: headers() });
        if (res.ok) progress = await res.json();
      } while (reloadProgress);
    } finally {
      loadingProgress = false;
    }
  }

  /** The first state of the log decides where the sheet starts: open while a next step waits. */
  function onLogState(next: CollectionState) {
    current = next;
    if (next.last_seq !== lastSeqShown) {
      lastSeqShown = next.last_seq;
      void loadProgress();
    }
    if (provisional && !interacted) {
      provisional = false;
      if (nextStep) {
        tab = nextStep;
        snap = "half";
      } else {
        tab = "tools";
        snap = "peek";
      }
    }
  }

  function chooseTab(next: Tab) {
    if (tab === next && snap !== "peek") snap = "peek";
    else {
      tab = next;
      if (snap === "peek") snap = "half";
    }
  }

  /** After the vehicle comes the area (if the collection has some); else the position stays in view. */
  function vehicleDone() {
    // Without a decision about the position the position step comes next; else the area.
    if (view && view.areas.length > 0 && positionDecided) tab = "areas";
  }

  function decidePosition(choice: "shared" | "skipped") {
    positionChoice = choice;
    try {
      localStorage.setItem(positionKey, choice);
    } catch {
      // Asked again after a reload.
    }
    if (view && view.areas.length > 0 && myClaim === undefined) tab = "areas";
    else snap = "peek";
  }

  function claimDone() {
    snap = "peek";
    showToast({ text: `Du fährst jetzt «${myArea?.name ?? "dein Gebiet"}».`, ms: 4000 });
  }

  function marked() {
    hintShown = true;
    try {
      localStorage.setItem(hintKey, "1");
    } catch {
      // The hint may come again.
    }
  }

  onMount(() => {
    let timer: ReturnType<typeof setInterval> | undefined;
    try {
      const choice = localStorage.getItem(positionKey);
      if (choice === "shared" || choice === "skipped") positionChoice = choice;
    } catch {
      // Not remembered.
    }
    try {
      hintShown = localStorage.getItem(hintKey) === "1";
    } catch {
      // Show the hint.
    }
    const query = window.matchMedia("(min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px)");
    wide = query.matches;
    const onQuery = () => (wide = query.matches);
    query.addEventListener("change", onQuery);
    // The form is usable first; the map code is fetched while the nickname is typed.
    const prefetch = setTimeout(() => void loadMaplibre(), 600);
    (async () => {
      const res = await fetch(`/api/join/${token}`);
      if (!res.ok) return (unknown = true);
      info = await res.json();
      await loadView();
      timer = setInterval(() => void (view && loadView()), 5000);
    })();
    const sync = getSync(token, session);
    syncState = sync.status;
    const offSync = sync.onStatus((s) => (syncState = s));
    return () => {
      clearInterval(timer);
      clearTimeout(prefetch);
      query.removeEventListener("change", onQuery);
      offSync();
      map?.remove();
      destroyed = true;
      if (map) void loadMaplibre().then((l) => l.removeProtocol("pmtiles"));
      hideToast();
    };
  });

  // The map is created once the participant is in (the element exists then).
  $effect(() => {
    if (view && mapElement && !map && !drawing) {
      drawing = true;
      drawMap(view);
    }
  });

  // Without the browser's default body margin the page is exactly as tall as the screen (no 16 px scroll).
  $effect(() => {
    document.documentElement.classList.add("pa-page");
    return () => document.documentElement.classList.remove("pa-page");
  });

  // The participant page is a full-screen app: no page scroll, no pull to refresh.
  $effect(() => {
    if (!view) return;
    document.documentElement.classList.add("pa-fixed");
    return () => document.documentElement.classList.remove("pa-fixed");
  });

  // A new participant sees the next step at once, without waiting for the log.
  $effect(() => {
    if (view && !opened) {
      opened = true;
      if (!view.closed) {
        tab = "vehicle";
        snap = "half";
      }
    }
  });

  // The tap hint is a nudge, not a fixture: it goes away by itself.
  $effect(() => {
    if (!mapReady) return;
    const timer = setTimeout(() => (hintTimedOut = true), 12_000);
    return () => clearTimeout(timer);
  });

  // A run (Start) starts following the own vehicle; Stop ends it. A manual pan pauses it, the button resumes it.
  $effect(() => {
    follow = runActive;
  });

  // Progress is there from the start, also while the log is still empty (it only reports when it grows).
  $effect(() => {
    if (view) void loadProgress();
  });

  // The log follows the server while somebody is subscribed.
  $effect(() => {
    if (!log) return;
    return log.subscribe(onLogState);
  });

  function tabLabel(id: Tab): string {
    return id === "vehicle" ? (myVehicle?.team_name ?? "Fahrzeug") : id === "areas" ? (myArea?.name ?? "Gebiete") : "Markieren";
  }
</script>

<svelte:window onpointerdown={() => (interacted = true)} onkeydown={() => (interacted = true)} />

<div class="pa" class:closed={view?.closed} style="--lift: {lift}px; --sheet-h: {sheetPx}px">
  {#if unknown}
    <main class="plain">
      <h1>Link ungültig</h1>
      <p data-testid="unknown">Diese Sammlung gibt es nicht. Prüfe den Beitrittslink und versuche es nochmals.</p>
    </main>
  {:else if !info}
    <main class="plain"><p>Lädt …</p></main>
  {:else if !view}
    <JoinForm {info} bind:nickname {error} {busy} onsubmit={join} />
  {:else}
    <div
      class="map"
      bind:this={mapElement}
      data-testid="map"
      data-ready={mapReady}
      data-pieces={pieceCount}
      data-basemap={basemap}
      data-idle={idle || undefined}
      data-map-errors={mapErrors}
      data-roads={roads}
      data-pad-top={padding.top}
      data-pad-bottom={padding.bottom}
      data-pad-left={padding.left}
    ></div>

    <header class="hud" data-testid="hud">
      <div class="progress" data-testid="overall-progress-box">
        {#if progress}
          <ProgressBar measure={progress.overall} testid="overall-progress" caption="short" />
        {:else}
          <div class="placeholder" aria-hidden="true"></div>
        {/if}
      </div>
      <SyncStatus {token} {session} />
      <OverflowMenu items={menuItems} content={menuContent} bind:suspended={historySuspended} />
    </header>

    {#if !mapReady}
      <div class="map-loading" data-testid="map-loading" role="status"><span>Karte wird geladen …</span></div>
    {/if}

    <div class="banners" data-testid="banners">
      {#if focus}
        <HistoryFocus map={readyMap} {focus} {padding} onClose={closeFocus} />
      {/if}
      {#if view.closed}
        <p class="banner closed-banner" role="status" data-testid="closed-banner">Geschlossen: nur Ansicht</p>
      {/if}
      {#if syncState === "offline"}
        <p class="banner offline" role="status" data-testid="offline-banner">
          Kein Netz. Deine Markierungen werden gesendet, sobald du wieder Empfang hast.
        </p>
      {/if}
      {#if ownAreaNotice !== undefined && noticeDismissed !== ownAreaNotice}
        <p class="banner notice" role="status" data-testid="own-area-notice">
          <span>Hinweis: {ownAreaNotice ? `«${ownAreaNotice}»` : "Dieses Gebiet"} hast du selbst gesammelt. Kontrollieren ist trotzdem erlaubt.</span>
          <button type="button" aria-label="Hinweis schliessen" onclick={() => (noticeDismissed = ownAreaNotice ?? "")}>✕</button>
        </p>
      {/if}
      {#if multi && tool !== "off" && selected === 0 && !view.closed}
        <p class="banner hint" role="status" data-testid="multi-hint">
          <span>Tippe Strassen an, dann bestätige.</span>
          <button type="button" onclick={() => (multi = false)}>Beenden</button>
        </p>
      {/if}
      {#if !hintShown && !hintTimedOut && !nextStep && snap === "peek" && !view.closed && tool === "tap" && ownAreaNotice === undefined}
        <p class="banner hint" role="status" data-testid="tap-hint">
          <span>{TAP_HINT}</span>
          <button type="button" aria-label="Hinweis schliessen" onclick={marked}>✕</button>
        </p>
      {/if}
    </div>

    {#if !toolsHidden}
      <MapTools map={readyMap} bind:follow canFollow={sharing && !view.closed} />
    {/if}

    <Sheet
      bind:snap
      bind:px={sheetPx}
      bind:zoneHeight
      scrollKey={positionPending ? `${tab}-position` : tab}
      {fitTo}
      keepMap={wide ? undefined : 0.4}
    >
      {#snippet tabs()}
        {#each TABS as id (id)}
          <button
            type="button"
            role="tab"
            class="tab"
            class:active={tab === id}
            class:attention={nextStep === id}
            aria-selected={tab === id}
            data-testid="tab-{id}"
            onclick={() => chooseTab(id)}
          >
            {#if id === "vehicle" && myVehicle}<VehicleIcon id={myVehicle.icon} size={24} />{/if}
            <span class="label">{tabLabel(id)}</span>
            {#if nextStep === id}<span class="dot" aria-label="Nächster Schritt"></span>{/if}
          </button>
        {/each}
      {/snippet}

      <div role="tabpanel" hidden={tab !== "vehicle"}>
        <p class="sr-only" data-testid="me">Du bist <strong>{view.me.nickname}</strong></p>
        <Vehicles
          {token}
          {session}
          me={view.me.id}
          participants={view.participants}
          refresh={loadView}
          closed={view.closed}
          {steps}
          {positionDecided}
          onVehicle={vehicleDone}
        >
          {#snippet positionStep()}
            <PositionStep
              bind:busy={stepBusy}
              {steps}
              share={async () => (await positions?.share()) ?? "unavailable"}
              onShared={() => decidePosition("shared")}
              onSkip={() => decidePosition("skipped")}
            />
          {/snippet}
          {#snippet positionSection()}
            <Positions
              bind:this={positions}
              bind:sharing
              {token}
              {session}
              map={readyMap}
              ownVehicleId={myVehicle?.id}
              closed={view?.closed}
              {follow}
              onFix={(fix) => run?.onFix(fix)}
            />
          {/snippet}
        </Vehicles>
      </div>
      <div role="tabpanel" hidden={tab !== "areas"}>
        <Claims
          {token}
          {session}
          me={view.me.id}
          areas={view.areas}
          progress={progress?.areas ?? []}
          closed={view.closed}
          pieces={() => marking?.pieces() ?? []}
          onGoVehicle={() => (tab = "vehicle")}
          onClaimed={claimDone}
        />
      </div>
      <div role="tabpanel" hidden={tab !== "tools"}>
        <Marking
          bind:this={marking}
          {token}
          {session}
          map={readyMap}
          closed={view.closed}
          me={view.me.id}
          bind:tool
          bind:multi
          bind:selected
          bind:streetNames
          onMarked={marked}
        />
      </div>
    </Sheet>

    <Run
      bind:this={run}
      bind:ownAreaNotice
      bind:running={runActive}
      {token}
      {session}
      me={view.me.id}
      closed={view.closed}
      {sharing}
      share={() => positions?.share()}
      areas={view.areas}
      onNeedVehicle={() => {
        tab = "vehicle";
        snap = "half";
      }}
    />
    <Toast />
  {/if}
</div>

{#snippet menuContent(id: string, close: () => void)}
  {#if id === "history"}
    <History
      {log}
      logState={current}
      me={view?.me.id ?? 0}
      closed={view?.closed ?? false}
      pieces={() => marking?.pieces() ?? []}
      areas={view?.areas ?? []}
      {flashId}
      onFocus={(f) => {
        focus = f;
        snap = "peek";
        historySuspended = true;
        flashId = undefined;
      }}
    />
  {:else if id === "ranking"}
    <Ranking {token} {session} me={view?.me.id ?? 0} areas={view?.areas ?? []} />
  {:else if id === "about"}
    <section class="about">
      <h2>Info und Karte</h2>
      <p>Du bist als <strong>{view?.me.nickname}</strong> dabei. Gespeichert wird nur dein Spitzname.</p>
      <p>Die Positionen der Fahrzeuge sind für alle Teilnehmer dieser Sammlung sichtbar.</p>
      <p>Kartendaten: © <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a>-Mitwirkende. Karte: MapLibre.</p>
      <h3>Fahrzeug-Symbole</h3>
      <ul class="icons">
        {#each VEHICLE_ICONS as i (i.id)}
          <li><VehicleIcon id={i.id} size={28} />{i.label}</li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

<style>
  .plain {
    max-width: 28rem;
    margin: 0 auto;
    padding: 24px 20px;
  }
  .map {
    position: fixed;
    inset: 0;
  }
  .map-loading {
    position: fixed;
    inset: 0;
    z-index: 2;
    display: flex;
    justify-content: center;
    padding-top: calc(var(--hud-h) + 28px);
    background: repeating-linear-gradient(135deg, #e4e8ec 0 18px, #eceff2 18px 36px);
    animation: pulse 1.4s ease-in-out infinite;
    pointer-events: none;
  }
  .map-loading span {
    align-self: flex-start;
    padding: 6px 16px;
    border-radius: 16px;
    background: #fff;
    border: 2px solid #14202b;
    font-weight: 700;
  }
  @keyframes pulse {
    50% {
      opacity: 0.7;
    }
  }
  .hud {
    position: fixed;
    z-index: 20;
    top: 0;
    left: 0;
    right: 0;
    height: var(--hud-h);
    display: flex;
    align-items: center;
    gap: 8px;
    padding: env(safe-area-inset-top, 0px) calc(6px + env(safe-area-inset-right, 0px)) 0 calc(10px + env(safe-area-inset-left, 0px));
    background: #fff;
    border-bottom: 2px solid #14202b;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.25);
  }
  .progress {
    flex: 1;
    min-width: 0;
    max-width: 30rem;
  }
  .placeholder {
    height: 14px;
    border: 2px solid #14202b;
    border-radius: 8px;
    background: #dfe5ea;
  }
  .hud :global(.chip) {
    margin-left: auto;
  }
  .banners {
    position: fixed;
    z-index: 15;
    top: calc(var(--hud-h) + var(--sim-h, 0px) + 8px);
    left: 8px;
    right: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    pointer-events: none;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .banners {
      left: calc(var(--zone-w) + 8px + env(safe-area-inset-left, 0px));
      max-width: 34rem;
    }
  }
  .banner {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 8px 14px;
    border-radius: 12px;
    background: #fff;
    border: 2px solid #14202b;
    font-weight: 600;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.3);
  }
  .banner span {
    flex: 1;
  }
  .banner button {
    flex: none;
    min-width: 48px;
    padding: 0 12px;
  }
  .offline {
    background: #ffe3e6;
    border-color: #8c0016;
    color: #5c000e;
  }
  .closed-banner {
    background: #8c0016;
    border-color: #8c0016;
    color: #fff;
    justify-content: center;
  }
  .notice {
    background: #fff1c2;
    border-color: #8a5a00;
    color: #4a3500;
  }
  .hint {
    background: #eaf3fc;
    border-color: #0b5cad;
  }
  .tab {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 44px;
    height: 44px;
    padding: 0 6px;
    gap: 6px;
    border-width: 2px;
    border-color: #9aa7b2;
    font-size: 0.875rem;
    color: #14202b;
  }
  .tab .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tab.active {
    background: #0b5cad;
    border-color: #0b5cad;
    color: #fff;
  }
  .tab.attention:not(.active) {
    border-color: #0b5cad;
    border-width: 3px;
  }
  .dot {
    position: absolute;
    top: -4px;
    right: -2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ff9800;
    border: 2px solid #fff;
    box-shadow: 0 0 0 1px #14202b;
  }
  .about {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .about h2 {
    font-size: 1.25rem;
  }
  .about h3 {
    font-size: 1rem;
  }
  .about a {
    color: #08437f;
  }
  .icons {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  .icons li {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  :global(.collection-point) {
    display: flex;
    flex-direction: column;
    align-items: center;
    pointer-events: none;
  }
  :global(.collection-point .name) {
    padding: 2px 8px;
    border-radius: 10px;
    background: #14202b;
    color: #fff;
    font: 700 0.8125rem/1.3 system-ui, sans-serif;
  }
  :global(.collection-point .pin) {
    width: 0;
    height: 0;
    border-left: 8px solid transparent;
    border-right: 8px solid transparent;
    border-bottom: 12px solid #14202b;
  }
</style>
