import type { LayerSpecification, StyleSpecification } from "maplibre-gl";

/** The font the street names use; its glyphs are `web/public/fonts/<name>/0-255.pbf` (Noto Sans, OFL). */
export const LABEL_FONT = "Noto Sans Bold";

/**
 * Piece statuses with their look. Colour is never the only cue (WCAG 1.4.1): lightness differs,
 * and so does the line style: Open thin and dark grey, Collected thick bright green with a dark
 * outline, Controlled thick blue with a white centre line (a double line), Excluded thin dashes.
 * Every line has an outline (casing) so it reads against the light base map (3:1 or more).
 */
export const STATUSES = [
  { id: "open", label: "offen", color: "#55616c" },
  { id: "collected", label: "gesammelt", color: "#3ccf5b" },
  { id: "controlled", label: "kontrolliert", color: "#1f78d1" },
  { id: "excluded", label: "ausgeschlossen", color: "#7d8791" },
] as const;

type Look = {
  /** Width relative to the base width. */
  k: number;
  casing: string;
  dash?: number[];
  /** A white line in the middle (double line). */
  core?: boolean;
};
export const LOOKS: Record<(typeof STATUSES)[number]["id"], Look> = {
  open: { k: 0.55, casing: "#ffffff" },
  collected: { k: 1, casing: "#0b4a20" },
  controlled: { k: 1, casing: "#082a52", core: true },
  excluded: { k: 0.5, casing: "#ffffff", dash: [2, 1.5] },
};

/** A line width that grows with the zoom: `k` times 3 px (zoom 12), 6 px (15), 12 px (18). */
const widthAt = (k: number, extra = 0) =>
  ["interpolate", ["linear"], ["zoom"], 12, 3 * k + extra, 15, 6 * k + extra, 18, 12 * k + extra] as never;

let tilesUrl: Promise<string> | undefined;

/**
 * The address of the base map archive, as the server names it (`GET /api/config`): the file
 * name is not hard-coded in the page. Asked once per page load.
 */
export function loadTilesUrl(): Promise<string> {
  tilesUrl ??= fetch("/api/config")
    .then(async (res) => {
      const url: string | null = res.ok ? (await res.json()).tiles_url : null;
      if (!url) throw new Error("no base map archive configured");
      return `${location.origin}${url}`;
    })
    .catch((e) => {
      tilesUrl = undefined;
      throw e;
    });
  return tilesUrl;
}

/**
 * The base map: our own PMTiles file (ADR 0004). The attribution required by
 * the OpenStreetMap license (NFR-8) is part of the source and shown by MapLibre.
 */
export function baseMapStyle(tilesUrl: string): StyleSpecification {
  return {
    version: 8,
    // Street names (see `streetLabelLayer`): glyphs come from our own server, never a third party (ADR 0004).
    glyphs: `${location.origin}/fonts/{fontstack}/{range}.pbf`,
    sources: {
      basemap: {
        type: "vector",
        url: `pmtiles://${tilesUrl}`,
        attribution:
          '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a>-Mitwirkende',
      },
    },
    layers: baseMapLayers(),
  };
}

/** Base map colours: a topographic look (light land, black buildings, white roads with black casing). */
const LAND = "#f6f4ee";
const BLACK = "#1a1a1a";
const WATER = "#7fb8e6";
const WOOD = "#d3e9c0";
const TREE = "#6fb84a";

const zoomWidth = (...stops: number[]) => ["interpolate", ["linear"], ["zoom"], ...stops] as never;
/** Road classes by width: [class, casing and fill width stops (zoom, px, zoom, px, ...)]. */
const ROAD_WIDTHS: [string, number[]][] = [
  ["motorway", [8, 3, 12, 6, 14, 9, 16, 14, 18, 26]],
  ["trunk", [8, 3, 12, 6, 14, 9, 16, 14, 18, 26]],
  ["primary", [8, 2.5, 12, 5, 14, 8, 16, 13, 18, 24]],
  ["secondary", [9, 2, 12, 4.5, 14, 7, 16, 12, 18, 22]],
  ["tertiary", [10, 1.6, 12, 3.5, 14, 6, 16, 11, 18, 20]],
  ["minor", [12, 2, 14, 4.5, 16, 8.5, 18, 16]],
  ["pedestrian", [15, 2, 16, 4, 18, 10]],
];
const roadFilter = (cls: string) => ["all", ["==", ["get", "class"], cls], ["!=", ["get", "brunnel"], "tunnel"]] as never;

