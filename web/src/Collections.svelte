<script lang="ts">
  // Collections of the Platform Admin (PRD FR-7, FR-8): create one from an area
  // layout and a day, and hand out its join link.
  import { onMount } from "svelte";
  import ActionLog from "./ActionLog.svelte";

  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Layout = { id: number; name: string };
  type Collection = {
    id: number;
    municipality: string;
    layout_name: string;
    day: string;
    join_path: string;
    participant_count: number;
    closed: boolean;
    closes_at: number | null;
  };

  let { municipalityName, municipalityId, api }: { municipalityName: string; municipalityId: number; api: Api } = $props();

  let layouts = $state<Layout[]>([]);
  let collections = $state<Collection[]>([]);
  let layoutId = $state("");
  let day = $state(new Date().toISOString().slice(0, 10));
  let message = $state("");

  async function refresh() {
    const l = await api("GET", `/municipalities/${municipalityId}/layouts`);
    if (l.ok) layouts = await l.json();
    const c = await api("GET", "/collections");
    if (c.ok) collections = (await c.json()).filter((x: Collection) => x.municipality === municipalityName);
    if (!layoutId && layouts.length > 0) layoutId = String(layouts[0].id);
  }

  async function create(event: Event) {
    event.preventDefault();
    const res = await api("POST", "/collections", { layout_id: Number(layoutId), day });
    message = res.ok ? "" : "Sammlung konnte nicht angelegt werden";
    await refresh();
  }

  // Closing (PRD FR-9): now, or at the end of a chosen day; the data always stays.
  let untilDay = $state(new Date().toISOString().slice(0, 10));

  async function closeNow(c: Collection) {
    message = (await api("POST", `/collections/${c.id}/close`)).ok ? "" : "Sammlung konnte nicht geschlossen werden";
    await refresh();
  }

  async function closeAtEndOf(c: Collection, until_day: string | null) {
    message = (await api("PUT", `/collections/${c.id}/closing`, { until_day })).ok
      ? ""
      : "Schliessungszeitpunkt konnte nicht gesetzt werden";
    await refresh();
  }

  const closingText = (c: Collection) =>
    c.closes_at === null
      ? ""
      : new Date(c.closes_at * 1000).toLocaleString("de-CH", { timeZone: "Europe/Zurich" });

  const link = (c: Collection) => `${location.origin}${c.join_path}`;

  onMount(refresh);
</script>

<section>
  <h3>Sammlungen</h3>
  <ul data-testid="collections">
    {#each collections as c (c.id)}
      <li data-testid="collection">
        {c.day}, {c.layout_name}: {c.participant_count} Teilnehmer<br />
        Beitrittslink: <a href={c.join_path} data-testid="join-link">{link(c)}</a><br />
        <span data-testid="collection-state">{c.closed ? "Geschlossen" : "Offen"}</span>
        ({c.closed ? "seit" : "bis"} {closingText(c)})
        {#if !c.closed}
          <button type="button" data-testid="close-now" onclick={() => closeNow(c)}>Jetzt beenden</button>
        {/if}
        <input type="date" bind:value={untilDay} data-testid="closing-day" aria-label="Schliessen am Ende des Tages" />
        <button type="button" data-testid="close-at-day" onclick={() => closeAtEndOf(c, untilDay)}>Am Tagesende beenden</button>
        <button type="button" data-testid="close-default" onclick={() => closeAtEndOf(c, null)}>Zurück zum Tagesende der Sammlung</button>
        <ActionLog collectionId={c.id} {api} />
      </li>
    {/each}
  </ul>
  {#if layouts.length > 0}
    <form onsubmit={create}>
      <label>
        Gebietsaufteilung
        <select bind:value={layoutId} data-testid="collection-layout">
          {#each layouts as l (l.id)}<option value={String(l.id)}>{l.name}</option>{/each}
        </select>
      </label>
      <label>Tag <input type="date" bind:value={day} data-testid="collection-day" /></label>
      <button type="submit">Sammlung anlegen</button>
    </form>
  {/if}
  <p data-testid="collection-message">{message}</p>
</section>
