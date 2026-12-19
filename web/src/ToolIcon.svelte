<script lang="ts">
  // Icons of the marking tools (Marking.svelte, tab label in Join.svelte):
  // off = hand (the map only pans), tap = a whole street with a finger tap, drag = a street with a marked stretch.
  let { id, size = 24 }: { id: "off" | "tap" | "drag"; size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" data-icon={id} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  {#if id === "off"}
    <!-- hand: pan the map -->
    <path d="M8 13V6.5a1.5 1.5 0 0 1 3 0V11m0-5.5v-1a1.5 1.5 0 0 1 3 0V11m0-4.5a1.5 1.5 0 0 1 3 0V13m0-4a1.5 1.5 0 0 1 3 0v5.5A6.5 6.5 0 0 1 14 21h-1.5a6 6 0 0 1-4.7-2.3L4.5 14.6a1.6 1.6 0 0 1 2.4-2.1L8 13.6" />
  {:else if id === "tap"}
    <!-- a whole street (long line) and a tap on it -->
    <path d="M3 20 L21 4" stroke-width="3.2" opacity="0.9" />
    <circle cx="12" cy="12" r="3" fill="currentColor" stroke="none" />
    <circle cx="12" cy="12" r="6.5" stroke-width="1.6" />
  {:else}
    <!-- a street with one marked stretch between two ends -->
    <path d="M3 18 L21 6" stroke-width="2" opacity="0.45" />
    <path d="M8.5 14.3 L15.5 9.7" stroke-width="4.2" />
    <path d="M8.5 11 V17.5 M15.5 6.5 V13" stroke-width="1.8" />
  {/if}
</svg>
