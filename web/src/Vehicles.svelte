<script lang="ts">
  // Vehicles of a collection (PRD FR-12, FR-13): create one with team name and icon,
  // join one, and see who is in which vehicle and who is at the collection point.
  // The state comes from the operation log (ADR 0003), live for all participants.
  // Without a vehicle this is the one clear next step: create one or join one.
  import { onMount, type Snippet } from "svelte";
  import { getLog, VEHICLE_ICONS, type CollectionState, type VehicleIconId } from "./oplog";
  import VehicleIcon from "./VehicleIcon.svelte";

  type Participant = { id: number; nickname: string };
  let {
    token,
    session,
    me,
    participants,
    refresh,
    closed = false,
    positionSection,
    positionStep,
    positionDecided = true,
    onVehicle,
    steps = 3,
  }: {
    token: string;
    session: () => string;
    me: number;
    participants: Participant[];
    /** Asks the page to reload the participant list (someone new appeared in the log). */
    refresh: () => void;
    closed?: boolean;
    /** The position switch: right under the own vehicle, else further down (one instance, never remounted). */
    positionSection?: Snippet;
    /** The guided position step, shown first (above the own vehicle) until the participant decided. */
    positionStep?: Snippet;
    /** Whether the participant decided about sharing (the permanent section appears then). */
    positionDecided?: boolean;
    /** Called when the participant got a vehicle (created or joined). */
    onVehicle?: () => void;
    /** How many steps the first use has: vehicle, position, area (2 without areas). */
    steps?: number;
  } = $props();

  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  // Demo builds prefill the dialog (the participant still confirms it).
  const demoTeamName = __PASAGO_DEMO__ ? "DemOkto" : "";
  let teamName = $state(demoTeamName);
  let icon = $state<VehicleIconId | "">("");
  let error = $state("");
  let creating = $state(false);
  const log = $derived(getLog(token, session, me));

  const MAX_VEHICLES = 8;
  const taken = $derived(new Set(current.vehicles.map((v) => v.icon)));
  const nickname = (id: number) => participants.find((p) => p.id === id)?.nickname ?? "…";
  const inVehicle = $derived(new Set(current.vehicles.flatMap((v) => v.members)));
  const atCollectionPoint = $derived(participants.filter((p) => !inVehicle.has(p.id)));
  const myVehicle = $derived(current.vehicles.find((v) => v.members.includes(me)));
  const others = $derived(current.vehicles.filter((v) => !v.members.includes(me)));
  const full = $derived(current.vehicles.length >= MAX_VEHICLES);
  const iconName = (id: VehicleIconId) => VEHICLE_ICONS.find((i) => i.id === id)?.label ?? "";

  onMount(() => {
    return log.subscribe((s) => {
      current = s;
      if (s.vehicles.some((v) => v.members.some((m) => !participants.some((p) => p.id === m)))) refresh();
    });
  });

  const REJECTED: Record<string, string> = {
    icon_taken: "Dieses Symbol ist schon vergeben. Wähle ein anderes.",
    too_many_vehicles: "Es gibt schon 8 Fahrzeuge. Tritt einem bei.",
    invalid_team_name: "Gib einen Teamnamen mit 1 bis 40 Zeichen ein.",
    unknown_vehicle: "Dieses Fahrzeug gibt es nicht mehr.",
  };

  async function run(kind: Parameters<typeof log.send>[0]) {
    error = "";
    const result = await log.send(kind);
    if (!result.ok) error = REJECTED[result.rejected ?? ""] ?? "Das hat nicht geklappt. Versuche es nochmals.";
    return result.ok;
  }

  /** A free icon, chosen at random, so a new team needs one tap less. */
  function freeIcon(): VehicleIconId | "" {
    // Demo builds preselect the octopus (with the prefilled team name) unless it is taken.
    if (__PASAGO_DEMO__ && !taken.has("octopus")) return "octopus";
    const free = VEHICLE_ICONS.filter((i) => !taken.has(i.id));
    return free.length ? free[Math.floor(Math.random() * free.length)].id : "";
  }

  function startCreating() {
    icon = freeIcon();
    creating = true;
  }

  async function create(event: Event) {
    event.preventDefault();
    if (!teamName.trim()) return (error = "Gib einen Teamnamen ein, z. B. «Rote Raben».");
    if (!icon) return (error = "Wähle ein Symbol für dein Fahrzeug.");
    if (await run({ type: "create_vehicle", team_name: teamName, icon })) {
      creating = false;
      teamName = demoTeamName;
      icon = "";
      onVehicle?.();
    }
  }

  async function join(id: string) {
    if (await run({ type: "join_vehicle", vehicle_id: id })) onVehicle?.();
  }
