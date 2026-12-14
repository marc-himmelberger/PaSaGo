<script lang="ts">
  // Home of the Platform Admin: the municipalities (PRD FR-1) and the form to add one.
  import ImportButton from "./ImportButton.svelte";
  import { paths } from "./route.svelte";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import type { Municipality } from "./types";

  let {
    municipalities,
    loaded,
    refresh,
    api,
  }: { municipalities: Municipality[]; loaded: boolean; refresh: () => Promise<void>; api: Api } = $props();

  let relationId = $state("");
  let name = $state("");
  let busy = $state(false);

  async function create(event: Event) {
    event.preventDefault();
    busy = true;
    const res = await api("POST", "/municipalities", { osm_relation_id: Number(relationId), name });
    busy = false;
    if (!res.ok) {
      return toast.show("Die Gemeinde konnte nicht angelegt werden. Prüfe, ob Relation-Nummer und Name stimmen.", true);
    }
    relationId = name = "";
    await refresh();
  }
</script>

<h1>Gemeinden</h1>

{#if loaded && municipalities.length === 0}
  <p class="notice" data-testid="first-steps">
    Noch keine Gemeinde. Lege unten deine erste Gemeinde an, importiere ihre Strassen und teile sie in Gebiete auf.
    Danach kannst du eine Sammlung anlegen.
  </p>
{/if}

<ul class="plain stack" data-testid="municipalities">
  {#each municipalities as m (m.id)}
    <li class="card" data-testid="municipality">
      <div class="card-head">
        <div>
          <h2>{m.name}</h2>
          <p class="muted small">OSM-Relation {m.osm_relation_id}</p>
        </div>
        <div class="row">
          <ImportButton municipality={m} {api} {refresh} />
          <a class="btn primary" href={paths.municipality(m.id)} data-testid="open-municipality">Öffnen</a>
        </div>
      </div>
      {#if m.versions.length === 0}
        <p class="muted">Noch keine Strassendaten. Starte den Import, damit du Gebietsaufteilungen anlegen kannst.</p>
      {:else}
        <ul class="plain">
          {#each m.versions as v (v.id)}
            <li data-testid="version">Strassendaten-Version {v.number}: {v.piece_count} Stücke</li>
          {/each}
        </ul>
      {/if}
    </li>
  {/each}
</ul>

<form class="card stack" onsubmit={create}>
  <h2>Gemeinde anlegen</h2>
  <div class="form-row">
    <label class="field">
      <span>OSM-Relation</span>
      <input bind:value={relationId} data-testid="relation" inputmode="numeric" required aria-describedby="relation-hint" />
    </label>
    <label class="field">
      <span>Name</span>
      <input bind:value={name} data-testid="name" required />
    </label>
    <button type="submit" class="btn primary" disabled={busy}>Gemeinde anlegen</button>
  </div>
  <p class="hint" id="relation-hint">
    Die OSM-Relation ist die Nummer der Gemeinde auf openstreetmap.org: Gemeinde suchen, anklicken, «Relation 1234567» im Titel.
  </p>
</form>
