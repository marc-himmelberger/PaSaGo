<script lang="ts">
  // The collections of one municipality, newest day first (PRD FR-7, FR-9). Each row says whether the
  // collection is open or closed and whether its day is today, and leads to its overview.
  import { onMount } from "svelte";
  import { dayLabel } from "./format";
  import { paths } from "./route.svelte";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import { joinUrl, type Collection } from "./types";

  let { municipalityId, api, canCreate }: { municipalityId: number; api: Api; canCreate: boolean } = $props();

  let collections = $state<Collection[]>([]);
  let loaded = $state(false);

  async function refresh() {
    const res = await api("GET", "/collections");
    if (res.ok) {
      const all: Collection[] = await res.json();
      collections = all.filter((c) => c.municipality_id === municipalityId);
      loaded = true;
    }
  }

  async function copy(c: Collection) {
    try {
      await navigator.clipboard.writeText(joinUrl(c));
      toast.show("Link kopiert");
    } catch {
      toast.show("Kopieren war nicht möglich. Öffne die Übersicht der Sammlung und kopiere den Link dort.", true);
    }
  }

  onMount(refresh);
</script>

<div>
  <div class="card-head">
    <h2 class="step-title">Sammlungen</h2>
    {#if canCreate}
      <a class="btn primary" href={paths.newCollection(municipalityId)} data-testid="new-collection">Neue Sammlung</a>
    {:else}
      <span class="btn primary" aria-disabled="true" role="link" data-testid="new-collection">Neue Sammlung</span>
    {/if}
  </div>
  {#if !canCreate}
    <p class="hint" style="margin-bottom: 12px">Lege zuerst eine Gebietsaufteilung mit Gebieten an.</p>
  {/if}
  {#if loaded && collections.length === 0}
    <p class="empty">Noch keine Sammlung. Eine Sammlung ist ein Sammeltag mit einer Gebietsaufteilung.</p>
  {/if}
  <ul class="plain list" data-testid="collections">
    {#each collections as c (c.id)}
      <li data-testid="collection">
        <div class="spread">
          <div>
            <div class="row" style="gap: 8px">
              <strong>{dayLabel(c.day)}</strong>
              <span class="chip {c.closed ? 'closed' : 'open'}" data-testid="collection-state">{c.closed ? "Geschlossen" : "Offen"}</span>
              {#if c.is_today}<span class="chip today" data-testid="collection-today">Heute</span>{/if}
            </div>
            <p class="muted small">{c.layout_name}, {c.participant_count} Teilnehmer</p>
          </div>
          <div class="row">
            <button type="button" class="btn" data-testid="copy-link-row" onclick={() => copy(c)}>Link kopieren</button>
            <a class="btn primary" href={paths.collection(c.id)} data-testid="open-collection">Übersicht</a>
          </div>
        </div>
      </li>
    {/each}
  </ul>
</div>
