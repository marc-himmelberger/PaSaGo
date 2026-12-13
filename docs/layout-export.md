# Area layout export format

The export of an area layout (PRD FR-10) is a single UTF-8 JSON document. It can be read with any JSON tool, without PaSaGo. Importing it (FR-10a) always adds a new layout; it never changes or replaces an existing one. Terms follow `GLOSSARY.md`.

The document contains no personal data: only names the Platform Admin gave to the layout and its areas, polygons, and references to pieces of public street data (OpenStreetMap). No participants, collections, tracks or positions are included.

## Structure (`format_version` 1)

```json
{
  "format": "pasago-area-layout",
  "format_version": 1,
  "name": "Gemeinde (Verein A)",
  "municipality": { "osm_relation_id": 424242, "name": "Musterhausen" },
  "street_data_version": 1,
  "areas": [
    { "id": 1, "name": "West", "polygon": [[7.9998, 46.999], [8.0006, 46.999], [8.0006, 47.002], [7.9998, 47.002]] },
    { "id": 2, "name": "Ost", "polygon": [[8.0006, 46.999], [8.004, 46.999], [8.004, 47.002], [8.0006, 47.002]] }
  ],
  "pieces": [
    { "way": 1001, "index": 0, "street": "Hauptstrasse", "length_m": 20.0, "area": 1 },
    { "way": 1002, "index": 0, "street": "Kurzgasse", "length_m": 12.5, "halves": { "left": 1, "right": 2 } },
    { "way": 1003, "index": 0, "street": "Mittelweg", "length_m": 20.0, "marking": "no_entrances" }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `format`, `format_version` | Always `"pasago-area-layout"` and `1`. A reader must refuse other values. |
| `name` | Name of the layout. |
| `municipality` | `osm_relation_id`: OpenStreetMap boundary relation of the municipality (identifies it); `name`: informational. |
| `street_data_version` | Number of the street data version (per municipality: 1, 2, 3, ...) the layout was drawn on. Pieces are only meaningful for this version. |
| `areas[].id` | Identifier inside this document (1, 2, 3, ...); not the database id. |
| `areas[].name`, `areas[].polygon` | Name and ring of `[lon, lat]` points in WGS 84 (open or closed ring, at least 3 points). |
| `pieces[]` | Only pieces that have an area, halves or a marking; every other piece of the version is unassigned and unmarked. A piece is identified by `way` (OSM way id of its street) and `index` (position of the piece within the street, from 0); each piece appears at most once. |
| `pieces[].street`, `length_m` | Informational (street name, length in metres); ignored on import. |
| `pieces[].area` | Id of the area the whole piece belongs to. Mutually exclusive with `halves`. |
| `pieces[].halves` | `left` and `right`: area ids (or `null`) of the two halves of a border piece. Left and right refer to the direction of the piece's geometry, which is the order of its points in the street data. |
| `pieces[].marking` | `no_entrances`, `not_relevant` or `not_drivable`. A marked piece is Excluded in this layout. Independent of `area`/`halves`. |

Unknown extra fields are ignored by the importer, so later versions may add fields without changing `format_version`; a change that alters the meaning of existing fields increments it.

## API (admin password required)

- `GET /api/admin/layouts/{id}/export`: the document, served as a download (`gebietsaufteilung.json`).
- `POST /api/admin/municipalities/{id}/layouts/import`: body is the document; responds `201` with the new layout. `400` if the document is invalid or does not fit the municipality; then nothing is stored.

## Import rules

- The municipality's `osm_relation_id` must equal the export's. A layout is imported onto the street data version with number `street_data_version`; if the municipality has no such version the import is rejected (a layout is never silently moved to another version, ADR 0005). Reviewing changed pieces when importing across versions is a later step (PRD FR-1a).
- Every piece reference must exist in that version, area ids must be unique and referenced areas must exist, polygons must be valid, markings known, and no piece may appear twice. Otherwise the whole import is rejected.
- The new layout gets the exported name; it is a separate layout and independent of the original.

Code: `crates/server/src/layout_format.rs` (format types and `export_layout`), `crates/server/src/store/layout_import.rs` (`Store::import_layout`), `crates/server/src/admin/layout_transfer.rs` (routes). Web: export and import controls in `web/src/Layouts.svelte`. Tests: `crates/server/tests/layout_export.rs` (round trip on the demo municipality), `e2e/tests/layout-transfer.spec.ts`.
