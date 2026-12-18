#!/usr/bin/env bash
# Local demo with the REAL OpenStreetMap data of three neighbouring municipalities in Aargau:
# Niederrohrdorf, Remetschwil and Oberrohrdorf. The demo start page (/#demo) shows them on one
# large-scale map; you pick the village to start in.
#
# The repository contains only fictional data (AGENTS.md), so this script downloads the real
# data on first run into the git-ignored folder local/ and derives everything there:
#   local/osm/       Geofabrik extract of Switzerland, per village the boundary, the cut
#                    extracts and the streets as Overpass-shaped JSON
#   local/tiles/<set>/   ONE PMTiles base map that covers all villages plus a margin (Tilemaker);
#                    <set> is the villages' slugs joined by "-"
#   local/pasago.sqlite   street data version 1 of every village (three municipalities)
# Later runs reuse what exists; delete a file (or all of local/) to rebuild it. The Switzerland
# extract (about 530 MB) is only needed while a village is prepared for the first time; delete it
# afterwards if disk space matters.
#
# Usage: scripts/demo-local.sh [run | up | prepare | stop]
#   run      (default) prepare, then run the demo server in the foreground (Ctrl-C stops it)
#   up       prepare, then run the demo server in the background (local/server.log, local/server.pid)
#   prepare  only download and derive the data
#   stop     stop the background server
#
# Needs Docker (osmium and Tilemaker run in containers), curl, and the toolchain from the README
# (Rust, Node with pnpm, wasm-bindgen). Data (c) OpenStreetMap contributors, ODbL (docs/base-map.md).
# Environment: PASAGO_DEMO_MUNICIPALITY (comma separated; default
# "Niederrohrdorf,Remetschwil,Oberrohrdorf"; a single name starts the demo straight in that village;
# each OSM boundary relation is looked up by name, admin_level=8), PASAGO_ADDRESS (default
# 127.0.0.1:3000), PASAGO_ADMIN_PASSWORD (default: a random one kept in local/admin-password).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export PATH="$HOME/.local/bin:$PATH"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"

names="${PASAGO_DEMO_MUNICIPALITY:-Niederrohrdorf,Remetschwil,Oberrohrdorf}"
address="${PASAGO_ADDRESS:-127.0.0.1:3000}"
# Margin around each municipality for the base map, in degrees (about 2 km).
margin=0.02
# Geofabrik's "latest" file for Switzerland (about 530 MB). One download, then reused.
source_url="https://download.geofabrik.de/europe/switzerland-latest.osm.pbf"

osm=local/osm
mkdir -p "$osm"

slugify() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9\n' '-'; }
IFS=, read -r -a villages <<< "$names"
slugs=()
for v in "${villages[@]}"; do slugs+=("$(slugify "$v")"); done
# One base map for all villages; its own folder, because the server serves the first *.pmtiles of its tiles directory.
set_slug="$(IFS=-; printf '%s' "${slugs[*]}")"
tiles="local/tiles/$set_slug"
mkdir -p "$tiles"

log() { printf '==> %s\n' "$*"; }

osmium() {
  docker run --rm --user "$(id -u):$(id -g)" -v "$root/local:/data" -v "$root/scripts:/scripts:ro" \
    pasago-osmium osmium "$@"
}

# Download of the Switzerland extract and the osmium image, once.
need_source() {
  if [ ! -f "$osm/switzerland-latest.osm.pbf" ]; then
    log "downloading $source_url (once; no personal data is sent)"
    # Resumable; a generic client name, no identifiers.
    curl --fail --location --continue-at - --user-agent "PaSaGo-demo-setup" \
      --output "$osm/switzerland-latest.osm.pbf.part" "$source_url"
    mv "$osm/switzerland-latest.osm.pbf.part" "$osm/switzerland-latest.osm.pbf"
  fi
  if ! docker image inspect pasago-osmium >/dev/null 2>&1; then
    log "building the osmium container image"
    printf 'FROM debian:stable-slim\nRUN apt-get update && apt-get install -y --no-install-recommends osmium-tool python3 && rm -rf /var/lib/apt/lists/*\n' \
      | docker build -q -t pasago-osmium - >/dev/null
  fi
}

