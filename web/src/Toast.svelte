<script lang="ts">
  // The feedback snackbar above the sheet and the action bar: what happened, and "Rückgängig" in one tap.
  import { hideToast, toast } from "./toast.svelte";

  async function act() {
    const action = toast.current?.action;
    hideToast();
    await action?.run();
  }
</script>

<div class="slot" class:wide={toast.current?.error} aria-live="polite" aria-atomic="true" data-testid="toast-region">
  {#if toast.current}
    {#key toast.current.key}
      <div
        class="toast"
        class:error={toast.current.error}
        role={toast.current.error ? "alert" : "status"}
        data-testid="toast"
      >
        <span class="text" data-testid={toast.current.testid ?? "toast-text"}>{toast.current.text}</span>
        {#if toast.current.action}
          <button type="button" class="act" data-testid="toast-action" onclick={act}>{toast.current.action.label}</button>
        {/if}
        {#if toast.current.error || !toast.current.action}
          <button type="button" class="quiet close" aria-label="Meldung schliessen" onclick={hideToast}>✕</button>
        {/if}
      </div>
    {/key}
  {/if}
</div>

<style>
  .slot {
    position: fixed;
    z-index: 60; /* above every docked bar, the selection bar, the street question and the overflow menu pages (the History redo toast) */
    left: 8px;
    right: 64px; /* leaves the map buttons at the right edge free */
    /* Above the attribution button (--attr-clear) and the selection bar (--selection-h): never over a control. */
    bottom: calc(var(--dock-h) + var(--lift) + 10px + var(--attr-clear, 0px) + var(--selection-h, 0px));
    display: flex;
    justify-content: center;
    pointer-events: none;
  }
  .slot.wide {
    right: 8px;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .slot {
      right: 72px;
      left: calc(var(--zone-w) + 8px + env(safe-area-inset-left, 0px));
      bottom: calc(16px + env(safe-area-inset-bottom, 0px) + var(--selection-h, 0px));
      justify-content: flex-start;
    }
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    min-height: 56px;
    padding: 4px 6px 4px 16px;
    border-radius: 14px;
    background: #14202b;
    color: #fff;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.45);
    font-weight: 600;
  }
  .toast.error {
    background: #8c0016;
  }
  .text {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .toast button {
    color: #fff;
    border-color: #fff;
    background: transparent;
  }
  .toast .act {
    background: #fff;
    color: #14202b;
    min-width: 96px;
  }
  .toast .close {
    border-color: transparent;
    text-decoration: none;
    min-width: 48px;
    padding: 0;
  }
</style>
