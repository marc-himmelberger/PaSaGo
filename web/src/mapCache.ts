// Map pre-loading (PRD FR-37): after joining, the whole PMTiles file of the
// collection area is fetched once and kept (in memory and in the browser's
// Cache API), so tile reads need no connection afterwards. Tile files are
// small because they cover one municipality only (ADR 0004).
import { PMTiles, type RangeResponse, type Source } from "pmtiles";

const CACHE_NAME = "pasago-basemap-v1";

/** A PMTiles source that reads byte ranges from a file held in memory. */
class MemorySource implements Source {
  constructor(
    private readonly key: string,
    private readonly bytes: ArrayBuffer,
  ) {}

  getKey(): string {
    return this.key;
  }

  async getBytes(offset: number, length: number): Promise<RangeResponse> {
    return { data: this.bytes.slice(offset, offset + length) };
  }
}

async function openCache(): Promise<Cache | undefined> {
  try {
    return await caches.open(CACHE_NAME);
  } catch {
    return undefined; // Cache API unavailable (e.g. insecure context)
  }
}

/** Fetch from the network (fresh copy, kept in the cache), else use the cached copy. */
async function loadFile(url: string): Promise<ArrayBuffer> {
  const cache = await openCache();
  try {
    const res = await fetch(url, { cache: "no-cache" });
    if (!res.ok) throw new Error(`tiles: ${res.status}`);
    await cache?.put(url, res.clone());
    return await res.arrayBuffer();
  } catch (error) {
    const cached = await cache?.match(url);
    if (!cached) throw error;
    return await cached.arrayBuffer();
  }
}

/**
 * Loads the base map file completely and returns an archive that serves all
 * tile reads locally, or `undefined` if that is not possible (the map then
 * reads the file over the network as before).
 */
export async function preloadBaseMap(url: string): Promise<PMTiles | undefined> {
  try {
    return new PMTiles(new MemorySource(url, await loadFile(url)));
  } catch {
    return undefined;
  }
}
