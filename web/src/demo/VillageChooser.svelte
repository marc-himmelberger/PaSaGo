<script lang="ts">
  // Demo start with several municipalities (PRD FR-42): a full-screen map shows them all, a tap selects
  // one, and a panel (bottom on a phone, right on a laptop) offers its area layouts with the embedded
  // layout editor and the button that starts the demo. Presentation only; the layouts, their pieces and
  // the demo collection come from the server (ADR 0001). Demo builds only (PRD FR-43).
  import maplibregl from "maplibre-gl";
  import "../admin/admin.css";
  import LayoutList from "../admin/LayoutList.svelte";
  import MapFrame from "../admin/MapFrame.svelte";
  import Toast from "../admin/Toast.svelte";
  import type { Layout } from "../admin/types";
  import LayoutEditor from "../LayoutEditor.svelte";
  import { demoAdminApi, type DemoMunicipality } from "./demoApi";

  let {
    municipalities,
    starting,
    message,
    onstart,
    onwatch,
  }: {
    municipalities: DemoMunicipality[];
    /** A demo collection is being made. */
    starting: boolean;
    message: string;
    /** Start the demo on this municipality; `layout` null: the demo layout made from the data. */
    onstart: (municipality: number, layout: number | null) => void;
    /** Watch a simulation on this municipality (Show Mode). */
    onwatch: (municipality: number, layout: number | null) => void;
  } = $props();

  const PLAIN = "#e8590c";
  const CHOSEN = "#1b5fd1";
  /** A tap counts if it is within this many pixels of the village: 44 px touch targets. */
  const REACH_PX = 22;

  let map = $state<maplibregl.Map>();
  let selectedId = $state<number | null>(null);
  let choice = $state<number | null>(null);
  let editing = $state<Layout | null>(null);
  let layoutCount = $state(0);

  const selected = $derived(municipalities.find((m) => m.id === selectedId));

  const DEMO_LAYOUT_TEXT = {
    border_streets: "Vier Gebiete um den Kreisel von Mellingerstrasse und Bremgartenstrasse, die Strassen halbiert",
    quadrants: "Vier Viertel der Gemeinde",
    strips: "Drei Streifen",
  };

  function bounds(list: DemoMunicipality[]): maplibregl.LngLatBoundsLike {
    const b = list.reduce(
      (a, m) => [Math.min(a[0], m.bounds[0]), Math.min(a[1], m.bounds[1]), Math.max(a[2], m.bounds[2]), Math.max(a[3], m.bounds[3])],
      [Infinity, Infinity, -Infinity, -Infinity],
    );
    return [b[0], b[1], b[2], b[3]];
  }

  function fitAll(animate: boolean) {
    map?.fitBounds(bounds(municipalities), { padding: { top: 56, bottom: 32, left: 24, right: 64 }, duration: animate ? 300 : 0, maxZoom: 14 });
  }

  function select(id: number) {
    selectedId = id;
    choice = null;
    layoutCount = 0;
  }

  function onMap(m: maplibregl.Map) {
    const features = municipalities.map((v) => ({
      type: "Feature" as const,
      properties: { id: v.id, name: v.name },
      geometry: { type: "Polygon" as const, coordinates: [[...v.outline, v.outline[0]]] },
    }));
    const points = municipalities.map((v) => ({
      type: "Feature" as const,
      properties: { id: v.id, name: v.name },
      geometry: { type: "Point" as const, coordinates: [v.centre.lon, v.centre.lat] },
    }));
    m.addSource("villages", { type: "geojson", data: { type: "FeatureCollection", features } });
    m.addSource("village-points", { type: "geojson", data: { type: "FeatureCollection", features: points } });
    const colour = (sel: number | null) => ["case", ["==", ["get", "id"], sel ?? -1], CHOSEN, PLAIN];
    m.addLayer({ id: "villages-fill", type: "fill", source: "villages", paint: { "fill-color": colour(null) as never, "fill-opacity": 0.16 } });
    m.addLayer({
      id: "villages-line",
      type: "line",
      source: "villages",
      layout: { "line-join": "round" },
      paint: { "line-color": colour(null) as never, "line-width": 3, "line-dasharray": [2, 1.5] },
    });
    m.addLayer({
      id: "villages-point",
      type: "circle",
      source: "village-points",
      paint: { "circle-radius": 9, "circle-color": colour(null) as never, "circle-stroke-color": "#fff", "circle-stroke-width": 3 },
    });
    m.addLayer({
      id: "villages-label",
      type: "symbol",
      source: "village-points",
      layout: {
        "text-field": ["get", "name"],
        "text-font": ["Noto Sans Bold"],
        "text-size": 17,
        "text-anchor": "top",
        "text-offset": [0, 0.9],
        "text-allow-overlap": true,
        "text-ignore-placement": true,
      },
      paint: { "text-color": "#1b2430", "text-halo-color": "#fff", "text-halo-width": 2.2 },
    });
    // A tap selects the municipality whose point is nearest, within REACH_PX (or a tap inside its outline).
    m.on("click", (e) => {
      const { x, y } = e.point;
      const hits = m.queryRenderedFeatures(
        [
          [x - REACH_PX, y - REACH_PX],
          [x + REACH_PX, y + REACH_PX],
        ],
        { layers: ["villages-fill", "villages-point", "villages-label"] },
      );
      const ids = new Set(hits.map((h) => h.properties?.id as number));
      let best: { id: number; d: number } | undefined;
      for (const v of municipalities.filter((v) => ids.has(v.id))) {
        const p = m.project([v.centre.lon, v.centre.lat]);
        const d = Math.hypot(p.x - x, p.y - y);
        if (!best || d < best.d) best = { id: v.id, d };
      }
      if (best) select(best.id);
    });
    m.on("mouseenter", "villages-fill", () => (m.getCanvas().style.cursor = "pointer"));
    m.on("mouseleave", "villages-fill", () => (m.getCanvas().style.cursor = ""));
    fitAll(false);
    map = m;
  }

  // Selected municipality: blue, the others orange; colour is not the only cue (heavier outline).
  $effect(() => {
    const m = map;
    if (!m) return;
    const colour = ["case", ["==", ["get", "id"], selectedId ?? -1], CHOSEN, PLAIN] as never;
    m.setPaintProperty("villages-fill", "fill-color", colour);
    m.setPaintProperty("villages-fill", "fill-opacity", ["case", ["==", ["get", "id"], selectedId ?? -1], 0.28, 0.14] as never);
    m.setPaintProperty("villages-line", "line-color", colour);
    m.setPaintProperty("villages-line", "line-width", ["case", ["==", ["get", "id"], selectedId ?? -1], 5, 3] as never);
    m.setPaintProperty("villages-point", "circle-color", colour);
    m.setPaintProperty("villages-point", "circle-radius", ["case", ["==", ["get", "id"], selectedId ?? -1], 12, 9] as never);
  });

  // The panel changes the size of the map; keep every municipality in view.
  $effect(() => {
    void selectedId;
    if (map) setTimeout(() => fitAll(true), 50);
  });

  function layoutsChanged(_count: number, layouts: Layout[]) {
    layoutCount = layouts.length;
    if (choice !== null && !layouts.some((l) => l.id === choice)) choice = null;
  }