function baseMapLayers(): LayerSpecification[] {
  const casings: unknown[] = [];
  const fills: unknown[] = [];
  const minZoom: Record<string, number> = { minor: 13, pedestrian: 15 };
  for (const [cls, stops] of ROAD_WIDTHS) {
    const z = minZoom[cls] ?? 8;
    casings.push({
      id: `road-casing-${cls}`,
      type: "line",
      source: "basemap",
      "source-layer": "transportation",
      minzoom: z,
      filter: roadFilter(cls),
      layout: { "line-cap": "butt", "line-join": "round" },
      paint: { "line-color": BLACK, "line-width": zoomWidth(...stops.map((v, i) => (i % 2 ? v + 2.6 : v))) },
    });
    fills.push({
      id: `road-${cls}`,
      type: "line",
      source: "basemap",
      "source-layer": "transportation",
      minzoom: z,
      filter: roadFilter(cls),
      layout: { "line-cap": "round", "line-join": "round" },
      paint: { "line-color": "#ffffff", "line-width": zoomWidth(...stops) },
    });
  }
  return [
    { id: "background", type: "background", paint: { "background-color": LAND } },
    {
      id: "landuse-wood",
      type: "fill",
      source: "basemap",
      "source-layer": "landuse",
      filter: ["==", ["get", "class"], "wood"],
      paint: { "fill-color": WOOD },
    },
    {
      id: "landuse-park",
      type: "fill",
      source: "basemap",
      "source-layer": "landuse",
      filter: ["==", ["get", "class"], "park"],
      paint: { "fill-color": "#e4f0d6" },
    },
    { id: "water", type: "fill", source: "basemap", "source-layer": "water", paint: { "fill-color": WATER } },
    {
      id: "waterway",
      type: "line",
      source: "basemap",
      "source-layer": "waterway",
      paint: {
        "line-color": WATER,
        "line-width": zoomWidth(10, 1.2, 14, 2.5, 18, 8),
      },
    },
    {
      id: "tree",
      type: "circle",
      source: "basemap",
      "source-layer": "tree",
      minzoom: 15,
      paint: { "circle-color": TREE, "circle-radius": zoomWidth(15, 1.5, 18, 3.5) },
    },
    // Tracks and footpaths: thin, dashed, black; footpaths only at the higher zooms.
    {
      id: "road-track",
      type: "line",
      source: "basemap",
      "source-layer": "transportation",
      minzoom: 15,
      filter: ["==", ["get", "class"], "track"],
      paint: { "line-color": "#6b5b3e", "line-width": zoomWidth(15, 0.6, 18, 1.6), "line-dasharray": [4, 2] },
    },
    {
      id: "road-path",
      type: "line",
      source: "basemap",
      "source-layer": "transportation",
      minzoom: 17,
      filter: ["==", ["get", "class"], "path"],
      paint: { "line-color": BLACK, "line-width": zoomWidth(17, 1, 18, 1.6), "line-dasharray": [3, 2] },
    },
    ...(casings as LayerSpecification[]),
    // The id "roads" stays: the page counts the rendered roads (data-roads).
    ...(fills as LayerSpecification[]).map((l) => (l.id === "road-minor" ? { ...l, id: "roads" } : l)),
    {
      id: "building",
      type: "fill",
      source: "basemap",
      "source-layer": "building",
      paint: { "fill-color": BLACK, "fill-antialias": true },
    },
    {
      // A hairline in the same black: the fill alone has jagged edges, the line is antialiased.
      id: "building-edge",
      type: "line",
      source: "basemap",
      "source-layer": "building",
      paint: { "line-color": BLACK, "line-width": 0.8 },
    },
    {
      id: "road-labels",
      type: "symbol",
      source: "basemap",
      "source-layer": "transportation",
      minzoom: 15,
      filter: ["all", ["has", "name"], ["!=", ["get", "class"], "path"], ["!=", ["get", "class"], "track"]],
      layout: {
        "symbol-placement": "line",
        "symbol-spacing": 280,
        "text-field": ["get", "name"],
        "text-font": [LABEL_FONT],
        "text-size": zoomWidth(15, 12, 18, 17),
        "text-max-angle": 40,
        "text-padding": 3,
      },
      paint: { "text-color": BLACK, "text-halo-color": "#ffffff", "text-halo-width": 1.8 },
    },
    {
      id: "spot-height",
      type: "symbol",
      source: "basemap",
      "source-layer": "spot_height",
      minzoom: 13,
      layout: { "text-field": ["get", "ele"], "text-font": [LABEL_FONT], "text-size": 12 },
      paint: { "text-color": BLACK, "text-halo-color": "#ffffff", "text-halo-width": 1.5 },
    },
    {
      id: "place-labels",
      type: "symbol",
      source: "basemap",
      "source-layer": "place",
      maxzoom: 14,
      layout: {
        "text-field": ["get", "name"],
        "text-font": [LABEL_FONT],
        "text-size": [
          "interpolate",
          ["linear"],
          ["zoom"],
          10,
          ["match", ["get", "class"], ["city", "town"], 18, "village", 15, 12],
          16,
          ["match", ["get", "class"], ["city", "town"], 24, "village", 22, 16],
        ],
      },
      paint: { "text-color": BLACK, "text-halo-color": "#ffffff", "text-halo-width": 2 },
    },
  ] as LayerSpecification[];
}

