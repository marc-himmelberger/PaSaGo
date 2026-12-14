# Area layouts

Notes for building on area layouts and areas (PRD FR-3, FR-6a; ADR 0005). Terms follow `GLOSSARY.md`.

- An area layout belongs to one street data version (chosen at creation, default the latest) and never moves to another. A re-import leaves existing layouts untouched.
- An area is a polygon (ring of `[lon, lat]` points). Saving it assigns every piece of the layout's version whose midpoint lies inside the polygon (`domain::piece_in_polygon`, `domain::is_valid_polygon`); a piece already assigned to another area of the layout moves to the new one. A border piece is assigned individually afterwards; this overrides the polygon until the area's polygon is redrawn (`PUT .../areas/{id}` derives the area's pieces again).
- Storage (`server::store`): tables `area_layout`, `area`, `piece_area` (`layout_id, piece_id -> area_id`; a piece without a row has no area). Deleting a layout cascades to its areas and assignments only. Collections will copy their own snapshot (FR-7), so deleting a layout cannot affect them.
- Admin routes (all in `server::admin::router`, code in `crates/server/src/admin/layouts.rs`, password required):
  - `GET|POST /municipalities/{id}/layouts` (`{name, version_id?}`)
  - Layout names are unique per municipality, ignoring case and surrounding blanks. If a name is already taken when a layout is created, imported or renamed, the server appends " (2)", " (3)", ... (the first free one) and returns the name it stored. A layout keeps its own name when it is renamed to the same name.
  - `GET|PATCH|DELETE /layouts/{id}` (`GET` returns areas with polygons and all pieces of the version as GeoJSON with `way`, `index`, `street`, `area_id`)
  - `POST /layouts/{id}/areas`, `PUT|DELETE /layouts/{id}/areas/{area_id}` (`{name, polygon}`)
  - `PUT /layouts/{id}/pieces/{way}/{index}/area` (`{area_id}`, `null` for no area)
- Web: `web/src/admin/LayoutList.svelte` (list, create, rename, delete after a confirmation, export, import) and `web/src/LayoutEditor.svelte` (MapLibre editor: draw a polygon, save, tap a piece to assign it), both inside the admin page. The editor fills the screen: map and tool panel side by side from 900 px width, the panel below the map (collapsible) on a portrait tablet. The base map has no attribution control on it; the OSM attribution is a line below the map (`web/src/admin/MapFrame.svelte`), so no tap on the map is swallowed. Drawing has large vertex handles (22 px), a filled preview, "Letzten Punkt entfernen" and "Gebiet speichern"; deleting an area asks first. Area colors: `areaColor` in `web/src/map.ts`.
- E2E: `e2e/tests/layouts.spec.ts` on the demo server. Export and import (FR-10, FR-10a) are documented in `docs/layout-export.md` (`e2e/tests/layout-transfer.spec.ts`).

## Halves and markings (PRD FR-4, FR-5, FR-17)

- Halves: `piece_half (layout_id, piece_id, side, area_id)`, side `left` or `right` in the direction of the piece's geometry. A piece has either a whole assignment (`piece_area`) or halves; setting one removes the other (also when a polygon is saved or redrawn). A half counts for half of the piece's length (`domain::PieceAssignment::share_for`).
- Markings: `piece_marking (layout_id, piece_id, marking)` with `no_entrances`, `not_relevant`, `not_drivable` (`domain::Marking`). A marked piece is Excluded in this layout whatever its stored status (`domain::effective_status`). They belong to the layout: another layout of the same version is unaffected.
- Progress by length: `domain::area_progress(pieces, area_id)` returns `Progress { controlled_m, collected_m, open_m }`; Excluded and marked pieces are not counted. Later milestones (progress bars, GPS marking) reuse it with `ProgressPiece`.
- Routes (admin, in `crates/server/src/admin/markings.rs`; storage in `crates/server/src/store/markings.rs`):
  - `PUT /layouts/{id}/pieces/{way}/{index}/halves` (`{left, right}`, area ids or `null`)
  - `PUT /layouts/{id}/pieces/{way}/{index}/marking` and `PUT /layouts/{id}/streets/{way}/marking` (`{marking}`, `null` removes)
  - `GET /layouts/{id}/progress` (per area, metres)
  - `GET /layouts/{id}` pieces now also carry `length_m`, `left_area_id`, `right_area_id`, `marking`, `status` (`area_id` is only set for whole assignments).
- Web: selected-piece panel in `LayoutEditor.svelte` (halves, markings); halves are drawn as two offset lines, marked pieces dashed orange. E2E: `e2e/tests/markings.spec.ts`.
