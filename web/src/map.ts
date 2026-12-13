import type { LayerSpecification, StyleSpecification } from "maplibre-gl";

/** Piece statuses with their look. German labels as in the glossary. */
export const STATUSES = [
  { id: "open", label: "offen", color: "#7a8793" },
  { id: "collected", label: "gesammelt", color: "#2e9e4f" },
  { id: "controlled", label: "kontrolliert", color: "#1b5fd1" },
  { id: "excluded", label: "ausgeschlossen", color: "#d1521b" },
] as const;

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
    sources: {
      basemap: {
        type: "vector",
        url: `pmtiles://${tilesUrl}`,
        attribution:
          '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a>-Mitwirkende',
      },
    },
    layers: [
      { id: "background", type: "background", paint: { "background-color": "#f1efe9" } },
      {
        id: "park",
        type: "fill",
        source: "basemap",
        "source-layer": "park",
        paint: { "fill-color": "#cfe6c3" },
      },
      {
        id: "roads",
        type: "line",
        source: "basemap",
        "source-layer": "transportation",
        paint: { "line-color": "#ffffff", "line-width": ["interpolate", ["linear"], ["zoom"], 12, 2, 18, 14] },
      },
    ],
  };
}

/** Pieces drawn on top of the base map, one look per status: color, and dashes for Excluded. */
export function pieceLayers(): LayerSpecification[] {
  const width: [string, ...unknown[]] = ["interpolate", ["linear"], ["zoom"], 12, 2, 18, 8];
  return STATUSES.map((status) => ({
    id: `pieces-${status.id}`,
    type: "line",
    source: "pieces",
    filter: ["==", ["get", "status"], status.id],
    layout: { "line-cap": "butt" },
    paint: {
      "line-color": status.color,
      "line-width": width as never,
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
/** Offset (px) of the two halves of a border piece from the street line. */
const HALF_OFFSET = 4;
/** The layer that receives taps. */
export const HIT_LAYER = "pieces-hit";

/**
 * Pieces of a collection (FR-16): one look per status. A border piece is drawn as two
 * lines, one per half, each with its own status. Invisible wide lines on top take the taps.
 */
export function collectionPieceLayers(): LayerSpecification[] {
  const width = ["interpolate", ["linear"], ["zoom"], 12, 2, 18, 8] as never;
  const halfWidth = ["interpolate", ["linear"], ["zoom"], 12, 1.5, 18, 5] as never;
  const layers: unknown[] = [];
  for (const status of STATUSES) {
    const dash = status.id === "excluded" ? { "line-dasharray": [1, 1] } : {};
    layers.push({
      id: `pieces-${status.id}`,
      type: "line",
      source: "pieces",
      filter: ["all", ["==", ["get", "status"], status.id], NO_HALVES],
      layout: { "line-cap": "butt" },
      paint: { "line-color": status.color, "line-width": width, ...dash },
    });
    for (const [side, key, offset] of [
      ["left", "status", -HALF_OFFSET],
      ["right", "status_right", HALF_OFFSET],
    ] as const) {
      layers.push({
        id: `pieces-${side}-${status.id}`,
        type: "line",
        source: "pieces",
        filter: ["all", ["==", ["get", key], status.id], HALVES],
        layout: { "line-cap": "butt" },
        paint: { "line-color": status.color, "line-width": halfWidth, "line-offset": offset, ...dash },
      });
    }
  }
  // The streets of a multi-street selection (FR-24) not yet confirmed.
  layers.push({
    id: "pieces-selected",
    type: "line",
    source: "pieces",
    filter: ["==", ["get", "selected"], true],
    paint: { "line-color": "#ff9800", "line-opacity": 0.55, "line-width": ["interpolate", ["linear"], ["zoom"], 12, 8, 18, 16] },
  });
  // Wide, almost invisible lines: large touch targets (at least 22 px wide).
  layers.push({
    id: HIT_LAYER,
    type: "line",
    source: "pieces",
    paint: {
      "line-color": "#000",
      "line-opacity": 0.01,
      "line-width": ["interpolate", ["linear"], ["zoom"], 12, 22, 18, 36],
    },
  });
  return layers as LayerSpecification[];
}

type Point = { x: number; y: number };

/**
 * The tapped piece among the candidates the hit layer found: the one whose line is nearest to
 * the tap (streets can be closer together than a finger is wide). `side` tells on which side of
 * the line (seen in the direction of the piece) the tap was, which picks the half of a border piece.
 */
export function nearestPiece<T extends { geometry: { coordinates: [number, number][] } }>(
  tap: Point,
  candidates: T[],
  project: (lonLat: [number, number]) => Point,
): { feature: T; side: "left" | "right" } | undefined {
  let best: { feature: T; side: "left" | "right"; distance: number } | undefined;
  for (const feature of candidates) {
    const line = feature.geometry.coordinates.map(project);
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
  }
  return best && { feature: best.feature, side: best.side };
}
