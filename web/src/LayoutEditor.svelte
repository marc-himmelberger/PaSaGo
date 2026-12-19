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
  import {
    loadEditorDomain,
    type BorderPlan,
    type BorderVertex,
    type EditorDomain,
    type PreviewHalves,
    type StreetMember,
  } from "./editorDomain";

  /** Pieces within this many pixels of a tap are candidates; the nearest one is selected. */
  const HIT_PX = 10;
  /** A border point within this many pixels of a street snaps to it (see `domain::border_route`). */
  const SNAP_PX = 24;

  type Area = { id: number; name: string; polygon: [number, number][]; piece_count: number; border?: BorderVertex[] | null };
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
  /** The points of the border being drawn: snapped to a street or free. */
  let draft = $state<BorderVertex[]>([]);
  /** Draw free points even where a street is near. */
  let forceFree = $state(false);
  let editorDomain = $state<EditorDomain | null>(null);
  let graph = $state<ReturnType<EditorDomain["graph"]> | null>(null);
  /** Where the next point would snap to (hover), shown as a ring on the street. */
  let hover = $state<{ lon: number; lat: number } | null>(null);
  let areaName = $state("");
  let selected = $state<{ way: number; index: number; street: string | null } | null>(null);
  /** Whether assigning and excluding act on the selected piece or on the whole street. */
  let scope = $state<"piece" | "street">("piece");
  /** All picked pieces: the clicked one, plus those added with Ctrl and Shift (the first is the anchor for Shift). */
  let picks = $state<{ way: number; index: number }[]>([]);
  let zoom = $state(0);
  /** The saved area whose border is being redrawn (replaced on save). */
  let editing = $state<Area | null>(null);
  let renaming = $state<Area | null>(null);
  let renameTo = $state("");
  let targetArea = $state("");
  let leftArea = $state("");
  let rightArea = $state("");
  let markingChoice = $state("");
  let progress = $state<AreaProgress[]>([]);
  let deleting = $state<Area | null>(null);

  /** The pieces of the selected street (the connected pieces with its name, across its ways). */
  const street = $derived.by<StreetMember[]>(() => {
    if (!selected || !editorDomain || !detail) return [];
    return editorDomain.streetOf(
      JSON.stringify(detail.pieces.features.map((f) => ({ way: f.properties.way, index: f.properties.index, street: f.properties.street, geometry: f.geometry.coordinates }))),
      selected.way,
      selected.index,
    );
  });
  const keyOf = (m: { way: number; index: number }) => `${m.way}/${m.index}`;
  /** What is painted orange: the whole street when it is chosen, else the picked pieces. */
  const highlightKeys = $derived(scope === "street" && selected ? street.map(keyOf) : picks.map(keyOf));
  const streetWays = $derived([...new Set(street.map((m) => m.way))]);

  const plan = $derived.by<BorderPlan | null>(() => {
    if (!graph || draft.length < 2) return null;
    return graph.plan(draft, false);
  });
  const closedPlan = $derived.by<BorderPlan | null>(() => {
    if (!graph || draft.length < 3) return null;
    return graph.plan(draft, true);
  });
  /** The halves the border would give its border pieces, decided by the domain crate. */
  const preview = $derived.by<PreviewHalves[]>(() => {
    if (!graph || !detail || draft.length < 3) return [];
    const assignments = detail.pieces.features.map((f) => ({
      area_id: f.properties.area_id,
      left_area_id: f.properties.left_area_id,
      right_area_id: f.properties.right_area_id,
    }));
    const areas = detail.areas.map((a) => ({ id: a.id, polygon: a.polygon }));
    return graph.preview(draft, JSON.stringify(assignments), JSON.stringify(areas));
  });
  /** Border pieces by street name, and what the other side of them is. */
  const previewSummary = $derived.by(() => {
    const features = detail?.pieces.features ?? [];
    const streets = new Map<string, number>();
    const others = new Map<number | null, number>();
    for (const h of preview) {
      const name = features[h.piece]?.properties.street ?? "ohne Name";
      streets.set(name, (streets.get(name) ?? 0) + 1);
      const other = h.left === 0 ? h.right : h.left;
      others.set(other, (others.get(other) ?? 0) + 1);
    }
    return {
      streets: [...streets].map(([name, n]) => `${name} (${n})`),
      others: [...others].map(([id, n]) => ({ name: detail?.areas.find((a) => a.id === id)?.name ?? "kein Gebiet", n })),
    };
  });
  const snappedCount = $derived(draft.filter((v) => v.snapped).length);

  const selectedFeature = $derived(
    selected
      ? detail?.pieces.features.find((f) => f.properties.way === selected!.way && f.properties.index === selected!.index)
      : undefined,
  );
  const hasHalves = (p: PieceFeature["properties"]) => p.left_area_id !== null || p.right_area_id !== null;

  /** Area 0 is the area being drawn. */
  const colorOfPreview = (areaId: number | null, next: string) => (areaId === 0 ? next : colorOf(areaId));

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
    if (!graph && detail) {
      // The street network does not change while the layout is edited: build it once.
      editorDomain ??= await loadEditorDomain();
      graph = editorDomain.graph(JSON.stringify(detail.pieces.features.map((f) => ({ geometry: f.geometry.coordinates }))));
    }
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
    const point = (c: [number, number]) => ({ type: "Point" as const, coordinates: c });
    const draftData = {
      type: "FeatureCollection",
      features: [
        // Filled once there are three points: shows what the area will be.
        ...(closedPlan
          ? [{ type: "Feature", properties: { color: next }, geometry: { type: "Polygon", coordinates: [[...closedPlan.ring, closedPlan.ring[0]]] } }]
          : []),
        // The closing line (last point back to the first) is only a hint until the area is saved.
        ...(closedPlan && plan && closedPlan.segments.length > plan.segments.length
          ? closedPlan.segments.slice(plan.segments.length).map((s) => ({
              type: "Feature",
              properties: { kind: "closing" },
              geometry: { type: "LineString", coordinates: s.coords },
            }))
          : []),
        ...(plan?.segments ?? []).map((s) => ({
          type: "Feature",
          properties: { kind: s.kind },
          geometry: { type: "LineString", coordinates: s.coords },
        })),
        ...draft.map((p, i) => ({
          type: "Feature",
          properties: { last: i === draft.length - 1, snapped: p.snapped, index: i },
          geometry: point([p.lon, p.lat]),
        })),
      ],
    };
    // Which side of each border piece the new area gets, and the other side.
    const sideLines = preview.flatMap((h) => {
      const f = detail!.pieces.features[h.piece];
      if (!f) return [];
      return (["left", "right"] as const).map((side) => ({
        type: "Feature",
        properties: { side, color: side === "left" ? colorOfPreview(h.left, next) : colorOfPreview(h.right, next) },
        geometry: f.geometry,
      }));
    });
    const hoverData = {
      type: "FeatureCollection",
      features: hover && drawing && !forceFree ? [{ type: "Feature", properties: {}, geometry: point([hover.lon, hover.lat]) }] : [],
    };
    const routePieces = new Set((plan?.segments ?? []).flatMap((s) => s.pieces.map((p) => p.piece)));
    const routeData = {
      type: "FeatureCollection",
      features: [...routePieces].map((i) => detail!.pieces.features[i]).filter(Boolean),
    };
    (map.getSource("layout-border-sides") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: sideLines } as never);
    (map.getSource("layout-border-route") as maplibregl.GeoJSONSource).setData(routeData as never);
    (map.getSource("layout-hover") as maplibregl.GeoJSONSource).setData(hoverData as never);
    (map.getSource("layout-pieces") as maplibregl.GeoJSONSource).setData(pieces as never);
    (map.getSource("layout-areas") as maplibregl.GeoJSONSource).setData(areas as never);
    (map.getSource("layout-draft") as maplibregl.GeoJSONSource).setData(draftData as never);
    const none = ["==", ["get", "way"], -1] as never;
    const isPiece = selected
      ? ([
          "in",
          ["concat", ["to-string", ["get", "way"]], "/", ["to-string", ["get", "index"]]],
          ["literal", highlightKeys],
        ] as never)
      : none;
    map.setFilter("layout-selected", isPiece);
    map.setFilter("layout-selected-core", isPiece);
    map.setFilter("layout-selected-direction", isPiece);
    map.setFilter(
      "layout-selected-street",
      selected ? (["in", ["get", "way"], ["literal", streetWays.length ? streetWays : [selected.way]]] as never) : none,
    );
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
    void [detail, draft, selected, picks, scope, mapReady, plan, closedPlan, preview, hover, forceFree, drawing, streetWays];
    render();
  });

  $effect(() => {
    const [isReady, isDrawing] = [mapReady, drawing];
    if (map && isReady) map.getCanvas().style.cursor = isDrawing ? "crosshair" : "";
  });

  /** The street node a border point at this position snaps to, `null` where it stays free. */
  function snapAt(at: { lng: number; lat: number }) {
    if (forceFree || !graph || !map) return null;
    // Metres per pixel of the 512 px tiles at this latitude and zoom: 24 px of reach, on any screen.
    const metresPerPx = (78271.517 * Math.cos((at.lat * Math.PI) / 180)) / 2 ** map.getZoom();
    return graph.snap(at.lng, at.lat, SNAP_PX * metresPerPx);
  }

  function onMapMove(event: maplibregl.MapMouseEvent) {
    if (!drawing) return;
    const snap = snapAt(event.lngLat);
    hover = snap ? { lon: snap.lon, lat: snap.lat } : null;
  }

  function addPoint(at: { lng: number; lat: number }) {
    const snap = snapAt(at);
    const vertex: BorderVertex = snap ? { lon: snap.lon, lat: snap.lat, snapped: true } : { lon: at.lng, lat: at.lat, snapped: false };
    const last = draft.at(-1);
    if (last && last.lon === vertex.lon && last.lat === vertex.lat) return;
    draft = [...draft, vertex];
  }

  // Moving a point already set: press on it, drag, release. The point snaps (or stays free) like a new one.
  let moving: number | null = null;
  let movedAt = 0;

  function pointAt(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent): number | null {
    if (!drawing || !map) return null;
    const { x, y } = event.point;
    const hit = map.queryRenderedFeatures(
      [
        [x - 14, y - 14],
        [x + 14, y + 14],
      ],
      { layers: ["layout-draft-points"] },
    );
    if (hit.length === 0) return null;
    // Several points under the finger: the one nearest to it.
    let best: { index: number; d: number } | null = null;
    for (const f of hit) {
      const i = Number(f.properties?.index);
      const v = draft[i];
      if (!v) continue;
      const at = map.project([v.lon, v.lat]);
      const d = Math.hypot(at.x - x, at.y - y);
      if (!best || d < best.d) best = { index: i, d };
    }
    return best?.index ?? null;
  }

  function moveStart(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if ("touches" in event.originalEvent && event.originalEvent.touches.length > 1) return;
    const index = pointAt(event);
    if (index === null) return;
    moving = index;
    map!.dragPan.disable();
    hover = null;
  }

  function moveOn(event: maplibregl.MapMouseEvent | maplibregl.MapTouchEvent) {
    if (moving === null) return;
    const snap = snapAt(event.lngLat);
    const vertex: BorderVertex = snap ? { lon: snap.lon, lat: snap.lat, snapped: true } : { lon: event.lngLat.lng, lat: event.lngLat.lat, snapped: false };
    draft = draft.map((v, i) => (i === moving ? vertex : v));
    movedAt = Date.now();
  }

  function moveEnd() {
    if (moving === null) return;
    moving = null;
    movedAt = Date.now();
    map?.dragPan.enable();
  }

  function onMapClick(event: maplibregl.MapMouseEvent) {
    // The click that ends a point move is not a new point.
    if (Date.now() - movedAt < 400) return;
    if (drawing) {
      addPoint(event.lngLat);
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
    if (!found) {
      selected = null;
      picks = [];
      return;
    }
    const oe = event.originalEvent as MouseEvent;
    const here = { way: found.feature.properties.way, index: found.feature.properties.index };
    if ((oe.ctrlKey || oe.metaKey) && selected) {
      // Ctrl: add the piece (or take it out again), wherever it is.
      const has = picks.some((m) => keyOf(m) === keyOf(here));
      picks = has ? picks.filter((m) => keyOf(m) !== keyOf(here)) : [...picks, here];
      scope = "piece";
    } else if (oe.shiftKey && selected && graph && detail) {
      // Shift: everything between the first piece and this one, routed like the border points.
      const route = routeBetween(picks[0] ?? selected, here);
      picks = [...new Map([picks[0] ?? selected, ...route, here].map((m) => [keyOf(m), m])).values()];
      scope = "piece";
    } else {
      select(found.feature);
      scope = "piece";
    }
    collapsed = false;
  }

  /** The pieces on the shortest way along the streets from one piece to another. */
  function routeBetween(a: { way: number; index: number }, b: { way: number; index: number }) {
    const features = detail!.pieces.features;
    const fa = features.find((f) => f.properties.way === a.way && f.properties.index === a.index);
    const fb = features.find((f) => f.properties.way === b.way && f.properties.index === b.index);
    if (!fa || !fb) return [];
    const ends = (f: PieceFeature) => [f.geometry.coordinates[0], f.geometry.coordinates.at(-1)!] as [number, number][];
    const mid = (f: PieceFeature) => {
      const [x, y] = ends(f);
      return [(x[0] + y[0]) / 2, (x[1] + y[1]) / 2];
    };
    const d = (p: number[], q: number[]) => Math.hypot(p[0] - q[0], p[1] - q[1]);
    const from = ends(fa).sort((x, y) => d(x, mid(fb)) - d(y, mid(fb)))[0];
    const to = ends(fb).sort((x, y) => d(x, mid(fa)) - d(y, mid(fa)))[0];
    const route = graph!.plan(
      [
        { lon: from[0], lat: from[1], snapped: true },
        { lon: to[0], lat: to[1], snapped: true },
      ],
      false,
    );
    return route.segments.flatMap((sg) => sg.pieces.map((q) => features[q.piece]?.properties)).filter(Boolean).map((q) => ({ way: q!.way, index: q!.index }));
  }

  function onMapDoubleClick(event: maplibregl.MapMouseEvent) {
    if (drawing || !selected) return;
    event.preventDefault();
    scope = "street";
  }

  function select(feature: PieceFeature) {
    const p = feature.properties;
    selected = { way: p.way, index: p.index, street: p.street };
    picks = [{ way: p.way, index: p.index }];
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
  const streetFeatures = $derived(
    (detail?.pieces.features ?? []).filter((f) => street.some((m) => m.way === f.properties.way && m.index === f.properties.index)),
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
    const features =
      scope === "street"
        ? streetFeatures
        : (detail?.pieces.features ?? []).filter((f) => picks.some((m) => m.way === f.properties.way && m.index === f.properties.index));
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
    const whole = scope === "street";
    // For a whole street the sides are seen in the direction of the selected piece; the server
    // gives every other piece of the street the same physical side (domain::street).
    const path = whole
      ? `/layouts/${layoutId}/streets/${selected.way}/${selected.index}/halves`
      : `/layouts/${layoutId}/pieces/${selected.way}/${selected.index}/halves`;
    const res = await api("PUT", path, {
      left: leftArea ? Number(leftArea) : null,
      right: rightArea ? Number(rightArea) : null,
    });
    if (!res.ok) return say("Die Strassenseiten konnten nicht zugewiesen werden. Versuche es noch einmal.", true);
    say(whole ? `Strassenseiten der ganzen Strasse zugewiesen (${street.length} Stücke)` : "Strassenseiten zugewiesen");
    await load();
  }

  async function saveMarking(wholeStreet: boolean) {
    if (!selected) return;
    const targets = wholeStreet ? [selected] : picks.length ? picks : [selected];
    for (const t of targets) {
      const path = wholeStreet
        ? `/layouts/${layoutId}/streets/${t.way}/marking`
        : `/layouts/${layoutId}/pieces/${t.way}/${t.index}/marking`;
      const res = await api("PUT", path, { marking: markingChoice || null });
      if (!res.ok) return say("Der Ausschluss konnte nicht gespeichert werden. Versuche es noch einmal.", true);
    }
    say(markingChoice ? "Ausgeschlossen" : "Ausschluss aufgehoben");
    await load();
  }

  async function saveArea(event: Event) {
    event.preventDefault();
    if (draft.length < 3) return say("Setze mindestens drei Punkte auf die Karte, bevor du das Gebiet speicherst.", true);
    const borderPieces = preview.length;
    // Redrawing replaces the saved area: it goes first, so its pieces and halves are free for the
    // new border; if the new border cannot be saved the old one is put back.
    const old = editing;
    if (old && !(await api("DELETE", `/layouts/${layoutId}/areas/${old.id}`)).ok) {
      return say("Das alte Gebiet konnte nicht ersetzt werden. Versuche es noch einmal.", true);
    }
    const res = await api("POST", `/layouts/${layoutId}/areas`, { name: areaName, border: draft });
    if (!res.ok) {
      if (old) await api("POST", `/layouts/${layoutId}/areas`, old.border ? { name: old.name, border: old.border } : { name: old.name, polygon: old.polygon });
      editing = null;
      drawing = false;
      draft = [];
      await load();
      return say("Das Gebiet konnte nicht gespeichert werden; das bisherige Gebiet ist wiederhergestellt.", true);
    }
    editing = null;
    const area: Area = await res.json();
    say(
      `Gebiet «${area.name}» gespeichert: ${area.piece_count} Stücke${borderPieces ? `, ${borderPieces} Grenzstücke mit Strassenseiten` : ""}. Tippe ein Stück an der Grenze an, um es einem anderen Gebiet zuzuweisen.`,
    );
    draft = [];
    areaName = "";
    drawing = false;
    await load();
  }

  function editBorder(area: Area) {
    // An area saved as a plain polygon is opened with its corners as free points.
    const ring = area.polygon.length > 1 && area.polygon[0].join() === area.polygon[area.polygon.length - 1].join() ? area.polygon.slice(0, -1) : area.polygon;
    const points: BorderVertex[] = area.border && area.border.length >= 3 ? area.border : ring.map(([lon, lat]) => ({ lon, lat, snapped: false }));
    if (points.length < 3) return say("Dieses Gebiet hat zu wenige Punkte zum Bearbeiten.", true);
    drawing = true;
    editing = area;
    selected = null;
    forceFree = false;
    draft = points.map((v) => ({ ...v }));
    areaName = area.name;
    collapsed = false;
  }

  function startDrawing() {
    editing = null;
    drawing = true;
    selected = null;
    forceFree = false;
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
    const wholeStreet = scope === "street";
    const targets = wholeStreet ? [selected] : picks.length ? picks : [selected];
    for (const t of targets) {
      const res = await api(
        "PUT",
        wholeStreet ? `/layouts/${layoutId}/streets/${t.way}/area` : `/layouts/${layoutId}/pieces/${t.way}/${t.index}/area`,
        { area_id: areaId },
      );
      if (!res.ok) return say("Das Stück konnte nicht zugewiesen werden. Versuche es noch einmal.", true);
    }
    say(wholeStreet ? `Ganze Strasse zugewiesen (${street.length} Stücke)` : targets.length > 1 ? `${targets.length} Stücke zugewiesen` : "Stück zugewiesen");
    await load();
  }

  function onMap(m: maplibregl.Map) {
    map = m;
    const empty = { type: "FeatureCollection", features: [] } as never;
    for (const id of ["layout-areas", "layout-pieces", "layout-draft", "layout-border-route", "layout-border-sides", "layout-hover"]) {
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
    // The pieces a border follows (border pieces): a wide pale halo under the drawn route, and the sides
    // the new area and the neighbour get next to it (one offset line per side, in the color of its area).
    m.addLayer({ id: "layout-border-route-halo", type: "line", source: "layout-border-route", paint: { "line-color": "#ffffff", "line-width": width(14, 30), "line-opacity": 0.9 } });
    for (const [side, offset] of [["left", -5], ["right", 5]] as const) {
      m.addLayer({
        id: `layout-border-side-${side}`,
        type: "line",
        source: "layout-border-sides",
        filter: ["==", ["get", "side"], side],
        paint: { "line-color": ["get", "color"], "line-width": width(3, 8), "line-offset": offset },
      });
    }
    // Free segments: dashed. Along streets: one solid line, so the two kinds differ by line style, not colour.
    m.addLayer({ id: "layout-draft-free", type: "line", source: "layout-draft", filter: ["all", ["==", ["geometry-type"], "LineString"], ["==", ["get", "kind"], "free"]], paint: { "line-color": "#14213a", "line-dasharray": [2, 1.5], "line-width": 3 } });
    m.addLayer({ id: "layout-draft-closing", type: "line", source: "layout-draft", filter: ["all", ["==", ["geometry-type"], "LineString"], ["==", ["get", "kind"], "closing"]], paint: { "line-color": "#14213a", "line-dasharray": [1, 2], "line-width": 3, "line-opacity": 0.85 } });
    m.addLayer({ id: "layout-draft-street-casing", type: "line", source: "layout-draft", filter: ["all", ["==", ["geometry-type"], "LineString"], ["==", ["get", "kind"], "street"]], paint: { "line-color": "#ffffff", "line-width": width(7, 13) } });
    m.addLayer({ id: "layout-draft-street", type: "line", source: "layout-draft", filter: ["all", ["==", ["geometry-type"], "LineString"], ["==", ["get", "kind"], "street"]], paint: { "line-color": "#0b4fd6", "line-width": width(4, 8) } });
    // Where the next point would snap to.
    m.addLayer({ id: "layout-hover-ring", type: "circle", source: "layout-hover", paint: { "circle-radius": 15, "circle-color": "#0b4fd6", "circle-opacity": 0.2, "circle-stroke-color": "#0b4fd6", "circle-stroke-width": 3 } });
    // Large vertex handles (radius 11 = 22 px wide). Snapped points are dark blue squares-in-circles: filled; free points
    // are white; the last one is orange: "Letzten Punkt entfernen" removes it.
    m.addLayer({
      id: "layout-draft-points",
      type: "circle",
      source: "layout-draft",
      filter: ["==", ["geometry-type"], "Point"],
      paint: {
        "circle-radius": 11,
        "circle-color": ["case", ["==", ["get", "last"], true], "#ff9800", ["==", ["get", "snapped"], true], "#0b4fd6", "#ffffff"],
        "circle-stroke-color": ["case", ["==", ["get", "snapped"], true], "#ffffff", "#14213a"],
        "circle-stroke-width": 3,
      },
    });
    m.addLayer({
      id: "layout-draft-points-ring",
      type: "circle",
      source: "layout-draft",
      filter: ["all", ["==", ["geometry-type"], "Point"], ["==", ["get", "snapped"], true]],
      paint: { "circle-radius": 14, "circle-color": "rgba(0,0,0,0)", "circle-stroke-color": "#0b4fd6", "circle-stroke-width": 2 },
    });
    m.doubleClickZoom.disable();
    m.boxZoom.disable();
    m.on("zoom", () => (zoom = m.getZoom()));
    m.on("load", () => (zoom = m.getZoom()));
    m.on("click", onMapClick);
    m.on("dblclick", onMapDoubleClick);
    m.on("mousemove", onMapMove);
    m.on("mousedown", moveStart);
    m.on("touchstart", moveStart);
    m.on("mousemove", moveOn);
    m.on("touchmove", moveOn);
    m.on("mouseup", moveEnd);
    m.on("touchend", moveEnd);
    m.on("mouseenter", "layout-draft-points", () => drawing && (m.getCanvas().style.cursor = "grab"));
    m.on("mouseleave", "layout-draft-points", () => drawing && (m.getCanvas().style.cursor = "crosshair"));
    mapReady = true;
  }

  onMount(() => {
    void load();
    return () => {
      clearTimeout(messageTimer);
      graph?.free();
    };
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
          "data-highlight": highlightKeys.join(" "),
          "data-zoom": zoom.toFixed(1),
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
          <form class="card stack tight" onsubmit={saveArea} data-testid="draw-form">
            <h3>{editing ? `Grenze von «${editing.name}» bearbeiten` : "Neues Gebiet zeichnen"}</h3>
            <p class="hint">Tippe die Grenze Punkt für Punkt auf die Karte. Mit «Auf Strassen einrasten» rastet der Punkt an der nächsten Strasse ein, am Dorfrand wählst du «Frei zeichnen». Gesetzte Punkte kannst du verschieben: ziehe sie an die neue Stelle.</p>
            <p data-testid="draw-status">
              <strong data-testid="draft-points">{draft.length} {draft.length === 1 ? "Punkt" : "Punkte"}</strong>
              <span class="muted small" data-testid="draft-kinds"> ({snappedCount} auf Strasse, {draft.length - snappedCount} frei)</span>
            </p>
            <div class="segment" role="radiogroup" aria-label="Einrasten">
              <label class="seg" class:on={!forceFree}>
                <input type="radio" name="snap" checked={!forceFree} onchange={() => { forceFree = false; }} data-testid="snap-on" />
                <span>Auf Strassen einrasten</span>
              </label>
              <label class="seg" class:on={forceFree}>
                <input type="radio" name="snap" checked={forceFree} onchange={() => { forceFree = true; hover = null; }} data-testid="force-free" />
                <span>Frei zeichnen</span>
              </label>
            </div>
            {#if preview.length > 0}
              <div class="stack tight" data-testid="border-preview">
                <strong>Grenzstücke: {preview.length}</strong>
                <p class="small">{previewSummary.streets.join(", ")}</p>
                <p class="small">
                  Das neue Gebiet erhält die Strassenseite zu sich hin. Gegenseite:
                  {previewSummary.others.map((o) => `${o.name} (${o.n})`).join(", ")}.
                </p>
              </div>
            {:else if draft.length >= 3}
              <p class="hint" data-testid="border-preview">Die Grenze folgt keiner Strasse: es gibt keine Grenzstücke.</p>
            {/if}
            <label class="field">
              <span>Name</span>
              <input bind:value={areaName} data-testid="area-name" required />
            </label>
            <div class="row">
              <button type="submit" class="btn primary" disabled={draft.length < 3}>{editing ? "Änderung speichern" : "Gebiet speichern"}</button>
              <button type="button" class="btn" data-testid="undo-point" disabled={draft.length === 0} onclick={() => (draft = draft.slice(0, -1))}>Letzten Punkt entfernen</button>
            </div>
            <button type="button" class="btn" data-testid="discard-area" onclick={() => { drawing = false; draft = []; hover = null; editing = null; }}>Verwerfen</button>
            <details class="small">
              <summary>Hilfe zum Zeichnen</summary>
              <p class="hint">
                Zwischen zwei eingerasteten Punkten folgt die Grenze der Strasse auf dem kürzesten Weg; diese Stücke werden Grenzstücke
                mit je einer Strassenseite für die beiden Gebiete. Du brauchst mindestens drei Punkte. «Gebiet speichern» schliesst die
                Grenze vom letzten zum ersten Punkt (gepunktete Linie). Mit «Frei zeichnen» setzt du Punkte ohne Einrasten. Gesetzte Punkte verschiebst du durch Ziehen.
              </p>
              <ul class="plain key">
                <li><i class="dot snapped"></i>Punkt auf der Strasse (blauer Punkt)</li>
                <li><i class="dot"></i>freier Punkt (weisser Punkt)</li>
                <li><i class="line street"></i>Grenze folgt der Strasse</li>
                <li><i class="line free"></i>freie Gerade</li>
              </ul>
            </details>
          </form>
        {/if}

        {#if selected && !drawing}
          <section class="card stack tight" aria-label="Ausgewähltes Stück">
            <div class="spread" style="flex-wrap: nowrap">
              <h3 data-testid="selected-piece">Stück {selected.street ?? "(ohne Name)"} #{selected.index}</h3>
              <button type="button" class="btn ghost" onclick={() => { selected = null; picks = []; }} aria-label="Auswahl aufheben">Aufheben</button>
            </div>
            <p class="muted small" data-testid="piece-info">
              Stück {position + 1} von {sameWay.length} dieser Strasse{selectedFeature?.properties.length_m ? `, ${Math.round(selectedFeature.properties.length_m)} m` : ""}
            </p>
            <p class="muted small" data-testid="street-info">
              {picks.length > 1 && scope === "piece" ? `${picks.length} Stücke gewählt. ` : ""}Ganze Strasse: {street.length} Stücke{streetWays.length > 1 ? ` auf ${streetWays.length} Wegen` : ""}
            </p>
            <div class="row">
              <button type="button" class="btn" data-testid="prev-piece" disabled={position <= 0} onclick={() => step(-1)}>‹ vorheriges Stück</button>
              <button type="button" class="btn" data-testid="next-piece" disabled={position >= sameWay.length - 1} onclick={() => step(1)}>nächstes Stück ›</button>
              <button type="button" class="btn" onclick={zoomToSelection}>Zur Auswahl zoomen</button>
            </div>
            <button type="button" class="btn" class:primary={scope === "street"} aria-pressed={scope === "street"} data-testid="whole-street" onclick={() => (scope = scope === "street" ? "piece" : "street")}>
              Ganze Strasse wählen ({street.length} Stücke)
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
              <span class="hint">Links und rechts in Pfeilrichtung (▶ auf der Karte) des gewählten Stücks gesehen.{scope === "street" ? " Auf der ganzen Strasse gilt dieselbe Strassenseite für alle Stücke, auch wo die Strassendaten andersherum laufen." : ""}</span>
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
              <button type="button" class="btn" data-testid="save-halves" disabled={picks.length > 1 && scope === "piece"} onclick={saveHalves}>
                {scope === "street" ? "Strassenseiten der ganzen Strasse zuweisen" : "Strassenseiten zuweisen"}
              </button>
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
          <p class="hint">Tippe ein Stück auf der Karte an (Strg: weiteres Stück, Umschalt: alles dazwischen, Doppelklick: ganze Strasse), um es einem Gebiet zuzuweisen, Strassenseiten zu teilen oder es auszuschliessen.</p>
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
                  <div class="row" style="flex-wrap: wrap">
                    <button type="button" class="btn" data-testid="edit-border" aria-label="Grenze von Gebiet «{area.name}» bearbeiten" onclick={() => editBorder(area)}>Grenze bearbeiten</button>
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
  .key {
    display: grid;
    gap: 4px;
  }
  .key .dot {
    display: inline-block;
    width: 14px;
    height: 14px;
    margin-right: 8px;
    vertical-align: -2px;
    border-radius: 50%;
    background: #fff;
    border: 3px solid #14213a;
  }
  .segment {
    display: grid;
    grid-template-columns: 1fr 1fr;
    border: 2px solid var(--primary, #0b5cad);
    border-radius: 12px;
    overflow: hidden;
  }
  .seg {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 48px;
    padding: 4px 8px;
    text-align: center;
    font-weight: 700;
    background: #fff;
    color: var(--primary, #0b5cad);
    cursor: pointer;
  }
  .seg + .seg {
    border-left: 2px solid var(--primary, #0b5cad);
  }
  .seg.on {
    background: var(--primary, #0b5cad);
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
  .key .dot.snapped {
    background: #0b4fd6;
    border-color: #fff;
    box-shadow: 0 0 0 2px #0b4fd6;
  }
  .key .line {
    display: inline-block;
    width: 22px;
    margin-right: 8px;
    vertical-align: 3px;
  }
  .key .line.street {
    border-top: 5px solid #0b4fd6;
  }
  .key .line.free {
    border-top: 3px dashed #14213a;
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
