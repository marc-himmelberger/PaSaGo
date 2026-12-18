<script lang="ts">
  // The area layouts of one municipality (PRD FR-6a, FR-10, FR-10a): create, rename, delete, export,
  // import, and open the editor. Deleting a layout is allowed and leaves existing collections alone.
  import { onMount, type Snippet } from "svelte";
  import ChangeReview from "./ChangeReview.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { go, paths } from "./route.svelte";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import type { Layout, Review } from "./types";
  let {
    municipalityId,
    api,
    hasVersion,
    latestVersion = null,
    onchange,
    onedit,
    selected,
    onselect,
    extra,
    compact = false,
  }: {
    municipalityId: number;
    api: Api;
    hasVersion: boolean;
    latestVersion?: number | null;
    onchange?: (count: number, layouts: Layout[]) => void;
    /** Embedded in another page: opens the editor there instead of navigating to its admin route. */
    onedit?: (layout: Layout) => void;
    /** Embedded: the layout that is chosen (each row gets a radio button), and the choice callback. */
    selected?: number | null;
    onselect?: (layout: Layout) => void;
    /** Embedded: further rows above the layouts (e.g. a generated layout that is not stored). */
    extra?: Snippet;
    /** Embedded in a narrow panel: no export and import. */
    compact?: boolean;
  } = $props();

  let review = $state<(Review & { name: string }) | null>(null);
  let layouts = $state<Layout[]>([]);
  let newName = $state("");
  let message = $state("");
  let renaming = $state<number | null>(null);
  let renameTo = $state("");
  let deleting = $state<Layout | null>(null);

  async function refresh() {
    const res = await api("GET", `/municipalities/${municipalityId}/layouts`);
    if (res.ok) {
      const list: Layout[] = await res.json();
      layouts = list.sort((a, b) => a.name.localeCompare(b.name, "de-CH", { numeric: true, sensitivity: "base" }));
      onchange?.(layouts.length, layouts);
    }
  }

  async function create(event: Event) {
    event.preventDefault();
    const res = await api("POST", `/municipalities/${municipalityId}/layouts`, { name: newName });
    if (!res.ok) {
      return (message = "Die Gebietsaufteilung konnte nicht angelegt werden. Gib einen Namen ein und versuche es noch einmal.");
    }
    const layout: Layout = await res.json();
    newName = "";
    message = "";
    if (onedit) {
      await refresh();
      onedit(layout);
    } else go(paths.layout(municipalityId, layout.id));
  }

  async function rename(id: number) {
    const res = await api("PATCH", `/layouts/${id}`, { name: renameTo });
    if (!res.ok) return (message = "Umbenennen hat nicht geklappt. Gib einen Namen ein und versuche es noch einmal.");
    renaming = null;
    message = "";
    await refresh();
  }

  async function remove(layout: Layout) {
    deleting = null;
    const res = await api("DELETE", `/layouts/${layout.id}`);
    if (!res.ok) return (message = "Die Gebietsaufteilung konnte nicht gelöscht werden. Versuche es noch einmal.");
    message = "";
    toast.show(`Gebietsaufteilung «${layout.name}» gelöscht`);
    await refresh();
  }

  // Export (FR-10): downloads the layout in the documented format.
  async function exportLayout(layout: Layout) {
    const res = await api("GET", `/layouts/${layout.id}/export`);
    if (!res.ok) return (message = "Der Export hat nicht geklappt. Versuche es noch einmal.");
    const url = URL.createObjectURL(await res.blob());
    const link = document.createElement("a");
    link.href = url;
    link.download = `${layout.name.replace(/[^\p{L}\p{N}_-]+/gu, "_")}.pasago-layout.json`;
    link.click();
    URL.revokeObjectURL(url);
  }

  // Import (FR-10a): always adds a new layout.
  async function importLayout(event: Event) {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    let doc: unknown;
    try {
      doc = JSON.parse(await file.text());
    } catch {
      input.value = "";
      return (message = "Die Datei ist keine gültige Gebietsaufteilung. Wähle eine Datei, die du aus PaSaGo exportiert hast.");
    }
    // The layout is created on the latest street data version; pieces whose streets changed
    // since the export are listed for review (FR-1a).
    const target = latestVersion === null ? "" : `?version=${latestVersion}`;
    const res = await api("POST", `/municipalities/${municipalityId}/layouts/import${target}`, doc);
    input.value = "";
    review = null;
    if (!res.ok) {
      return (message =
        "Import fehlgeschlagen: Die Datei passt nicht zu dieser Gemeinde und ihren Strassendaten. Prüfe, ob du die richtige Datei gewählt hast.");
    }
    const imported: Layout & { review: Omit<Review, "name"> } = await res.json();
    message = "Gebietsaufteilung importiert";
    if (imported.review.changed.length > 0) review = { name: imported.name, ...imported.review };
    await refresh();
  }

  onMount(refresh);
