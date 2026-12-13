# Area layouts

Notes for building on area layouts and areas (PRD FR-3, FR-6a; ADR 0005). Terms follow `GLOSSARY.md`.

- An area layout belongs to one street data version (chosen at creation, default the latest) and never moves to another. A re-import leaves existing layouts untouched.
- An area is a polygon (ring of `[lon, lat]` points). Saving it assigns every piece of the layout's version whose midpoint lies inside the polygon (`domain::piece_in_polygon`, `domain::is_valid_polygon`); a piece already assigned to another area of the layout moves to the new one. A border piece is assigned individually afterwards; this overrides the polygon until the area's polygon is redrawn (`PUT .../areas/{id}` derives the area's pieces again).
- Storage (`server::store`): tables `area_layout`, `area`, `piece_area` (`layout_id, piece_id -> area_id`; a piece without a row has no area). Deleting a layout cascades to its areas and assignments only. Collections will copy their own snapshot (FR-7), so deleting a layout cannot affect them.
- Admin routes (all in `server::admin::router`, code in `crates/server/src/admin/layouts.rs`, password required):
  - `GET|POST /municipalities/{id}/layouts` (`{name, version_id?}`)
  - `GET|PATCH|DELETE /layouts/{id}` (`GET` returns areas with polygons and all pieces of the version as GeoJSON with `way`, `index`, `street`, `area_id`)
  - `POST /layouts/{id}/areas`, `PUT|DELETE /layouts/{id}/areas/{area_id}` (`{name, polygon}`)
  - `PUT /layouts/{id}/pieces/{way}/{index}/area` (`{area_id}`, `null` for no area)
- Web: `web/src/Layouts.svelte` (list, create, rename, delete) and `web/src/LayoutEditor.svelte` (MapLibre editor: draw a polygon, save, click a piece to assign it), both inside the admin page. Area colors: `areaColor` in `web/src/map.ts`.
- E2E: `e2e/tests/layouts.spec.ts` on the demo server. Not yet built: border halves (FR-4), street markings (FR-5), export and import (FR-10, FR-10a); they extend the same tables and routes.
