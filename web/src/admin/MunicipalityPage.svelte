<script lang="ts">
  // One municipality in three steps: street data, area layouts, collections.
  import Breadcrumb from "./Breadcrumb.svelte";
  import CollectionList from "./CollectionList.svelte";
  import ImportButton from "./ImportButton.svelte";
  import LayoutList from "./LayoutList.svelte";
  import { paths } from "./route.svelte";
  import type { Api } from "./session.svelte";
  import type { Municipality } from "./types";

  let { municipality, refresh, api }: { municipality: Municipality; refresh: () => Promise<void>; api: Api } = $props();

  let layoutCount = $state(0);
  const latest = $derived(municipality.versions.length ? Math.max(...municipality.versions.map((v) => v.number)) : null);
</script>

<Breadcrumb items={[{ label: "Gemeinden", href: paths.home }, { label: municipality.name }]} />

<div class="stack steps" data-testid="municipality">
  <div class="spread">
    <h1>{municipality.name}</h1>
    <span class="muted">OSM-Relation {municipality.osm_relation_id}</span>
  </div>

  <section class="card">
    <div class="card-head">
      <h2 class="step-title">Strassendaten</h2>
      <ImportButton {municipality} {api} {refresh} />
    </div>
    {#if municipality.versions.length === 0}
      <p class="notice">Importiere zuerst die Strassen der Gemeinde. Das dauert wenige Sekunden.</p>
    {:else}
      <ul class="plain">
        {#each municipality.versions as v (v.id)}
          <li data-testid="version">Strassendaten-Version {v.number}: {v.piece_count} Stücke</li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="card">
    <LayoutList municipalityId={municipality.id} {api} hasVersion={municipality.versions.length > 0} latestVersion={latest} onchange={(n) => (layoutCount = n)} />
  </section>

  <section class="card">
    <CollectionList municipalityId={municipality.id} {api} canCreate={layoutCount > 0} />
  </section>
</div>
