// Show Mode: the outlines of the buildings around the streets, read from our own base map
// (ADR 0004). What they mean for the simulation is decided in the domain (`domain::show`).
import { VectorTile } from "@mapbox/vector-tile";
import Pbf from "pbf";
import { PMTiles } from "pmtiles";

/** The most detailed zoom of the base map (tiles/config.json). */
const ZOOM = 14;

const column = (lon: number) => Math.floor(((lon + 180) / 360) * 2 ** ZOOM);
const row = (lat: number) => Math.floor(((1 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / Math.PI) / 2) * 2 ** ZOOM);

/** The outer rings of all buildings in the tiles that cover `bounds` ([west, south], [east, north]). */
export async function buildingOutlines(tilesUrl: string, bounds: [[number, number], [number, number]]): Promise<[number, number][][]> {
  const [[west, south], [east, north]] = bounds;
  const archive = new PMTiles(tilesUrl);
  const outlines: [number, number][][] = [];
  for (let x = column(west); x <= column(east); x++) {
    for (let y = row(north); y <= row(south); y++) {
      const tile = await archive.getZxy(ZOOM, x, y);
      const layer = tile && new VectorTile(new Pbf(new Uint8Array(tile.data))).layers.building;
      if (!layer) continue;
      for (let i = 0; i < layer.length; i++) {
        const feature = layer.feature(i);
        // A building across a tile edge is in both tiles; it counts where its first corner is inside.
        const first = feature.loadGeometry()[0]?.[0];
        if (!first || first.x < 0 || first.x >= layer.extent || first.y < 0 || first.y >= layer.extent) continue;
        const { geometry } = feature.toGeoJSON(x, y, ZOOM);
        if (geometry.type === "Polygon") outlines.push(geometry.coordinates[0] as [number, number][]);
        else if (geometry.type === "MultiPolygon") for (const p of geometry.coordinates) outlines.push(p[0] as [number, number][]);
      }
    }
  }
  return outlines;
}
