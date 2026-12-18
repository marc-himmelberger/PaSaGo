// Thin loader for the layout editor's part of the WASM bridge. Contains no domain logic (ADR 0001):
// snapping, routes along streets, border halves and the street of a piece are decided in `domain`.
import init, { BorderGraph, street_of } from "./wasm/client_wasm.js";

export type BorderVertex = { lon: number; lat: number; snapped: boolean };
export type RoutePiece = { piece: number; reversed: boolean };
export type BorderSegment = { kind: "street" | "free"; coords: [number, number][]; pieces: RoutePiece[] };
export type BorderPlan = { ring: [number, number][]; segments: BorderSegment[] };
export type PreviewHalves = { piece: number; left: number | null; right: number | null };
export type StreetMember = { way: number; index: number; reversed: boolean };

export type EditorDomain = {
  /** The street network of the layout's pieces (`{geometry}` each; piece `i` is the `i`-th). */
  graph: (piecesJson: string) => {
    /** The street node a position within `maxM` metres snaps to, or `null`. */
    snap: (lon: number, lat: number, maxM: number) => { lon: number; lat: number; distance_m: number } | null;
    /** The border resolved against the streets (between snapped points along streets). */
    plan: (vertices: BorderVertex[], closed: boolean) => BorderPlan;
    /** The halves the closed border gives its border pieces (area id 0 is the new area). */
    preview: (vertices: BorderVertex[], assignmentsJson: string, areasJson: string) => PreviewHalves[];
    free: () => void;
  };
  /** The pieces of the street of a piece (`{way, index, street, geometry}` list) with their direction. */
  streetOf: (piecesJson: string, way: number, index: number) => StreetMember[];
};

export async function loadEditorDomain(): Promise<EditorDomain> {
  await init();
  return {
    graph: (piecesJson) => {
      const g = new BorderGraph(piecesJson);
      return {
        snap: (lon, lat, maxM) => JSON.parse(g.snap(lon, lat, maxM)),
        plan: (vertices, closed) => JSON.parse(g.plan(JSON.stringify(vertices), closed)),
        preview: (vertices, assignmentsJson, areasJson) =>
          JSON.parse(g.preview(JSON.stringify(vertices), assignmentsJson, areasJson)),
        free: () => g.free(),
      };
    },
    streetOf: (piecesJson, way, index) => JSON.parse(street_of(piecesJson, way, index)),
  };
}
