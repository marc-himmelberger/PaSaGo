<script lang="ts">
  // Editor for one area layout (PRD FR-3, FR-4, FR-5): draw a polygon per area on the map, assign single
  // border pieces, split border streets into halves and mark streets as excluded. Which pieces lie in a
  // polygon is decided by the server (domain crate); this component only draws and sends.
  //
  // Layout: the map and a tool panel side by side on laptops and landscape tablets; on a portrait tablet
  // the panel sits below the map and can be collapsed to give the map the whole height.
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import Breadcrumb from "./admin/Breadcrumb.svelte";
  import ConfirmDialog from "./admin/ConfirmDialog.svelte";
  import MapFrame from "./admin/MapFrame.svelte";
  import { metres } from "./admin/format";
  import { go, paths } from "./admin/route.svelte";
  import type { Api } from "./admin/session.svelte";
  import { NO_AREA_COLOR, areaColor, nearestPiece } from "./map";

  /** Pieces within this many pixels of a tap are candidates; the nearest one is selected. */
  const HIT_PX = 10;

  type Area = { id: number; name: string; polygon: [number, number][]; piece_count: number };
  type PieceFeature = {
    type: "Feature";
    properties: {
      way: number;
      index: number;
      street: string | null;
      length_m?: number | null;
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

  let {
    layoutId,
    municipalityId,
    municipalityName,
    api,
    onclose,
  }: {
    layoutId: number;
    municipalityId: number;
    municipalityName: string;
    api: Api;
    /** Set when the editor is embedded in another page (no admin breadcrumb): called by "Schliessen". */
    onclose?: () => void;
  } = $props();

  let map: maplibregl.Map | undefined;
  let mapReady = $state(false);
  let detail = $state<Detail | null>(null);
  let message = $state("");
  let messageIsError = $state(false);
  let messageTimer: ReturnType<typeof setTimeout> | undefined;
  let fitted = false;
  // Embedded on a phone the map gets the screen; the tools are one tap away.
  let collapsed = $state(onclose !== undefined && matchMedia("(max-width: 899px)").matches);

  let drawing = $state(false);
  let draft = $state<[number, number][]>([]);
  let areaName = $state("");
  let selected = $state<{ way: number; index: number; street: string | null } | null>(null);
  /** Whether assigning and excluding act on the selected piece or on the whole street. */
  let scope = $state<"piece" | "street">("piece");
  let renaming = $state<Area | null>(null);
  let renameTo = $state("");
  let targetArea = $state("");
  let leftArea = $state("");
  let rightArea = $state("");
  let markingChoice = $state("");
  let progress = $state<AreaProgress[]>([]);
  let deleting = $state<Area | null>(null);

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

  function say(text: string, error = false) {
    message = text;
    messageIsError = error;
    clearTimeout(messageTimer);
    messageTimer = setTimeout(() => (message = ""), error ? 12_000 : 7_000);
  }

  async function load() {
    const res = await api("GET", `/layouts/${layoutId}`);
    if (!res.ok) return say("Die Gebietsaufteilung konnte nicht geladen werden. Lade die Seite neu.", true);
    detail = await res.json();
    const progressRes = await api("GET", `/layouts/${layoutId}/progress`);
    if (progressRes.ok) progress = await progressRes.json();
  }

  // Area names on the map: one label at the middle of each polygon (HTML markers; the base map has no fonts).
  const labelMarkers = new Map<number, maplibregl.Marker>();
  function renderLabels() {
    if (!map || !detail) return;
    const seen = new Set<number>();
    detail.areas.forEach((a, i) => {
      seen.add(a.id);
      const centre: [number, number] = [
        a.polygon.reduce((s, p) => s + p[0], 0) / a.polygon.length,
        a.polygon.reduce((s, p) => s + p[1], 0) / a.polygon.length,
      ];
      let marker = labelMarkers.get(a.id);
      if (!marker) {
        const el = document.createElement("div");
        el.className = "area-label";
        el.dataset.testid = "area-label";
        marker = new maplibregl.Marker({ element: el }).setLngLat(centre).addTo(map!);
        labelMarkers.set(a.id, marker);
      }
      const el = marker.getElement();
      el.textContent = a.name;
      el.style.borderColor = areaColor(i);
      marker.setLngLat(centre);
    });
    for (const [id, marker] of labelMarkers) {
      if (!seen.has(id)) {
        marker.remove();
        labelMarkers.delete(id);
      }
    }
  }

  async function renameArea(event: Event) {
    event.preventDefault();
    if (!renaming) return;
    const area = renaming;
    const res = await api("PATCH", `/layouts/${layoutId}/areas/${area.id}`, { name: renameTo });
    if (!res.ok) return say("Das Gebiet konnte nicht umbenannt werden. Gib einen Namen ein und versuche es noch einmal.", true);
    renaming = null;
    say(`Gebiet umbenannt in «${renameTo.trim()}»`);
    await load();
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
    const next = areaColor(detail.areas.length);
    const draftData = {
      type: "FeatureCollection",
      features: [
        // Filled once there are three corners: shows what the area will be.
        ...(draft.length >= 3
          ? [{ type: "Feature", properties: { color: next }, geometry: { type: "Polygon", coordinates: [[...draft, draft[0]]] } }]
          : []),
        { type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: draft } },
        ...draft.map((p, i) => ({
          type: "Feature",
          properties: { last: i === draft.length - 1 },
          geometry: { type: "Point", coordinates: p },
        })),
      ],
    };
    (map.getSource("layout-pieces") as maplibregl.GeoJSONSource).setData(pieces as never);
    (map.getSource("layout-areas") as maplibregl.GeoJSONSource).setData(areas as never);
    (map.getSource("layout-draft") as maplibregl.GeoJSONSource).setData(draftData as never);
    const none = ["==", ["get", "way"], -1] as never;
    const isPiece = selected
      ? (["all", ["==", ["get", "way"], selected.way], ["==", ["get", "index"], selected.index]] as never)
      : none;
    map.setFilter("layout-selected", isPiece);
    map.setFilter("layout-selected-core", isPiece);
    map.setFilter("layout-selected-direction", isPiece);
    map.setFilter("layout-selected-street", selected ? (["==", ["get", "way"], selected.way] as never) : none);
    renderLabels();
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

  $effect(() => {
    const [isReady, isDrawing] = [mapReady, drawing];
    if (map && isReady) map.getCanvas().style.cursor = isDrawing ? "crosshair" : "";
  });

  function onMapClick(event: maplibregl.MapMouseEvent) {
    if (drawing) {
      draft = [...draft, [event.lngLat.lng, event.lngLat.lat]];
      return;
    }
    const { x, y } = event.point;
    // A fingertip is wider than a street line, but streets lie close together: look at the pieces
    // within HIT_PX of the tap and take the nearest one, not the first one found.
    const rendered = map!.queryRenderedFeatures(
      [
        [x - HIT_PX, y - HIT_PX],
        [x + HIT_PX, y + HIT_PX],
      ],
      { layers: ["layout-pieces"] },
    );
    const keys = new Set(rendered.map((f) => `${f.properties.way}/${f.properties.index}`));
    const candidates = (detail?.pieces.features ?? []).filter((f) => keys.has(`${f.properties.way}/${f.properties.index}`));
    const found = nearestPiece({ x, y }, candidates, (p) => map!.project(p));
    if (!found) return (selected = null);
    select(found.feature);
    collapsed = false;
  }

  function select(feature: PieceFeature) {
    const p = feature.properties;
    selected = { way: p.way, index: p.index, street: p.street };
    targetArea = p.area_id ? String(p.area_id) : "";
    const id = (v: unknown) => (v === null || v === undefined || v === "null" ? "" : String(v));
    leftArea = id(p.left_area_id);
    rightArea = id(p.right_area_id);
    markingChoice = p.marking ?? "";
  }

  const sameWay = $derived(
    selected
      ? (detail?.pieces.features ?? [])
          .filter((f) => f.properties.way === selected!.way)
          .sort((a, b) => a.properties.index - b.properties.index)
      : [],
  );
  const position = $derived(sameWay.findIndex((f) => f.properties.index === selected?.index));

  function step(delta: number) {
    const next = sameWay[position + delta];
    if (!next) return;
    select(next);
    const [first, last] = [next.geometry.coordinates[0], next.geometry.coordinates.at(-1)!];
    const centre: [number, number] = [(first[0] + last[0]) / 2, (first[1] + last[1]) / 2];
    if (!map!.getBounds().contains(centre)) map!.easeTo({ center: centre, duration: 300 });
  }

  function zoomToSelection() {
    const features = scope === "street" ? sameWay : selectedFeature ? [selectedFeature] : [];
    const points = features.flatMap((f) => f.geometry.coordinates);
    if (points.length === 0) return;
    const lons = points.map((p) => p[0]);
    const lats = points.map((p) => p[1]);
    map!.fitBounds(
      [
        [Math.min(...lons), Math.min(...lats)],
        [Math.max(...lons), Math.max(...lats)],
      ],
      { padding: 80, maxZoom: 19, duration: 400 },
    );
  }

  async function saveHalves() {
    if (!selected) return;
    const res = await api("PUT", `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/halves`, {
      left: leftArea ? Number(leftArea) : null,
      right: rightArea ? Number(rightArea) : null,
    });
    if (!res.ok) return say("Die Strassenseiten konnten nicht zugewiesen werden. Versuche es noch einmal.", true);
    say("Strassenseiten zugewiesen");
    await load();
  }

  async function saveMarking(wholeStreet: boolean) {
    if (!selected) return;
    const path = wholeStreet
      ? `/layouts/${layoutId}/streets/${selected.way}/marking`
      : `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/marking`;
    const res = await api("PUT", path, { marking: markingChoice || null });
    if (!res.ok) return say("Der Ausschluss konnte nicht gespeichert werden. Versuche es noch einmal.", true);
    say(markingChoice ? "Ausgeschlossen" : "Ausschluss aufgehoben");
    await load();
  }

  async function saveArea(event: Event) {
    event.preventDefault();
    if (draft.length < 3) return say("Setze mindestens drei Punkte auf die Karte, bevor du das Gebiet speicherst.", true);
    const res = await api("POST", `/layouts/${layoutId}/areas`, { name: areaName, polygon: draft });
    if (!res.ok) return say("Das Gebiet konnte nicht gespeichert werden. Gib einen Namen ein und versuche es noch einmal.", true);
    const area: Area = await res.json();
    say(`Gebiet «${area.name}» gespeichert: ${area.piece_count} Stücke. Tippe ein Stück an der Grenze an, um es einem anderen Gebiet zuzuweisen.`);
    draft = [];
    areaName = "";
    drawing = false;
    await load();
  }

  function startDrawing() {
    drawing = true;
    selected = null;
    areaName = `Gebiet ${(detail?.areas.length ?? 0) + 1}`;
  }

  async function deleteArea(area: Area) {
    deleting = null;
    const res = await api("DELETE", `/layouts/${layoutId}/areas/${area.id}`);
    if (!res.ok) return say("Das Gebiet konnte nicht gelöscht werden. Versuche es noch einmal.", true);
    say(`Gebiet «${area.name}» gelöscht`);
    await load();
  }

  async function assign(areaId: number | null) {
    if (!selected) return;
    const street = scope === "street";
    const res = await api(
      "PUT",
      street
        ? `/layouts/${layoutId}/streets/${selected.way}/area`
        : `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/area`,
      { area_id: areaId },
    );
    if (!res.ok) return say("Das Stück konnte nicht zugewiesen werden. Versuche es noch einmal.", true);
    say(street ? `Ganze Strasse zugewiesen (${sameWay.length} Stücke)` : "Stück zugewiesen");
    await load();
  }

  function onMap(m: maplibregl.Map) {
    map = m;
    const empty = { type: "FeatureCollection", features: [] } as never;
    for (const id of ["layout-areas", "layout-pieces", "layout-draft"]) {
      m.addSource(id, { type: "geojson", data: empty });
    }
    const width = (a: number, b: number) => ["interpolate", ["linear"], ["zoom"], 12, a, 18, b] as never;
    m.addLayer({ id: "layout-area-fill", type: "fill", source: "layout-areas", paint: { "fill-color": ["get", "color"], "fill-opacity": 0.15 } });
    m.addLayer({ id: "layout-area-line", type: "line", source: "layout-areas", paint: { "line-color": ["get", "color"], "line-width": 2.5 } });
    // The selected street: a pale halo along all its pieces. The selected piece: a wide orange halo
    // under the piece and a dark core line over it, so it stands out on any area color.
    m.addLayer({
      id: "layout-selected-street",
      type: "line",
      source: "layout-pieces",
      filter: ["==", ["get", "way"], -1],
      paint: { "line-color": "#ffd54f", "line-width": width(12, 24), "line-opacity": 0.6 },
    });
    m.addLayer({
      id: "layout-selected",
      type: "line",
      source: "layout-pieces",
      filter: ["==", ["get", "way"], -1],
      paint: { "line-color": "#ff6d00", "line-width": width(16, 34), "line-opacity": 0.9 },
    });
    m.addLayer({
      id: "layout-pieces",
      type: "line",
      source: "layout-pieces",
      paint: { "line-color": ["get", "color"], "line-width": width(4, 10) },
    });
    // Halves of border pieces: one offset line per street side, in the color of its area.
    for (const [side, offset] of [["left", -4], ["right", 4]] as const) {
      m.addLayer({
        id: `layout-half-${side}`,
        type: "line",
        source: "layout-pieces",
        filter: ["any", ["!=", ["get", "left_area_id"], null], ["!=", ["get", "right_area_id"], null]],
        paint: { "line-color": ["get", `${side}_color`], "line-width": width(2, 6), "line-offset": offset },
      });
    }
    // Excluded (marked) pieces look different: dashed and dark over the area color.
    m.addLayer({
      id: "layout-excluded",
      type: "line",
      source: "layout-pieces",
      filter: ["!=", ["get", "marking"], null],
      paint: { "line-color": "#d1521b", "line-width": width(3, 9), "line-dasharray": [1, 1] },
    });
    m.addLayer({
      id: "layout-selected-core",
      type: "line",
      source: "layout-pieces",
      filter: ["==", ["get", "way"], -1],
      paint: { "line-color": "#14213a", "line-width": width(2, 4) },
    });
    // Arrows along the selected piece: its direction, which says what "links" and "rechts" mean.
    const arrow = document.createElement("canvas");
    arrow.width = arrow.height = 24;
    const g = arrow.getContext("2d")!;
    g.fillStyle = "#ffffff";
    g.strokeStyle = "#14213a";
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(4, 3);
    g.lineTo(21, 12);
    g.lineTo(4, 21);
    g.closePath();
    g.fill();
    g.stroke();
    m.addImage("direction-arrow", g.getImageData(0, 0, 24, 24));
    m.addLayer({
      id: "layout-selected-direction",
      type: "symbol",
      source: "layout-pieces",
      filter: ["==", ["get", "way"], -1],
      layout: { "symbol-placement": "line", "symbol-spacing": 40, "icon-image": "direction-arrow", "icon-allow-overlap": true, "icon-size": 0.9 },
    });
    m.addLayer({ id: "layout-draft-fill", type: "fill", source: "layout-draft", filter: ["==", ["geometry-type"], "Polygon"], paint: { "fill-color": ["get", "color"], "fill-opacity": 0.3 } });
    m.addLayer({ id: "layout-draft-line", type: "line", source: "layout-draft", filter: ["==", ["geometry-type"], "LineString"], paint: { "line-color": "#14213a", "line-dasharray": [2, 1.5], "line-width": 3 } });
    // Large vertex handles (radius 11 = 22 px wide), the last one in orange: "Letzten Punkt entfernen" removes it.
    m.addLayer({
      id: "layout-draft-points",
      type: "circle",
      source: "layout-draft",
      filter: ["==", ["geometry-type"], "Point"],
      paint: {
        "circle-radius": 11,
        "circle-color": ["case", ["==", ["get", "last"], true], "#ff9800", "#ffffff"],
        "circle-stroke-color": "#14213a",
        "circle-stroke-width": 3,
      },
    });
    m.on("click", onMapClick);
    mapReady = true;
  }

  onMount(() => {
    void load();
    return () => clearTimeout(messageTimer);
  });
</script>

<section class="editor" class:collapsed data-testid="layout-editor">
  <header class="editor-head">
    {#if onclose}
      <p class="embedded-title"><strong>{municipalityName}</strong>: {detail?.name ?? "Gebietsaufteilung"}</p>
    {:else}
      <Breadcrumb
        items={[
          { label: "Gemeinden", href: paths.home },
          { label: municipalityName, href: paths.municipality(municipalityId) },
          { label: detail?.name ?? "Gebietsaufteilung" },
        ]}
      />
    {/if}
    <div class="row">
      <span class="chip" class:hide-narrow={onclose}>Strassendaten-Version {detail?.version.number ?? ""}</span>
      <button type="button" class="btn" data-testid="close-editor" onclick={() => (onclose ? onclose() : go(paths.municipality(municipalityId)))}>Schliessen</button>
    </div>
  </header>

  <div class="editor-body">
    <div class="mapcell">
      <MapFrame
        onmap={onMap}
        canvasProps={{
          "data-testid": "editor-map",
          "data-ready": mapReady && detail !== null,
          "data-draft": draft.length,
          "data-assigned": detail?.pieces.features.filter((f) => f.properties.area_id !== null || hasHalves(f.properties)).length ?? 0,
          "data-excluded": detail?.pieces.features.filter((f) => f.properties.marking !== null).length ?? 0,
        }}
      />
      <ul class="legend plain" data-testid="editor-legend" aria-label="Legende">
        <li><i class="swatch" style="background: {NO_AREA_COLOR}"></i>ohne Gebiet</li>
        <li><i class="swatch dashed"></i>ausgeschlossen</li>
        <li><i class="swatch sel"></i>ausgewähltes Stück</li>
        <li>▶ Richtung des Stücks (links/rechts)</li>
      </ul>
    </div>

    <aside class="panel" aria-label="Werkzeuge">
      <button type="button" class="btn ghost handle" aria-expanded={!collapsed} onclick={() => (collapsed = !collapsed)}>
        <span aria-hidden="true">{collapsed ? "▲" : "▼"}</span>
        {collapsed ? "Werkzeuge einblenden" : "Werkzeuge ausblenden"}
      </button>

      <p class="msg" class:error={messageIsError} role="status" aria-live="polite" data-testid="editor-message" hidden={!message}>
        <span>{message}</span>
        <button type="button" class="btn ghost" aria-label="Meldung ausblenden" onclick={() => (message = "")}>×</button>
      </p>

      <div class="panel-scroll stack">
        {#if !drawing}
          <button type="button" class="btn primary big" onclick={startDrawing}>Gebiet zeichnen</button>
        {:else}
          <form class="card stack tight" onsubmit={saveArea}>
            <h3>Neues Gebiet zeichnen</h3>
            <p class="hint">Tippe auf die Karte, um die Ecken zu setzen. Du brauchst mindestens drei.</p>
            <p>
              <strong data-testid="draft-points">{draft.length} {draft.length === 1 ? "Punkt" : "Punkte"}</strong>
            </p>
            <label class="field">
              <span>Name</span>
              <input bind:value={areaName} data-testid="area-name" required />
            </label>
            <div class="row">
              <button type="submit" class="btn primary">Gebiet speichern</button>
              <button type="button" class="btn" disabled={draft.length === 0} onclick={() => (draft = draft.slice(0, -1))}>Letzten Punkt entfernen</button>
            </div>
            <button type="button" class="btn ghost" onclick={() => { drawing = false; draft = []; }}>Verwerfen</button>
          </form>
        {/if}

        {#if selected && !drawing}
          <section class="card stack tight" aria-label="Ausgewähltes Stück">
            <div class="spread" style="flex-wrap: nowrap">
              <h3 data-testid="selected-piece">Stück {selected.street ?? "(ohne Name)"} #{selected.index}</h3>
              <button type="button" class="btn ghost" onclick={() => (selected = null)} aria-label="Auswahl aufheben">Aufheben</button>
            </div>
            <p class="muted small" data-testid="piece-info">
              Stück {position + 1} von {sameWay.length} dieser Strasse{selectedFeature?.properties.length_m ? `, ${Math.round(selectedFeature.properties.length_m)} m` : ""}
            </p>
            <div class="row">
              <button type="button" class="btn" data-testid="prev-piece" disabled={position <= 0} onclick={() => step(-1)}>‹ vorheriges Stück</button>
              <button type="button" class="btn" data-testid="next-piece" disabled={position >= sameWay.length - 1} onclick={() => step(1)}>nächstes Stück ›</button>
              <button type="button" class="btn" onclick={zoomToSelection}>Zur Auswahl zoomen</button>
            </div>
            <button type="button" class="btn" class:primary={scope === "street"} aria-pressed={scope === "street"} data-testid="whole-street" onclick={() => (scope = scope === "street" ? "piece" : "street")}>
              Ganze Strasse wählen ({sameWay.length} Stücke)
            </button>
            <p class="hint">{scope === "street" ? "Zuweisen und Ausschliessen gelten für die ganze Strasse." : "Zuweisen und Ausschliessen gelten nur für dieses Stück."}</p>

            <div class="stack tight">
              <strong>Grenzstück einem Gebiet zuweisen</strong>
              <div class="row">
                <select bind:value={targetArea} data-testid="target-area" aria-label="Gebiet" style="flex: 1">
                  <option value="">kein Gebiet</option>
                  {#each detail?.areas ?? [] as area (area.id)}
                    <option value={String(area.id)}>{area.name}</option>
                  {/each}
                </select>
                <button type="button" class="btn" onclick={() => assign(targetArea ? Number(targetArea) : null)}>Stück zuweisen</button>
              </div>
            </div>

            <div class="stack tight" data-testid="halves">
              <strong>Strassenseiten (Grenzstrasse)</strong>
              <span class="hint">Links und rechts in Pfeilrichtung (▶ auf der Karte) gesehen.</span>
              <div class="form-row halves-row">
                <label class="field">
                  <span>links</span>
                  <select bind:value={leftArea} data-testid="left-area">
                    <option value="">kein Gebiet</option>
                    {#each detail?.areas ?? [] as area (area.id)}
                      <option value={String(area.id)}>{area.name}</option>
                    {/each}
                  </select>
                </label>
                <label class="field">
                  <span>rechts</span>
                  <select bind:value={rightArea} data-testid="right-area">
                    <option value="">kein Gebiet</option>
                    {#each detail?.areas ?? [] as area (area.id)}
                      <option value={String(area.id)}>{area.name}</option>
                    {/each}
                  </select>
                </label>
              </div>
              <button type="button" class="btn" onclick={saveHalves}>Strassenseiten zuweisen</button>
            </div>

            <div class="stack tight" data-testid="marking">
              <div class="spread">
                <strong>Ausschluss (Markierung)</strong>
                {#if selectedFeature?.properties.marking}<span class="chip" data-testid="piece-excluded">ausgeschlossen</span>{/if}
              </div>
              <select bind:value={markingChoice} data-testid="marking-choice" aria-label="Grund für den Ausschluss">
                <option value="">kein Ausschluss</option>
                {#each MARKINGS as m (m.id)}
                  <option value={m.id}>{m.label}</option>
                {/each}
              </select>
              <button type="button" class="btn" data-testid="save-marking" onclick={() => saveMarking(scope === "street")}>
                {markingChoice ? (scope === "street" ? "Ganze Strasse ausschliessen" : "Stück ausschliessen") : "Ausschluss aufheben"}
              </button>
            </div>
          </section>
        {:else if !drawing}
          <p class="hint">Tippe ein Stück auf der Karte an, um es einem Gebiet zuzuweisen, Strassenseiten zu teilen oder es auszuschliessen.</p>
        {/if}

        {#if renaming}
          <form class="card stack tight" onsubmit={renameArea}>
            <label class="field">
              <span>Neuer Name für «{renaming.name}»</span>
              <input bind:value={renameTo} data-testid="area-rename-input" required />
            </label>
            <div class="row">
              <button type="submit" class="btn primary">Speichern</button>
              <button type="button" class="btn" onclick={() => (renaming = null)}>Abbrechen</button>
            </div>
          </form>
        {/if}

        <section>
          <h3 style="margin-bottom: 8px">Gebiete</h3>
          {#if (detail?.areas.length ?? 0) === 0}
            <p class="empty">Noch kein Gebiet. Zeichne das erste auf die Karte.</p>
          {/if}
          <ul class="plain list" data-testid="areas">
            {#each detail?.areas ?? [] as area, i (area.id)}
              <li data-testid="area">
                <div class="spread" style="flex-wrap: nowrap">
                  <div style="min-width: 0">
                    <i class="swatch" style="background: {areaColor(i)}"></i><strong>{area.name}</strong>
                    <p class="muted small">
                      <span data-testid="area-pieces">{area.piece_count} Stücke</span>,
                      <span data-testid="area-length">{metres(progress.find((p) => p.area_id === area.id)?.total_m ?? 0)}</span>
                    </p>
                  </div>
                  <div class="row" style="flex-wrap: nowrap">
                    <button type="button" class="btn" aria-label="Gebiet «{area.name}» umbenennen" onclick={() => { renaming = area; renameTo = area.name; }}>Umbenennen</button>
                    <button type="button" class="btn danger" aria-label="Gebiet «{area.name}» löschen" onclick={() => (deleting = area)}>Löschen</button>
                  </div>
                </div>
              </li>
            {/each}
          </ul>
        </section>
      </div>
    </aside>
  </div>
</section>

<ConfirmDialog
  open={deleting !== null}
  title={`Gebiet «${deleting?.name ?? ""}» löschen?`}
  text="Die Stücke und Strassenseiten, die diesem Gebiet zugeteilt sind, werden frei. Bestehende Sammlungen bleiben unverändert."
  confirmLabel="Gebiet löschen"
  danger
  onconfirm={() => deleting && deleteArea(deleting)}
  oncancel={() => (deleting = null)}
/>

<style>
  .editor {
    display: flex;
    flex-direction: column;
    height: var(--editor-height, calc(100dvh - var(--topbar)));
    min-height: 0;
  }
  .editor-head .row {
    flex-wrap: nowrap;
  }
  @media (max-width: 599px) {
    .hide-narrow {
      display: none;
    }
    .editor .editor-head {
      flex-wrap: nowrap;
      padding: 0 8px 0 12px;
    }
  }
  .embedded-title {
    margin: 0;
    padding: 8px 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .editor-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 16px;
    padding: 0 16px;
    background: #fff;
    border-bottom: 1px solid var(--line);
  }
  .editor-body {
    flex: 1 1 auto;
    min-height: 0;
    display: grid;
    gap: 12px;
    padding: 12px;
    grid-template-columns: minmax(0, 1fr) 24rem;
  }
  .mapcell {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .mapcell :global(.mapframe) {
    flex: 1;
  }
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: #fff;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .panel-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 16px;
  }
  .handle {
    display: none;
  }
  .msg {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin: 8px 12px 0;
    padding: 6px 6px 6px 12px;
    border-radius: 8px;
    background: #e8f5e9;
    border: 1px solid #a5d6a7;
  }
  .msg[hidden] {
    display: none;
  }
  .msg.error {
    background: var(--danger-tint);
    color: var(--danger);
    border-color: var(--danger);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    margin-top: 8px;
    font-size: 0.9rem;
  }
  .legend :global(.swatch.dashed) {
    background: repeating-linear-gradient(90deg, #d1521b 0 4px, transparent 4px 8px);
  }
  .legend :global(.swatch.sel) {
    background: #ff6d00;
    outline: 2px solid #14213a;
  }
  .check {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    font-size: 0.95rem;
  }
  :global(.area-label) {
    padding: 2px 8px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.92);
    border: 2px solid #14213a;
    font-weight: 700;
    font-size: 0.85rem;
    pointer-events: none;
    white-space: nowrap;
  }
  .big {
    min-height: 52px;
    font-size: 1.05rem;
  }
  .tight {
    gap: 10px;
  }
  .halves-row :global(.field) {
    flex: 1 1 8rem;
  }
  .card.tight {
    padding: 14px;
    background: #f8fafc;
  }
  @media (max-width: 899px) {
    .editor-body {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(14rem, 1fr) minmax(0, 1fr);
    }
    .handle {
      display: inline-flex;
      justify-content: flex-start;
      border-bottom: 1px solid var(--line);
      border-radius: var(--radius) var(--radius) 0 0;
    }
    .collapsed .editor-body {
      grid-template-rows: minmax(0, 1fr) auto;
    }
    .collapsed .panel-scroll {
      display: none;
    }
  }
</style>
