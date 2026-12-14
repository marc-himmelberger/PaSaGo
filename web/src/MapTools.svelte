<script lang="ts">
  // Buttons on the map, at the right edge above the sheet (so they move with it, brief rules 42, 43):
  // zoom in and out (pinching is not the only way), the legend, and the explicit switch to the
  // "Ziehen" marking mode (see Marking.svelte). All 48 px.
  import type maplibregl from "maplibre-gl";
  import Legend from "./Legend.svelte";

  let {
    map,
    tool = $bindable("tap"),
    closed,
    follow = $bindable(false),
    canFollow = false,
  }: {
    map: maplibregl.Map | undefined;
    tool?: "tap" | "drag";
    closed: boolean;
    /** The map follows the own vehicle (on while a position is shared, off after a manual pan). */
    follow?: boolean;
    canFollow?: boolean;
  } = $props();

  let legend = $state(false);
</script>

<div class="tools" data-testid="map-tools">
  {#if legend}
    <div class="legend-card" data-testid="legend-card">
      <Legend />
    </div>
  {/if}
  {#if !closed}
    <button
      type="button"
      class="mode"
      class:on={tool === "drag"}
      aria-pressed={tool === "drag"}
      data-testid="map-tool-drag"
      onclick={() => (tool = tool === "drag" ? "tap" : "drag")}
    >
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path d="M4 18 L20 6" stroke="currentColor" stroke-width="3" stroke-linecap="round" /><circle cx="4" cy="18" r="2.6" fill="currentColor" /><circle cx="20" cy="6" r="2.6" fill="currentColor" /></svg>
      <span>Ziehen</span>
    </button>
  {/if}
  {#if canFollow}
    <button
      type="button"
      class="mode"
      class:on={follow}
      aria-pressed={follow}
      data-testid="follow-toggle"
      onclick={() => (follow = !follow)}
    >
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><circle cx="12" cy="12" r="4" fill="currentColor" /><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="2.4" /><path d="M12 1v4M12 19v4M1 12h4M19 12h4" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" /></svg>
      <span>Zentrieren</span>
    </button>
  {/if}
  <button type="button" class="round" aria-label="Legende" aria-pressed={legend} data-testid="legend-toggle" onclick={() => (legend = !legend)}>
    <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path d="M4 7h4M4 12h4M4 17h4M11 7h9M11 12h9M11 17h9" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" /></svg>
  </button>
  <div class="zoom">
    <button type="button" class="round" aria-label="Hineinzoomen" data-testid="zoom-in" onclick={() => map?.zoomIn()}>
      <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" /></svg>
    </button>
    <button type="button" class="round" aria-label="Herauszoomen" data-testid="zoom-out" onclick={() => map?.zoomOut()}>
      <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path d="M5 12h14" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" /></svg>
    </button>
  </div>
</div>

<style>
  .tools {
    position: fixed;
    z-index: 16;
    right: calc(8px + env(safe-area-inset-right, 0px));
    bottom: calc(var(--dock-h) + var(--lift) + 12px);
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .tools {
      bottom: calc(16px + env(safe-area-inset-bottom, 0px));
    }
  }
  button {
    background: #fff;
    border-color: #14202b;
    color: #14202b;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4);
  }
  .round {
    width: 48px;
    height: 48px;
    padding: 0;
    border-radius: 24px;
  }
  .zoom {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .mode {
    height: 48px;
    padding: 0 14px 0 12px;
    border-radius: 24px;
  }
  .mode.on,
  .round[aria-pressed="true"] {
    background: #0b5cad;
    border-color: #0b5cad;
    color: #fff;
  }
  .legend-card {
    padding: 10px 14px;
    border-radius: 14px;
    background: #fff;
    border: 2px solid #14202b;
    box-shadow: 0 3px 10px rgba(0, 0, 0, 0.4);
  }
</style>
