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
| `areas[].border` | Optional. The points the area was drawn with: `[{"lon", "lat", "snapped"}]`. `snapped` points lie on a street end or junction and are joined to the next snapped point along the streets; the other points by straight lines. The polygon stays the truth for which pieces are in the area; this only restores how it was drawn (ADR 0006). Absent for plain polygons and exports of earlier versions. |
| `pieces[]` | Only pieces that have an area, halves or a marking; every other piece of the version is unassigned and unmarked. A piece is identified by `way` (OSM way id of its street) and `index` (position of the piece within the street, from 0); each piece appears at most once. |
| `pieces[].street`, `length_m` | Street name and length in metres. `street` is also used to find the piece again on a newer street data version; `length_m` is informational. |
| `pieces[].geometry` | Optional. Points `[lon, lat]` of the piece. Lets an import onto a newer street data version find the piece again (see below). Without it, the importer can only compare if its database still has the version the export was drawn on. |
| `pieces[].area` | Id of the area the whole piece belongs to. Mutually exclusive with `halves`. |
| `pieces[].halves` | `left` and `right`: area ids (or `null`) of the two halves of a border piece. Left and right refer to the direction of the piece's geometry, which is the order of its points in the street data. |
| `pieces[].marking` | `no_entrances`, `not_relevant` or `not_drivable`. A marked piece is Excluded in this layout. Independent of `area`/`halves`. |

Unknown extra fields are ignored by the importer, so later versions may add fields without changing `format_version`; a change that alters the meaning of existing fields increments it.

## API (admin password required)

- `GET /api/admin/layouts/{id}/export`: the document, served as a download (`gebietsaufteilung.json`).
- `POST /api/admin/municipalities/{id}/layouts/import[?version=<number>]`: body is the document; responds `201` with the new layout (as `GET /layouts/{id}`) plus `review` (see below). `version` is the number of the street data version to create the layout on; default is the version the export was drawn on. `400` if the document is invalid or does not fit the municipality; then nothing is stored.

## Import rules

- The municipality's `osm_relation_id` must equal the export's. A layout is imported onto the street data version with number `street_data_version`; if the municipality has no such version the import is rejected. A layout is never silently moved to another version (ADR 0005): only if the caller asks for another version (`?version=`; the admin page always asks for the latest) the layout is created there, see the next section.
- Every piece reference must exist in that version, area ids must be unique and referenced areas must exist, polygons must be valid, markings known, and no piece may appear twice. Otherwise the whole import is rejected.
- The new layout gets the exported name; if the municipality already has a layout of that name (ignoring case and surrounding blanks), the name gets the suffix " (2)", " (3)", ... (the first free one), as for creating and renaming layouts. Besides that, it is a separate layout and independent of the original.

Code: `crates/server/src/layout_format.rs` (format types and `export_layout`), `crates/server/src/store/layout_import.rs` (`Store::import_layout`), `crates/server/src/admin/layout_transfer.rs` (routes). Web: export and import controls in `web/src/admin/LayoutList.svelte`. Tests: `crates/server/tests/layout_export.rs` (round trip on the demo municipality), `e2e/tests/layout-transfer.spec.ts`.

## Import onto a newer street data version (PRD FR-1a)

Piece ids `(way, index)` are not stable across street data versions (ways are split or renumbered), so a piece of the export is found again by comparing street name and geometry (`domain::match_pieces`): same street name, same length and same shape within 1 m, in either direction. Assignments, halves (swapped if the new piece runs the other way round) and markings of found pieces carry over to the new version's pieces.

A piece without counterpart is a **changed piece**: the street was renamed, moved, resized or removed. It is not assigned in the new layout. The response lists them in `review`:

```json
{ "from_version": 1, "to_version": 2,
  "changed": [{ "way": 1002, "index": 0, "street": "Kurzgasse", "length_m": 18.0, "areas": ["West", "Ost"], "marking": null }] }
```

`areas` are the names of the areas the piece or its halves belonged to in the export. The review is only returned by the import; it is not stored. New streets in the newer version are not listed (the export does not say which pieces were unassigned on purpose), they are simply unassigned. Existing layouts, versions and collections are not changed. Code: `Store::import_layout_reviewed` (`import_layout` is the same-version shortcut). The e2e test `e2e/tests/layout-review.spec.ts` uses the fake Overpass API, which serves version 2 of the demo streets from the second import of a municipality on.
