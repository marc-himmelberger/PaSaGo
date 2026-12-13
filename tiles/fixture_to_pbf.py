"""Converts the fictional Overpass fixture (Musterhausen) into an .osm.pbf file.

Real municipalities do not need this: there the .osm.pbf is an extract
downloaded from an OpenStreetMap mirror (see docs/base-map.md). This script
only exists because the repository may contain fictional data only and the
public Overpass servers are not reachable from the development machine.

Usage: python fixture_to_pbf.py <fixture.json> <out.osm.pbf>
Needs the `osmium` Python package.
"""

import json
import sys

import osmium


def main(fixture_path: str, out_path: str) -> None:
    with open(fixture_path, encoding="utf-8") as f:
        elements = json.load(f)["elements"]

    writer = osmium.SimpleWriter(out_path, overwrite=True)
    node_ids: dict[tuple[float, float], int] = {}

    def node(lat: float, lon: float) -> int:
        key = (lat, lon)
        if key not in node_ids:
            node_ids[key] = len(node_ids) + 1
            writer.add_node(osmium.osm.mutable.Node(id=node_ids[key], location=(lon, lat)))
        return node_ids[key]

    ways = []
    for element in elements:
        refs = [node(p["lat"], p["lon"]) for p in element["geometry"]]
        ways.append((element["id"], refs, element.get("tags", {})))

    # A fictional park south-west of the streets, a closed way.
    park = [(46.9997, 7.9996), (46.9997, 8.0004), (46.99995, 8.0004), (46.99995, 7.9996)]
    park_refs = [node(lat, lon) for lat, lon in park]
    ways.append((9001, park_refs + park_refs[:1], {"leisure": "park", "name": "Musterpark"}))

    for way_id, refs, tags in ways:
        writer.add_way(osmium.osm.mutable.Way(id=way_id, nodes=refs, tags=tags))
    writer.close()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
