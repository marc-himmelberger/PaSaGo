<script lang="ts">
  // The History's "Auf der Karte zeigen" (issue #28): outlines the street sections of one action
  // on the big map, fits the map to them and names them by street. One tap on "Schliessen" (or
  // Escape) takes it away again. The sections come from the domain code; this only draws them.
  import type maplibregl from "maplibre-gl";
  import { focusBounds, focusGeoJson, sectionsText, lengthText, type Focus } from "./historyFocus";

  let {
    map,
    focus,
    padding,
    onClose,
  }: {
    map: maplibregl.Map | undefined;
    focus: Focus;
    /** The free part of the map (below the top bar, beside the sheet), as set on the map. */
    padding: { top: number; bottom: number; left: number };
    onClose: () => void;
  } = $props();

  const SOURCE = "history-focus";
  /** The halo colour: magenta, apart from the status colours (grey, green, blue) and the blue GPS dots. */
  const HALO = "#c4007a";
  let card = $state<HTMLElement>();
  // What the map really shows once it stopped moving (for the tests and the diagnosis): how many
  // outline pieces are drawn and whether the whole focus is inside the visible map.
  let drawn = $state(0);
  let inView = $state(false);

  $effect(() => {
    const m = map;
    if (!m) return;
    const data = focusGeoJson(focus) as never;
    m.addSource(SOURCE, { type: "geojson", data });
    const before = m.getLayer("street-labels") ? "street-labels" : undefined;
    // The halo lies UNDER the status lines of the pieces: a white casing and a wide magenta line.
    // The section keeps its own look (green, blue, grey) on top of it. Magenta is no status colour
    // and no GPS blue; the shape (a wide double outline) tells the focus apart without colour.
    const under = m.getLayer("pieces-casing-whole-open") ? "pieces-casing-whole-open" : before;
    const width = (extra: number) => ["interpolate", ["linear"], ["zoom"], 12, 10 + extra, 15, 16 + extra, 18, 30 + extra] as never;
    const round = { "line-cap": "round", "line-join": "round" } as const;
    const sections = ["==", ["get", "kind"], "section"] as never;
    m.addLayer({ id: "history-focus-area", type: "fill", source: SOURCE, filter: ["==", ["get", "kind"], "area"], paint: { "fill-color": HALO, "fill-opacity": 0.06 } }, under);
    m.addLayer({ id: "history-focus-area-line", type: "line", source: SOURCE, filter: ["==", ["get", "kind"], "area"], paint: { "line-color": HALO, "line-width": 4, "line-dasharray": [2, 1.5] } }, under);
    m.addLayer({ id: "history-focus-casing", type: "line", source: SOURCE, filter: sections, layout: round, paint: { "line-color": "#ffffff", "line-width": width(8) } }, under);
    m.addLayer({ id: "history-focus-line", type: "line", source: SOURCE, filter: sections, layout: round, paint: { "line-color": HALO, "line-width": width(0) } }, under);
    return () => {
      for (const id of ["history-focus-line", "history-focus-casing", "history-focus-area-line", "history-focus-area"]) if (m.getLayer(id)) m.removeLayer(id);
      if (m.getSource(SOURCE)) m.removeSource(SOURCE);
    };
  });

  // Fit the map to the sections, below the card and beside the sheet.
  $effect(() => {
    const m = map;
    const box = focusBounds(focus);
    if (!m || !box) return;
    // The right side keeps clear of the map-side buttons (the Ziehen toggle is the widest).
    // Closing the focus brings back the view the participant had.
    const before = { center: m.getCenter(), zoom: m.getZoom() };
    const cardH = card?.getBoundingClientRect().height ?? 90;
    m.fitBounds(box, {
      padding: { top: Math.max(padding.top, 0) + cardH + 16, bottom: Math.max(padding.bottom - padding.top, 0) + 24, left: padding.left + 24, right: 132 },
      maxZoom: 18.5,
      duration: 0,
    });
    const measure = () => {
      drawn = m.queryRenderedFeatures({ layers: ["history-focus-line", "history-focus-area-line"].filter((id) => m.getLayer(id)) }).length;
      const view = m.getBounds();
      inView = view.contains(box[0]) && view.contains(box[1]);
    };
    m.once("idle", measure);
    return () => {
      m.off("idle", measure);
      m.jumpTo(before);
    };
  });

  const total = $derived(focus.sections.reduce((sum, s) => sum + s.length_m, 0));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<section class="card" bind:this={card} data-testid="history-focus" data-drawn={drawn} data-in-view={inView} aria-label="Auf der Karte gezeigt">
  <div class="text">
    <strong>{focus.title}</strong>
    {#if focus.area}
      <span data-testid="history-focus-text">Gebiet «{focus.area.name}», {lengthText(total)}</span>
    {:else}
      <span data-testid="history-focus-text">{sectionsText(focus.sections, 3)}</span>
    {/if}
  </div>
  <button type="button" data-testid="history-focus-close" onclick={onClose}>Schliessen</button>
</section>

<style>
  .card {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 8px 14px;
    border-radius: 12px;
    background: #fff;
    border: 2px solid #c4007a;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.3);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
  button {
    flex: none;
    min-width: 48px;
    min-height: 48px;
    padding: 0 14px;
  }
</style>
