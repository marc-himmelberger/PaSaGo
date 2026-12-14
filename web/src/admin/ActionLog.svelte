<script lang="ts">
  // The Action Log of a collection for the Platform Admin (PRD FR-36): every action with nickname and
  // time. Read-only; also available once the collection is closed.
  import { dateTimeSeconds } from "./format";
  import type { Api } from "./session.svelte";

  type Row = { seq: number; time: number | null; nickname: string; type: string; changed: number };

  let { collectionId, api }: { collectionId: number; api: Api } = $props();

  let rows = $state<Row[]>([]);
  let shown = $state(false);
  let loaded = $state(false);
  let failed = $state(false);

  const LABELS: Record<string, string> = {
    create_vehicle: "Fahrzeug angelegt",
    join_vehicle: "Fahrzeug beigetreten",
    leave_vehicle: "Fahrzeug verlassen",
    claim_area: "Gebiet übernommen",
    mark_collected: "Als gesammelt markiert",
    mark_area: "Gebiet als gesammelt markiert",
    mark_controlled: "Als kontrolliert markiert",
    undo: "Rückgängig gemacht",
  };

  async function load() {
    const res = await api("GET", `/collections/${collectionId}/actions`);
    failed = !res.ok;
    if (res.ok) rows = await res.json();
    loaded = true;
  }

  let nickname = $state("");
  let type = $state("");
  const types = $derived([...new Set(rows.map((r) => r.type))]);
  const nicknames = $derived([...new Set(rows.map((r) => r.nickname))].sort());
  const filtered = $derived(rows.filter((r) => (nickname === "" || r.nickname === nickname) && (type === "" || r.type === type)));

  // CSV of the rows shown (Excel-friendly: semicolon, UTF-8 with BOM).
  function exportCsv() {
    const cell = (v: string | number) => `"${String(v).replaceAll('"', '""')}"`;
    const lines = [["Zeit", "Spitzname", "Aktion", "Stücke"].map(cell).join(";")];
    for (const r of filtered) {
      lines.push([r.time === null ? "" : dateTimeSeconds(r.time), r.nickname, LABELS[r.type] ?? r.type, r.changed].map(cell).join(";"));
    }
    const url = URL.createObjectURL(new Blob(["﻿" + lines.join("\r\n")], { type: "text/csv;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `aktionslog-sammlung-${collectionId}.csv`;
    link.click();
    URL.revokeObjectURL(url);
  }

  async function toggle() {
    shown = !shown;
    if (shown) await load();
  }
</script>

<div class="stack">
  <div class="row">
    <button type="button" class="btn" data-testid="action-log-toggle" aria-expanded={shown} onclick={toggle}>
      {shown ? "Aktionslog ausblenden" : "Aktionslog anzeigen"}
    </button>
    {#if shown}<button type="button" class="btn ghost" onclick={load}>Aktualisieren</button>{/if}
  </div>
  {#if shown}
    {#if failed}
      <p class="notice error">Der Aktionslog konnte nicht geladen werden. Versuche es noch einmal.</p>
    {:else if loaded && rows.length === 0}
      <p class="empty" data-testid="action-log-empty">Noch keine Aktionen.</p>
    {:else}
      <div class="form-row">
        <label class="field">
          <span>Spitzname</span>
          <select bind:value={nickname} data-testid="log-filter-nickname">
            <option value="">alle</option>
            {#each nicknames as n (n)}<option value={n}>{n}</option>{/each}
          </select>
        </label>
        <label class="field">
          <span>Aktion</span>
          <select bind:value={type} data-testid="log-filter-type">
            <option value="">alle</option>
            {#each types as t (t)}<option value={t}>{LABELS[t] ?? t}</option>{/each}
          </select>
        </label>
        <button type="button" class="btn" data-testid="log-export" onclick={exportCsv}>Als CSV exportieren</button>
      </div>
      <p class="muted small" data-testid="log-count">{filtered.length} von {rows.length} Einträgen</p>
      <div class="table-wrap">
        <table data-testid="action-log">
          <thead><tr><th>Zeit</th><th>Spitzname</th><th>Aktion</th><th>Stücke</th></tr></thead>
          <tbody>
            {#each filtered as r (r.seq)}
              <tr data-testid="action-log-row">
                <td style="white-space: nowrap">{r.time === null ? "" : dateTimeSeconds(r.time)}</td>
                <td>{r.nickname}</td>
                <td>{LABELS[r.type] ?? r.type}</td>
                <td>{r.changed || ""}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}
</div>
