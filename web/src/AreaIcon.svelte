<script lang="ts">
  // The icon of an area (tab, area list): an area shape in the area's colour on the map.
  // Without a colour it is the neutral "Gebiete" icon.
  let { color = "currentColor", size = 24 }: { color?: string; size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" data-icon="area">
  <path d="M4 8 L10 4 L20 7 L21 16 L13 21 L5 18 Z" fill={color} fill-opacity="0.35" stroke={color} stroke-width="2.2" stroke-linejoin="round" />
</svg>
