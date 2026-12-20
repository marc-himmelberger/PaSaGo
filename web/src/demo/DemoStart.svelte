<script lang="ts">
  // Demo mode start page (/#demo): creates a demo collection on a demo municipality of the server
  // (the fictional Musterhausen, or the local data of scripts/demo-local.sh) and drops straight into
  // its join page with the keyboard simulator. With several municipalities (the local demo has
  // three) a map asks for the municipality and the area layout first (VillageChooser).
  // /#demo?municipality=<id> skips the map; /#demo?seed=7&noise=0 sets the simulator (default 1 and
  // 5 m). Demo builds only (PRD FR-43).
  import { onMount } from "svelte";
  import { type DemoMunicipality } from "./demoApi";
  import VillageChooser from "./VillageChooser.svelte";

  let message = $state("");
  let failed = $state(false);
  let starting = $state(false);
  let municipalities = $state<DemoMunicipality[]>([]);

  const params = new URLSearchParams(location.hash.split("?")[1] ?? "");

  async function create(municipality?: number, layout?: number | null) {
    message = "";
    failed = false;
    starting = true;
    const seed = Number(params.get("seed") ?? 1) || 1;
    const noise = Number(params.get("noise") ?? 5);
    const body = { ...(municipality ? { municipality } : {}), ...(layout ? { layout } : {}) };
    const res = await fetch("/api/demo/collections", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }).catch(() => undefined);
    starting = false;
    if (!res?.ok) {
      message =
        res?.status === 404 && municipality
          ? "Diese Gebietsaufteilung gibt es nicht mehr. Wähle eine andere."
          : "Der Demo-Modus ist auf diesem Server nicht eingeschaltet.";
      failed = municipalities.length < 2;
      return;
    }
    const { token, simulator_start: start } = await res.json();
    // The simulated vehicle starts where the server says (local data); else at its default.
    const at = start ? `&start=${start.lon},${start.lat}` : "";
    location.replace(`/?simulator=${seed}&noise=${noise}${at}#join/${token}`);
  }

  function watch(municipality: number, layout: number | null) {
    location.assign(`/#demo/show?municipality=${municipality}${layout ? `&layout=${layout}` : ""}`);
    location.reload();
  }

  onMount(async () => {
    document.documentElement.lang = "de-CH";
    const requested = Number(params.get("municipality")) || undefined;
    if (requested) return create(requested);
    const res = await fetch("/api/demo/info").catch(() => undefined);
    if (!res?.ok) {
      message = "Der Demo-Modus ist auf diesem Server nicht eingeschaltet.";
      failed = true;
      return;
    }
    const list: DemoMunicipality[] = (await res.json()).municipalities;
    if (list.length > 1) municipalities = list;
    else await create(list[0]?.id);
  });
</script>

{#if municipalities.length > 1}
  <VillageChooser {municipalities} {starting} {message} onstart={(m, layout) => create(m, layout)} onwatch={watch} />
{:else}
  <main>
    <h1>Demo-Modus</h1>
    <p data-testid="demo-municipality">{failed ? "" : "Die Demo-Sammlung wird angelegt …"}</p>
    <p class="error" data-testid="demo-message">{message}</p>
    {#if failed}
      <button type="button" data-testid="create-demo-collection" onclick={() => create()}>Nochmals versuchen</button>
    {/if}
  </main>
{/if}

<style>
  main { max-width: 32rem; margin: 2rem auto; font-family: system-ui, sans-serif; }
  .error { color: #b00020; }
</style>