# Boundary, bounding box and base map extract of one village (name $1, slug $2).
cut_village() {
  local name="$1" slug="$2"
  need_source

  log "looking up the boundary relation of $name (boundary=administrative, admin_level=8)"
  osmium tags-filter -R -O -f opl -o "/data/osm/$slug.candidates.opl" \
    "/data/osm/switzerland-latest.osm.pbf" "r/name=$name"
  # Tags are comma separated in the T field of an OPL line.
  local matches
  matches="$(grep -E "^r[0-9]+ " "$osm/$slug.candidates.opl" \
    | grep -F 'boundary=administrative' | grep -F 'admin_level=8' \
    | grep -E "[ ,]name=$name(,| |\$)" | cut -d' ' -f1 | tr -d r || true)"
  if [ "$(printf '%s\n' "$matches" | grep -c .)" != 1 ]; then
    echo "expected exactly one boundary relation named '$name', found: ${matches:-none}" >&2
    exit 1
  fi
  printf '%s\n' "$matches" > "$osm/$slug.relation"
  log "relation $matches"

  log "boundary polygon and bounding box of $name"
  osmium getid -r -O -o "/data/osm/$slug.boundary.osm.pbf" \
    "/data/osm/switzerland-latest.osm.pbf" "r$matches"
  osmium export -O -f geojson --geometry-types=polygon \
    -o "/data/osm/$slug.boundary.geojson" "/data/osm/$slug.boundary.osm.pbf"
  # "(minlon,minlat,maxlon,maxlat)" -> bbox with margin
  local bbox w s e n
  bbox="$(osmium fileinfo -e -g data.bbox "/data/osm/$slug.boundary.osm.pbf" | tr -d '()')"
  IFS=, read -r w s e n <<< "$bbox"
  printf '%s,%s,%s,%s\n' "$(awk "BEGIN{print $w-$margin}")" "$(awk "BEGIN{print $s-$margin}")" \
    "$(awk "BEGIN{print $e+$margin}")" "$(awk "BEGIN{print $n+$margin}")" > "$osm/$slug.bbox"

  log "cutting the base map extract of $name (bbox $(cat "$osm/$slug.bbox"))"
  osmium extract -O -b "$(cat "$osm/$slug.bbox")" \
    -o "/data/osm/$slug.osm.pbf" "/data/osm/switzerland-latest.osm.pbf"
}

# Streets of one village inside its boundary, in the Overpass JSON shape (slug $1).
village_streets() {
  local slug="$1"
  log "streets inside the boundary of $slug, in the Overpass JSON shape"
  # Same classes as server::overpass (docs/street-import.md); ways crossing the border are kept whole.
  osmium extract -O -p "/data/osm/$slug.boundary.geojson" --strategy complete_ways \
    -o "/data/osm/$slug.inside.osm.pbf" "/data/osm/$slug.osm.pbf"
  osmium tags-filter -O -o "/data/osm/$slug.highways.osm.pbf" "/data/osm/$slug.inside.osm.pbf" \
    "w/highway=primary,secondary,tertiary,unclassified,residential,living_street,service,pedestrian,primary_link,secondary_link,tertiary_link"
  osmium export -O -f geojsonseq -x print_record_separator=false -a type,id --geometry-types=linestring \
    -o "/data/osm/$slug.highways.geojsonseq" "/data/osm/$slug.highways.osm.pbf"
  docker run --rm --user "$(id -u):$(id -g)" -v "$root/local:/data" -v "$root/scripts:/scripts:ro" \
    pasago-osmium sh -c "python3 -I /scripts/osm_to_overpass_json.py < /data/osm/$slug.highways.geojsonseq > /data/osm/$slug.streets.json.part"
  mv "$osm/$slug.streets.json.part" "$osm/$slug.streets.json"
}

# Whether the database already has the municipality with this OSM relation (relation $1).
imported() {
  [ -f local/pasago.sqlite ] && python3 -I -c '
import sqlite3, sys
row = sqlite3.connect("file:local/pasago.sqlite?mode=ro", uri=True).execute(
    "SELECT 1 FROM municipality WHERE osm_relation_id = ?", (int(sys.argv[1]),)).fetchone()
sys.exit(0 if row else 1)' "$1" 2>/dev/null
}

