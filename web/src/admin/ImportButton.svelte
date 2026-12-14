<script lang="ts">
  // Starts the import of a municipality's street data (PRD FR-1, FR-1a). Each import adds a new street
  // data version and changes nothing else, so a Re-import asks first.
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import type { Municipality } from "./types";

  let { municipality, api, refresh }: { municipality: Municipality; api: Api; refresh: () => Promise<void> } = $props();

  let busy = $state(false);
  let confirming = $state(false);

  async function start() {
    confirming = false;
    busy = true;
    toast.show("Import läuft …");
    const res = await api("POST", `/municipalities/${municipality.id}/import`);
    busy = false;
    await refresh();
    if (res.ok) toast.show("Import abgeschlossen");
    else {
      toast.show(
        "Der Import hat nicht geklappt. Der Kartendienst antwortet vielleicht gerade nicht, oder die Relation-Nummer stimmt nicht. Versuche es in ein paar Minuten noch einmal.",
        true,
      );
    }
  }
</script>

<button
  type="button"
  class="btn"
  disabled={busy}
  aria-busy={busy}
  onclick={() => (municipality.versions.length > 0 ? (confirming = true) : start())}
>
  {busy ? "Import läuft …" : "Import starten"}
</button>

<ConfirmDialog
  open={confirming}
  title="Neuimport starten?"
  text="Es entsteht eine neue Strassendaten-Version. Bestehende Gebietsaufteilungen und Sammlungen bleiben unverändert."
  confirmLabel="Neuimport starten"
  onconfirm={start}
  oncancel={() => (confirming = false)}
/>
