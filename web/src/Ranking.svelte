<script lang="ts">
  // Area ranking (PRD FR-20): all areas by progress, with the claiming vehicles. Shown in the
  // overflow menu only. Order and completion come from the domain (`domain::ranking`); the
  // progress numbers come from the server, claims and vehicles from the operation log.
  import { onMount } from "svelte";
  import { loadDomain } from "./domain";
  import type { Area } from "./types";
  import { getLog, VEHICLE_ICONS, type CollectionState } from "./oplog";

  let {
    token,
    session,
    me,
    areas,
  }: { token: string; session: () => string; me: number; areas: Area[] } = $props();

  type Row = { rank: number; area_id: number; completion: number; vehicle_ids: string[] };
  type ProgressArea = { area_id: number; controlled_m: number; collected_m: number; open_m: number };

  let current = $state<CollectionState>({ vehicles: [], last_seq: 0, claims: {}, pieces: {} });
  let progress = $state<ProgressArea[]>([]);
  let rows = $state<Row[]>([]);

  const emoji = (icon: string) => VEHICLE_ICONS.find((i) => i.id === icon)?.emoji ?? "";
  const nameOf = (id: number) => areas.find((a) => a.id === id)?.name ?? "";
  const vehicle = (id: string) => current.vehicles.find((v) => v.id === id);

  async function loadProgress() {
    const res = await fetch(`/api/collections/${token}/progress`, { headers: { "X-Session": session() } });
    if (res.ok) progress = (await res.json()).areas;
  }

  // Re-rank whenever progress or claims change.
  $effect(() => {
    const areasJson = JSON.stringify(progress);
    const claimsJson = JSON.stringify(current.claims);
    loadDomain().then((domain) => (rows = JSON.parse(domain.rankAreas(areasJson, claimsJson))));
  });

  onMount(() => {
    const unsubscribe = getLog(token, session, me).subscribe((s) => (current = s));
    void loadProgress();
    const timer = setInterval(loadProgress, 3000);
    return () => {
      clearInterval(timer);
      unsubscribe();
    };
  });
</script>

<section class="ranking" data-testid="ranking">
  <h2>Rangliste der Gebiete</h2>
  <ol>
    {#each rows as row (row.area_id)}
      <li data-testid="ranking-row" data-area={nameOf(row.area_id)}>
        <span class="rank">{row.rank}.</span>
        <span class="name">{nameOf(row.area_id)}</span>
        <span class="percent" data-testid="ranking-percent">{Math.floor(row.completion * 100)} %</span>
        <span class="vehicles" data-testid="ranking-vehicles">
          {#each row.vehicle_ids as id (id)}
            {#if vehicle(id)}<span>{emoji(vehicle(id)!.icon)} {vehicle(id)!.team_name} </span>{/if}
          {/each}
        </span>
      </li>
    {/each}
  </ol>
</section>

<style>
  h2 { font-size: 1rem; margin: 0 1.5rem 0.4rem 0; }
  ol { list-style: none; margin: 0; padding: 0; }
  li { margin-bottom: 0.4rem; }
  .rank { display: inline-block; width: 1.6rem; }
  .name { font-weight: bold; }
  .percent { margin-left: 0.4rem; }
  .vehicles { display: block; margin-left: 1.6rem; font-size: 0.9rem; }
</style>
