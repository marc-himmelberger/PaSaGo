<script lang="ts">
  // Read-only live map of a collection for the Platform Admin: pieces by status, areas, vehicles with
  // their latest position and the collection point. Nothing here sends anything.
  import maplibregl from "maplibre-gl";
  import MapFrame from "./MapFrame.svelte";
  import { STATUSES, areaColor, collectionPieceLayers } from "../map";
  import { iconSvg } from "../vehicleIcons";
  import type { VehicleIconId } from "../oplog";

  type Vehicle = {
    vehicle_id: string;
    team_name: string;
    icon: VehicleIconId;
    position: { lon: number; lat: number; outdated: boolean } | null;
  };
  let {
    pieces,
    areas,
    vehicles,
    collectionPoint,
  }: {
    pieces: { features: { geometry: { coordinates: [number, number][] } }[] } | null;
    areas: { id: number; polygon: [number, number][] }[];
    vehicles: Vehicle[];
    collectionPoint: [number, number];
  } = $props();

  let map: maplibregl.Map | undefined;
  let ready = $state(false);
  let fitted = false;
  let pointMarker: maplibregl.Marker | undefined;
  const vehicleMarkers = new Map<string, maplibregl.Marker>();

  function onMap(m: maplibregl.Map) {
    map = m;
    m.addSource("areas", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    m.addSource("pieces", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    m.addLayer({ id: "area-fill", type: "fill", source: "areas", paint: { "fill-color": ["get", "color"], "fill-opacity": 0.1 } });
    m.addLayer({ id: "area-line", type: "line", source: "areas", paint: { "line-color": ["get", "color"], "line-width": 2 } });
    for (const layer of collectionPieceLayers()) m.addLayer(layer);
    // Zoomed out, vehicle names overlap into a blob: show icons only (the name is the tooltip and
    // listed under the map) until the map is zoomed in close enough.
    const compact = () => m.getContainer().classList.toggle("compact-vehicles", m.getZoom() < 16);
    m.on("zoom", compact);
    compact();
    ready = true;
  }

  $effect(() => {
    // Read the reactive inputs first: `map` is not reactive, so an early return would hide them.
    const [isReady, shown, shownAreas] = [ready, pieces, areas];
    if (!map || !isReady || !shown) return;
    (map.getSource("pieces") as maplibregl.GeoJSONSource).setData(shown as never);
    (map.getSource("areas") as maplibregl.GeoJSONSource).setData({
      type: "FeatureCollection",
      features: shownAreas.map((a, i) => ({
        type: "Feature",
        properties: { color: areaColor(i) },
        geometry: { type: "Polygon", coordinates: [[...a.polygon, a.polygon[0]]] },
      })),
    } as never);
    if (!fitted) {
      const points = shown.features.flatMap((f) => f.geometry.coordinates);
      if (points.length > 0) {
        fitted = true;
        map.fitBounds(
          [
            [Math.min(...points.map((p) => p[0])), Math.min(...points.map((p) => p[1]))],
            [Math.max(...points.map((p) => p[0])), Math.max(...points.map((p) => p[1]))],
          ],
          { padding: 50, animate: false },
        );
      }
    }
  });

  $effect(() => {
    const [isReady, point, list] = [ready, collectionPoint, vehicles];
    if (!map || !isReady) return;
    if (!pointMarker) {
      const el = document.createElement("div");
      el.className = "point-marker";
      el.textContent = "⚑";
      el.title = "Sammelplatz";
      pointMarker = new maplibregl.Marker({ element: el }).setLngLat(point).addTo(map);
    } else pointMarker.setLngLat(point);

    const seen = new Set<string>();
    for (const v of list) {
      if (!v.position) continue;
      seen.add(v.vehicle_id);
      let marker = vehicleMarkers.get(v.vehicle_id);
      if (!marker) {
        marker = new maplibregl.Marker({ element: document.createElement("div") }).setLngLat([v.position.lon, v.position.lat]).addTo(map);
        vehicleMarkers.set(v.vehicle_id, marker);
      }
      const el = marker.getElement();
      el.classList.add("vehicle-marker");
      el.classList.toggle("outdated", v.position.outdated);
      el.innerHTML = iconSvg(v.icon, 28);
      const name = document.createElement("span");
      name.className = "vehicle-name";
      name.textContent = ` ${v.team_name}`;
      el.append(name);
      el.title = v.team_name;
      marker.setLngLat([v.position.lon, v.position.lat]);
    }
    for (const [id, marker] of vehicleMarkers) {
      if (!seen.has(id)) {
        marker.remove();
        vehicleMarkers.delete(id);
      }
    }
  });

  $effect(() => () => {
    pointMarker?.remove();
    for (const marker of vehicleMarkers.values()) marker.remove();
  });
</script>

<div class="overview-map">
  <MapFrame
    onmap={onMap}
    canvasProps={{ "data-testid": "overview-map", "data-ready": ready && pieces !== null, "data-pieces": pieces?.features.length ?? 0 }}
  />
</div>
<ul class="legend plain" style="margin-top: 10px">
  {#each STATUSES as status (status.id)}
    <li><i class="swatch" style="background: {status.color}"></i>{status.label}</li>
  {/each}
  <li>⚑ Sammelplatz</li>
</ul>

<style>
  .overview-map {
    height: min(30rem, 60dvh);
    display: flex;
    flex-direction: column;
  }
  .overview-map :global(.mapframe) {
    flex: 1;
  }
  .overview-map :global(.compact-vehicles .vehicle-name) {
    display: none;
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
  }
</style>
