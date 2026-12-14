<script lang="ts">
  // The three-part progress bar (controlled / collected / open) with the share in words
  // (FR-18). The percentage comes from the domain code (`domain::Progress::done_percent`).
  import { loadDomain } from "./domain";

  type Measure = { controlled_m: number; collected_m: number; open_m: number; total_m: number };

  let {
    measure,
    testid,
    caption = "full",
    height = 14,
  }: { measure: Measure; testid: string; caption?: "full" | "short" | "none"; height?: number } = $props();

  let percent = $state(0);
  $effect(() => {
    const { controlled_m, collected_m, open_m } = measure;
    let current = true;
    void loadDomain().then((d) => {
      if (current) percent = d.donePercent(controlled_m, collected_m, open_m);
    });
    return () => (current = false);
  });

  const part = (key: "controlled_m" | "collected_m" | "open_m") => (measure.total_m > 0 ? (measure[key] / measure.total_m) * 100 : 0);
  const metres = (value: number) => Math.round(value).toLocaleString("de-CH");
  const text = $derived(`${percent} % gesammelt, ${metres(measure.open_m)} m offen`);
</script>

<div
  class="bar"
  style="height: {height}px"
  role="progressbar"
  aria-label="Fortschritt"
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={percent}
  aria-valuetext={text}
  data-testid={testid}
  data-percent={percent}
  data-controlled-m={measure.controlled_m}
  data-collected-m={measure.collected_m}
  data-open-m={measure.open_m}
>
  <span class="controlled" style="width: {part('controlled_m')}%"></span>
  <span class="collected" style="width: {part('collected_m')}%"></span>
  <span class="open" style="width: {part('open_m')}%"></span>
</div>
{#if caption !== "none"}
  <p class="figures" data-testid="{testid}-figures">
    <strong>{percent} % gesammelt</strong>
    {#if caption === "full"}<span>· {metres(measure.open_m)} m offen</span>{/if}
  </p>
{/if}

<style>
  .bar {
    display: flex;
    width: 100%;
    background: #fff;
    border: 2px solid #14202b;
    border-radius: 8px;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
  }
  /* Same looks as on the map: controlled has stripes (double line), collected is solid, open is plain. */
  .controlled {
    background: repeating-linear-gradient(135deg, #1f78d1 0 5px, #ffffff 5px 7px);
  }
  .collected {
    background: #3ccf5b;
    box-shadow: inset -2px 0 0 #0b4a20;
  }
  .open {
    background: #dfe5ea;
  }
  .figures {
    display: flex;
    gap: 6px;
    margin: 3px 0 0;
    font-size: 0.875rem;
    line-height: 1.2;
    color: #14202b;
    white-space: nowrap;
  }
</style>
