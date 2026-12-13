<script lang="ts">
  // The Action Log of a collection for the Platform Admin (PRD FR-36): every action with
  // nickname and time. Read-only; also available once the collection is closed.
  type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
  type Row = { seq: number; time: number | null; nickname: string; type: string; changed: number };

  let { collectionId, api }: { collectionId: number; api: Api } = $props();

  let rows = $state<Row[]>([]);
  let shown = $state(false);

  const LABELS: Record<string, string> = {
    create_vehicle: "Fahrzeug angelegt",
    join_vehicle: "Fahrzeug beigetreten",
    leave_vehicle: "Fahrzeug verlassen",
    claim_area: "Gebiet beansprucht",
    mark_collected: "Als gesammelt markiert",
    mark_area: "Gebiet als gesammelt markiert",
    mark_controlled: "Als kontrolliert markiert",
    undo: "Rückgängig gemacht",
  };

  const time = (t: number | null) =>
    t === null ? "" : new Date(t * 1000).toLocaleString("de-CH", { timeZone: "Europe/Zurich" });

  async function toggle() {
    shown = !shown;
    if (!shown) return;
    const res = await api("GET", `/collections/${collectionId}/actions`);
    if (res.ok) rows = await res.json();
  }
</script>

<button type="button" data-testid="action-log-toggle" onclick={toggle}>{shown ? "Aktionslog ausblenden" : "Aktionslog anzeigen"}</button>
{#if shown}
  <table data-testid="action-log">
    <thead><tr><th>Zeit</th><th>Spitzname</th><th>Aktion</th><th>Stücke</th></tr></thead>
    <tbody>
      {#each rows as r (r.seq)}
        <tr data-testid="action-log-row">
          <td>{time(r.time)}</td>
          <td>{r.nickname}</td>
          <td>{LABELS[r.type] ?? r.type}</td>
          <td>{r.changed || ""}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
