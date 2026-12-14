// MapLibre is the largest part of the page and the join form does not need it: it is loaded
// once the participant is in and the map is drawn (`loadMaplibre`), as its own chunk.
import type * as MapLibre from "maplibre-gl";

let loaded: typeof MapLibre | undefined;

/** The module, once `loadMaplibre` has resolved (a map exists only after that). */
export function maplibre(): typeof MapLibre {
  if (!loaded) throw new Error("MapLibre is not loaded yet");
  return loaded;
}

export async function loadMaplibre(): Promise<typeof MapLibre> {
  loaded ??= await import("maplibre-gl");
  return loaded;
}