</script>

<div data-testid="layouts">
  <div class="card-head">
    <h2 class={compact ? "" : "step-title"}>Gebietsaufteilungen</h2>
  </div>

  {#if layouts.length === 0}
    <p class="empty">
      {#if hasVersion}Noch keine Gebietsaufteilung. Lege eine an und zeichne darin die Gebiete auf die Karte.{:else}Für Gebietsaufteilungen zuerst die Strassendaten importieren.{/if}
    </p>
  {/if}
  <ul class="plain list">
    {@render extra?.()}
    {#each layouts as layout (layout.id)}
      <li data-testid="layout">
        {#if renaming === layout.id}
          <form class="form-row" onsubmit={(e) => { e.preventDefault(); void rename(layout.id); }}>
            <label class="field">
              <span>Neuer Name</span>
              <input bind:value={renameTo} data-testid="rename-input" />
            </label>
            <button type="submit" class="btn primary">Speichern</button>
            <button type="button" class="btn" onclick={() => (renaming = null)}>Abbrechen</button>
          </form>
        {:else}
          <div class="spread">
            <div class="grow">
              {#if onselect}
                <label class="choice">
                  <input type="radio" name="layout-choice" checked={selected === layout.id} onchange={() => onselect(layout)} data-testid="layout-choice" />
                  <strong data-testid="layout-name">{layout.name}</strong>
                </label>
              {:else}
                <strong data-testid="layout-name">{layout.name}</strong>
              {/if}
              <p class="muted small">Strassendaten-Version {layout.version.number}, {layout.areas.length} Gebiete</p>
            </div>
            <div class="row">
              {#if onedit}
                <button type="button" class="btn primary" data-testid="edit-layout" onclick={() => onedit(layout)}>Bearbeiten</button>
              {:else}
                <a class="btn primary" href={paths.layout(municipalityId, layout.id)} data-testid="edit-layout">Bearbeiten</a>
              {/if}
              <button type="button" class="btn" onclick={() => { renaming = layout.id; renameTo = layout.name; }}>Umbenennen</button>
              {#if !compact}<button type="button" class="btn" onclick={() => exportLayout(layout)}>Exportieren</button>{/if}
              <button type="button" class="btn danger" onclick={() => (deleting = layout)}>Löschen</button>
            </div>
          </div>
        {/if}
      </li>
    {/each}
  </ul>

  {#if hasVersion}
    <div class="stack" style="margin-top: 20px">
      <form class="form-row" onsubmit={create}>
        <label class="field">
          <span>Name der neuen Gebietsaufteilung</span>
          <input bind:value={newName} data-testid="layout-new-name" placeholder="z. B. Verein Musterhausen" required />
        </label>
        <button type="submit" class="btn primary">Gebietsaufteilung anlegen</button>
      </form>
      {#if !compact}
        <div>
          <label class="btn" style="cursor: pointer">
            Gebietsaufteilung importieren
            <input type="file" class="sr-only" accept=".json,application/json" onchange={importLayout} data-testid="layout-import" />
          </label>
        </div>
      {/if}
    </div>
  {/if}

  {#if message}
    <p class="notice {message.startsWith('Gebietsaufteilung importiert') ? '' : 'error'}" style="margin-top: 16px" role="status" data-testid="layouts-message">{message}</p>
  {:else}
    <p class="sr-only" data-testid="layouts-message"></p>
  {/if}

  {#if review}
    <ChangeReview {review} ondismiss={() => (review = null)} />
  {/if}
</div>

<ConfirmDialog
  open={deleting !== null}
  title={`Gebietsaufteilung «${deleting?.name ?? ""}» löschen?`}
  text="Die Gebiete und Zuteilungen dieser Gebietsaufteilung gehen verloren. Bestehende Sammlungen bleiben unverändert: Sie haben eine eigene Kopie. Exportiere die Gebietsaufteilung vorher, wenn du sie behalten möchtest."
  confirmLabel="Gebietsaufteilung löschen"
  danger
  onconfirm={() => deleting && remove(deleting)}
  oncancel={() => (deleting = null)}
/>
