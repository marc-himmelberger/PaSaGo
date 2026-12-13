<script lang="ts">
  // Claims (PRD FR-14, FR-15): a vehicle claims one area at a time, informational only.
  // Everyone sees which vehicles claimed which area; several vehicles can share one.
  // Claiming never blocks marking. The state comes from the operation log (ADR 0003).
  import { onMount } from "svelte";
  import { OperationLog, VEHICLE_ICONS, type CollectionState } from "./oplog";

  let {
    token,
    session,
    me,
    areas,
  }: {
    token: string;
    session: () => string;
    me: number;
    areas: { id: number; name: string }[];
  } = $props();

  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  let error = $state("");
  let log: OperationLog | undefined;

  const myVehicle = $derived(current.vehicles.find((v) => v.members.includes(me)));
  const myClaim = $derived(myVehicle ? current.claims[myVehicle.id] : undefined);
  const claimants = (areaId: number) => current.vehicles.filter((v) => current.claims[v.id] === areaId);
  const emoji = (icon: string) => VEHICLE_ICONS.find((i) => i.id === icon)?.emoji ?? "";

  onMount(() => {
    log = new OperationLog(token, session, (s) => (current = s), me);
    log.start();
    return () => log?.stop();
  });

  async function claim(areaId: number) {
    error = "";
    const result = await log!.send({ type: "claim_area", area_id: areaId });
    if (!result.ok) error = "Das hat nicht geklappt. Bitte nochmals versuchen.";
  }
</script>

<section class="claims" data-testid="claims">
  <h2>Gebiete</h2>
  {#if !myVehicle}
    <p class="hint">Tritt einem Fahrzeug bei, um ein Gebiet zu übernehmen.</p>
  {/if}
  <ul>
    {#each areas as area (area.id)}
      <li data-testid="claim-area" class:mine={myClaim === area.id}>
        <span class="name">{area.name}</span>
        <span data-testid="claimants">
          {#each claimants(area.id) as v (v.id)}<span>{emoji(v.icon)} {v.team_name} </span>{/each}
        </span>
        {#if myVehicle && myClaim !== area.id}
          <button type="button" data-testid="claim-button" onclick={() => claim(area.id)}>Gebiet übernehmen</button>
        {/if}
      </li>
    {/each}
  </ul>
  <p class="error" data-testid="claim-error">{error}</p>
</section>

<style>
  .claims h2 { font-size: 1rem; margin: 0.5rem 0 0.2rem; }
  ul { list-style: none; padding: 0 !important; }
  li { margin-bottom: 0.3rem; }
  li.mine .name { font-weight: bold; }
  .hint { font-size: 0.85rem; margin: 0.3rem 0 0; }
  .error { color: #b00020; min-height: 1.2em; font-size: 0.85rem; margin: 0.2rem 0 0; }
</style>
