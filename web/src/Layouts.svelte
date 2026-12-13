<script lang="ts">
  // The area layouts of one municipality (PRD FR-6a): create, rename, delete, open the editor.
  import { onMount } from "svelte";
  import LayoutEditor from "./LayoutEditor.svelte";

  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Layout = { id: number; name: string; version: { id: number; number: number }; areas: unknown[] };

  type ChangedPiece = {
    way: number;
    index: number;
    street: string | null;
    length_m: number | null;
    areas: string[];
    marking: string | null;
  };
  type Review = { from_version: number; to_version: number; changed: ChangedPiece[] };

  let {
    municipalityId,
    api,
    hasVersion,
    latestVersion = null,
  }: { municipalityId: number; api: Api; hasVersion: boolean; latestVersion?: number | null } = $props();

  const MARKINGS: Record<string, string> = {
    no_entrances: "keine Hauseingänge",
    not_relevant: "nicht relevant",
    not_drivable: "nicht befahrbar",
  };

  let review = $state<(Review & { name: string }) | null>(null);

  let layouts = $state<Layout[]>([]);
  let newName = $state("");
  let message = $state("");
  let editing = $state<number | null>(null);
  let renaming = $state<number | null>(null);
  let renameTo = $state("");
  let confirmDelete = $state<number | null>(null);

  async function refresh() {
    const res = await api("GET", `/municipalities/${municipalityId}/layouts`);
    if (res.ok) layouts = await res.json();
  }

  async function create(event: Event) {
    event.preventDefault();
    const res = await api("POST", `/municipalities/${municipalityId}/layouts`, { name: newName });
    if (!res.ok) return (message = "Gebietsaufteilung konnte nicht angelegt werden");
    const layout: Layout = await res.json();
    newName = "";
    message = "";
    await refresh();
    editing = layout.id;
  }

  async function rename(id: number) {
    const res = await api("PATCH", `/layouts/${id}`, { name: renameTo });
    if (!res.ok) return (message = "Umbenennen fehlgeschlagen");
    renaming = null;
    await refresh();
  }

  async function remove(id: number) {
    await api("DELETE", `/layouts/${id}`);
    confirmDelete = null;
    if (editing === id) editing = null;
    await refresh();
  }

  // Export (FR-10): downloads the layout in the documented format.
  async function exportLayout(layout: Layout) {
    const res = await api("GET", `/layouts/${layout.id}/export`);
    if (!res.ok) return (message = "Export fehlgeschlagen");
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
      return (message = "Die Datei ist keine gültige Gebietsaufteilung");
    }
    // The layout is created on the latest street data version; pieces whose streets changed
    // since the export are listed for review (FR-1a).
    const target = latestVersion === null ? "" : `?version=${latestVersion}`;
    const res = await api("POST", `/municipalities/${municipalityId}/layouts/import${target}`, doc);
    input.value = "";
    review = null;
    if (!res.ok) return (message = "Import fehlgeschlagen: Die Datei passt nicht zu dieser Gemeinde und ihren Strassendaten");
    const imported: Layout & { review: Review } = await res.json();
    message = "Gebietsaufteilung importiert";
    if (imported.review.changed.length > 0) review = { name: imported.name, ...imported.review };
    await refresh();
  }

  onMount(refresh);
</script>

<div data-testid="layouts">
  <h4>Gebietsaufteilungen</h4>
  <ul>
    {#each layouts as layout (layout.id)}
      <li data-testid="layout">
        {#if renaming === layout.id}
          <input bind:value={renameTo} data-testid="rename-input" />
          <button onclick={() => rename(layout.id)}>Speichern</button>
          <button onclick={() => (renaming = null)}>Abbrechen</button>
        {:else}
          <strong data-testid="layout-name">{layout.name}</strong>
          (Strassendaten-Version {layout.version.number}, {layout.areas.length} Gebiete)
          <button onclick={() => (editing = layout.id)}>Bearbeiten</button>
          <button onclick={() => { renaming = layout.id; renameTo = layout.name; }}>Umbenennen</button>
          <button onclick={() => exportLayout(layout)}>Exportieren</button>
          {#if confirmDelete === layout.id}
            <button onclick={() => remove(layout.id)}>Wirklich löschen</button>
            <button onclick={() => (confirmDelete = null)}>Abbrechen</button>
          {:else}
            <button onclick={() => (confirmDelete = layout.id)}>Löschen</button>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
  {#if hasVersion}
    <form onsubmit={create}>
      <label>Name <input bind:value={newName} data-testid="layout-new-name" /></label>
      <button type="submit">Gebietsaufteilung anlegen</button>
    </form>
  {:else}
    <p>Für Gebietsaufteilungen zuerst die Strassendaten importieren.</p>
  {/if}
  {#if hasVersion}
    <label>Gebietsaufteilung importieren
      <input type="file" accept=".json,application/json" onchange={importLayout} data-testid="layout-import" />
    </label>
  {/if}
  <p data-testid="layouts-message">{message}</p>
  {#if review}
    <section data-testid="review">
      <h4>
        Geänderte Stücke prüfen: «{review.name}» (Strassendaten-Version {review.from_version} auf {review.to_version})
      </h4>
      <p>
        Diese Stücke gibt es in der neuen Strassendaten-Version nicht mehr in gleicher Form. Sie sind in der neuen
        Gebietsaufteilung nicht zugeteilt und müssen im Editor neu zugeteilt werden.
      </p>
      <ul>
        {#each review.changed as piece (`${piece.way}/${piece.index}`)}
          <li data-testid="changed-piece">
            {piece.street ?? "Strasse ohne Namen"}{piece.length_m === null ? "" : `, ${Math.round(piece.length_m)} m`}
            (Stück {piece.way}/{piece.index}){piece.areas.length ? `, Gebiet ${piece.areas.join(" / ")}` : ""}{piece.marking
              ? `, Markierung ${MARKINGS[piece.marking] ?? piece.marking}`
              : ""}
          </li>
        {/each}
      </ul>
      <button onclick={() => (review = null)}>Prüfung abschliessen</button>
    </section>
  {/if}
  {#if editing !== null}
    {#key editing}
      <LayoutEditor
        layoutId={editing}
        {api}
        onclose={() => { editing = null; refresh(); }}
      />
    {/key}
  {/if}
</div>
