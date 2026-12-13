<script lang="ts">
  // Mark a whole area as collected (PRD FR-25): a button per area, and a confirmation that says
  // how much of the area is still open. What gets marked and the open share come from the
  // domain code (WASM, `domain::area_marking`); the result is one `mark_area` operation, one
  // undoable entry in the History.
  import { loadDomain } from "./domain";
  import type { Area } from "./types";
  import type { CollectionState, OperationLog, PieceTarget } from "./oplog";

  let {
    area,
    log,
    logState,
    closed,
    pieces,
    done,
  }: {
    area: Area;
    log: OperationLog | undefined;
    logState: CollectionState | undefined;
    closed: boolean;
    /** The collection's pieces as loaded: `{properties, geometry}` features. */
    pieces: () => { properties: object; geometry: { coordinates: unknown } }[];
    /** Reports the outcome for the feedback line. */
    done: (message: string, failed: boolean) => void;
  } = $props();

  type Plan = { targets: PieceTarget[]; open_m: number; total_m: number; open_percent: number };
  let plan = $state<Plan | null>(null);
  let sending = $state(false);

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
      done(`${area.name} als gesammelt markiert${result.queued ? " (gespeichert, wird bei Verbindung gesendet)" : ""}`, false);
    } else {
      done("Das Gebiet markieren hat nicht geklappt. Bitte nochmals versuchen.", true);
    }
  }
</script>

{#if !closed}
  <button type="button" class="open-dialog" data-testid="mark-area" onclick={ask}>Gebiet als gesammelt markieren</button>
{/if}

{#if plan}
  <div class="dialog" role="alertdialog" aria-label="Gebiet markieren" data-testid="mark-area-dialog">
    {#if plan.targets.length === 0}
      <p data-testid="mark-area-open">Im Gebiet «{area.name}» ist nichts mehr offen.</p>
      <button type="button" data-testid="mark-area-cancel" onclick={() => (plan = null)}>Schliessen</button>
    {:else}
      <p>
        Gebiet «{area.name}» ganz als gesammelt markieren?
        <strong data-testid="mark-area-open" data-open-percent={plan.open_percent}>{plan.open_percent} % offen</strong>
        ({Math.round(plan.open_m).toLocaleString("de-CH")} m von {Math.round(plan.total_m).toLocaleString("de-CH")} m).
        Alles Offene gilt danach als gesammelt.
      </p>
      <button type="button" data-testid="mark-area-confirm" disabled={sending} onclick={confirm}>Ja, als gesammelt markieren</button>
      <button type="button" data-testid="mark-area-cancel" onclick={() => (plan = null)}>Abbrechen</button>
    {/if}
  </div>
{/if}

<style>
  .open-dialog { margin-top: 0.3rem; font-size: 0.85rem; }
  .dialog { position: fixed; z-index: 5; left: 50%; top: 30%; transform: translateX(-50%); width: min(22rem, 90vw); background: white; padding: 1rem; border-radius: 6px; box-shadow: 0 2px 12px rgba(0, 0, 0, 0.4); font-family: system-ui, sans-serif; }
</style>
