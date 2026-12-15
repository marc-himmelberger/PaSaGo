<script lang="ts">
  // Overflow menu of the participant page (PRD FR-20, FR-41 follow-ups): the "⋮" button in the top
  // bar. Features that must not clutter the main screen (History, ranking, about the map) add an
  // entry: give `items` an `{id, label}` and render its content in the `content` snippet, which
  // gets the open entry's id and a function that closes the page. An entry opens as a page over the map.
  import type { Snippet } from "svelte";
  import { portal } from "./portal";

  let {
    items,
    content,
    suspended = $bindable(false),
  }: {
    items: { id: string; label: string }[];
    content: Snippet<[string, () => void]>;
    /** The open page is hidden but kept (list, scroll position), e.g. while the map shows what the page pointed at. */
    suspended?: boolean;
  } = $props();

  let menuOpen = $state(false);
  let openId = $state<string | null>(null);

  function choose(id: string) {
    openId = id;
    suspended = false;
    menuOpen = false;
  }
  function keydown(event: KeyboardEvent) {
    // While suspended, Escape belongs to whatever is shown instead (it brings the page back).
    if (suspended) return;
    if (event.key === "Escape") {
      menuOpen = false;
      openId = null;
    }
  }
</script>

<svelte:window onkeydowncapture={keydown} />

<button
  type="button"
  class="toggle"
  data-testid="overflow-menu-button"
  aria-label="Menü"
  aria-haspopup="menu"
  aria-expanded={menuOpen}
  onclick={() => (menuOpen = !menuOpen)}
>
  <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><circle cx="12" cy="5" r="2.4" /><circle cx="12" cy="12" r="2.4" /><circle cx="12" cy="19" r="2.4" /></svg>
</button>

{#if menuOpen}
  <button type="button" class="scrim" use:portal aria-label="Menü schliessen" tabindex="-1" onclick={() => (menuOpen = false)}></button>
  <ul class="entries" data-testid="overflow-menu" role="menu" use:portal>
    {#each items as item (item.id)}
      <li role="none">
        <button type="button" role="menuitem" data-testid={`menu-${item.id}`} onclick={() => choose(item.id)}>{item.label}</button>
      </li>
    {/each}
  </ul>
{/if}

{#if openId}
  <section class="page" class:suspended data-testid={`sheet-${openId}`} aria-hidden={suspended} use:portal>
    <div class="top">
      <button type="button" class="close" data-testid="sheet-close" aria-label="Schliessen" onclick={() => (openId = null)}>
        <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path d="M5 5 L19 19 M19 5 L5 19" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" /></svg>
        <span>Schliessen</span>
      </button>
    </div>
    <div class="body">
      {@render content(openId, () => (openId = null))}
    </div>
  </section>
{/if}

<style>
  .toggle {
    padding: 0;
    width: 48px;
    height: 48px;
    border-radius: 24px;
    fill: #14202b;
    border-color: #14202b;
    color: #14202b;
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 40;
    min-height: 0;
    min-width: 0;
    border: 0;
    border-radius: 0;
    background: rgba(10, 20, 30, 0.25);
  }
  .entries {
    position: fixed;
    z-index: 41;
    top: calc(var(--hud-h) - 6px);
    right: 8px;
    list-style: none;
    margin: 0;
    padding: 6px;
    background: #fff;
    border-radius: 14px;
    box-shadow: 0 4px 18px rgba(0, 0, 0, 0.4);
    min-width: 14rem;
  }
  .entries button {
    width: 100%;
    justify-content: flex-start;
    min-height: 52px;
    border-color: transparent;
    font-size: 1.0625rem;
    color: #14202b;
  }
  .page {
    position: fixed;
    z-index: 50;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: #fff;
    padding-top: env(safe-area-inset-top, 0px);
    padding-bottom: env(safe-area-inset-bottom, 0px);
  }
  /* Hidden but not removed: the scroll position survives (display: none would reset it). */
  .page.suspended {
    visibility: hidden;
    pointer-events: none;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .page {
      left: auto;
      width: min(30rem, 100vw);
      box-shadow: -4px 0 18px rgba(0, 0, 0, 0.35);
    }
  }
  .top {
    flex: none;
    display: flex;
    padding: 8px;
    border-bottom: 2px solid #e1e7ec;
  }
  .close {
    min-height: 52px;
    padding: 0 16px 0 10px;
    border-color: transparent;
    color: #14202b;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 12px 14px 24px;
  }
</style>
