# Street data import

Notes for working on and building on the street data import (PRD FR-1, FR-1a, FR-2; ADR 0002, 0005). Terms follow `GLOSSARY.md`.

## Usage

```
cargo run -p server -- import --relation <OSM relation id> --name <municipality> [--db pasago.sqlite] [--overpass <url>]
```

Instead of `--overpass` the streets can come from a file: `--file <streets.json>` (`server::import::FileSource`) reads the Overpass `out geom` JSON shape described below from disk and does not touch the network. `scripts/demo-local.sh` produces such a file from a Geofabrik extract (`scripts/osm_to_overpass_json.py`, the same `highway` classes and exclusions as the query; ways crossing the boundary are kept whole, as with the Overpass query) and so avoids Overpass completely; see docs/base-map.md. The file is the municipality, so `--relation` only labels it.

Every run stores a new street data version (1, 2, 3, ...) of the municipality; existing versions are never changed. A failed or empty import stores nothing. The same import is available to the Platform Admin over HTTP, see `docs/admin-access.md`.

## Where things live

- `domain::divide_street` / `domain::piece_lengths` / `domain::polyline_length_m`: piece division and geometry (pure, also WASM). `domain::Coord` is a WGS 84 position.
- `server::overpass`: Overpass query (`query`) and parser (`parse_response`). The only place that knows the Overpass format.
- `server::import`: `import_municipality(store, source, municipality)`, the `StreetSource` trait (`OverpassSource` for the network; tests use a canned answer).
- `server::store`: SQLite behind `Store` (`create_version`, `municipalities`, `versions`, `pieces`). No SQL outside this module. Tables: `municipality`, `street_data_version`, `piece`.
- Test data: the fictional municipality "Musterhausen" in `crates/server/tests/fixtures/musterhausen_v1.json` and `_v2.json` (v2 has a split, a renamed, a new and a removed street).

## Decisions

- A municipality is identified by the id of its OSM boundary relation (`admin_level=8` in Switzerland). The Overpass area id is `3600000000 + relation id`. Selecting by relation id avoids ambiguity of names.
- The unit of import is the OSM way. A piece is identified within a version by `(osm_way_id, index)`. This is not stable across versions (ways get split or renumbered), so the review of changed pieces on layout import (FR-1a) compares street name and geometry, not ids (`domain::match_pieces`, see `docs/layout-export.md`).
- Tolerance: ways without name are kept (name is `NULL`); ways with fewer than two distinct points are dropped; repeated points are ignored; a source without any usable street, an unparsable answer or an Overpass `remark` (timeout, runtime error) fails the import instead of creating an empty version.
- Not done here: **street sections** (street between two intersections, glossary) are not modelled; an OSM way can span several. Needed for manual ticking (M5), where the intersection splitting has to be done (nodes shared by several ways).
- Not done here: restricting pieces to the municipality boundary. The query uses the boundary area, so ways crossing the border are included whole.

## Overpass query

```
[out:json][timeout:120];
area(id:3600000000 + <relation id>)->.municipality;
way(area.municipality)["highway"~"^(primary|secondary|tertiary|unclassified|residential|living_street|service|pedestrian|primary_link|secondary_link|tertiary_link)$"]
  ["access"!~"^(private|no)$"]["service"!~"^(driveway|parking_aisle)$"];
out geom tags;
```

(The actual text is built by `server::overpass::query`.) `out geom` returns the coordinates of each way's nodes inline, so one request is enough.

**Verification status:** parsing is verified against the fixture, which follows the documented `out geom` JSON shape (`elements[]` with `type`, `id`, `tags`, `geometry[{lat, lon}]`). The query itself was **not** run against a live server: the public instance `overpass-api.de` answered with a permanent ban for the development machine's address, and the other public mirrors tried (`overpass.kumi.systems`, `overpass.private.coffee`, `overpass.openstreetmap.fr`) were broken or restricted. Run the import once from a normal connection (or a self-hosted/commercial Overpass, via `--overpass`) with a real relation id and check that pieces are plausible before relying on it. Use a descriptive User-Agent (set in `OverpassSource`) and import rarely: imports are one-time per version, not live queries (ADR 0005).

## For later tickets

- PMTiles (#3): generate from an OSM extract with Tilemaker or Planetiler, not from this import. The map should draw pieces from the stored geometry of a street data version (`Store::pieces`, geometry as `[lon, lat]`) as a layer on top of the base map.
- Piece status, area layouts and collections reference `piece` rows of one version (`version_id`, `id`), never a later version (ADR 0005).
