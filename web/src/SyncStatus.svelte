<script lang="ts">
  // Sync status (PRD FR-38): online, offline or syncing. Never shows how many changes are waiting.
  import { onMount } from "svelte";
  import { getSync, type SyncStatus } from "./sync";

  let { token, session }: { token: string; session: () => string } = $props();

  const sync = getSync(token, session);
  let status = $state<SyncStatus>(sync.status);

  const LABELS: Record<SyncStatus, string> = {
    online: "Online",
    offline: "Offline: Änderungen werden gespeichert",
    syncing: "Synchronisiert …",
  };

  onMount(() => {
    status = sync.status;
    return sync.onStatus((next) => (status = next));
  });
</script>

<p class="sync" data-testid="sync-status" data-status={status}>
  <span class="dot"></span>{LABELS[status]}
</p>

<style>
  .sync { margin: 0 0 0.3rem; font-size: 0.85rem; }
  .dot { display: inline-block; width: 0.6rem; height: 0.6rem; border-radius: 50%; margin-right: 0.4rem; background: #2e9e4f; }
  [data-status="offline"] .dot { background: #b00020; }
  [data-status="syncing"] .dot { background: #e0a000; }
</style>
