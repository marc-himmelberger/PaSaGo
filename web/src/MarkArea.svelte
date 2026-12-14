<script lang="ts">
  // Mark a whole area as collected (PRD FR-25): a button per area, and a confirmation that says
  // how much of the area is still open. What gets marked and the open share come from the
  // domain code (WASM, `domain::area_marking`); the result is one `mark_area` operation, one
  // undoable entry in the History. The confirmation is the only dialog left (large scope);
  // everything smaller is done at once with an Undo toast.
  import { loadDomain } from "./domain";
  import type { Area } from "./types";
  import type { CollectionState, OperationLog, PieceTarget } from "./oplog";
  import { showToast } from "./toast.svelte";
  import { portal } from "./portal";
  import { markedToast } from "./undo";

  let {
    area,
    log,
    logState,
    closed,
    pieces,
  }: {
    area: Area;
    log: OperationLog | undefined;
    logState: CollectionState | undefined;
    closed: boolean;
    /** The collection's pieces as loaded: `{properties, geometry}` features. */
    pieces: () => { properties: object; geometry: { coordinates: unknown } }[];
  } = $props();

  type Plan = { targets: PieceTarget[]; open_m: number; total_m: number; open_percent: number };
  let plan = $state<Plan | null>(null);
  let sending = $state(false);
  let cancelButton = $state<HTMLButtonElement>();

  async function ask() {
    const domain = await loadDomain();
    const wire = pieces().map((f) => ({ ...f.properties, geometry: f.geometry.coordinates }));
    plan = JSON.parse(domain.areaMarkPlan(JSON.stringify(wire), JSON.stringify(logState?.pieces ?? {}), area.id));
  }

  async function confirm() {
    if (!plan || !log || plan.targets.length === 0) return;
    sending = true;
    const result = await log.send({ type: "mark_area", area_id: area.id, pieces: plan.targets });
    sending = false;
    plan = null;
    if (result.ok) {
      markedToast(log, `${area.name} als gesammelt markiert`, result.id, result.queued);
    } else {
      showToast({ text: "Das Gebiet markieren hat nicht geklappt. Versuche es nochmals.", error: true });
    }
  }

  // The safe choice has the focus, so a stray Enter cannot confirm.
  $effect(() => {
    if (plan) cancelButton?.focus();
  });
</script>

{#if !closed}
  <button type="button" class="open-dialog" data-testid="mark-area" onclick={ask}>Gebiet als gesammelt markieren</button>
{/if}

{#if plan}
  <div class="backdrop" use:portal>
    <div class="dialog" role="alertdialog" aria-modal="true" aria-label="Gebiet als gesammelt markieren" data-testid="mark-area-dialog">
      {#if plan.targets.length === 0}
        <p class="lead" data-testid="mark-area-open">Im Gebiet «{area.name}» ist nichts mehr offen.</p>
        <button type="button" class="primary" data-testid="mark-area-cancel" bind:this={cancelButton} onclick={() => (plan = null)}>Schliessen</button>
      {:else}
        <p class="big">
          <strong data-testid="mark-area-open" data-open-percent={plan.open_percent}>{plan.open_percent} % offen</strong>
        </p>
        <p class="lead">
          Das ganze Gebiet «{area.name}» wird als gesammelt markiert. Noch offen: {Math.round(plan.open_m).toLocaleString("de-CH")} m von {Math.round(plan.total_m).toLocaleString("de-CH")} m.
        </p>
        <button type="button" class="primary" data-testid="mark-area-confirm" disabled={sending} onclick={confirm}>Als gesammelt markieren</button>
        <button type="button" data-testid="mark-area-cancel" bind:this={cancelButton} onclick={() => (plan = null)}>Abbrechen</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .open-dialog {
    align-self: flex-start;
  }
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background: rgba(10, 20, 30, 0.6);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: min(24rem, 100%);
    padding: 20px 18px;
    background: #fff;
    border-radius: 18px;
    box-shadow: 0 6px 30px rgba(0, 0, 0, 0.5);
  }
  .big {
    font-size: 2.25rem;
    line-height: 1.1;
  }
  .lead {
    font-size: 1.0625rem;
  }
  .dialog button {
    min-height: 56px;
  }
</style>
