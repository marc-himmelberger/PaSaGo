<script lang="ts">
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { loadDomain } from "./domain";

  // Demo street for the smoke test; fictional.
  const STREET_LENGTH_M = 100;

  let mapElement: HTMLDivElement;
  let mapReady = $state(false);
  let pieces = $state<number[] | null>(null);

  onMount(() => {
    // Empty map: a style with only a background, no tile source yet (M1 adds the base map).
    const map = new maplibregl.Map({
      container: mapElement,
      style: {
        version: 8,
        sources: {},
        layers: [{ id: "background", type: "background", paint: { "background-color": "#e8eef2" } }],
      },
      center: [8.54, 47.37],
      zoom: 12,
    });
    map.on("load", () => (mapReady = true));

    loadDomain().then((domain) => (pieces = domain.pieceLengths(STREET_LENGTH_M)));

    return () => map.remove();
  });
</script>

<div class="map" bind:this={mapElement} data-testid="map" data-ready={mapReady}></div>
<p class="overlay" data-testid="piece-division">
  {#if pieces}
    Strasse von {STREET_LENGTH_M} m: {pieces.length} Stücke
  {:else}
    Lädt …
  {/if}
</p>

<style>
  :global(html, body) { margin: 0; height: 100%; font-family: system-ui, sans-serif; }
  .map { position: fixed; inset: 0; }
  .overlay { position: fixed; top: 0.5rem; left: 0.5rem; margin: 0; padding: 0.4rem 0.6rem; background: white; border-radius: 4px; z-index: 1; }
</style>
