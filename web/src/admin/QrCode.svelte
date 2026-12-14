<script lang="ts">
  // A QR code drawn client-side with `uqr` (MIT, no dependencies). Dark modules on a white quiet zone,
  // error correction level M, so it also scans from a screen in sunlight or from a printout.
  import { encode } from "uqr";

  let { text, size = 220, label = "QR-Code des Beitrittslinks" }: { text: string; size?: number; label?: string } = $props();

  const QUIET = 4;
  const modules = $derived(encode(text, { ecc: "M", border: 0 }).data as boolean[][]);
  const n = $derived(modules.length);
  const path = $derived(
    modules
      .flatMap((row, y) => row.map((dark, x) => (dark ? `M${x + QUIET} ${y + QUIET}h1v1h-1z` : "")))
      .join(""),
  );
</script>

<svg
  xmlns="http://www.w3.org/2000/svg"
  viewBox="0 0 {n + 2 * QUIET} {n + 2 * QUIET}"
  width={size}
  height={size}
  role="img"
  aria-label={label}
  shape-rendering="crispEdges"
  data-testid="qr-code"
  data-modules={n}
>
  <rect width="100%" height="100%" fill="#fff" />
  <path d={path} fill="#000" />
</svg>
