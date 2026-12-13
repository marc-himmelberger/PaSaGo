<script lang="ts">
  // Participant page (PRD FR-11, FR-13, FR-32), reachable at /#join/<token>:
  // join with a nickname, no account, then see the map of the collection.
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { Protocol } from "pmtiles";
  import { preloadBaseMap } from "./mapCache";
  import { STATUSES, areaColor, baseMapStyle, collectionPieceLayers } from "./map";
  import Vehicles from "./Vehicles.svelte";
  import Positions from "./Positions.svelte";
  import Claims from "./Claims.svelte";
  import Marking from "./Marking.svelte";
  import Run from "./Run.svelte";
  import SyncStatus from "./SyncStatus.svelte";
  import OverflowMenu from "./OverflowMenu.svelte";
  import Ranking from "./Ranking.svelte";

  // Entries of the overflow menu (PRD FR-20); each id is handled in `menuContent` below.
  const menuItems = [{ id: "ranking", label: "Rangliste" }];

  let { token }: { token: string } = $props();

  type Info = { municipality: string; layout_name: string; day: string; closed: boolean };
  type Participant = { id: number; nickname: string; at_collection_point: boolean };
  type Area = { id: number; name: string; polygon: [number, number][] };
  type View = {
    municipality: string;
    day: string;
    closed: boolean;
    collection_point: { lon: number; lat: number };
    me: { id: number; nickname: string };
    areas: Area[];
    participants: Participant[];
  };

  // The nickname belongs to the browser session (tab), not to a person.
  const sessionKey = $derived(`pasago-session-${token}`);

  let info = $state<Info | null>(null);
  let unknown = $state(false);
  let nickname = $state("");
  let error = $state("");
  let view = $state<View | null>(null);
  let mapElement = $state<HTMLDivElement>();
  let mapReady = $state(false);
  let pieceCount = $state(0);
  // Test hooks: whether the base map was preloaded, and what the map did since.
  let basemap = $state("network");
  let idle = $state(0);
  let mapErrors = $state(0);
  let roads = $state(0);
  let map: maplibregl.Map | undefined;
  // Set once the map has loaded, so the position markers can be added.
  let readyMap = $state<maplibregl.Map>();
  let drawing = false;
  // The position switch and the run: the run reads the fixes of the same position source.
  let positions = $state<ReturnType<typeof Positions>>();
  let run = $state<ReturnType<typeof Run>>();
  let sharing = $state(false);

  const headers = () => ({ "X-Session": sessionStorage.getItem(sessionKey) ?? "" });

  async function loadView(): Promise<boolean> {
    const res = await fetch(`/api/collections/${token}`, { headers: headers() });
    if (!res.ok) return false;
    view = await res.json();
    return true;
  }

  async function join(event: Event) {
    event.preventDefault();
    error = "";
    const res = await fetch(`/api/join/${token}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ nickname }),
    });
    if (res.status === 403) return (error = "Diese Sammlung ist geschlossen. Beitreten ist nicht mehr möglich.");
    if (res.status === 409) return (error = "Dieser Spitzname ist in dieser Sammlung schon vergeben.");
    if (!res.ok) return (error = "Beitreten nicht möglich. Bitte einen Spitznamen mit 1 bis 40 Zeichen wählen.");
    sessionStorage.setItem(sessionKey, (await res.json()).session);
    await loadView();
  }

  function polygonFeature(area: Area, index: number) {
    return {
      type: "Feature",
      properties: { color: areaColor(index) },
      geometry: { type: "Polygon", coordinates: [[...area.polygon, area.polygon[0]]] },
    };
  }

  async function drawMap(current: View) {
    const protocol = new Protocol();
    maplibregl.addProtocol("pmtiles", protocol.tile);
    // After joining, the base map is loaded in advance (FR-37).
    const tilesUrl = `${location.origin}/tiles/musterhausen.pmtiles`;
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
    });
    map = m;
    m.on("error", () => (mapErrors += 1));
    m.on("idle", () => {
      idle += 1;
      roads = m.queryRenderedFeatures({ layers: ["roads"] }).length;
    });
    m.on("load", async () => {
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
      new maplibregl.Marker({ color: "#222" })
        .setLngLat([current.collection_point.lon, current.collection_point.lat])
        .addTo(m);
      pieceCount = pieces.features.length;
      mapReady = true;
      readyMap = m;
    });
  }

  onMount(() => {
    let timer: ReturnType<typeof setInterval> | undefined;
    (async () => {
      const res = await fetch(`/api/join/${token}`);
      if (!res.ok) return (unknown = true);
      info = await res.json();
      await loadView();
      timer = setInterval(loadView, 5000);
    })();
    return () => {
      clearInterval(timer);
      map?.remove();
      maplibregl.removeProtocol("pmtiles");
    };
  });

  // The map is created once the participant is in (the element exists then).
  $effect(() => {
    if (view && mapElement && !map && !drawing) {
      drawing = true;
      drawMap(view);
    }
  });
</script>

{#if unknown}
  <main>
    <h1>Link ungültig</h1>
    <p data-testid="unknown">Diese Sammlung gibt es nicht. Bitte den Beitrittslink prüfen.</p>
  </main>
{:else if !info}
  <main><p>Lädt …</p></main>
{:else if !view}
  <main>
    <h1>{info.municipality}</h1>
    <p data-testid="collection-info">Sammlung vom {info.day} ({info.layout_name})</p>
    {#if info.closed}
      <p data-testid="closed-notice">Diese Sammlung ist geschlossen. Beitreten ist nicht mehr möglich.</p>
    {/if}
    <form onsubmit={join}>
      <label>Spitzname <input bind:value={nickname} data-testid="nickname" maxlength="40" autocomplete="off" /></label>
      <button type="submit">Beitreten</button>
    </form>
    <p class="notice" data-testid="location-notice">
      Die Positionen der Fahrzeuge werden mit allen Teilnehmern dieser Sammlung geteilt. Es werden nur
      Spitznamen gespeichert, keine echten Namen oder E-Mail-Adressen.
    </p>
    <p class="error" data-testid="join-error">{error}</p>
  </main>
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
  ></div>
  <aside class="panel">
    {#if view.closed}
      <p class="closed" data-testid="closed-banner">Geschlossen: nur Ansicht</p>
    {/if}
    <SyncStatus {token} session={() => sessionStorage.getItem(sessionKey) ?? ""} />
    <p data-testid="me">Du bist <strong>{view.me.nickname}</strong></p>
    <Vehicles
      {token}
      session={() => sessionStorage.getItem(sessionKey) ?? ""}
      me={view.me.id}
      participants={view.participants}
      refresh={loadView}
    />
    <Positions
      bind:this={positions}
      bind:sharing
      {token}
      session={() => sessionStorage.getItem(sessionKey) ?? ""}
      map={readyMap}
      onFix={(fix) => run?.onFix(fix)}
    />
    <Marking
      {token}
      session={() => sessionStorage.getItem(sessionKey) ?? ""}
      map={readyMap}
      closed={view.closed}
      areas={view.areas}
      me={view.me.id}
    />
    <Run
      bind:this={run}
      {token}
      session={() => sessionStorage.getItem(sessionKey) ?? ""}
      me={view.me.id}
      closed={view.closed}
      {sharing}
      share={() => positions?.share()}
      areas={view.areas}
    />
    <Claims {token} session={() => sessionStorage.getItem(sessionKey) ?? ""} me={view.me.id} areas={view.areas} />
    <ul class="legend">
      {#each STATUSES as status (status.id)}
        <li><span class="swatch" style="background: {status.color}"></span>{status.label}</li>
      {/each}
    </ul>
  </aside>
  <!-- Other features add their entry to `menuItems` and a branch to the snippet. -->
  <OverflowMenu items={menuItems} content={menuContent} />
{/if}

{#snippet menuContent(id: string)}
  {#if id === "ranking"}
    <Ranking {token} session={() => sessionStorage.getItem(sessionKey) ?? ""} areas={view?.areas ?? []} />
  {/if}
{/snippet}

<style>
  main { max-width: 28rem; margin: 1rem auto; padding: 0 1rem; font-family: system-ui, sans-serif; }
  label { display: block; margin-bottom: 0.5rem; }
  input { width: 100%; box-sizing: border-box; font-size: 1.1rem; padding: 0.4rem; }
  button { font-size: 1.1rem; padding: 0.4rem 1rem; }
  .notice { font-size: 0.9rem; color: #444; }
  .closed { font-weight: bold; color: #b00020; margin: 0 0 0.4rem; }
  .error { color: #b00020; min-height: 1.2em; }
  .map { position: fixed; inset: 0; }
  .panel { position: fixed; top: 0.5rem; right: 0.5rem; z-index: 1; background: white; padding: 0.4rem 0.8rem; border-radius: 4px; font-family: system-ui, sans-serif; max-width: 16rem; max-height: calc(100vh - 1rem); overflow-y: auto; }
  .panel ul { margin: 0; padding-left: 1.2rem; }
  .legend { list-style: none; padding: 0 !important; margin-top: 0.5rem !important; }
  .swatch { display: inline-block; width: 1.6rem; height: 0.35rem; margin-right: 0.5rem; vertical-align: middle; border-radius: 2px; }
</style>