</script>

<div class="adm start" data-testid="village-chooser">
  {#if editing && selected}
    <div class="editor-page" data-testid="embedded-editor">
      <LayoutEditor layoutId={editing.id} municipalityId={selected.id} municipalityName={selected.name} api={demoAdminApi} onclose={() => (editing = null)} />
    </div>
  {:else}
    <div class="mapside">
      <MapFrame onmap={onMap} canvasProps={{ "data-testid": "village-map", "data-ready": map !== undefined, "data-selected": selectedId ?? "" }}>
        {#if !selected}
          <p class="overlay" data-testid="village-hint">Tippe auf eine Gemeinde, um die Demo dort zu starten.</p>
        {/if}
      </MapFrame>
    </div>

    <aside class="panel" class:open={selected !== undefined} aria-label="Demo starten" data-testid="village-panel">
      {#if selected}
        <header class="head">
          <h1 data-testid="village-name">{selected.name}</h1>
          <button type="button" class="btn ghost" aria-label="Auswahl aufheben" onclick={() => (selectedId = null)}>×</button>
        </header>
        <div class="scroll">
          {#key selected.id}
            <LayoutList
              municipalityId={selected.id}
              api={demoAdminApi}
              hasVersion={selected.piece_count > 0}
              compact
              onedit={(layout) => (editing = layout)}
              selected={choice}
              onselect={(layout) => (choice = layout.id)}
              onchange={layoutsChanged}
            >
              {#snippet extra()}
                <li data-testid="demo-layout">
                  <label class="choice">
                    <input type="radio" name="layout-choice" checked={choice === null} onchange={() => (choice = null)} data-testid="layout-choice-demo" />
                    <strong>Demo-Gebietsaufteilung</strong>
                  </label>
                  <p class="muted small">{DEMO_LAYOUT_TEXT[selected.demo_layout]}</p>
                </li>
              {/snippet}
            </LayoutList>
          {/key}
        </div>
        <div class="dock">
          {#if message}<p class="notice error" role="alert" data-testid="demo-message">{message}</p>{/if}
          <button type="button" class="btn primary big" data-testid="start-demo" disabled={starting} onclick={() => onstart(selected.id, choice)}>
            {starting ? "Demo wird angelegt …" : "Selber sammeln"}
          </button>
          <button type="button" class="btn big" data-testid="watch-demo" disabled={starting} onclick={() => onwatch(selected.id, choice)}>
            Simulation anschauen
          </button>
        </div>
      {:else}
        <div class="idle" role="group" aria-label="Gemeinden">
          {#each municipalities as m (m.id)}
            <button type="button" class="btn" data-testid="village-choice" onclick={() => select(m.id)}>{m.name}</button>
          {/each}
        </div>
      {/if}
    </aside>
  {/if}
  <Toast />
</div>

<style>
  .start {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }
  .mapside {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .mapside :global(.mapframe) {
    flex: 1;
    border: 0;
    border-radius: 0;
  }
  .mapside :global(.mapframe .overlay) {
    left: 50%;
    transform: translateX(-50%);
    max-width: calc(100% - 24px);
    width: max-content;
    text-align: center;
    font-weight: 600;
  }
  .panel {
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: #fff;
    border-top: 1px solid var(--line);
    box-shadow: 0 -2px 8px rgba(0, 0, 0, 0.12);
    padding-bottom: env(safe-area-inset-bottom);
  }
  .panel.open {
    max-height: 50dvh;
  }
  .idle {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 10px 16px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px 0 16px;
  }
  .head h1 {
    font-size: 1.3rem;
  }
  .scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 4px 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .dock {
    flex: 0 0 auto;
    padding: 8px 16px 12px;
    border-top: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .big {
    width: 100%;
    min-height: 56px;
    font-size: 1.15rem;
  }
  .editor-page {
    flex: 1 1 auto;
    min-height: 0;
    background: var(--bg);
    --editor-height: 100dvh;
  }
  @media (min-width: 900px) {
    .start {
      flex-direction: row;
    }
    .panel {
      width: 26rem;
      max-height: none;
      border-top: 0;
      border-left: 1px solid var(--line);
      box-shadow: -2px 0 8px rgba(0, 0, 0, 0.12);
    }
    .panel.open {
      max-height: none;
    }
    .idle {
      flex-direction: column;
      padding: 16px;
    }
  }
</style>
