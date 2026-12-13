<script lang="ts">
  // Live vehicle positions (PRD FR-30, FR-31): the vehicles on the map with team name
  // and icon, outdated positions shown faded, and a switch to share this device's
  // position for the vehicle the participant is in. Positions are not operations;
  // they use their own light endpoint (see crates/server/src/positions.rs).
  // Positions come only from the position source interface (positionSource.ts).
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import { VEHICLE_ICONS, type VehicleIconId } from "./oplog";
  import { createPositionSource, type Fix, type PositionSource } from "./positionSource";
  import { getSync } from "./sync";

  type VehiclePosition = { lon: number; lat: number; age_secs: number; outdated: boolean };
  type VehicleOnMap = { vehicle_id: string; team_name: string; icon: VehicleIconId; position: VehiclePosition | null };

  let {
    token,
    session,
    map,
    source = createPositionSource,
    onFix,
    sharing = $bindable(false),
  }: {
    token: string;
    session: () => string;
    map: maplibregl.Map | undefined;
    /** Creates the position source; the simulator can pass another one. */
    source?: () => PositionSource;
    /** Called with every fix of the position source (the run reads the same fixes). */
    onFix?: (fix: Fix) => void;
    /** Whether this device shares its position; bind it to read it. */
    sharing?: boolean;
  } = $props();

  const POLL_MS = 3000;
  const SEND_MS = 4000;

  let vehicles = $state<VehicleOnMap[]>([]);
  let message = $state("");
  const markers = new Map<string, { marker: maplibregl.Marker; element: HTMLElement }>();
  let positionSource: PositionSource | undefined;
  let lastFix: Fix | undefined;
  // Fixes of a source with `sendEveryFix` are sent one after the other, so none is lost or reordered.
  let sendQueue: Promise<void> = Promise.resolve();
  let sendTimer: ReturnType<typeof setInterval> | undefined;

  const sync = getSync(token, session);
  const headers = () => ({ "X-Session": session(), "Content-Type": "application/json" });
  const url = () => `/api/collections/${token}/positions`;
  const emoji = (id: VehicleIconId) => VEHICLE_ICONS.find((i) => i.id === id)?.emoji ?? "";

  async function poll() {
    try {
      const res = await fetch(url(), { headers: headers() });
      if (res.ok) vehicles = (await res.json()).vehicles;
      sync.reportNetwork(true);
    } catch {
      // Offline: keep showing the last known positions.
      sync.reportNetwork(false);
    }
  }

  // Positions go through the offline queue: without connection they are kept with their
  // time and sent on reconnection (FR-38). The server may refuse them for good.
  async function send(fix: Fix) {
    await sync.sendPosition(fix);
    void poll();
  }

  const ERRORS = {
    denied: "Der Standort ist nicht erlaubt. Bitte die Standortfreigabe im Browser erlauben.",
    unavailable: "Der Standort ist gerade nicht verfügbar.",
    unsupported: "Dieses Gerät kann den Standort nicht bestimmen.",
  } as const;

  /** Starts sharing this device's position (the switch on the page does the same). */
  export function share() {
    if (!sharing) start();
  }

  function start() {
    message = "";
    positionSource = source();
    sharing = true;
    positionSource.start(
      (fix) => {
        const first = !lastFix;
        lastFix = fix;
        onFix?.(fix);
        if (positionSource?.sendEveryFix) sendQueue = sendQueue.then(() => send(fix));
        else if (first) void send(fix);
      },
      (error) => {
        message = ERRORS[error];
        stop();
      },
    );
    // The latest fix is resent regularly, also while the vehicle stands still.
    // A simulated source delivers every fix itself and is sent in full, so nothing is resent.
    if (!positionSource.sendEveryFix) sendTimer = setInterval(() => lastFix && void send(lastFix), SEND_MS);
  }

  function stop() {
    positionSource?.stop();
    positionSource = undefined;
    clearInterval(sendTimer);
    lastFix = undefined;
    sharing = false;
  }

  function label(v: VehicleOnMap): string {
    if (!v.position) return "kein Standort";
    return v.position.outdated ? `veraltet (vor ${Math.round(v.position.age_secs)} s)` : "live";
  }

  // Keep the map markers in line with the vehicles that share a position.
  $effect(() => {
    if (!map) return;
    const live = new Set<string>();
    for (const v of vehicles) {
      if (!v.position) continue;
      live.add(v.vehicle_id);
      let entry = markers.get(v.vehicle_id);
      if (!entry) {
        const element = document.createElement("div");
        element.className = "vehicle-marker";
        element.dataset.testid = "vehicle-marker";
        entry = { marker: new maplibregl.Marker({ element }).setLngLat([v.position.lon, v.position.lat]).addTo(map), element };
        markers.set(v.vehicle_id, entry);
      }
      entry.marker.setLngLat([v.position.lon, v.position.lat]);
      entry.element.dataset.outdated = String(v.position.outdated);
      entry.element.dataset.team = v.team_name;
      entry.element.textContent = `${emoji(v.icon)} ${v.team_name}`;
    }
    for (const [id, entry] of markers) {
      if (!live.has(id)) {
        entry.marker.remove();
        markers.delete(id);
      }
    }
  });

  onMount(() => {
    const refused = sync.onPositionRefused((reason) => {
      message =
        reason === "no_vehicle"
          ? "Bitte zuerst ein Fahrzeug anlegen oder einem Fahrzeug beitreten."
          : "Diese Sammlung ist geschlossen.";
      stop();
    });
    void poll();
    const timer = setInterval(poll, POLL_MS);
    return () => {
      refused();
      clearInterval(timer);
      stop();
      for (const entry of markers.values()) entry.marker.remove();
      markers.clear();
    };
  });
</script>

<section class="positions" data-testid="positions">
  <h2>Standorte</h2>
  <ul>
    {#each vehicles as v (v.vehicle_id)}
      <li data-testid="position-entry" data-outdated={v.position?.outdated ?? ""}>
        {emoji(v.icon)} {v.team_name}: {label(v)}
      </li>
    {/each}
  </ul>
  {#if sharing}
    <button type="button" data-testid="stop-sharing" onclick={stop}>Standort nicht mehr teilen</button>
  {:else}
    <button type="button" data-testid="share-position" onclick={start}>Meinen Standort teilen</button>
  {/if}
  <p class="hint">Die Position deines Fahrzeugs ist für alle Teilnehmer sichtbar.</p>
  <p class="error" data-testid="position-message">{message}</p>
</section>

<style>
  .positions h2 { font-size: 1rem; margin: 0.5rem 0 0.2rem; }
  .hint { font-size: 0.8rem; margin: 0.3rem 0 0; }
  .error { color: #b00020; min-height: 1.2em; font-size: 0.85rem; margin: 0.2rem 0 0; }
  ul { margin: 0; padding-left: 1.2rem; }
  li[data-outdated="true"] { opacity: 0.5; }
  :global(.vehicle-marker) {
    background: white; border: 2px solid #1b5fd1; border-radius: 1rem; padding: 0.1rem 0.5rem;
    font: 0.85rem system-ui, sans-serif; white-space: nowrap; box-shadow: 0 1px 4px rgba(0, 0, 0, 0.4);
  }
  :global(.vehicle-marker[data-outdated="true"]) { opacity: 0.45; border-style: dashed; border-color: #7a8793; }
</style>
