<script lang="ts">
  // The History of the participant (PRD FR-33 to FR-35): their own actions in this browser
  // session, newest first, each undoable with one tap. Which actions exist and what they
  // changed comes from the domain code (WASM, `domain::history`); undo is an operation in the
  // log (ADR 0003) and the server decides which pieces it still reverts. Once the collection
  // is closed the list stays visible but cannot be changed. Opened from the overflow menu.
  import { loadDomain } from "./domain";
  import type { CollectionState, OperationLog } from "./oplog";
  import { redoAction, undoneText } from "./undo";
  import { sectionsText, type Focus, type FocusSection } from "./historyFocus";

  type Change = { way: number; index: number; side?: "left" | "right"; before: string; after: string };
  type Entry = {
    id: string;
    seq: number;
    action: "mark_collected" | "mark_area" | "mark_controlled";
    area_id: number | null;
    changes: Change[];
    undone: { by: string; reverted: number; skipped: number } | null;
  };

  let {
    log,
    logState,
    me,
    closed,
    pieces,
    areas,
    onFocus,
    flashId,
  }: {
    log: OperationLog | undefined;
    logState: CollectionState | undefined;
    me: number;
    closed: boolean;
    /** The collection's pieces as loaded (street name and geometry for the map). */
    pieces: () => { properties: { way: number; index: number; street?: string | null }; geometry: { coordinates: unknown } }[];
    areas: { id: number; name: string; polygon: [number, number][] }[];
    /** Shows the entry's street sections on the big map (the page closes). */
    onFocus: (focus: Focus) => void;
    /** The entry that was just shown on the map: it flashes briefly (an outline when motion is reduced). */
    flashId?: string;
  } = $props();

  let entries = $state<Entry[]>([]);
  /** The street sections of every entry by id, from the domain code. */
  let sections = $state<Record<string, FocusSection[]>>({});
  let message = $state("");
  let failed = $state(false);

  $effect(() => {
    // Recomputed whenever the log grew.
    if (!log || !logState) return;
    const json = log.entriesJson();
    let active = true;
    loadDomain().then((domain) => {
      if (!active) return;
      const list: Entry[] = JSON.parse(domain.history(json, me));
      const wire = JSON.stringify(
        pieces().map((f) => ({ way: f.properties.way, index: f.properties.index, street: f.properties.street ?? null, geometry: f.geometry.coordinates })),
      );
      sections = Object.fromEntries(list.map((e) => [e.id, JSON.parse(domain.historyFocus(JSON.stringify(e.changes), wire)) as FocusSection[]]));
      entries = list;
    });
    return () => (active = false);
  });

  const LABELS: Record<Entry["action"], string> = {
    mark_collected: "Als gesammelt markiert",
    mark_area: "Gebiet als gesammelt markiert",
    mark_controlled: "Als kontrolliert markiert",
  };

  /** "Mellingerstrasse, 40 m · Bahnweg, 20 m und 3 weitere" (never piece numbers). */
  const streetsOf = (e: Entry) => {
    if (e.action === "mark_area") {
      const area = areas.find((a) => a.id === e.area_id);
      if (area) return `Gebiet «${area.name}»`;
    }
    return sectionsText(sections[e.id] ?? []);
  };

  function show(e: Entry) {
    const area = e.action === "mark_area" ? areas.find((a) => a.id === e.area_id) : undefined;
    onFocus({
      entryId: e.id,
      title: LABELS[e.action],
      sections: sections[e.id] ?? [],
      area: area ? { name: area.name, polygon: area.polygon } : undefined,
    });
  }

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

  async function redo(e: Entry) {
    if (closed || !log) return;
    const result = await redoAction(log, e.id);
    failed = !result.ok;
    message = result.text;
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
        <li data-testid="history-entry" data-undone={e.undone ? "true" : "false"} data-flash={flashId === e.id ? "true" : "false"} class:flash={flashId === e.id}>
          <div class="row">
            <div class="what">
              <strong>{LABELS[e.action]}</strong>
              <span data-testid="history-streets">{streetsOf(e)}</span>
            </div>
            {#if !closed}
              {#if e.undone}
                {#if e.undone.reverted > 0}
                  <button type="button" data-testid="redo" onclick={() => redo(e)}>Wiederholen</button>
                {/if}
              {:else}
                <button type="button" data-testid="undo" onclick={() => undo(e)}>Rückgängig</button>
              {/if}
            {/if}
          </div>
          {#if e.undone}<p class="undone" data-testid="history-outcome">{undoneText(e.undone)}</p>{/if}
          <button type="button" class="quiet" data-testid="history-open" onclick={() => show(e)}>Auf der Karte zeigen</button>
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
  li.flash {
    border-color: #c4007a;
    animation: flash 1.8s ease-out;
  }
  @keyframes flash {
    0%,
    30% {
      background: #fbd9ee;
      box-shadow: 0 0 0 4px #c4007a;
    }
    100% {
      background: transparent;
      box-shadow: 0 0 0 0 rgba(196, 0, 122, 0);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    /* No fade: the outline just stays while the flag is set. */
    li.flash {
      animation: none;
      box-shadow: 0 0 0 4px #c4007a;
    }
  }
  .feedback:empty {
    display: none;
  }
</style>
