<script lang="ts">
  // Areas (PRD FR-14, FR-15, FR-18, FR-19): every area with its progress, the vehicles that
  // claimed it, "Gebiet beitreten" (informational, never blocks marking) and, one tap further,
  // "Gebiet als gesammelt markieren". One list instead of three. Claims come from the
  // operation log (ADR 0003), progress from the server.
  import { onMount } from "svelte";
  import type { Area } from "./types";
  import { getLog, type CollectionState } from "./oplog";
  import MarkArea from "./MarkArea.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import VehicleIcon from "./VehicleIcon.svelte";
  import AreaIcon from "./AreaIcon.svelte";
  import { areaColor } from "./map";

  type Measure = { controlled_m: number; collected_m: number; open_m: number; total_m: number };

  let {
    token,
    session,
    me,
    areas,
    progress = [],
    closed = false,
    pieces,
    onGoVehicle,
    onClaimed,
  }: {
    token: string;
    session: () => string;
    me: number;
    areas: Area[];
    /** Progress per area, from the server. */
    progress?: (Measure & { area_id: number; name: string })[];
    closed?: boolean;
    /** The collection's pieces as loaded (Mark Area needs them). */
    pieces: () => { properties: object; geometry: { coordinates: unknown } }[];
    /** Asks the page to show the vehicle step (no vehicle yet). */
    onGoVehicle?: () => void;
    onClaimed?: () => void;
  } = $props();

  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  let error = $state("");
  let more = $state<number | null>(null);
  const log = $derived(getLog(token, session, me));

  const myVehicle = $derived(current.vehicles.find((v) => v.members.includes(me)));
  const myClaim = $derived(myVehicle ? current.claims[myVehicle.id] : undefined);
  const claimants = (areaId: number) => current.vehicles.filter((v) => current.claims[v.id] === areaId);
  const measureOf = (areaId: number) => progress.find((p) => p.area_id === areaId);

  onMount(() => {
    return log.subscribe((s) => (current = s));
  });

  async function claim(areaId: number) {
    error = "";
    const result = await log.send({ type: "claim_area", area_id: areaId });
    if (!result.ok) error = "Das hat nicht geklappt. Versuche es nochmals.";
    else onClaimed?.();
  }
</script>

<section class="claims" data-testid="claims">
  <h2 class="sr-only">Gebiete</h2>
  {#if areas.length === 0}
    <p class="muted" data-testid="no-areas">Für diese Sammlung gibt es keine Gebiete. Du kannst trotzdem Strassen markieren.</p>
  {:else if !closed && !myVehicle}
    <div class="next">
      <p class="step">Schritt 3 von 3</p>
      <p class="lead">Tritt zuerst einem Fahrzeug bei, dann kannst du ein Gebiet beitreten.</p>
      <button type="button" class="primary" onclick={() => onGoVehicle?.()}>Zum Fahrzeug</button>
    </div>
  {:else if !closed && myClaim === undefined}
    <div class="next" data-testid="next-step-claim">
      <p class="step">Schritt 3 von 3</p>
      <p class="lead">Welches Gebiet fährst du? Tippe auf «Gebiet beitreten». Das ist nur eine Info für die anderen.</p>
    </div>
  {/if}

  <ul>
    {#each areas as area (area.id)}
      {@const m = measureOf(area.id)}
      <li data-testid="area-progress" data-area={area.name}>
        <div class="area" data-testid="claim-area" class:mine={myClaim === area.id}>
          <div class="head">
            <AreaIcon color={areaColor(areas.indexOf(area))} size={22} />
            <strong class="name">{area.name}</strong>
            {#if myClaim === area.id}<span class="badge">Dein Gebiet</span>{/if}
          </div>
          {#if m}<ProgressBar measure={m} testid="area-bar" height={12} />{/if}
          <span class="claimants" data-testid="claimants">
            {#each claimants(area.id) as v (v.id)}
              <span class="chip"><VehicleIcon id={v.icon} size={22} />{v.team_name}</span>
            {/each}
          </span>
          {#if !closed}
            <div class="actions">
              {#if myVehicle && myClaim !== area.id}
                <button type="button" class:primary={myClaim === undefined} data-testid="claim-button" onclick={() => claim(area.id)}>Gebiet beitreten</button>
              {/if}
              <button
                type="button"
                class="quiet"
                data-testid="area-more"
                aria-expanded={more === area.id}
                aria-label="Mehr zu {area.name}"
                onclick={() => (more = more === area.id ? null : area.id)}>{more === area.id ? "Weniger" : "Mehr"}</button
              >
            </div>
          {/if}
          {#if more === area.id && !closed}
            <div class="more">
              <MarkArea {area} {log} logState={current} {closed} {pieces} />
            </div>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
  <p class="error-text" role="alert" data-testid="claim-error">{error}</p>
</section>

<style>
  .claims {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 8px;
  }
  .next {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border: 3px solid #0b5cad;
    border-radius: 16px;
    background: #eaf3fc;
  }
  .step {
    font-size: 0.875rem;
    font-weight: 700;
    color: #08437f;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .lead {
    font-size: 1.0625rem;
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .area {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 2px solid #c8d1d9;
    border-radius: 14px;
    background: #fff;
  }
  .area.mine {
    border-color: #0b5cad;
    background: #eaf3fc;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .name {
    font-size: 1.1875rem;
    flex: 1;
  }
  .badge {
    padding: 2px 10px;
    border-radius: 12px;
    background: #0b5cad;
    color: #fff;
    font-size: 0.875rem;
    font-weight: 700;
  }
  .claimants {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .claimants:empty {
    display: none;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 10px 2px 4px;
    border: 1px solid #9aa7b2;
    border-radius: 16px;
    background: #fff;
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .actions button:first-child:not(.quiet) {
    flex: 1;
  }
  .actions .quiet {
    margin-left: auto;
  }
  .more {
    display: flex;
    flex-direction: column;
    padding-top: 8px;
    border-top: 2px solid #e1e7ec;
  }
  /* A phone: the step card is compact, so the first area (and its button) is in view. */
  @media (max-height: 900px) {
    .next {
      gap: 2px;
      padding: 6px 12px;
      border-width: 2px;
    }
    .step {
      font-size: 0.75rem;
    }
    .lead {
      font-size: 0.9375rem;
    }
    .area {
      padding: 8px 12px;
    }
  }
  .error-text:empty {
    display: none;
  }
</style>