</script>

<section class="vehicles" data-testid="vehicles">
  <h2 class="sr-only">Fahrzeug</h2>

  {#if myVehicle}
    <div class="mine" data-testid="vehicle" style="order: 1">
      <VehicleIcon id={myVehicle.icon} size={44} />
      <div class="who">
        <strong class="team">{myVehicle.team_name}</strong>
        <span class="muted small">Dein Fahrzeug</span>
        <ul class="members" data-testid="vehicle-members">
          {#each myVehicle.members as m (m)}<li>{nickname(m)}</li>{/each}
        </ul>
      </div>
      {#if !closed}
        <button type="button" class="danger" onclick={() => run({ type: "leave_vehicle" })}>Verlassen</button>
      {/if}
    </div>
  {:else if !closed && !creating}
    <div class="next" data-testid="next-step-vehicle" style="order: 1">
      <p class="step">Schritt 1 von {steps}</p>
      <h3>Bist du mit einem Fahrzeug unterwegs?</h3>
      <p class="muted">Lege dein Fahrzeug an oder tritt einem bei. Ohne Fahrzeug bist du am Sammelplatz.</p>
      <button type="button" class="primary big" data-testid="new-vehicle" disabled={full} onclick={startCreating}>
        Fahrzeug anlegen
      </button>
      {#if full}<p class="muted small">Alle 8 Fahrzeuge sind vergeben. Tritt einem bei.</p>{/if}
    </div>
  {/if}

  {#if creating}
    <form class="create" onsubmit={create} style="order: 2">
      <h3>Neues Fahrzeug</h3>
      <label class="field">
        <span>Teamname</span>
        <input bind:value={teamName} data-testid="team-name" maxlength="40" autocomplete="off" autocapitalize="words" enterkeyhint="done" placeholder="z. B. Rote Raben" />
      </label>
      <div class="field">
        <span id="icon-label">Symbol</span>
        <div class="icons" role="radiogroup" aria-labelledby="icon-label">
          {#each VEHICLE_ICONS as i (i.id)}
            <button
              type="button"
              role="radio"
              aria-checked={icon === i.id}
              class="iconbtn"
              class:selected={icon === i.id}
              disabled={taken.has(i.id)}
              aria-label={taken.has(i.id) ? `${i.label} (vergeben)` : i.label}
              data-testid="icon-{i.id}"
              onclick={() => (icon = i.id)}
            >
              <VehicleIcon id={i.id} size={36} />
              <span class="iname">{taken.has(i.id) ? "vergeben" : i.label}</span>
            </button>
          {/each}
        </div>
      </div>
      <div class="row">
        <button type="submit" class="primary">Anlegen</button>
        <button type="button" onclick={() => (creating = false)}>Abbrechen</button>
      </div>
    </form>
  {/if}

  {#if myVehicle && !positionDecided && !closed}
    <div class="step-position" style="order: 0">{@render positionStep?.()}</div>
  {/if}

  <!-- One instance, never remounted: hidden while the guided step asks. -->
  <div class="position" class:asking={myVehicle && !positionDecided && !closed} style="order: {myVehicle ? 2 : 7}">{@render positionSection?.()}</div>

  {#if others.length > 0}
    <h3 class="head" style="order: 4">{myVehicle ? "Weitere Fahrzeuge" : "Oder tritt einem Fahrzeug bei"}</h3>
    {#each others as v (v.id)}
      <div class="vehicle" data-testid="vehicle" style="order: 5">
        <VehicleIcon id={v.icon} size={36} />
        <div class="who">
          <strong class="team">{v.team_name}</strong>
          <ul class="members" data-testid="vehicle-members">
            {#each v.members as m (m)}<li>{nickname(m)}</li>{/each}
          </ul>
        </div>
        {#if !closed}
          <button type="button" class:primary={!myVehicle} data-testid="join-vehicle" aria-label="Fahrzeug {v.team_name} ({iconName(v.icon)}) beitreten" onclick={() => join(v.id)}>
            Beitreten
          </button>
        {/if}
      </div>
    {/each}
  {/if}

  {#if myVehicle && !creating && !closed}
    <button type="button" class="quiet" style="order: 6" data-testid="new-vehicle" disabled={full} onclick={startCreating}>Weiteres Fahrzeug anlegen</button>
  {/if}

  <h3 class="head" style="order: 8">Am Sammelplatz</h3>
  <ul class="at-point" data-testid="participants" style="order: 9">
    {#each atCollectionPoint as p (p.id)}
      <li data-testid="participant">{p.nickname}</li>
    {/each}
  </ul>
  {#if atCollectionPoint.length === 0}<p class="muted small" style="order: 9">Alle sind in einem Fahrzeug.</p>{/if}
  <p class="error-text" role="alert" data-testid="vehicle-error" style="order: 10">{error}</p>
</section>

<style>
  .vehicles {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 8px;
  }
  .next {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px;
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
  h3 {
    font-size: 1.1875rem;
    line-height: 1.25;
  }
  .head {
    font-size: 0.9375rem;
    font-weight: 700;
    color: #33414d;
    margin-top: 6px;
  }
  .big {
    min-height: 56px;
    font-size: 1.1875rem;
  }
  /* A short screen: the first step is a compact card, so the map keeps 40 % of the screen. */
  @media (max-height: 900px) {
    .next {
      gap: 2px;
      padding: 6px 12px;
      border-width: 2px;
    }
    .next .muted {
      display: none;
    }
    .next .step {
      font-size: 0.75rem;
    }
    .next h3 {
      font-size: 1.0625rem;
    }
    .next .big {
      min-height: 48px;
    }
  }
  .mine,
  .vehicle {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border: 2px solid #c8d1d9;
    border-radius: 14px;
    background: #fff;
  }
  .mine {
    border-color: #0b5cad;
    background: #eaf3fc;
  }
  .who {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  .team {
    font-size: 1.125rem;
    overflow-wrap: anywhere;
  }
  .members,
  .at-point {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    font-size: 0.9375rem;
  }
  .members li:not(:last-child)::after {
    content: ",";
  }
  .at-point li {
    padding: 4px 12px;
    border-radius: 14px;
    background: #eef2f5;
    border: 1px solid #c8d1d9;
  }
  .create {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px;
    border: 2px solid #c8d1d9;
    border-radius: 14px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-weight: 700;
  }
  .icons {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }
  .iconbtn {
    flex-direction: column;
    gap: 2px;
    padding: 6px 2px;
    min-height: 72px;
    border-color: #9aa7b2;
    color: #14202b;
  }
  .iconbtn .iname {
    font-size: 0.8125rem;
    font-weight: 600;
  }
  .iconbtn.selected {
    border-color: #0b5cad;
    background: #d6e8fb;
    box-shadow: inset 0 0 0 2px #0b5cad;
  }
  .iconbtn:disabled {
    background: repeating-linear-gradient(135deg, #eef2f5 0 6px, #dfe5ea 6px 12px);
    color: #33414d;
  }
  .iconbtn:disabled :global(svg) {
    opacity: 0.45;
  }
  .position {
    display: flex;
    flex-direction: column;
  }
  .position.asking {
    display: none;
  }
  .row {
    display: flex;
    gap: 10px;
  }
  .row button {
    flex: 1;
  }
  .error-text:empty {
    display: none;
  }
</style>
