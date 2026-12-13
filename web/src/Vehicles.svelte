<script lang="ts">
  // Vehicles of a collection (PRD FR-12, FR-13): create one with team name and icon,
  // join one, and see who is in which vehicle and who is at the collection point.
  // The state comes from the operation log (ADR 0003), live for all participants.
  import { onMount } from "svelte";
  import { OperationLog, VEHICLE_ICONS, type CollectionState, type VehicleIconId } from "./oplog";

  type Participant = { id: number; nickname: string };
  let {
    token,
    session,
    me,
    participants,
    refresh,
  }: {
    token: string;
    session: () => string;
    me: number;
    participants: Participant[];
    /** Asks the page to reload the participant list (someone new appeared in the log). */
    refresh: () => void;
  } = $props();

  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  let teamName = $state("");
  let icon = $state<VehicleIconId | "">("");
  let error = $state("");
  let creating = $state(false);
  let log: OperationLog | undefined;

  const MAX_VEHICLES = 8;
  const taken = $derived(new Set(current.vehicles.map((v) => v.icon)));
  const nickname = (id: number) => participants.find((p) => p.id === id)?.nickname ?? "…";
  const inVehicle = $derived(new Set(current.vehicles.flatMap((v) => v.members)));
  const atCollectionPoint = $derived(participants.filter((p) => !inVehicle.has(p.id)));
  const myVehicle = $derived(current.vehicles.find((v) => v.members.includes(me)));
  const iconOf = (id: VehicleIconId) => VEHICLE_ICONS.find((i) => i.id === id)!;

  onMount(() => {
    log = new OperationLog(token, session, (s) => {
      current = s;
      if (s.vehicles.some((v) => v.members.some((m) => !participants.some((p) => p.id === m)))) refresh();
    }, me);
    log.start();
    return () => log?.stop();
  });

  const REJECTED: Record<string, string> = {
    icon_taken: "Dieses Symbol ist schon vergeben.",
    too_many_vehicles: "Es gibt schon 8 Fahrzeuge in dieser Sammlung.",
    invalid_team_name: "Bitte einen Teamnamen mit 1 bis 40 Zeichen wählen.",
    unknown_vehicle: "Dieses Fahrzeug gibt es nicht mehr.",
  };

  async function run(kind: Parameters<OperationLog["send"]>[0]) {
    error = "";
    const result = await log!.send(kind);
    if (!result.ok) error = REJECTED[result.rejected ?? ""] ?? "Das hat nicht geklappt. Bitte nochmals versuchen.";
    return result.ok;
  }

  async function create(event: Event) {
    event.preventDefault();
    if (!icon) return (error = "Bitte ein Symbol wählen.");
    if (await run({ type: "create_vehicle", team_name: teamName, icon })) {
      creating = false;
      teamName = "";
      icon = "";
    }
  }
</script>

<section class="vehicles" data-testid="vehicles">
  <h2>Fahrzeuge</h2>
  {#each current.vehicles as v (v.id)}
    <div class="vehicle" data-testid="vehicle">
      <strong>{iconOf(v.icon).emoji} {v.team_name}</strong>
      {#if v.members.includes(me)}
        <button type="button" onclick={() => run({ type: "leave_vehicle" })}>Verlassen</button>
      {:else}
        <button type="button" data-testid="join-vehicle" onclick={() => run({ type: "join_vehicle", vehicle_id: v.id })}>
          Beitreten
        </button>
      {/if}
      <ul data-testid="vehicle-members">
        {#each v.members as m (m)}<li>{nickname(m)}</li>{/each}
      </ul>
    </div>
  {/each}

  <h2>Am Sammelplatz</h2>
  <ul data-testid="participants">
    {#each atCollectionPoint as p (p.id)}
      <li data-testid="participant">{p.nickname}</li>
    {/each}
  </ul>

  {#if !creating}
    <button type="button" data-testid="new-vehicle" disabled={current.vehicles.length >= MAX_VEHICLES} onclick={() => (creating = true)}>
      Fahrzeug anlegen
    </button>
    {#if myVehicle}<p class="hint">Du bist in: {myVehicle.team_name}</p>{/if}
  {:else}
    <form onsubmit={create}>
      <label>Teamname <input bind:value={teamName} data-testid="team-name" maxlength="40" autocomplete="off" /></label>
      <div class="icons" role="radiogroup" aria-label="Symbol">
        {#each VEHICLE_ICONS as i (i.id)}
          <button
            type="button"
            role="radio"
            aria-checked={icon === i.id}
            class:selected={icon === i.id}
            disabled={taken.has(i.id)}
            title={i.label}
            data-testid="icon-{i.id}"
            onclick={() => (icon = i.id)}>{i.emoji}</button
          >
        {/each}
      </div>
      <button type="submit">Anlegen</button>
      <button type="button" onclick={() => (creating = false)}>Abbrechen</button>
    </form>
  {/if}
  <p class="error" data-testid="vehicle-error">{error}</p>
</section>

<style>
  .vehicles h2 { font-size: 1rem; margin: 0.5rem 0 0.2rem; }
  .vehicle { margin-bottom: 0.4rem; }
  ul { margin: 0; padding-left: 1.2rem; }
  input { width: 100%; box-sizing: border-box; }
  .icons { display: grid; grid-template-columns: repeat(4, 1fr); gap: 0.2rem; margin: 0.3rem 0; }
  .icons button { font-size: 1.4rem; }
  .icons button.selected { outline: 3px solid #1b5fd1; }
  .icons button:disabled { opacity: 0.3; }
  .hint { font-size: 0.85rem; margin: 0.3rem 0 0; }
  .error { color: #b00020; min-height: 1.2em; font-size: 0.85rem; margin: 0.2rem 0 0; }
</style>