/** Pieces drawn on top of the base map, one look per status (the smoke page). */
export function pieceLayers(): LayerSpecification[] {
  return STATUSES.map((status) => ({
    id: `pieces-${status.id}`,
    type: "line",
    source: "pieces",
    filter: ["==", ["get", "status"], status.id],
    layout: { "line-cap": "butt" },
    paint: {
      "line-color": status.color,
      "line-width": widthAt(1),
      ...(status.id === "excluded" ? { "line-dasharray": [1, 1] } : {}),
    },
  })) as LayerSpecification[];
}

/** Colors of the areas of a layout, by position in the layout. */
export const AREA_COLORS = ["#e6194b", "#3cb44b", "#4363d8", "#f58231", "#911eb4", "#008080", "#9a6324", "#800000"];

export function areaColor(index: number): string {
  return AREA_COLORS[index % AREA_COLORS.length];
}

/** Color of pieces that belong to no area. */
export const NO_AREA_COLOR = "#7a8793";

const HALVES = ["any", ["!=", ["get", "left_area_id"], null], ["!=", ["get", "right_area_id"], null]] as never;
const NO_HALVES = ["!", HALVES] as never;
/** A half is drawn this much thinner than a whole piece, and this far off the street line (relative to the base width). */
const HALF_K = 0.6;
/** The layer that receives taps. */
export const HIT_LAYER = "pieces-hit";
/** Width in px of the invisible layer that takes taps: 44 px or more at every zoom (22 px each side of the line, plus margin). */
export const HIT_WIDTH_PX = 48;

/**
 * Pieces of a collection (FR-16): one look per status, with an outline. A border piece is drawn
 * as two thinner lines, one per half, each with its own status. A transparent, wide line on top
 * takes the taps.
 */
export function collectionPieceLayers(): LayerSpecification[] {
  const casings: unknown[] = [];
  const fills: unknown[] = [];
  const cores: unknown[] = [];
  const variants = [
    { id: "whole", filter: NO_HALVES, key: "status", scale: 1, offset: undefined as number | undefined },
    { id: "left", filter: HALVES, key: "status", scale: HALF_K, offset: -1 },
    { id: "right", filter: HALVES, key: "status_right", scale: HALF_K, offset: 1 },
  ];
  for (const status of STATUSES) {
    const look = LOOKS[status.id];
    for (const v of variants) {
      const filter = ["all", ["==", ["get", v.key], status.id], v.filter];
      const dash = look.dash ? { "line-dasharray": look.dash } : {};
      const offset =
        v.offset === undefined
          ? {}
          : { "line-offset": ["interpolate", ["linear"], ["zoom"], 12, v.offset * 2.2, 15, v.offset * 3.8, 18, v.offset * 7] };
      const k = look.k * v.scale;
      casings.push({
        id: `pieces-casing-${v.id}-${status.id}`,
        type: "line",
        source: "pieces",
        filter,
        layout: { "line-cap": "butt" },
        paint: { "line-color": look.casing, "line-width": widthAt(k, 3), ...offset },
      });
      fills.push({
        id: v.id === "whole" ? `pieces-${status.id}` : `pieces-${v.id}-${status.id}`,
        type: "line",
        source: "pieces",
        filter,
        layout: { "line-cap": "butt" },
        paint: { "line-color": status.color, "line-width": widthAt(k), ...dash, ...offset },
      });
      if (look.core) {
        cores.push({
          id: `pieces-core-${v.id}-${status.id}`,
          type: "line",
          source: "pieces",
          filter,
          layout: { "line-cap": "butt" },
          paint: { "line-color": "#ffffff", "line-width": widthAt(k * 0.3), ...offset },
        });
      }
    }
  }
  // The streets of a multi-street selection (FR-24) not yet confirmed.
  const selected = {
    id: "pieces-selected",
    type: "line",
    source: "pieces",
    filter: ["==", ["get", "selected"], true],
    paint: { "line-color": "#ff9800", "line-opacity": 0.6, "line-width": widthAt(2, 4) },
  };
  // A wide, transparent line: the street is hit within 24 px of its line, a finger's width and more.
  const hit = {
    id: HIT_LAYER,
    type: "line",
    source: "pieces",
    paint: { "line-color": "#000", "line-opacity": 0, "line-width": HIT_WIDTH_PX },
  };
  return [...casings, ...fills, ...cores, selected, hit] as LayerSpecification[];
}

