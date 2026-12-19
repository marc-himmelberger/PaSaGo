<script lang="ts">
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { Protocol } from "pmtiles";
  import { loadDomain } from "./domain";
  import { STATUSES, baseMapStyle, loadTilesUrl, pieceLayers } from "./map";

  // Demo street for the smoke test; fictional.
  const STREET_LENGTH_M = 100;

  let mapElement: HTMLDivElement;
  let mapReady = $state(false);
  let baseMapDrawn = $state(false);
  let pieceCount = $state(0);
  let municipality = $state("");
  let pieces = $state<number[] | null>(null);

  type Municipality = { id: number; name: string };
  type Piece = { geometry: { coordinates: [number, number][] } };
  type PieceCollection = { type: "FeatureCollection"; features: Piece[] };

  function bounds(collection: PieceCollection): maplibregl.LngLatBoundsLike | null {
    const points = collection.features.flatMap((f) => f.geometry.coordinates);
    if (points.length === 0) return null;
    const lons = points.map((p) => p[0]);
    const lats = points.map((p) => p[1]);
    return [
      [Math.min(...lons), Math.min(...lats)],
      [Math.max(...lons), Math.max(...lats)],
    ];
  }

  onMount(() => {
    const protocol = new Protocol();
    maplibregl.addProtocol("pmtiles", protocol.tile);
    let map: maplibregl.Map | undefined;
    let gone = false;
    void loadTilesUrl().then((tilesUrl) => {
      if (!gone) map = drawMap(tilesUrl);
    });

    loadDomain().then((domain) => (pieces = domain.pieceLengths(STREET_LENGTH_M)));

    return () => {
      gone = true;
      map?.remove();
      maplibregl.removeProtocol("pmtiles");
    };
  });

  function drawMap(tilesUrl: string): maplibregl.Map {
    const map = new maplibregl.Map({
      container: mapElement,
      style: baseMapStyle(tilesUrl),
      canvasContextAttributes: { antialias: true },
      center: [8.0, 47.0],
      zoom: 12,
      maxZoom: 22,
    });
    map.on("load", async () => {
      mapReady = true;
      const list: Municipality[] = await (await fetch("/api/municipalities")).json();
      if (list.length === 0) return;
      municipality = list[0].name;
      const collection: PieceCollection = await (
        await fetch(`/api/municipalities/${list[0].id}/pieces`)
      ).json();
      map.addSource("pieces", { type: "geojson", data: collection as never });
      for (const layer of pieceLayers()) map.addLayer(layer);
      pieceCount = collection.features.length;
      const box = bounds(collection);
      if (box) map.fitBounds(box, { padding: 60, animate: false });
    });
    map.on("idle", () => {
      baseMapDrawn =
        map.getSource("basemap") !== undefined &&
        map.querySourceFeatures("basemap", { sourceLayer: "transportation" }).length > 0;
    });

    return map;
  }
</script>

<div
  class="map"
  bind:this={mapElement}
  data-testid="map"
  data-ready={mapReady}
  data-basemap={baseMapDrawn}
  data-pieces={pieceCount}
></div>
<p class="overlay" data-testid="piece-division">
  {#if pieces}
    Strasse von {STREET_LENGTH_M} m: {pieces.length} Stücke
  {:else}
    Lädt …
  {/if}
</p>
<p class="municipality" data-testid="municipality">{municipality}</p>
<ul class="legend">
  {#each STATUSES as status (status.id)}
    <li data-testid="legend-{status.id}">
      <span class="swatch" style="background: {status.color}"></span>{status.label}
    </li>
  {/each}
</ul>

<style>
  :global(html, body) { margin: 0; height: 100%; font-family: system-ui, sans-serif; }
  .map { position: fixed; inset: 0; }
  .overlay, .municipality, .legend { position: fixed; margin: 0; padding: 0.4rem 0.6rem; background: white; border-radius: 4px; z-index: 1; }
  .overlay { top: 0.5rem; left: 0.5rem; }
  .municipality { top: 0.5rem; right: 0.5rem; font-weight: 600; }
  .municipality:empty { display: none; }
  .legend { left: 0.5rem; bottom: 2rem; list-style: none; }
  .swatch { display: inline-block; width: 1.6rem; height: 0.35rem; margin-right: 0.5rem; vertical-align: middle; border-radius: 2px; }
</style>
