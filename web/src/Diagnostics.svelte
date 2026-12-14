<script lang="ts">
  // GPS diagnostics page for the Platform Admin (PRD FR-44): what the position source delivers
  // on this device. It only reads through the position source interface and sends nothing
  // to the server. Shown by Admin.svelte after the admin password was accepted.
  import { onDestroy, onMount } from "svelte";
  import { createPositionSource, type Fix, type PositionSource, type SourceEvent } from "./positionSource";

  let { source = createPositionSource }: { source?: () => PositionSource } = $props();

  type Interruption = { at: Date; text: string };
  const RECENT = 10;

  let fix = $state<Fix | undefined>();
  let fixCount = $state(0);
  let arrivals = $state<number[]>([]);
  let lastAt = $state<Date | undefined>();
  let now = $state(Date.now());
  let error = $state("");
  let wakeLock = $state("unbekannt");
  let interruptions = $state<Interruption[]>([]);
  let positionSource: PositionSource | undefined;
  let ticker: ReturnType<typeof setInterval> | undefined;

  const time = (d: Date) => d.toLocaleTimeString("de-CH");
  const ERRORS = {
    denied: "Positionsfreigabe verweigert",
    unavailable: "Position nicht verfügbar",
    unsupported: "Positionsbestimmung wird von diesem Browser nicht unterstützt",
  };

  function onFix(f: Fix) {
    const at = new Date();
    fix = f;
    fixCount += 1;
    lastAt = at;
    arrivals = [...arrivals, at.getTime()].slice(-RECENT);
    error = "";
  }

  function interrupted(text: string) {
    interruptions = [{ at: new Date(), text }, ...interruptions];
  }

  function onEvent(event: SourceEvent) {
    if (event === "wake-lock-held") wakeLock = "aktiv (Bildschirm bleibt an)";
    else if (event === "wake-lock-unavailable") wakeLock = "nicht verfügbar";
    else if (event === "wake-lock-released") {
      wakeLock = "freigegeben";
      interrupted("Bildschirm-Wachhaltung vom Browser aufgehoben");
    } else if (event === "page-hidden") interrupted("Seite im Hintergrund oder Bildschirm gesperrt");
    else if (event === "page-visible") interrupted("Seite wieder zurück im Vordergrund");
  }

  // Mean interval of the most recent fixes, in seconds.
  const interval = $derived(
    arrivals.length < 2 ? undefined : (arrivals[arrivals.length - 1] - arrivals[0]) / (arrivals.length - 1) / 1000,
  );
  const age = $derived(lastAt ? Math.max(0, Math.round((now - lastAt.getTime()) / 1000)) : undefined);

  onMount(() => {
    ticker = setInterval(() => (now = Date.now()), 1000);
    positionSource = source();
    positionSource.start(onFix, (e) => (error = ERRORS[e]), onEvent);
  });
  onDestroy(() => {
    clearInterval(ticker);
    positionSource?.stop();
  });
</script>

<section class="card stack" data-testid="diagnostics">
  <h1>GPS-Diagnose</h1>
  <p class="muted">Zeigt, was dieses Gerät an Positionen liefert. Es wird nichts an den Server gesendet. Nimm das Gerät mit nach draussen, das du bei der Sammlung benutzt.</p>
  {#if error}<p data-testid="diag-error" class="notice error" role="alert">{error}. Erlaube die Position in den Einstellungen des Browsers und lade die Seite neu.</p>{/if}
  <dl>
    <dt>Position</dt>
    <dd data-testid="diag-position">
      {#if fix}{fix.lat.toFixed(5)}, {fix.lon.toFixed(5)}{:else}–{/if}
    </dd>
    <dt>Genauigkeit</dt>
    <dd data-testid="diag-accuracy">
      {#if fix?.accuracy_m !== undefined}{Math.round(fix.accuracy_m)} m{:else}–{/if}
    </dd>
    <dt>Letzte Aktualisierung</dt>
    <dd data-testid="diag-last-update">
      {#if lastAt}{time(lastAt)} (vor {age} s){:else}–{/if}
    </dd>
    <dt>Aktualisierungen</dt>
    <dd><span data-testid="diag-fixes">{fixCount}</span>{#if interval !== undefined}, im Mittel alle {interval.toFixed(1)} s{/if}</dd>
    <dt>Bildschirm bleibt an</dt>
    <dd data-testid="diag-wakelock">{wakeLock}</dd>
  </dl>
  <h2>Unterbrechungen</h2>
  <ul data-testid="diag-interruptions">
    {#each interruptions as i (i.at.getTime() + i.text)}
      <li data-testid="diag-interruption">{time(i.at)}: {i.text}</li>
    {:else}
      <li>Keine</li>
    {/each}
  </ul>
</section>

<style>
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 0.5rem 1.5rem; margin: 0; }
  dt { font-weight: 600; }
  dd { margin: 0; }
</style>
