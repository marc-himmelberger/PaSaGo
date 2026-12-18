<script lang="ts">
  // Demo mode start page (/#demo): creates a demo collection on the demo municipality of the
  // server (the fictional Musterhausen, or the local data of scripts/demo-local.sh) and drops
  // straight into its join page with the keyboard simulator, without asking anything. Seed and
  // noise default to 1 and 5 m; override them with /#demo?seed=7&noise=0. Demo builds only
  // (PRD FR-43).
  import { onMount } from "svelte";

  let message = $state("");
  let failed = $state(false);

  async function create() {
    message = "";
    failed = false;
    const params = new URLSearchParams(location.hash.split("?")[1] ?? "");
    const seed = Number(params.get("seed") ?? 1) || 1;
    const noise = Number(params.get("noise") ?? 5);
    const res = await fetch("/api/demo/collections", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    }).catch(() => undefined);
    if (!res?.ok) {
      message = "Der Demo-Modus ist auf diesem Server nicht eingeschaltet.";
      failed = true;
      return;
    }
    const { token, simulator_start: start } = await res.json();
    // The simulated vehicle starts where the server says (local data); else at its default.
    const at = start ? `&start=${start.lon},${start.lat}` : "";
    location.replace(`/?simulator=${seed}&noise=${noise}${at}#join/${token}`);
  }

  onMount(create);
</script>

<main>
  <h1>Demo-Modus</h1>
  <p data-testid="demo-municipality">{failed ? "" : "Die Demo-Sammlung wird angelegt …"}</p>
  <p class="error" data-testid="demo-message">{message}</p>
  {#if failed}
    <button type="button" data-testid="create-demo-collection" onclick={create}>Nochmals versuchen</button>
  {/if}
</main>

<style>
  main { max-width: 32rem; margin: 2rem auto; font-family: system-ui, sans-serif; }
  .error { color: #b00020; }
</style>
