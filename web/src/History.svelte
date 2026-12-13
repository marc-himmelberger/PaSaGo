<script lang="ts">
  // The History of the participant (PRD FR-33 to FR-35): their own actions in this browser
  // session, newest first, each openable and undoable. Which actions exist and what they
  // changed comes from the domain code (WASM, `domain::history`); undo is an operation in the
  // log (ADR 0003) and the server decides which pieces it still reverts. Once the collection
  // is closed the list stays visible but cannot be changed.
  import { loadDomain } from "./domain";
  import type { CollectionState, OperationLog } from "./oplog";

  type Change = { way: number; index: number; side?: "left" | "right"; before: string; after: string };
  type Entry = {
    id: string;
    seq: number;
    action: "mark_collected" | "mark_area" | "mark_controlled";
    changes: Change[];
    undone: { by: string; reverted: number; skipped: number } | null;
  };

  let {
    log,
    logState,
    me,
    closed,
    streetNames = {},
  }: {
    log: OperationLog | undefined;
    logState: CollectionState | undefined;
    me: number;
    closed: boolean;
    /** Street names by OSM way id, if known. */
    streetNames?: Record<number, string>;
  } = $props();

  let entries = $state<Entry[]>([]);
  let open = $state<string | null>(null);
  let message = $state("");
  let failed = $state(false);

  $effect(() => {
    // Recomputed whenever the log grew.
    if (!log || !logState) return;
    const json = log.entriesJson();
    let active = true;
    loadDomain().then((domain) => {
      if (active) entries = JSON.parse(domain.history(json, me));
    });
    return () => (active = false);
  });

  const LABELS: Record<Entry["action"], string> = {
    mark_collected: "Als gesammelt markiert",
    mark_area: "Gebiet als gesammelt markiert",
    mark_controlled: "Als kontrolliert markiert",
  };
  const pieces = (n: number) => `${n} ${n === 1 ? "Stück" : "Stücke"}`;

  function title(e: Entry): string {
    const ways = [...new Set(e.changes.map((c) => c.way))];
    const names = ways.map((w) => streetNames[w] ?? `Strasse ${w}`);
    return `${LABELS[e.action]}: ${names.slice(0, 2).join(", ")}${names.length > 2 ? " …" : ""} (${pieces(e.changes.length)})`;
  }

  function outcome(e: Entry): string {
    if (!e.undone) return "";
    const { reverted, skipped } = e.undone;
    return skipped > 0
      ? `Rückgängig gemacht: ${pieces(reverted)}, ${skipped} übersprungen, weil inzwischen verändert.`
      : `Rückgängig gemacht: ${pieces(reverted)}.`;
  }

  async function undo(e: Entry) {
    if (closed || !log) return;
    failed = false;
    const result = await log.send({ type: "undo", target: e.id });
    if (result.ok) {
      const info = log.state.undone?.[e.id];
      message = info
        ? `Rückgängig gemacht: ${pieces(info.reverted)}${info.skipped > 0 ? `, ${info.skipped} übersprungen, weil inzwischen verändert` : ""}.`
        : "Rückgängig gemacht.";
    } else {
      failed = true;
      message = "Rückgängig machen hat nicht geklappt.";
    }
  }
</script>

<section class="history" data-testid="history">
  <h2>Verlauf</h2>
  {#if closed}
    <p class="hint">Die Sammlung ist geschlossen: der Verlauf ist nur noch zum Lesen.</p>
  {/if}
  <p class="feedback" class:error={failed} data-testid="undo-feedback">{message}</p>
  {#if entries.length === 0}
    <p class="hint" data-testid="history-empty">Noch keine Aktionen.</p>
  {:else}
    <ul>
      {#each entries as e (e.id)}
        <li data-testid="history-entry" data-undone={e.undone ? "true" : "false"}>
          <button type="button" class="title" data-testid="history-open" onclick={() => (open = open === e.id ? null : e.id)}>
            {title(e)}
          </button>
          {#if e.undone}<span class="undone" data-testid="history-outcome">{outcome(e)}</span>{/if}
          {#if open === e.id}
            <ul class="detail" data-testid="history-detail">
              {#each e.changes as c}
                <li>
                  {streetNames[c.way] ?? `Strasse ${c.way}`}, Stück {c.index}{c.side === "left" ? " (linke Seite)" : c.side === "right" ? " (rechte Seite)" : ""}
                </li>
              {/each}
            </ul>
            {#if !e.undone && !closed}
              <button type="button" data-testid="undo" onclick={() => undo(e)}>Rückgängig machen</button>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .history h2 { font-size: 1rem; margin: 0.5rem 0 0.2rem; }
  ul { list-style: none; padding: 0 !important; margin: 0.3rem 0 0; }
  .detail { font-size: 0.8rem; max-height: 8rem; overflow: auto; }
  .title { background: none; border: none; padding: 0; text-align: left; cursor: pointer; font: inherit; text-decoration: underline; }
  .undone { display: block; font-size: 0.8rem; color: #555; }
  .hint { font-size: 0.85rem; margin: 0.3rem 0 0; }
  .feedback { min-height: 1.2em; font-size: 0.85rem; margin: 0.2rem 0 0; }
  .feedback.error { color: #b00020; }
</style>