prepare() {
  command -v docker >/dev/null || { echo "Docker is needed (osmium and Tilemaker run in containers)" >&2; exit 1; }

  local i name slug
  for i in "${!villages[@]}"; do
    name="${villages[$i]}"; slug="${slugs[$i]}"
    if [ ! -f "$osm/$slug.osm.pbf" ] || [ ! -f "$osm/$slug.relation" ] || [ ! -f "$osm/$slug.boundary.geojson" ]; then
      cut_village "$name" "$slug"
    fi
    if [ ! -f "$osm/$slug.streets.json" ]; then
      village_streets "$slug"
    fi
  done

  # One extract and one base map for all villages: the union of the cut extracts and of their bounding boxes.
  if ! ls "$tiles"/*.pmtiles >/dev/null 2>&1; then
    if ! docker image inspect pasago-osmium >/dev/null 2>&1; then need_source; fi
    local inputs=() bbox="" w s e n
    for slug in "${slugs[@]}"; do inputs+=("/data/osm/$slug.osm.pbf"); done
    if [ "${#slugs[@]}" -gt 1 ]; then
      log "merging the extracts of ${villages[*]}"
      osmium merge -O -o "/data/osm/$set_slug.osm.pbf" "${inputs[@]}"
      region="$osm/$set_slug.osm.pbf"
    else
      region="$osm/${slugs[0]}.osm.pbf"
    fi
    local boxes=()
    for slug in "${slugs[@]}"; do boxes+=("$osm/$slug.bbox"); done
    bbox="$(cat "${boxes[@]}" | awk -F, 'NR==1{w=$1;s=$2;e=$3;n=$4}
      {if($1<w)w=$1;if($2<s)s=$2;if($3>e)e=$3;if($4>n)n=$4} END{printf "%s,%s,%s,%s", w,s,e,n}')"
    log "building the PMTiles base map of all villages with Tilemaker (bbox $bbox)"
    docker run --rm --user "$(id -u):$(id -g)" -v "$root/local:/data" -v "$root/tiles:/profile:ro" \
      ghcr.io/systemed/tilemaker:master \
      --input "/data/${region#local/}" --output "/data/tiles/$set_slug/$set_slug.pmtiles" --bbox "$bbox" \
      --config /profile/config.json --process /profile/process.lua
  fi

  if [ ! -d web/dist-demo ]; then
    log "building the demo flavour of the web page"
    pnpm install --frozen-lockfile
    pnpm --filter web build:demo
  fi

  log "building the server (demo feature, release)"
  cargo build --release -p server --features demo

  for i in "${!villages[@]}"; do
    name="${villages[$i]}"; slug="${slugs[$i]}"
    relation="$(cat "$osm/$slug.relation")"
    if ! imported "$relation"; then
      log "importing the street data of $name"
      target/release/server import --relation "$relation" --name "$name" \
        --db local/pasago.sqlite --file "$osm/$slug.streets.json"
    fi
  done
  if [ ! -f local/admin-password ]; then
    (umask 077; head -c 18 /dev/urandom | base64 | tr -d '/+=' > local/admin-password)
  fi
}

serve_env() {
  export PASAGO_DEMO=1 PASAGO_DEMO_MUNICIPALITY="$names" PASAGO_ADDRESS="$address"
  export PASAGO_WEB_DIR=web/dist-demo PASAGO_TILES_DIR="$tiles" PASAGO_DB=local/pasago.sqlite
  export PASAGO_ADMIN_PASSWORD="${PASAGO_ADMIN_PASSWORD:-$(cat local/admin-password)}"
}

case "${1:-run}" in
  prepare) prepare ;;
  run)
    prepare
    serve_env
    log "demo on http://$address/#demo (admin password in local/admin-password)"
    exec target/release/server
    ;;
  up)
    prepare
    serve_env
    nohup setsid target/release/server > local/server.log 2>&1 < /dev/null &
    echo $! > local/server.pid
    log "demo on http://$address/#demo, pid $(cat local/server.pid), log local/server.log; stop with scripts/demo-local.sh stop"
    ;;
  stop)
    if [ -f local/server.pid ] && kill "$(cat local/server.pid)" 2>/dev/null; then
      rm -f local/server.pid
      log "stopped"
    else
      echo "no running background server (local/server.pid)" >&2
    fi
    ;;
  *) sed -n '2,32p' "$0"; exit 2 ;;
esac
