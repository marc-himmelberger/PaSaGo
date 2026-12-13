import type { LayerSpecification, StyleSpecification } from "maplibre-gl";

/** Piece statuses with their look. German labels as in the glossary. */
export const STATUSES = [
  { id: "open", label: "offen", color: "#7a8793" },
  { id: "collected", label: "gesammelt", color: "#2e9e4f" },
  { id: "controlled", label: "kontrolliert", color: "#1b5fd1" },
  { id: "excluded", label: "ausgeschlossen", color: "#d1521b" },
] as const;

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
