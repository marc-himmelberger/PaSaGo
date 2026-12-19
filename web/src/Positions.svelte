<script lang="ts">
  // Live vehicle positions (PRD FR-30, FR-31): the vehicles on the map with team name
  // and icon, outdated positions shown faded, and a switch to share this device's
  // position for the vehicle the participant is in. Positions are not operations;
  // they use their own light endpoint (see crates/server/src/positions.rs).
  // Positions come only from the position source interface (positionSource.ts).
  import { onMount } from "svelte";
  import type maplibregl from "maplibre-gl";
  import { maplibre } from "./maplibre";
  import { visibleMapPadding } from "./map";
  import type { VehicleIconId } from "./oplog";
  import { iconSvg } from "./vehicleIcons";
  import { createPositionSource, type Fix, type PositionSource } from "./positionSource";
  import { getSync } from "./sync";
  import { SHARE_ERRORS, type ShareResult } from "./shareErrors";

  type VehiclePosition = { lon: number; lat: number; age_secs: number; outdated: boolean };
  type VehicleOnMap = { vehicle_id: string; team_name: string; icon: VehicleIconId; position: VehiclePosition | null };

  let {
    token,
    session,
    map,
    source = createPositionSource,
    onFix,
    sharing = $bindable(false),
    ownVehicleId,
    closed = false,
    follow = false,
    layoutKey = "",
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
    /** The vehicle of this participant: its marker gets a thick outline. */
    ownVehicleId?: string;
    /** A closed collection takes no more positions: the switch is not offered. */
    closed?: boolean;
    /** The map follows the own vehicle's position (paused by a manual pan, see Join.svelte). */
    follow?: boolean;
    /** Changes whenever the sheet moves: a followed vehicle is centred again in the new visible part. */
    layoutKey?: string;
  } = $props();

  const POLL_MS = 3000;
  /** Diameter of the dot that marks the exact coordinate of a vehicle. */
  const ANCHOR_PX = 14;
  const SEND_MS = 4000;
  /** Navigation arrow (tip = front, flat back) of the simulated own vehicle; demo only. Drawn pointing north. */
  const ARROW_SVG = __PASAGO_DEMO__
    ? '<svg viewBox="0 0 36 36" width="36" height="36" aria-hidden="true" data-testid="vehicle-arrow"><path d="M18 3 L31 32 L18 25 L5 32 Z" fill="#0b5cad" stroke="#14202b" stroke-width="5.5" stroke-linejoin="round"/><path d="M18 3 L31 32 L18 25 L5 32 Z" fill="#0b5cad" stroke="#fff" stroke-width="2.6" stroke-linejoin="round"/></svg>'
    : "";

  let vehicles = $state<VehicleOnMap[]>([]);
  let message = $state("");
  // Demo only (FR-43): the true position of the simulated own vehicle, set by demo/gpsDots.
  let trueAt = $state<[number, number] | undefined>();
  let trueHeading = $state<number | undefined>();
  // Where the simulated vehicle stood when sharing stopped: the marker stays there (the last noisy fix on the server would move it).
  let heldAt = $state<[number, number] | undefined>();
  let heldHeading = $state<number | undefined>();
  const markers = new Map<string, { marker: maplibregl.Marker; element: HTMLElement }>();
  let positionSource: PositionSource | undefined;
  let lastFix: Fix | undefined;
  let stopDots: (() => void) | undefined;
  // Fixes of a source with `sendEveryFix` are sent one after the other, so none is lost or reordered.
  let sendQueue: Promise<void> = Promise.resolve();
  let sendTimer: ReturnType<typeof setInterval> | undefined;
  // Resolves the pending `share()` with the outcome of the first position.
  let starting: ((result: ShareResult) => void) | undefined;

  const sync = getSync(token, session);
  const headers = () => ({ "X-Session": session(), "Content-Type": "application/json" });
  const url = () => `/api/collections/${token}/positions`;
  const icon = (id: VehicleIconId, size = 24) => iconSvg(id, size);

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

  /**
   * Starts sharing this device's position and tells when the first position is there, or why it
   * will not come (permission denied, no signal). The run's Start waits for it, so it never
   * claims to record without positions.
   */
  export function share(): Promise<ShareResult> {
    if (sharing) return Promise.resolve("ok");
    return new Promise((resolve) => {
      starting = resolve;
      start();
    });
  }

  function start() {
    message = "";
    heldAt = undefined;
    heldHeading = undefined;
    positionSource = source();
    sharing = true;
    if (__PASAGO_DEMO__ && map) {
      const m = map;
      void import("./demo/gpsDots").then(({ showGpsDots }) => {
        if (!sharing) return;
        stopDots?.();
        stopDots = showGpsDots(m, (at, heading) => {
          trueAt = at;
          trueHeading = heading;
        });
      });
    }
    positionSource.start(
      (fix) => {
        const first = !lastFix;
        lastFix = fix;
        starting?.("ok");
        starting = undefined;
        onFix?.(fix);
        if (positionSource?.sendEveryFix) sendQueue = sendQueue.then(() => send(fix));
        else if (first) void send(fix);
      },
      (error) => {
        message = SHARE_ERRORS[error];
        starting?.(error);
        starting = undefined;
        stop();
      },
    );
    // A simulated source needs no permission and may wait for keys: it counts as started.
    if (positionSource?.sendEveryFix) {
      starting?.("ok");
      starting = undefined;
    }
    // The latest fix is resent regularly, also while the vehicle stands still.
    // A simulated source delivers every fix itself and is sent in full, so nothing is resent.
    if (!positionSource.sendEveryFix) sendTimer = setInterval(() => lastFix && void send(lastFix), SEND_MS);
  }

  function stop() {
    starting?.("unavailable");
    starting = undefined;
    positionSource?.stop();
    positionSource = undefined;
    clearInterval(sendTimer);
    stopDots?.();
    stopDots = undefined;
    heldAt = trueAt ?? heldAt;
    heldHeading = trueHeading ?? heldHeading;
    trueAt = undefined;
    trueHeading = undefined;
    lastFix = undefined;
    sharing = false;
  }

  /** "vor 42 s" / "vor 3 Min." */
  function ago(secs: number): string {
    return secs < 90 ? `vor ${Math.round(secs)} s` : `vor ${Math.round(secs / 60)} Min.`;
  }

  function label(v: VehicleOnMap): string {
    if (!v.position) return "keine Position";
    return v.position.outdated ? `veraltet (${ago(v.position.age_secs)})` : "live";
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
        // The anchor dot sits on the exact coordinate; the label (icon, team name) is offset beside it.
        element.innerHTML =
          '<span class="anchor"></span><span class="label"><span class="pin"></span><span class="name"></span><span class="age"></span></span>';
        entry = {
          marker: new (maplibre().Marker)({ element, anchor: "left", offset: [-ANCHOR_PX / 2, 0] })
            .setLngLat([v.position.lon, v.position.lat])
            .addTo(map),
          element,
        };
        markers.set(v.vehicle_id, entry);
      }
      const own = v.vehicle_id === ownVehicleId;
      // Demo: the own marker follows the true simulated position; the noisy fixes are the blue dots.
      const at: [number, number] = own && (trueAt ?? heldAt) ? (trueAt ?? heldAt)! : [v.position.lon, v.position.lat];
      entry.marker.setLngLat(at);
      if (follow && own && !v.position.outdated) {
        // Centre in the visible part of the map (between top bar and sheet), not of the whole screen.
        void layoutKey;
        map.easeTo({ center: at, padding: visibleMapPadding(), duration: 500, essential: true });
      }
      const el = entry.element;
      el.dataset.outdated = String(v.position.outdated);
      el.dataset.team = v.team_name;
      el.dataset.icon = v.icon;
      el.dataset.own = String(v.vehicle_id === ownVehicleId);
      // Demo only (FR-43): the own simulated vehicle is a navigation arrow turned to its heading.
      if (__PASAGO_DEMO__) {
        const anchor = el.querySelector(".anchor")!;
        const shownHeading = trueAt ? trueHeading : heldHeading;
        if (own && (trueAt ?? heldAt) && shownHeading !== undefined) {
          if (!anchor.firstChild) anchor.innerHTML = ARROW_SVG;
          el.dataset.arrow = "true";
          el.dataset.heading = shownHeading.toFixed(1);
          (anchor.firstChild as SVGElement).style.transform = `rotate(${shownHeading}deg)`;
        } else {
          delete el.dataset.arrow;
          delete el.dataset.heading;
        }
      }
      const pin = el.querySelector(".pin")!;
      if (pin.getAttribute("data-icon") !== v.icon) {
        pin.innerHTML = icon(v.icon, 30);
        pin.setAttribute("data-icon", v.icon);
      }
      el.querySelector(".name")!.textContent = v.team_name;
      el.querySelector(".age")!.textContent = v.position.outdated ? ` · ${ago(v.position.age_secs)}` : "";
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
      message = SHARE_ERRORS[reason];
      starting?.(reason);
      starting = undefined;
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
  <h3>Position</h3>
  {#if closed}
    <p class="muted">Die Sammlung ist geschlossen. Es werden keine Positionen mehr geteilt.</p>
  {:else if sharing}
    <p class="on" role="status"><span class="dot"></span> Deine Position wird geteilt.</p>
    <button type="button" data-testid="stop-sharing" onclick={stop}>Position nicht mehr teilen</button>
  {:else}
    <p class="muted">Teile die Position deines Fahrzeugs. Sie ist für alle Teilnehmer sichtbar.</p>
    <button type="button" class="primary" data-testid="share-position" onclick={start}>Position teilen</button>
  {/if}
  <p class="error-text" role="alert" data-testid="position-message">{message}</p>
  {#if vehicles.length > 0}
    <h3>Fahrzeuge auf der Karte</h3>
    <ul class="list">
      {#each vehicles as v (v.vehicle_id)}
        <li data-testid="position-entry" data-outdated={v.position?.outdated ?? ""}>
          <span class="ic">{@html icon(v.icon, 28)}</span>
          <span class="t">{v.team_name}</span>
          <span class="s" class:old={v.position?.outdated}>{label(v)}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .positions {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  h3 {
    font-size: 0.9375rem;
    font-weight: 700;
    color: #33414d;
    margin-top: 6px;
  }
  .on {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 700;
    color: #0f4a20;
  }
  .dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #17692f;
    box-shadow: 0 0 0 4px #bfe3c9;
  }
  .error-text:empty {
    display: none;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
  }
  .list .t {
    flex: 1;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .list .s {
    font-size: 0.9375rem;
  }
  .list .s.old {
    font-weight: 700;
    color: #7a4b00;
  }
  .list .ic {
    display: inline-flex;
  }
  :global(.vehicle-marker) {
    display: flex;
    align-items: center;
    gap: 3px;
    max-width: min(70vw, 11rem);
    color: #14202b;
    font: 700 0.8125rem/1.2 system-ui, sans-serif;
    white-space: nowrap;
  }
  /* The exact coordinate: the dot's centre is the position. */
  :global(.vehicle-marker .anchor) {
    flex: none;
    box-sizing: border-box;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #14202b;
    border: 2px solid #fff;
    box-shadow: 0 0 0 1px #14202b;
  }
  :global(.vehicle-marker .label) {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    padding: 2px 8px 2px 3px;
    background: #fff;
    border: 2px solid #14202b;
    border-radius: 20px;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.5);
  }
  :global(.vehicle-marker .name) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(.vehicle-marker .age) {
    flex: none;
  }
  :global(.vehicle-marker .pin) {
    flex: none;
    display: inline-flex;
    width: 30px;
    height: 30px;
  }
  :global(.vehicle-marker[data-own="true"] .label) {
    border: 3px solid #0b5cad;
  }
  :global(.vehicle-marker[data-own="true"] .anchor) {
    background: #0b5cad;
    box-shadow: 0 0 0 1px #0b5cad;
  }
  /* Demo: the own simulated vehicle is an arrow; the box keeps the dot's size so the label stays beside it. */
  :global(.vehicle-marker[data-arrow="true"] .anchor) {
    position: relative;
    background: none;
    border: 0;
    box-shadow: none;
    margin-right: 12px;
  }
  :global(.vehicle-marker[data-arrow="true"] .anchor svg) {
    position: absolute;
    left: -11px;
    top: -11px;
  }
  :global(.vehicle-marker[data-outdated="true"] .label) {
    background: #e3e7ea;
    border-style: dashed;
    border-color: #4a5560;
    color: #33414d;
  }
  :global(.vehicle-marker[data-outdated="true"] .anchor) {
    background: #8a949d;
    box-shadow: 0 0 0 1px #4a5560;
  }
  /* The navigation arrow turns grey with the team name once the position is outdated. */
  :global(.vehicle-marker[data-outdated="true"] .anchor svg path:last-child) {
    fill: #8a949d;
  }
  :global(.vehicle-marker[data-outdated="true"] .anchor svg path:first-child) {
    stroke: #4a5560;
  }
  :global(.vehicle-marker[data-outdated="true"] .pin) {
    filter: grayscale(1);
    opacity: 0.7;
  }
</style>
