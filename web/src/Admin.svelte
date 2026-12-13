<script lang="ts">
  // Platform Admin page (PRD FR-6), reachable at /#admin. All setup functions
  // go through /api/admin, which the server protects with the admin password.
  import { onMount } from "svelte";
  import Collections from "./Collections.svelte";
  import Diagnostics from "./Diagnostics.svelte";
  import Layouts from "./Layouts.svelte";

  type Version = { id: number; number: number; piece_count: number };
  type Municipality = { id: number; osm_relation_id: number; name: string; versions: Version[] };

  const KEY = "pasago-admin-password";
  let password = $state(sessionStorage.getItem(KEY) ?? "");
  let loggedIn = $state(false);
  let municipalities = $state<Municipality[]>([]);
  let message = $state("");
  let diagnostics = $state(false);
  let relationId = $state("");
  let name = $state("");

  async function api(method: string, path: string, body?: unknown): Promise<Response> {
    return fetch(`/api/admin${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${password}`,
        ...(body ? { "Content-Type": "application/json" } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
  }

  async function refresh() {
    const res = await api("GET", "/municipalities");
    if (res.status === 401) {
      loggedIn = false;
      sessionStorage.removeItem(KEY);
      message = "Falsches Passwort";
      return;
    }
    municipalities = await res.json();
    loggedIn = true;
    message = "";
    sessionStorage.setItem(KEY, password);
  }

  async function createMunicipality(event: Event) {
    event.preventDefault();
    const res = await api("POST", "/municipalities", {
      osm_relation_id: Number(relationId),
      name,
    });
    if (!res.ok) return (message = "Gemeinde konnte nicht angelegt werden");
    relationId = name = "";
    await refresh();
  }

  async function startImport(id: number) {
    message = "Import läuft …";
    const res = await api("POST", `/municipalities/${id}/import`);
    const result = res.ok ? "Import abgeschlossen" : `Import fehlgeschlagen: ${await res.text()}`;
    await refresh();
    message = result;
  }

  onMount(() => {
    if (password) refresh();
  });
</script>

<main>
  <h1>Plattform-Admin</h1>
  {#if !loggedIn}
    <form onsubmit={(e) => { e.preventDefault(); refresh(); }}>
      <label>Passwort <input type="password" bind:value={password} data-testid="password" /></label>
      <button type="submit">Anmelden</button>
    </form>
  {:else}
    {#if diagnostics}
      <button onclick={() => (diagnostics = false)}>GPS-Diagnose schliessen</button>
      <Diagnostics />
    {:else}
      <button onclick={() => (diagnostics = true)} data-testid="open-diagnostics">GPS-Diagnose öffnen</button>
    {/if}
    <h2>Gemeinden</h2>
    <ul data-testid="municipalities">
      {#each municipalities as m (m.id)}
        <li data-testid="municipality">
          <strong>{m.name}</strong> (OSM-Relation {m.osm_relation_id})
          <button onclick={() => startImport(m.id)}>Import starten</button>
          <ul>
            {#each m.versions as v (v.id)}
              <li data-testid="version">Strassendaten-Version {v.number}: {v.piece_count} Stücke</li>
            {/each}
          </ul>
          <Layouts municipalityId={m.id} {api} hasVersion={m.versions.length > 0} latestVersion={m.versions.length ? Math.max(...m.versions.map((v) => v.number)) : null} />
          <Collections municipalityId={m.id} municipalityName={m.name} {api} />
        </li>
      {/each}
    </ul>
    <form onsubmit={createMunicipality}>
      <label>OSM-Relation <input bind:value={relationId} data-testid="relation" inputmode="numeric" /></label>
      <label>Name <input bind:value={name} data-testid="name" /></label>
      <button type="submit">Gemeinde anlegen</button>
    </form>
  {/if}
  <p data-testid="message">{message}</p>
</main>

<style>
  main { max-width: 60rem; margin: 1rem auto; padding: 0 1rem; font-family: system-ui, sans-serif; }
  label { margin-right: 0.5rem; }
</style>
