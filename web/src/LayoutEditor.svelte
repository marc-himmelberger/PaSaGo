<script lang="ts">
  // Editor for one area layout (PRD FR-3): draw a polygon per area on the map,
  // and assign single border pieces. Which pieces lie in a polygon is decided
  // by the server (domain crate); this component only draws and sends.
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { Protocol } from "pmtiles";
  import { NO_AREA_COLOR, areaColor, baseMapStyle } from "./map";

  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Area = { id: number; name: string; polygon: [number, number][]; piece_count: number };
  type PieceFeature = {
    type: "Feature";
    properties: { way: number; index: number; street: string | null; area_id: number | null; color?: string };
    geometry: { type: "LineString"; coordinates: [number, number][] };
  };
  type Detail = {
    id: number;
    name: string;
    version: { id: number; number: number };
    areas: Area[];
    pieces: { type: "FeatureCollection"; features: PieceFeature[] };
  };

  let { layoutId, api, onclose }: { layoutId: number; api: Api; onclose: () => void } = $props();

  let mapElement: HTMLDivElement;
  let map: maplibregl.Map | undefined;
  let mapReady = $state(false);
  let detail = $state<Detail | null>(null);
  let message = $state("");
  let fitted = false;

  let drawing = $state(false);
  let draft = $state<[number, number][]>([]);
  let areaName = $state("");
  let selected = $state<{ way: number; index: number; street: string | null } | null>(null);
  let targetArea = $state("");

  const colorOf = (areaId: number | null) => {
    const index = detail?.areas.findIndex((a) => a.id === areaId) ?? -1;
    return index < 0 ? NO_AREA_COLOR : areaColor(index);
  };

  async function load() {
    const res = await api("GET", `/layouts/${layoutId}`);
    if (!res.ok) return (message = "Gebietsaufteilung konnte nicht geladen werden");
    detail = await res.json();
  }

  function render() {
    if (!map || !mapReady || !detail) return;
    const pieces = {
      type: "FeatureCollection",
      features: detail.pieces.features.map((f) => ({
        ...f,
        properties: { ...f.properties, color: colorOf(f.properties.area_id) },
      })),
    };
    const areas = {
      type: "FeatureCollection",
      features: detail.areas.map((a, i) => ({
        type: "Feature",
        properties: { color: areaColor(i) },
        geometry: { type: "Polygon", coordinates: [[...a.polygon, a.polygon[0]]] },
      })),
    };
    const draftData = {
      type: "FeatureCollection",
      features: [
        { type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: draft } },
        ...draft.map((p) => ({ type: "Feature", properties: {}, geometry: { type: "Point", coordinates: p } })),
      ],
    };
    (map.getSource("layout-pieces") as maplibregl.GeoJSONSource).setData(pieces as never);
    (map.getSource("layout-areas") as maplibregl.GeoJSONSource).setData(areas as never);
    (map.getSource("layout-draft") as maplibregl.GeoJSONSource).setData(draftData as never);
    map.setFilter("layout-selected", selected
      ? ["all", ["==", ["get", "way"], selected.way], ["==", ["get", "index"], selected.index]]
      : ["==", ["get", "way"], -1]);
    if (!fitted && detail.pieces.features.length > 0) {
      fitted = true;
      const points = detail.pieces.features.flatMap((f) => f.geometry.coordinates);
      map.fitBounds(
        [
          [Math.min(...points.map((p) => p[0])), Math.min(...points.map((p) => p[1]))],
          [Math.max(...points.map((p) => p[0])), Math.max(...points.map((p) => p[1]))],
        ],
        { padding: 60, animate: false },
      );
    }
  }

  $effect(() => {
    // Re-render when any of these change.
    void [detail, draft, selected, mapReady];
    render();
  });

  function onMapClick(event: maplibregl.MapMouseEvent) {
    if (drawing) {
      draft = [...draft, [event.lngLat.lng, event.lngLat.lat]];
      return;
    }
    const { x, y } = event.point;
    const hit = map!.queryRenderedFeatures(
      [
        [x - 8, y - 8],
        [x + 8, y + 8],
      ],
      { layers: ["layout-pieces"] },
    )[0];
    if (!hit) return (selected = null);
    const p = hit.properties as { way: number; index: number; street: string | null; area_id: number | null };
    selected = { way: p.way, index: p.index, street: p.street };
    targetArea = p.area_id ? String(p.area_id) : "";
  }

  async function saveArea(event: Event) {
    event.preventDefault();
    if (draft.length < 3) return (message = "Mindestens drei Punkte nötig");
    const res = await api("POST", `/layouts/${layoutId}/areas`, { name: areaName, polygon: draft });
    if (!res.ok) return (message = "Gebiet konnte nicht gespeichert werden");
    const area: Area = await res.json();
    message = `Gebiet «${area.name}» gespeichert: ${area.piece_count} Stücke`;
    draft = [];
    areaName = "";
    drawing = false;
    await load();
  }

  async function deleteArea(id: number) {
    await api("DELETE", `/layouts/${layoutId}/areas/${id}`);
    await load();
  }

  async function assign(areaId: number | null) {
    if (!selected) return;
    const res = await api("PUT", `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/area`, {
      area_id: areaId,
    });
    if (!res.ok) return (message = "Stück konnte nicht zugewiesen werden");
    message = "Stück zugewiesen";
    await load();
  }

  onMount(() => {
    const protocol = new Protocol();
    maplibregl.addProtocol("pmtiles", protocol.tile);
    map = new maplibregl.Map({
      container: mapElement,
      style: baseMapStyle(`${location.origin}/tiles/musterhausen.pmtiles`),
      center: [8.0, 47.0],
      zoom: 12,
      maxZoom: 22,
    });
    map.on("load", () => {
      const empty = { type: "FeatureCollection", features: [] } as never;
      for (const id of ["layout-areas", "layout-pieces", "layout-draft"]) {
        map!.addSource(id, { type: "geojson", data: empty });
      }
      map!.addLayer({ id: "layout-area-fill", type: "fill", source: "layout-areas", paint: { "fill-color": ["get", "color"], "fill-opacity": 0.15 } });
      map!.addLayer({ id: "layout-area-line", type: "line", source: "layout-areas", paint: { "line-color": ["get", "color"], "line-width": 2 } });
      map!.addLayer({
        id: "layout-pieces",
        type: "line",
        source: "layout-pieces",
        paint: { "line-color": ["get", "color"], "line-width": ["interpolate", ["linear"], ["zoom"], 12, 3, 18, 9] },
      });
      map!.addLayer({
        id: "layout-selected",
        type: "line",
        source: "layout-pieces",
        filter: ["==", ["get", "way"], -1],
        paint: { "line-color": "#000000", "line-width": ["interpolate", ["linear"], ["zoom"], 12, 6, 18, 14], "line-opacity": 0.35 },
      });
      map!.addLayer({ id: "layout-draft-line", type: "line", source: "layout-draft", filter: ["==", ["geometry-type"], "LineString"], paint: { "line-color": "#000", "line-dasharray": [2, 2], "line-width": 2 } });
      map!.addLayer({ id: "layout-draft-points", type: "circle", source: "layout-draft", filter: ["==", ["geometry-type"], "Point"], paint: { "circle-radius": 4, "circle-color": "#000" } });
      mapReady = true;
    });
    map.on("click", onMapClick);
    load();
    return () => {
      map?.remove();
      maplibregl.removeProtocol("pmtiles");
    };
  });
