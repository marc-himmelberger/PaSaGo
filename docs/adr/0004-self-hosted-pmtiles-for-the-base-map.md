---
status: accepted
---

# The base map is served as self-generated PMTiles

The public OpenStreetMap tile servers must not be used for a production app, and offline tolerance needs map data that can be pre-loaded. We generate vector tiles from OpenStreetMap data as PMTiles for the area around each municipality and serve them ourselves, rendered with MapLibre GL JS. Tile generation is done by an external tool in the import pipeline, not in Rust. The map shows the OpenStreetMap attribution required by the ODbL license.
