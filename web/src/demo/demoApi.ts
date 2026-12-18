// The demo start page edits area layouts as admin without a password: a demo server offers the
// admin routes under /api/demo/admin, for local use only (docs/base-map.md). Demo builds only.
import type { Api } from "../admin/session.svelte";

export const demoAdminApi: Api = (method, path, body) =>
  fetch(`/api/demo/admin${path}`, {
    method,
    headers: body ? { "Content-Type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });

/** One municipality the demo can start in (`GET /api/demo/info`). */
export type DemoMunicipality = {
  id: number;
  name: string;
  centre: { lon: number; lat: number };
  /** west, south, east, north */
  bounds: [number, number, number, number];
  /** Convex outline of its streets, as lon/lat pairs. */
  outline: [number, number][];
  piece_count: number;
  demo_layout: "strips" | "border_streets" | "quadrants";
};
