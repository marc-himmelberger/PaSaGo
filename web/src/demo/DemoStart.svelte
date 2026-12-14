<script lang="ts">
  // Demo mode start page (/#demo): creates a demo collection on the demo municipality of the
  // server (the fictional Musterhausen, or the local data of scripts/demo-local.sh) and opens
  // its join page with the keyboard simulator. Demo builds only (PRD FR-43).
  import { onMount } from "svelte";

  let message = $state("");
  let municipality = $state("");
  let seed = $state(1);
  let noise = $state(5);

  onMount(async () => {
    const res = await fetch("/api/demo/info");
    if (res.ok) municipality = (await res.json()).municipality;
  });

  async function create() {
    message = "";
    const res = await fetch("/api/demo/collections", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    });
    if (!res.ok) {
      message = "Der Demo-Modus ist auf diesem Server nicht eingeschaltet.";
      return;
    }
    const { token, simulator_start: start } = await res.json();
    // The simulated vehicle starts where the server says (local data); else at its default.
    const at = start ? `&start=${start.lon},${start.lat}` : "";
    location.href = `/?simulator=${seed}&noise=${noise}${at}#join/${token}`;
  }
</script>

<main>
  <h1>Demo-Modus</h1>
  <p data-testid="demo-municipality">Eine Demo-Sammlung in der Gemeinde {municipality || "…"} mit einem simulierten Fahrzeug, das mit der Tastatur gesteuert wird.</p>
  <label>Seed <input type="number" data-testid="demo-seed" bind:value={seed} /></label>
  <label>Rauschen (m) <input type="number" min="0" data-testid="demo-noise" bind:value={noise} /></label>
  <button type="button" data-testid="create-demo-collection" onclick={create}>Demo-Sammlung anlegen</button>
  <p class="error" data-testid="demo-message">{message}</p>
</main>

<style>
  main { max-width: 32rem; margin: 2rem auto; font-family: system-ui, sans-serif; }
  label { display: block; margin: 0.4rem 0; }
  .error { color: #b00020; }
</style>
