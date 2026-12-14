<script lang="ts">
  // Review of the Changed Pieces after importing a layout export on newer street data (PRD FR-1a):
  // grouped by street, with a map that shows where they are. Click a group to zoom to it.
  import maplibregl from "maplibre-gl";
  import MapFrame from "./MapFrame.svelte";
  import { metres } from "./format";

  import type { ChangedPiece, Review } from "./types";

  let { review, ondismiss }: { review: Review; ondismiss: () => void } = $props();

  const MARKINGS: Record<string, string> = {
    no_entrances: "keine Hauseingänge",
    not_relevant: "nicht relevant",
    not_drivable: "nicht befahrbar",
  };
  const UNNAMED = "Strasse ohne Namen";

  type Group = { street: string; pieces: ChangedPiece[]; metres: number; areas: string[]; markings: string[] };
  const groups = $derived.by(() => {
    const byStreet = new Map<string, Group>();
    for (const p of review.changed) {
      const key = p.street ?? UNNAMED;
      const g = byStreet.get(key) ?? { street: key, pieces: [], metres: 0, areas: [], markings: [] };
      g.pieces.push(p);
      g.metres += p.length_m ?? 0;
      for (const a of p.areas) if (!g.areas.includes(a)) g.areas.push(a);
      const m = p.marking ? (MARKINGS[p.marking] ?? p.marking) : null;
      if (m && !g.markings.includes(m)) g.markings.push(m);
      byStreet.set(key, g);
    }
    return [...byStreet.values()].sort((a, b) => b.metres - a.metres);
  });
  const totalMetres = $derived(groups.reduce((s, g) => s + g.metres, 0));

  let map: maplibregl.Map | undefined;
  let ready = $state(false);
  let active = $state<string | null>(null);
  let root: HTMLElement;

  const bounds = (pieces: ChangedPiece[]) => {
    const points = pieces.flatMap((p) => p.geometry);
    if (points.length === 0) return null;
    const lons = points.map((p) => p[0]);
    const lats = points.map((p) => p[1]);
    return [
      [Math.min(...lons), Math.min(...lats)],
      [Math.max(...lons), Math.max(...lats)],
    ] as [[number, number], [number, number]];
  };

  function onMap(m: maplibregl.Map) {
    map = m;
    m.addSource("changed", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    m.addLayer({
      id: "changed-casing",
      type: "line",
      source: "changed",
      filter: ["==", ["get", "active"], true],
      paint: { "line-color": "#14213a", "line-width": 14, "line-opacity": 0.5 },
    });
    m.addLayer({
      id: "changed-line",
      type: "line",
      source: "changed",
      paint: { "line-color": "#ff6d00", "line-width": ["case", ["==", ["get", "active"], true], 8, 5] },
    });
    ready = true;
  }

  $effect(() => {
    const [isReady, list, current] = [ready, review.changed, active];
    if (!map || !isReady) return;
    (map.getSource("changed") as maplibregl.GeoJSONSource).setData({
      type: "FeatureCollection",
      features: list
        .filter((p) => p.geometry.length >= 2)
        .map((p) => ({
          type: "Feature",
          properties: { active: current !== null && (p.street ?? UNNAMED) === current },
          geometry: { type: "LineString", coordinates: p.geometry },
        })),
    } as never);
  });

  let fitted = false;
  $effect(() => {
    if (!map || !ready || fitted) return;
    const b = bounds(review.changed);
    if (b) {
      fitted = true;
      map.fitBounds(b, { padding: 60, maxZoom: 18, animate: false });
    }
  });

  function zoomTo(group: Group) {
    active = group.street;
    const b = bounds(group.pieces);
    if (b && map) map.fitBounds(b, { padding: 80, maxZoom: 19, duration: 400 });
  }

  $effect(() => {
    root?.scrollIntoView({ block: "start", behavior: "smooth" });
  });
</script>

<section class="notice warn stack" style="margin-top: 16px" data-testid="review" bind:this={root}>
  <div class="spread" style="flex-wrap: nowrap">
    <h3>Geänderte Stücke prüfen: «{review.name}» (Strassendaten-Version {review.from_version} auf {review.to_version})</h3>
    <button type="button" class="btn ghost" aria-label="Zusammenfassung ausblenden" onclick={ondismiss}>×</button>
  </div>
  <p data-testid="review-summary">
    <strong>{review.changed.length} {review.changed.length === 1 ? "Stück" : "Stücke"}</strong> in
    <strong>{groups.length} {groups.length === 1 ? "Strasse" : "Strassen"}</strong>, zusammen {metres(totalMetres)}, haben sich
    geändert. Sie sind in der neuen Gebietsaufteilung nicht zugeteilt und müssen im Editor neu zugeteilt werden.
  </p>

  <div class="review-map">
    <MapFrame onmap={onMap} canvasProps={{ "data-testid": "review-map", "data-ready": ready }} />
  </div>

  <ul class="plain list">
    {#each groups as group (group.street)}
      <li data-testid="changed-street">
        <button type="button" class="btn group" class:on={active === group.street} aria-pressed={active === group.street} onclick={() => zoomTo(group)}>
          <strong>{group.street}</strong>
          <span>
            {group.pieces.length}
            {group.pieces.length === 1 ? "Stück" : "Stücke"}, {metres(group.metres)}{group.areas.length ? `, Gebiet ${group.areas.join(" / ")}` : ""}{group.markings.length
              ? `, Ausschluss: ${group.markings.join(" / ")}`
              : ""}
          </span>
        </button>
      </li>
    {/each}
  </ul>

  <details>
    <summary>Technische Angaben</summary>
    <ul class="small">
      {#each review.changed as p (`${p.way}/${p.index}`)}
        <li data-testid="changed-piece">{p.street ?? UNNAMED}: Stück {p.way}/{p.index}{p.length_m === null ? "" : `, ${Math.round(p.length_m)} m`}</li>
      {/each}
    </ul>
  </details>
  <div><button type="button" class="btn" onclick={ondismiss}>Prüfung abschliessen</button></div>
</section>

<style>
  .review-map {
    height: min(22rem, 50dvh);
    display: flex;
    flex-direction: column;
  }
  .review-map :global(.mapframe) {
    flex: 1;
  }
  .group {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
  }
  .group.on {
    border-color: #ff6d00;
    box-shadow: 0 0 0 2px #ff6d00;
  }
</style>
