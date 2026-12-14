<script lang="ts">
  // Legend of the map (a popover next to the map buttons): every status as line sample and word,
  // the same look as on the map (colour, line style and outline), so it also works without colour.
  import { LOOKS, STATUSES } from "./map";

  const width = 6;
  const dashes = (k: number, dash?: number[]) => (dash ? dash.map((d) => d * width * k).join(" ") : undefined);
</script>

<ul class="legend" data-testid="legend">
  {#each STATUSES as status (status.id)}
    {@const look = LOOKS[status.id]}
    <li data-testid="legend-{status.id}">
      <svg viewBox="0 0 56 14" width="56" height="14" aria-hidden="true">
        <line x1="2" y1="7" x2="54" y2="7" stroke={look.casing} stroke-width={width * look.k + 3} stroke-dasharray={dashes(look.k, look.dash)} />
        <line x1="2" y1="7" x2="54" y2="7" stroke={status.color} stroke-width={width * look.k} stroke-dasharray={dashes(look.k, look.dash)} />
        {#if look.core}<line x1="2" y1="7" x2="54" y2="7" stroke="#fff" stroke-width={width * look.k * 0.3} />{/if}
      </svg>
      <span>{status.label}</span>
    </li>
  {/each}
</ul>

<style>
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 32px;
    font-size: 1rem;
    font-weight: 600;
    color: #14202b;
  }
</style>
