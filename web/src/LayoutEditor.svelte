<script lang="ts">
  // Editor for one area layout (PRD FR-3): draw a polygon per area on the map,
  // and assign single border pieces. Which pieces lie in a polygon is decided
  // by the server (domain crate); this component only draws and sends.
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { Protocol } from "pmtiles";
  import { NO_AREA_COLOR, areaColor, baseMapStyle, loadTilesUrl } from "./map";

  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Area = { id: number; name: string; polygon: [number, number][]; piece_count: number };
  type PieceFeature = {
    type: "Feature";
    properties: {
      way: number;
      index: number;
      street: string | null;
      area_id: number | null;
      left_area_id: number | null;
      right_area_id: number | null;
      marking: string | null;
      color?: string;
      left_color?: string;
      right_color?: string;
    };
    geometry: { type: "LineString"; coordinates: [number, number][] };
  };
  type AreaProgress = { area_id: number; total_m: number; controlled_m: number; collected_m: number; open_m: number };
  const MARKINGS = [
    { id: "no_entrances", label: "keine Hauseingänge" },
    { id: "not_relevant", label: "nicht relevant" },
    { id: "not_drivable", label: "nicht befahrbar" },
  ];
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
  let leftArea = $state("");
  let rightArea = $state("");
  let markingChoice = $state("");
  let progress = $state<AreaProgress[]>([]);

  const selectedFeature = $derived(
    selected
      ? detail?.pieces.features.find((f) => f.properties.way === selected!.way && f.properties.index === selected!.index)
      : undefined,
  );
  const hasHalves = (p: PieceFeature["properties"]) => p.left_area_id !== null || p.right_area_id !== null;

  const colorOf = (areaId: number | null) => {
    const index = detail?.areas.findIndex((a) => a.id === areaId) ?? -1;
    return index < 0 ? NO_AREA_COLOR : areaColor(index);
  };

  async function load() {
    const res = await api("GET", `/layouts/${layoutId}`);
    if (!res.ok) return (message = "Gebietsaufteilung konnte nicht geladen werden");
    detail = await res.json();
    const progressRes = await api("GET", `/layouts/${layoutId}/progress`);
    if (progressRes.ok) progress = await progressRes.json();
  }

  function render() {
    if (!map || !mapReady || !detail) return;
    const pieces = {
      type: "FeatureCollection",
      features: detail.pieces.features.map((f) => ({
        ...f,
        properties: {
          ...f.properties,
          color: colorOf(f.properties.area_id),
          left_color: colorOf(f.properties.left_area_id),
          right_color: colorOf(f.properties.right_area_id),
        },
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
    const p = hit.properties as PieceFeature["properties"];
    selected = { way: p.way, index: p.index, street: p.street };
    targetArea = p.area_id ? String(p.area_id) : "";
    // Properties of rendered features come back as strings or null; "null" would be an id.
    const id = (v: unknown) => (v === null || v === undefined || v === "null" ? "" : String(v));
    leftArea = id(p.left_area_id);
    rightArea = id(p.right_area_id);
    markingChoice = p.marking ?? "";
  }

  async function saveHalves() {
    if (!selected) return;
    const res = await api("PUT", `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/halves`, {
      left: leftArea ? Number(leftArea) : null,
      right: rightArea ? Number(rightArea) : null,
    });
    if (!res.ok) return (message = "Strassenseiten konnten nicht zugewiesen werden");
    message = "Strassenseiten zugewiesen";
    await load();
  }

  async function saveMarking(wholeStreet: boolean) {
    if (!selected) return;
    const path = wholeStreet
      ? `/layouts/${layoutId}/streets/${selected.way}/marking`
      : `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/marking`;
    const res = await api("PUT", path, { marking: markingChoice || null });
    if (!res.ok) return (message = "Markierung konnte nicht gespeichert werden");
    message = markingChoice ? "Markierung gespeichert" : "Markierung entfernt";
    await load();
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
    let gone = false;
    void loadTilesUrl().then((tilesUrl) => {
      if (!gone) drawMap(tilesUrl);
    });
    load();
    return () => {
      gone = true;
      map?.remove();
      maplibregl.removeProtocol("pmtiles");
    };
  });

  function drawMap(tilesUrl: string) {
    map = new maplibregl.Map({
      container: mapElement,
      style: baseMapStyle(tilesUrl),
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
      // Halves of border pieces: one offset line per street side, in the color of its area.
      const halfWidth = ["interpolate", ["linear"], ["zoom"], 12, 2, 18, 6] as never;
      for (const [side, offset] of [["left", -4], ["right", 4]] as const) {
        map!.addLayer({
          id: `layout-half-${side}`,
          type: "line",
          source: "layout-pieces",
          filter: ["any", ["!=", ["get", "left_area_id"], null], ["!=", ["get", "right_area_id"], null]],
          paint: { "line-color": ["get", `${side}_color`], "line-width": halfWidth, "line-offset": offset },
        });
      }
      // Excluded (marked) pieces look different: dashed and dark over the area color.
      map!.addLayer({
        id: "layout-excluded",
        type: "line",
        source: "layout-pieces",
        filter: ["!=", ["get", "marking"], null],
        paint: {
          "line-color": "#d1521b",
          "line-width": ["interpolate", ["linear"], ["zoom"], 12, 3, 18, 9],
          "line-dasharray": [1, 1],
        },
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
  }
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
    data-assigned={detail?.pieces.features.filter((f) => f.properties.area_id !== null || hasHalves(f.properties)).length ?? 0}
    data-excluded={detail?.pieces.features.filter((f) => f.properties.marking !== null).length ?? 0}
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
        <span data-testid="area-length">{Math.round(progress.find((p) => p.area_id === area.id)?.total_m ?? 0)} m</span>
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
    <p data-testid="halves">
      Strassenseiten (Grenzstrasse, in Richtung des Stücks):
      <label>
        links
        <select bind:value={leftArea} data-testid="left-area">
          <option value="">kein Gebiet</option>
          {#each detail?.areas ?? [] as area (area.id)}
            <option value={String(area.id)}>{area.name}</option>
          {/each}
        </select>
      </label>
      <label>
        rechts
        <select bind:value={rightArea} data-testid="right-area">
          <option value="">kein Gebiet</option>
          {#each detail?.areas ?? [] as area (area.id)}
            <option value={String(area.id)}>{area.name}</option>
          {/each}
        </select>
      </label>
      <button onclick={saveHalves}>Strassenseiten zuweisen</button>
    </p>
    <p data-testid="marking">
      Markierung:
      <select bind:value={markingChoice} data-testid="marking-choice">
        <option value="">keine</option>
        {#each MARKINGS as m (m.id)}
          <option value={m.id}>{m.label}</option>
        {/each}
      </select>
      <button onclick={() => saveMarking(false)}>Stück markieren</button>
      <button onclick={() => saveMarking(true)}>Ganze Strasse markieren</button>
      {#if selectedFeature?.properties.marking}<strong data-testid="piece-excluded">ausgeschlossen</strong>{/if}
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
