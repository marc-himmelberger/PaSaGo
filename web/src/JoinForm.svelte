<script lang="ts">
  // The page a participant sees first (PRD FR-11, FR-32, NFR-4): what this is, when, one field
  // (the nickname) and one button. The notice about shared positions stays above the button.
  type Info = { municipality: string; layout_name: string; day: string; closed: boolean };

  let {
    info,
    nickname = $bindable(""),
    error = "",
    busy = false,
    onsubmit,
  }: {
    info: Info;
    nickname?: string;
    error?: string;
    busy?: boolean;
    onsubmit: (event: Event) => void;
  } = $props();

  /** "Samstag, 14. Dezember" (the year only when it is not the current one). */
  const date = $derived.by(() => {
    const d = new Date(`${info.day}T12:00:00`);
    if (Number.isNaN(d.getTime())) return info.day;
    const options: Intl.DateTimeFormatOptions = { weekday: "long", day: "numeric", month: "long" };
    if (d.getFullYear() !== new Date().getFullYear()) options.year = "numeric";
    return d.toLocaleDateString("de-CH", options);
  });

  let input = $state<HTMLInputElement>();
  $effect(() => {
    if (error) input?.focus();
  });
</script>

<main class="join">
  <p class="brand">PaSaGo</p>
  <h1>Papiersammlung {info.municipality}</h1>
  <p class="date" data-testid="collection-info">{date}</p>
  <p class="purpose">Hier siehst du live, welche Strassen schon gesammelt sind und wo die Fahrzeuge unterwegs sind.</p>

  {#if info.closed}
    <p class="closed" role="status" data-testid="closed-notice">Diese Sammlung ist geschlossen. Beitreten ist nicht mehr möglich.</p>
  {/if}

  <form {onsubmit} novalidate>
    <label for="nickname">Wie heisst du?</label>
    <input
      id="nickname"
      bind:this={input}
      bind:value={nickname}
      data-testid="nickname"
      maxlength="40"
      autocomplete="off"
      autocapitalize="words"
      enterkeyhint="go"
      placeholder="Dein Spitzname, z. B. Anna"
      aria-invalid={error ? "true" : undefined}
      aria-describedby="join-error"
    />
    <p class="error-text" id="join-error" role="alert" data-testid="join-error">{error}</p>

    <p class="notice" data-testid="location-notice">
      <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path d="M12 2a7 7 0 0 0-7 7c0 5 7 13 7 13s7-8 7-13a7 7 0 0 0-7-7Zm0 9.5A2.5 2.5 0 1 1 12 6a2.5 2.5 0 0 1 0 5.5Z" fill="currentColor" /></svg>
      <span>
        Die Positionen der Fahrzeuge werden mit allen Teilnehmern dieser Sammlung geteilt.
        Gespeichert wird nur dein Spitzname, kein echter Name und keine E-Mail-Adresse.
      </span>
    </p>

    <button type="submit" class="primary" disabled={busy}>Beitreten</button>
  </form>
</main>

<style>
  .join {
    max-width: 28rem;
    min-height: 100dvh;
    margin: 0 auto;
    padding: calc(24px + env(safe-area-inset-top, 0px)) 20px calc(24px + env(safe-area-inset-bottom, 0px));
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .brand {
    font-weight: 800;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: #08437f;
    font-size: 0.9375rem;
  }
  h1 {
    font-size: 1.875rem;
    line-height: 1.15;
  }
  .date {
    font-size: 1.25rem;
    font-weight: 700;
  }
  .purpose {
    font-size: 1.0625rem;
    color: #33414d;
    margin-bottom: 10px;
  }
  .closed {
    padding: 12px;
    border-radius: 12px;
    background: #ffe3e6;
    color: #7a0013;
    font-weight: 700;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  label {
    font-weight: 700;
    font-size: 1.125rem;
  }
  .error-text {
    min-height: 1.4em;
  }
  .error-text:empty {
    display: none;
  }
  .notice {
    display: flex;
    gap: 10px;
    padding: 12px;
    border-radius: 12px;
    background: #eaf3fc;
    border: 2px solid #0b5cad;
    color: #0e2a45;
    font-size: 1rem;
  }
  .notice svg {
    flex: none;
    color: #0b5cad;
  }
  form button {
    min-height: 56px;
    font-size: 1.1875rem;
  }
</style>
