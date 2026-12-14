<script lang="ts">
  // The History of the participant (PRD FR-33 to FR-35): their own actions in this browser
  // session, newest first, each undoable with one tap. Which actions exist and what they
  // changed comes from the domain code (WASM, `domain::history`); undo is an operation in the
  // log (ADR 0003) and the server decides which pieces it still reverts. Once the collection
  // is closed the list stays visible but cannot be changed. Opened from the overflow menu.
  import { loadDomain } from "./domain";
  import type { CollectionState, OperationLog } from "./oplog";
  import { piecesText, undoneText } from "./undo";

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

  const streetsOf = (e: Entry) => {
    const ways = [...new Set(e.changes.map((c) => c.way))];
    const names = ways.map((w) => streetNames[w] ?? `Strasse ${w}`);
    return names.slice(0, 2).join(", ") + (names.length > 2 ? ` und ${names.length - 2} weitere` : "");
  };

  async function undo(e: Entry) {
    if (closed || !log) return;
    failed = false;
    const result = await log.send({ type: "undo", target: e.id });
    if (result.ok) {
      message = undoneText(log.state.undone?.[e.id]);
    } else {
      failed = true;
      message = "Rückgängig machen hat nicht geklappt. Versuche es nochmals.";
    }
  }
</script>

<section class="history" data-testid="history">
  <h2>Verlauf</h2>
  {#if closed}
    <p class="muted">Die Sammlung ist geschlossen: der Verlauf ist nur noch zum Lesen.</p>
  {/if}
  <p class="feedback" class:error-text={failed} role="status" data-testid="undo-feedback">{message}</p>
  {#if entries.length === 0}
    <p class="muted" data-testid="history-empty">Noch keine Aktionen. Was du markierst, erscheint hier.</p>
  {:else}
    <ul>
      {#each entries as e (e.id)}
        <li data-testid="history-entry" data-undone={e.undone ? "true" : "false"}>
          <div class="row">
            <div class="what">
              <strong>{LABELS[e.action]}</strong>
              <span>{streetsOf(e)} · {piecesText(e.changes.length)}</span>
            </div>
            {#if !e.undone && !closed}
              <button type="button" data-testid="undo" onclick={() => undo(e)}>Rückgängig</button>
            {/if}
          </div>
          {#if e.undone}<p class="undone" data-testid="history-outcome">{undoneText(e.undone)}</p>{/if}
          <button type="button" class="quiet" data-testid="history-open" aria-expanded={open === e.id} onclick={() => (open = open === e.id ? null : e.id)}>
            {open === e.id ? "Details ausblenden" : "Details"}
          </button>
          {#if open === e.id}
            <ul class="detail" data-testid="history-detail">
              {#each e.changes as c, i (i)}
                <li>
                  {streetNames[c.way] ?? `Strasse ${c.way}`}, Stück {c.index}{c.side === "left" ? " (linke Seite)" : c.side === "right" ? " (rechte Seite)" : ""}
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  h2 {
    font-size: 1.25rem;
    margin-bottom: 8px;
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 8px 0 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  li[data-testid="history-entry"] {
    padding: 10px 12px;
    border: 2px solid #c8d1d9;
    border-radius: 14px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    align-items: flex-start;
  }
  .row {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 10px;
  }
  .what {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .what span {
    overflow-wrap: anywhere;
  }
  .undone {
    font-size: 0.9375rem;
    color: #33414d;
  }
  .detail {
    margin: 0;
    font-size: 0.9375rem;
    max-height: 9rem;
    overflow: auto;
    gap: 2px;
  }
  .feedback:empty {
    display: none;
  }
</style>
