<script lang="ts">
  // Collections of the Platform Admin (PRD FR-7, FR-8): create one from an area
  // layout and a day, and hand out its join link.
  import { onMount } from "svelte";

  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Layout = { id: number; name: string };
  type Collection = {
    id: number;
    municipality: string;
    layout_name: string;
    day: string;
    join_path: string;
    participant_count: number;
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

  const link = (c: Collection) => `${location.origin}${c.join_path}`;

  onMount(refresh);
</script>

<section>
  <h3>Sammlungen</h3>
  <ul data-testid="collections">
    {#each collections as c (c.id)}
      <li data-testid="collection">
        {c.day}, {c.layout_name}: {c.participant_count} Teilnehmer<br />
        Beitrittslink: <a href={c.join_path} data-testid="join-link">{link(c)}</a>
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
