#!/usr/bin/env python3
"""Turns line-delimited GeoJSON of OSM ways (`osmium export -f geojsonseq`) into the Overpass
JSON shape (`out geom`, see docs/street-import.md) that `server import --file` reads.

Usage: osm_to_overpass_json.py < ways.geojsonseq > streets.json

It applies the street selection of the Overpass query (`server::overpass::query`): the
`highway` classes, and no private/no-access ways, driveways or parking aisles. The `highway`
classes are therefore pre-filtered by `osmium tags-filter` in demo-local.sh with the same list;
this script checks them again so the two cannot drift silently.
Standard library only.
"""
import json
import re
import sys

HIGHWAY = {
    "primary", "secondary", "tertiary", "unclassified", "residential", "living_street",
    "service", "pedestrian", "primary_link", "secondary_link", "tertiary_link",
}


def way_id(feature):
    props = feature.get("properties") or {}
    raw = props.get("@id", feature.get("id"))
    match = re.fullmatch(r"w?(\d+)", str(raw))
    return int(match.group(1)) if match else None


def keep(tags):
    return (
        tags.get("highway") in HIGHWAY
        and tags.get("access") not in ("private", "no")
        and tags.get("service") not in ("driveway", "parking_aisle")
    )


def main():
    elements = []
    for line in sys.stdin:
        line = line.strip("\x1e \r\n")
        if not line:
            continue
        feature = json.loads(line)
        geometry = feature.get("geometry") or {}
        wid = way_id(feature)
        tags = {k: v for k, v in (feature.get("properties") or {}).items() if not k.startswith("@")}
        if wid is None or geometry.get("type") != "LineString" or not keep(tags):
            continue
        elements.append({
            "type": "way",
            "id": wid,
            "tags": tags,
            "geometry": [{"lat": lat, "lon": lon} for lon, lat in geometry["coordinates"]],
        })
    if not elements:
        sys.exit("no streets in the input (did the filter drop the nodes?)")
    json.dump({"elements": elements}, sys.stdout, ensure_ascii=False, separators=(",", ":"))
    sys.stdout.write("\n")
    print(f"{len(elements)} streets", file=sys.stderr)


if __name__ == "__main__":
    main()
