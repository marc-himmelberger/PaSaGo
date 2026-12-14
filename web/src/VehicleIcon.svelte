<script lang="ts">
  // A Vehicle Icon as inline SVG (see vehicleIcons.ts).
  import type { VehicleIconId } from "./oplog";
  import { iconSvg } from "./vehicleIcons";

  let { id, size = 28 }: { id: VehicleIconId; size?: number } = $props();
</script>

<span class="icon" style="width: {size}px; height: {size}px" data-icon={id}>{@html iconSvg(id, size)}</span>

<style>
  .icon {
    display: inline-flex;
    flex: none;
  }
</style>
