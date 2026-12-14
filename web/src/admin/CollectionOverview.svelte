<script lang="ts">
  // Overview of one collection for the Platform Admin (PRD FR-9, FR-13, FR-17, FR-18, FR-36): its Join Link,
  // progress overall and per area, vehicles, participants, closing time and the Action Log, and the live
  // map to look at. Read-only except for closing; the numbers come from the server.
  import { onMount } from "svelte";
  import ActionLog from "./ActionLog.svelte";
  import Breadcrumb from "./Breadcrumb.svelte";
  import ClosingControls from "./ClosingControls.svelte";
  import JoinLink from "./JoinLink.svelte";
  import OverviewMap from "./OverviewMap.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import { dayLabel } from "./format";
  import { paths } from "./route.svelte";
  import type { Api } from "./session.svelte";
  import { joinUrl, type Collection } from "./types";
  import { VEHICLE_ICONS } from "../oplog";

  type Progress = { controlled_m: number; collected_m: number; open_m: number; total_m: number };
  type Overview = {
    collection: Collection;
    progress: { overall: Progress; areas: (Progress & { area_id: number; name: string })[] };
    areas: { id: number; name: string; polygon: [number, number][] }[];
    vehicles: {
      vehicle_id: string;
      team_name: string;
      icon: string;
      members: string[];
      claim: string | null;
      position: { lon: number; lat: number; age_secs: number; outdated: boolean } | null;
    }[];
    participants: string[];
  };

  let { id, api }: { id: number; api: Api } = $props();

  let data = $state<Overview | null>(null);
  let pieces = $state<{ features: { geometry: { coordinates: [number, number][] } }[] } | null>(null);
  let today = $state("");
  let missing = $state(false);

  async function load() {
    const [o, p] = await Promise.all([api("GET", `/collections/${id}/overview`), api("GET", `/collections/${id}/pieces`)]);
    if (o.status === 404) return (missing = true);
    if (o.ok) data = await o.json();
    if (p.ok) pieces = await p.json();
  }

  onMount(() => {
    void load();
    void api("GET", "/today").then(async (r) => r.ok && (today = (await r.json()).day));
    // The live view follows the collection every few seconds while the page is in front.
    const timer = setInterval(() => {
      if (!document.hidden) void load();
    }, 5000);
    return () => clearInterval(timer);
  });

  const c = $derived(data?.collection);
  const iconOf = (icon: string) => VEHICLE_ICONS.find((i) => i.id === icon)?.emoji ?? "🚚";
</script>

{#if missing}
  <Breadcrumb items={[{ label: "Gemeinden", href: paths.home }, { label: "Unbekannte Sammlung" }]} />
  <p class="notice warn">Diese Sammlung gibt es nicht. <a href={paths.home}>Zurück zu den Gemeinden</a></p>
{:else if !data || !c}
  <p class="muted">Lädt …</p>
{:else}
  <Breadcrumb
    items={[
      { label: "Gemeinden", href: paths.home },
      { label: c.municipality, href: paths.municipality(c.municipality_id) },
      { label: `Sammlung ${dayLabel(c.day)}` },
    ]}
  />

  <div class="stack" data-testid="collection-overview">
    <div class="spread">
      <div>
        <div class="row" style="gap: 10px">
          <h1>Sammlung {dayLabel(c.day)}</h1>
          <span class="chip {c.closed ? 'closed' : 'open'}" data-testid="collection-state">{c.closed ? "Geschlossen" : "Offen"}</span>
          {#if c.is_today}<span class="chip today">Heute</span>{/if}
        </div>
        <p class="muted">{c.municipality}, Gebietsaufteilung «{c.layout_name}»</p>
      </div>
      <a class="btn" href={paths.municipality(c.municipality_id)}>Zur Gemeinde {c.municipality}</a>
    </div>

    <section class="card">
      <div class="card-head"><h2>Beitrittslink</h2></div>
      <JoinLink url={joinUrl(c)} title={`${c.municipality}, ${dayLabel(c.day)}`} />
    </section>

    <div class="cols">
      <div class="stack">
        <section class="card stack">
          <h2>Fortschritt</h2>
          <ProgressBar
            testid="progress-overall"
            controlled={data.progress.overall.controlled_m}
            collected={data.progress.overall.collected_m}
            open={data.progress.overall.open_m}
          />
          {#if data.progress.areas.length > 0}
            <ul class="plain list" data-testid="progress-areas">
              {#each data.progress.areas as a (a.area_id)}
                <li class="stack" style="gap: 6px" data-testid="progress-area">
                  <strong>{a.name}</strong>
                  <ProgressBar controlled={a.controlled_m} collected={a.collected_m} open={a.open_m} />
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <div class="card-head"><h2>Live-Karte</h2><span class="muted small">Nur ansehen, aktualisiert sich alle paar Sekunden</span></div>
          <OverviewMap {pieces} areas={data.areas} vehicles={data.vehicles} collectionPoint={c.collection_point} />
        </section>
      </div>

      <div class="stack">
        <section class="card">
          <div class="card-head"><h2>Schliessung</h2></div>
          <ClosingControls collection={c} {today} {api} onchange={(updated) => data && (data.collection = updated)} />
        </section>

        <section class="card">
          <div class="card-head"><h2>Fahrzeuge</h2><span class="muted" data-testid="vehicle-count">{data.vehicles.length}</span></div>
          {#if data.vehicles.length === 0}
            <p class="empty">Noch kein Fahrzeug unterwegs.</p>
          {:else}
            <ul class="plain list" data-testid="vehicles">
              {#each data.vehicles as v (v.vehicle_id)}
                <li data-testid="vehicle">
                  <strong>{iconOf(v.icon)} {v.team_name}</strong>
                  <p class="muted small">
                    {v.members.join(", ") || "niemand"}
                    {v.claim ? ` · Gebiet «${v.claim}»` : ""}
                    {v.position ? (v.position.outdated ? " · Position veraltet" : " · Position bekannt") : " · ohne Position"}
                  </p>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <div class="card-head">
            <h2>Teilnehmer</h2>
            <span class="muted" data-testid="participant-count">{c.participant_count}</span>
          </div>
          {#if data.participants.length === 0}
            <p class="empty">Noch niemand beigetreten. Verteile den Beitrittslink.</p>
          {:else}
            <p data-testid="participants">{data.participants.join(", ")}</p>
          {/if}
        </section>

        <section class="card">
          <div class="card-head"><h2>Aktionslog</h2></div>
          <ActionLog collectionId={c.id} {api} />
        </section>
      </div>
    </div>
  </div>
{/if}
