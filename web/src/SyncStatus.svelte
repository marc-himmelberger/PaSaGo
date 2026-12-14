<script lang="ts">
  // Sync status (PRD FR-38): online, offline or syncing, always visible in the top bar with an
  // icon and a word (not colour alone). Never shows how many changes are waiting.
  import { onMount } from "svelte";
  import { getSync, type SyncStatus } from "./sync";

  let { token, session }: { token: string; session: () => string } = $props();

  const sync = getSync(token, session);
  let status = $state<SyncStatus>(sync.status);

  const LABELS: Record<SyncStatus, string> = {
    online: "Online",
    offline: "Offline",
    syncing: "Sendet …",
  };

  onMount(() => {
    status = sync.status;
    return sync.onStatus((next) => (status = next));
  });
</script>

<p class="chip" data-testid="sync-status" data-status={status}>
  <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
    {#if status === "online"}
      <path d="M3 8.5 L6.5 12 L13 4.5" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" />
    {:else if status === "offline"}
      <path d="M3 3 L13 13 M13 3 L3 13" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" />
    {:else}
      <path d="M8 2 a6 6 0 1 1 -5.7 4.2" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" />
    {/if}
  </svg>
  <span>{LABELS[status]}</span>
</p>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    padding: 0 10px;
    border-radius: 16px;
    font-size: 0.875rem;
    font-weight: 700;
    border: 2px solid #17692f;
    background: #e6f4ea;
    color: #0f4a20;
    white-space: nowrap;
  }
  [data-status="offline"] {
    border-color: #8c0016;
    background: #ffe3e6;
    color: #7a0013;
  }
  [data-status="syncing"] {
    border-color: #8a5a00;
    background: #fff1c2;
    color: #5c4300;
  }
  [data-status="syncing"] svg {
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
