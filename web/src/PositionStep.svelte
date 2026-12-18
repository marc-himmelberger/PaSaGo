<script lang="ts">
  // The guided step between vehicle and area: share the position or work by hand (UI flow only;
  // the choice is remembered by the page, the position itself is shared by Positions.svelte).
  import { SHARE_ERRORS, type ShareResult } from "./shareErrors";

  let {
    steps,
    busy = $bindable(false),
    share,
    onShared,
    onSkip,
  }: {
    /** How many steps the first use has in total (3 with areas, else 2). */
    steps: number;
    /** True while waiting for the first position. */
    busy?: boolean;
    /** Starts sharing and tells how it went. */
    share: () => Promise<ShareResult>;
    onShared: () => void;
    onSkip: () => void;
  } = $props();

  let failure = $state<keyof typeof SHARE_ERRORS | "">("");

  async function yes() {
    if (busy) return;
    busy = true;
    failure = "";
    const result = await share();
    busy = false;
    if (result === "ok") onShared();
    else failure = result;
  }
</script>

<div class="next" data-testid="next-step-position">
  <p class="step">Schritt 2 von {steps}</p>
  <h3>GPS für dein Fahrzeug nutzen?</h3>
  <p class="muted explain">
    Dein Handy teilt per GPS, wo ihr fahrt: Die App markiert die gefahrenen Strassen dann automatisch, und alle sehen dein Fahrzeug auf der Karte.
    Ohne GPS markierst du nur von Hand (tippen oder ziehen im Tab «Markieren»), und niemand sieht dein Fahrzeug.
  </p>
  <div class="buttons">
    <button type="button" class="primary big" data-testid="position-yes" disabled={busy} onclick={yes}>
      {busy ? "Position wird gesucht …" : failure ? "Nochmals versuchen" : "Ja, GPS nutzen"}
    </button>
    <button type="button" class="big" data-testid="position-skip" onclick={onSkip}>Überspringen (nur von Hand)</button>
  </div>
  <p class="error-text" role="alert" data-testid="position-step-error">{failure ? SHARE_ERRORS[failure] : ""}</p>
</div>

<style>
  .next {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px;
    border: 3px solid #0b5cad;
    border-radius: 16px;
    background: #eaf3fc;
  }
  .step {
    font-size: 0.875rem;
    font-weight: 700;
    color: #08437f;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  h3 {
    font-size: 1.1875rem;
    line-height: 1.25;
  }
  .big {
    min-height: 56px;
    font-size: 1.1875rem;
  }
  .buttons {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .error-text:empty {
    display: none;
  }
  /* A short screen: a compact card so the map keeps 40 % of the screen. */
  @media (max-height: 900px) {
    .next {
      gap: 4px;
      padding: 6px 12px;
      border-width: 2px;
    }
    .step {
      font-size: 0.75rem;
    }
    h3 {
      font-size: 1.0625rem;
    }
    .buttons {
      flex-direction: row;
    }
    .buttons button {
      flex: 1;
      line-height: 1.15;
      padding: 4px 6px;
      font-size: 1rem;
    }
    /* The choice first; the explanation sits below the buttons and scrolls inside the sheet. */
    .explain {
      order: 5;
      font-size: 0.8125rem;
      line-height: 1.3;
    }
    .big {
      min-height: 48px;
      font-size: 1.0625rem;
    }
  }
</style>