/** A tap snaps to a street at most this far (screen px) from its line: half the hit width. */
export const SNAP_PX = HIT_WIDTH_PX / 2;

type Point = { x: number; y: number };

/** A piece near a tap: its screen distance and the side of its line the tap was on. */
export type NearPiece<T> = { feature: T; side: "left" | "right"; distance: number };

/**
 * The pieces within reach of a tap, nearest first, each with its distance to the tap (streets can
 * be closer together than a finger is wide). `side` tells on which side of the line (seen in the
 * direction of the piece) the tap was, which picks the half of a border piece. Wrong-street guard:
 * a piece further than `maxDistance` from the tap is not within reach. Which one is meant is the
 * domain's decision (`chooseTap`).
 */
export function piecesNear<T extends { geometry: { coordinates: [number, number][] } }>(
  tap: Point,
  candidates: T[],
  project: (lonLat: [number, number]) => Point,
  maxDistance = SNAP_PX,
): NearPiece<T>[] {
  const found: NearPiece<T>[] = [];
  for (const feature of candidates) {
    const line = feature.geometry.coordinates.map(project);
    let best: NearPiece<T> | undefined;
    for (let i = 0; i + 1 < line.length; i++) {
      const [a, b] = [line[i], line[i + 1]];
      const [dx, dy] = [b.x - a.x, b.y - a.y];
      const length2 = dx * dx + dy * dy;
      const t = length2 === 0 ? 0 : Math.max(0, Math.min(1, ((tap.x - a.x) * dx + (tap.y - a.y) * dy) / length2));
      const [px, py] = [a.x + t * dx, a.y + t * dy];
      const distance = Math.hypot(tap.x - px, tap.y - py);
      // Screen y points down: a positive cross product is to the right of the direction.
      const side = dx * (tap.y - py) - dy * (tap.x - px) >= 0 ? "right" : "left";
      if (!best || distance < best.distance) best = { feature, side, distance };
    }
    if (best && best.distance <= maxDistance) found.push(best);
  }
  return found.sort((x, y) => x.distance - y.distance);
}

/** The nearest piece within reach of a tap (the layout editor picks without asking). */
export function nearestPiece<T extends { geometry: { coordinates: [number, number][] } }>(
  tap: Point,
  candidates: T[],
  project: (lonLat: [number, number]) => Point,
  maxDistance = SNAP_PX,
): { feature: T; side: "left" | "right" } | undefined {
  return piecesNear(tap, candidates, project, maxDistance)[0];
}

/**
 * The street names, along the lines from zoom 15 on, with a white halo so they read over the
 * base map and the pieces. A name is drawn once per stretch (MapLibre thins repeats).
 */
export function streetLabelLayer(): LayerSpecification {
  return {
    id: "street-labels",
    type: "symbol",
    source: "pieces",
    minzoom: 15,
    filter: ["to-boolean", ["get", "street"]],
    layout: {
      "symbol-placement": "line",
      "symbol-spacing": 320,
      "text-field": ["get", "street"],
      "text-font": [LABEL_FONT],
      "text-size": ["interpolate", ["linear"], ["zoom"], 15, 11, 18, 14],
      "text-max-angle": 40,
      "text-padding": 4,
    },
    paint: { "text-color": "#14202b", "text-halo-color": "#ffffff", "text-halo-width": 2 },
  } as LayerSpecification;
}

/**
 * The part of the map the participant actually sees: below the top bar and above the sheet on a
 * phone, right of the sheet column on wide screens. Centring on the own vehicle uses it as the map
 * padding, so the vehicle lands in the middle of what is visible, not of the whole screen.
 */
export function visibleMapPadding(): { top: number; bottom: number; left: number; right: number } {
  const hud = document.querySelector('[data-testid="hud"]')?.getBoundingClientRect();
  const sheet = document.querySelector('[data-testid="sheet"]')?.getBoundingClientRect();
  const wide = window.matchMedia("(min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px)").matches;
  const top = Math.round(hud?.bottom ?? 0);
  if (!sheet) return { top, bottom: 0, left: 0, right: 0 };
  // Wide: the sheet closes when centring, so the vehicle goes to the middle of the whole map panel.
  if (wide) return { top, bottom: 0, left: 0, right: 0 };
  return { top, bottom: Math.max(0, Math.round(window.innerHeight - sheet.top)), left: 0, right: 0 };
}
