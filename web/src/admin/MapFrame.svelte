<script lang="ts">
  // A base map for the Platform Admin pages: our own PMTiles base map (ADR 0004) in a frame with
  //  - its OSM attribution (NFR-8) in a line BELOW the drawing area, not as a control over it, so a tap
  //    on the map is never swallowed by the attribution button,
  //  - zoom buttons of 44 px (pinch is not the only way to zoom), vertically centred at the right edge,
  //  - no rotation or tilt, which are easily triggered by accident on a tablet.
  import { onMount, type Snippet } from "svelte";
  import maplibregl from "maplibre-gl";
  import { Protocol } from "pmtiles";
  import { baseMapStyle, loadTilesUrl } from "../map";

  let {
    onmap,
    children,
    canvasProps = {},
    zoomButtons = true,
  }: {
    /** Called once with the map when its style has loaded. */
    onmap: (map: maplibregl.Map) => void;
    /** Overlays inside the frame (hints, messages). */
    children?: Snippet;
    /** Attributes of the drawing area (test ids, data attributes). */
    canvasProps?: Record<string, unknown>;
    zoomButtons?: boolean;
  } = $props();

  let element: HTMLDivElement;
  let map: maplibregl.Map | undefined;

  onMount(() => {
    // Registered once for the whole page and never removed: the admin pages show one map at a time,
    // and a page change must not pull the protocol away from the map that is created next.
    maplibregl.addProtocol("pmtiles", new Protocol().tile);
    let gone = false;
    void loadTilesUrl().then((tilesUrl) => {
      if (gone) return;
      map = new maplibregl.Map({
        container: element,
        style: baseMapStyle(tilesUrl),
        canvasContextAttributes: { antialias: true },
        center: [8.0, 47.0],
        zoom: 12,
        maxZoom: 22,
        attributionControl: false,
        dragRotate: false,
        pitchWithRotate: false,
        maxPitch: 0,
      });
      map.touchZoomRotate.disableRotation();
      map.keyboard.disableRotation();
      map.on("load", () => onmap(map!));
    });
    return () => {
      gone = true;
      map?.remove();
    };
  });
</script>

<div class="mapframe">
  <div class="canvas" bind:this={element} {...canvasProps}></div>
  {#if zoomButtons}
    <div class="zoom">
      <button type="button" class="btn icon" aria-label="Vergrössern" onclick={() => map?.zoomIn()}>+</button>
      <button type="button" class="btn icon" aria-label="Verkleinern" onclick={() => map?.zoomOut()}>−</button>
    </div>
  {/if}
  {@render children?.()}
  <div class="attribution">
    © <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a>-Mitwirkende
  </div>
</div>
