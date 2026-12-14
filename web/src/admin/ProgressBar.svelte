<script lang="ts">
  // Progress by length as a three-part bar: controlled, collected, open (PRD FR-17, FR-18). The numbers
  // come from the server; excluded pieces are not in them. Not colour alone: the open part is hatched.
  import { metres, percent } from "./format";

  let {
    controlled,
    collected,
    open,
    testid,
  }: { controlled: number; collected: number; open: number; testid?: string } = $props();

  const total = $derived(controlled + collected + open);
  const done = $derived(percent(controlled + collected, total));
  const label = $derived(
    `${percent(controlled, total)} % kontrolliert, ${percent(collected, total)} % gesammelt, ${percent(open, total)} % offen`,
  );
</script>

<div
  class="stack"
  style="gap: 8px"
  data-testid={testid}
  data-controlled-m={Math.round(controlled)}
  data-collected-m={Math.round(collected)}
  data-open-m={Math.round(open)}
  data-total-m={Math.round(total)}
>
  <div class="bar" role="img" aria-label={label}>
    <span class="controlled" style="width: {total > 0 ? (controlled / total) * 100 : 0}%"></span>
    <span class="collected" style="width: {total > 0 ? (collected / total) * 100 : 0}%"></span>
    <span class="open" style="width: {total > 0 ? (open / total) * 100 : 0}%"></span>
  </div>
  <div class="legend">
    <span><i class="swatch" style="background: #1b5fd1"></i>kontrolliert {metres(controlled)}</span>
    <span><i class="swatch" style="background: #2e9e4f"></i>gesammelt {metres(collected)}</span>
    <span><i class="swatch" style="background: repeating-linear-gradient(135deg, #dfe4e9 0 3px, #f4f6f8 3px 6px)"></i>offen {metres(open)}</span>
    <span><strong>{done} % erledigt</strong></span>
  </div>
</div>