</script>

<section class="editor" data-testid="layout-editor">
  <h3>
    {detail?.name ?? ""} <small>(Strassendaten-Version {detail?.version.number ?? ""})</small>
    <button onclick={onclose}>Schliessen</button>
  </h3>
  <div
    class="map"
    bind:this={mapElement}
    data-testid="editor-map"
    data-ready={mapReady && detail !== null}
    data-draft={draft.length}
    data-assigned={detail?.pieces.features.filter((f) => f.properties.area_id !== null).length ?? 0}
  ></div>

  <div class="tools">
    {#if !drawing}
      <button onclick={() => { drawing = true; selected = null; }}>Gebiet zeichnen</button>
    {:else}
      <form onsubmit={saveArea}>
        <span data-testid="draft-points">{draft.length} Punkte</span>
        <label>Name <input bind:value={areaName} data-testid="area-name" /></label>
        <button type="submit">Gebiet speichern</button>
        <button type="button" onclick={() => (draft = draft.slice(0, -1))}>Letzten Punkt entfernen</button>
        <button type="button" onclick={() => { drawing = false; draft = []; }}>Verwerfen</button>
      </form>
    {/if}
  </div>

  <ul data-testid="areas">
    {#each detail?.areas ?? [] as area, i (area.id)}
      <li data-testid="area">
        <span class="swatch" style="background: {areaColor(i)}"></span>
        <strong>{area.name}</strong>: <span data-testid="area-pieces">{area.piece_count} Stücke</span>
        <button onclick={() => deleteArea(area.id)}>Gebiet löschen</button>
      </li>
    {/each}
  </ul>

  {#if selected}
    <p data-testid="selected-piece">
      Stück {selected.street ?? "(ohne Name)"} #{selected.index} (Grenzstück zuweisen):
      <select bind:value={targetArea} data-testid="target-area">
        <option value="">kein Gebiet</option>
        {#each detail?.areas ?? [] as area (area.id)}
          <option value={String(area.id)}>{area.name}</option>
        {/each}
      </select>
      <button onclick={() => assign(targetArea ? Number(targetArea) : null)}>Stück zuweisen</button>
    </p>
  {:else if !drawing}
    <p>Stück auf der Karte anklicken, um es einem Gebiet zuzuweisen.</p>
  {/if}
  <p data-testid="editor-message">{message}</p>
</section>

<style>
  .map { height: 36rem; border: 1px solid #ccc; }
  .swatch { display: inline-block; width: 1rem; height: 0.5rem; margin-right: 0.4rem; }
  .tools form { display: flex; gap: 0.5rem; flex-wrap: wrap; align-items: center; }
</style>
