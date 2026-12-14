#!/usr/bin/env bash
# Regenerates tiles/musterhausen.pmtiles from the fictional fixture.
# Needs Docker and Python 3 (an `osmium` package is installed into a temporary venv).
# Repeatable: the same fixture and profile give the same tiles.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(dirname "$here")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --quiet osmium
"$work/venv/bin/python" "$here/fixture_to_pbf.py" \
  "$repo/crates/server/tests/fixtures/musterhausen_v1.json" "$work/musterhausen.osm.pbf"

# Bounding box around the fictional streets (the pbf written here has no bbox header).
docker run --rm -v "$work:/data" -v "$here:/profile:ro" ghcr.io/systemed/tilemaker:master \
  --input /data/musterhausen.osm.pbf --output /data/musterhausen.pmtiles \
  --bbox 7.998,46.998,8.004,47.002 \
  --config /profile/config.json --process /profile/process.lua

cp "$work/musterhausen.pmtiles" "$here/musterhausen.pmtiles"
echo "wrote $here/musterhausen.pmtiles"
