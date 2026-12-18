// Demo flavour only (PRD FR-43): shows what "GPS" says against where the simulated vehicle
// really is. The simulator reports every tick as a "pasago-demo-trace" event with its true
// position and the noisy fix; the true position moves the own vehicle's marker smoothly and
// the last noisy fixes are drawn as small fading blue dots (injected jumps show up far away).
import type maplibregl from "maplibre-gl";

export const TRACE_EVENT = "pasago-demo-trace";
export type Trace = { truth: [number, number]; fix: [number, number]; heading: number };

/** How many noisy fixes stay on the map. */
export const DOT_COUNT = 25;

const SOURCE = "gps-dots";

/** Starts drawing the dots; `onTruth` receives the true position and the heading (degrees clockwise from north) of the simulated vehicle. Returns the cleanup. */
export function showGpsDots(map: maplibregl.Map, onTruth: (at: [number, number], heading: number) => void): () => void {
  const fixes: [number, number][] = [];
  const container = map.getContainer();
  const features = () => ({
    type: "FeatureCollection" as const,
    // age 0 is the newest fix.
    features: fixes.map((c, i) => ({
      type: "Feature" as const,
      properties: { age: fixes.length - 1 - i },
      geometry: { type: "Point" as const, coordinates: c },
    })),
  });
  const ensure = () => {
    if (map.getSource(SOURCE)) return;
    map.addSource(SOURCE, { type: "geojson", data: features() });
    map.addLayer({
      id: SOURCE,
      type: "circle",
      source: SOURCE,
      paint: {
        "circle-radius": 3.5,
        "circle-color": "#1e88e5",
        "circle-stroke-color": "#ffffff",
        "circle-stroke-width": 1,
        "circle-opacity": ["max", 0.15, ["-", 1, ["*", ["get", "age"], 0.035]]],
        "circle-stroke-opacity": ["max", 0.15, ["-", 1, ["*", ["get", "age"], 0.035]]],
      },
    });
  };
  const onTrace = (e: Event) => {
    const { truth, fix, heading } = (e as CustomEvent<Trace>).detail;
    onTruth(truth, heading);
    fixes.push(fix);
    if (fixes.length > DOT_COUNT) fixes.shift();
    ensure();
    (map.getSource(SOURCE) as maplibregl.GeoJSONSource).setData(features() as never);
    container.dataset.gpsDots = String(fixes.length);
  };
  window.addEventListener(TRACE_EVENT, onTrace);
  return () => {
    window.removeEventListener(TRACE_EVENT, onTrace);
    if (map.getLayer(SOURCE)) map.removeLayer(SOURCE);
    if (map.getSource(SOURCE)) map.removeSource(SOURCE);
    delete container.dataset.gpsDots;
  };
}
