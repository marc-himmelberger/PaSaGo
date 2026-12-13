<script lang="ts">
  // Overflow menu of the participant page (PRD FR-20, FR-41 follow-ups). Features that must not
  // clutter the main screen (ranking, later history) add an entry: give `items` an
  // `{id, label}` and render its content in the `content` snippet, which gets the open entry's id.
  import type { Snippet } from "svelte";

  let {
    items,
    content,
  }: { items: { id: string; label: string }[]; content: Snippet<[string]> } = $props();

  let menuOpen = $state(false);
  let openId = $state<string | null>(null);

  function choose(id: string) {
    openId = id;
    menuOpen = false;
  }
</script>

<div class="overflow">
  <button type="button" class="toggle" data-testid="overflow-menu-button" aria-label="Menü" aria-expanded={menuOpen} onclick={() => (menuOpen = !menuOpen)}>⋮</button>
  {#if menuOpen}
    <ul class="entries" data-testid="overflow-menu" role="menu">
      {#each items as item (item.id)}
        <li role="none">
          <button type="button" role="menuitem" data-testid={`menu-${item.id}`} onclick={() => choose(item.id)}>{item.label}</button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

{#if openId}
  <section class="sheet" data-testid={`sheet-${openId}`}>
    <button type="button" class="close" data-testid="sheet-close" aria-label="Schliessen" onclick={() => (openId = null)}>×</button>
    {@render content(openId)}
  </section>
{/if}

<style>
  .overflow { position: fixed; left: 0.5rem; bottom: 2.5rem; z-index: 3; font-family: system-ui, sans-serif; }
  .toggle { font-size: 1.4rem; line-height: 1; width: 2.6rem; height: 2.6rem; border-radius: 50%; border: 1px solid #888; background: white; }
  .entries { position: absolute; bottom: 3rem; left: 0; list-style: none; margin: 0; padding: 0.2rem; background: white; border-radius: 4px; box-shadow: 0 1px 6px #0004; min-width: 10rem; }
  .entries button { display: block; width: 100%; text-align: left; font-size: 1rem; padding: 0.5rem 0.7rem; border: 0; background: none; }
  .sheet { position: fixed; left: 0.5rem; bottom: 6rem; z-index: 3; background: white; padding: 0.6rem 0.9rem; border-radius: 4px; box-shadow: 0 1px 6px #0004; font-family: system-ui, sans-serif; width: min(22rem, calc(100vw - 1rem)); max-height: 60vh; overflow-y: auto; }
  .close { position: absolute; top: 0.2rem; right: 0.4rem; border: 0; background: none; font-size: 1.4rem; }
</style>
