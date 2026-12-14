<script lang="ts">
  // The bottom sheet (research brief rule 6): peek / half / full, draggable by its header, with
  // a button alternative (WCAG 2.5.7). It is not modal: at peek and half the map stays usable.
  // It lives in a zone between the top bar and the action bar, so it never covers either.
  // On wide screens (landscape phone, tablet, desktop) the zone is a column at the left.
  import type { Snippet } from "svelte";

  export type Snap = "peek" | "half" | "full";
  /** The height of the closed sheet: a grip row (44 px) and the tab row (52 px). */
  const PEEK = 96;
  /** The content area's top border and padding. */
  const CONTENT_CHROME = 22;

  let {
    snap = $bindable("peek"),
    px = $bindable(0),
    zoneHeight = $bindable(0),
    scrollKey,
    fitTo,
    keepMap,
    tabs,
    children,
  }: {
    snap?: Snap;
    /** The current height of the sheet in px (follows the finger while dragging). */
    px?: number;
    /** The height of the zone the sheet lives in. */
    zoneHeight?: number;
    /** When it changes, the content scrolls back to the top (a new tab). */
    scrollKey?: string;
    /** A CSS selector: when it matches, the open sheet is only as tall as the page down to that element (a compact first step on a small screen). */
    fitTo?: string;
    /** The share of the window (0 to 1) the map keeps free while a compact step is shown on a phone; the page scrolls inside the sheet. */
    keepMap?: number;
    tabs: Snippet;
    children: Snippet;
  } = $props();

  /** The natural height of the page shown: a short page does not open a tall sheet over the map. */
  let viewH = $state(0);
  let innerHeight = $state(0);
  let innerEl = $state<HTMLDivElement>();
  let fitHeight = $state<number | undefined>();
  $effect(() => {
    const el = innerEl;
    const selector = fitTo;
    if (!el) return;
    const measure = () => {
      const target = selector ? el.querySelector<HTMLElement>(selector) : null;
      fitHeight = target ? target.offsetTop + target.offsetHeight : undefined;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  });
  const heights = $derived({
    peek: PEEK,
    half: Math.min(
      zoneHeight,
      Math.max(Math.round(zoneHeight * 0.74), 320),
      Math.max(PEEK + 120, PEEK + (fitHeight === undefined ? CONTENT_CHROME + innerHeight : 12 + fitHeight)),
      fitHeight !== undefined && keepMap !== undefined ? Math.max(PEEK + 120, zoneHeight - keepMap * viewH) : Infinity,
    ),
    full: zoneHeight,
  });
  let dragDy = $state<number | null>(null);
  const live = $derived(
    Math.max(PEEK, Math.min(zoneHeight || PEEK, dragDy === null ? heights[snap] : heights[snap] - dragDy)),
  );
  $effect(() => {
    px = live;
  });

  let contentEl = $state<HTMLDivElement>();
  $effect(() => {
    void scrollKey;
    if (contentEl) contentEl.scrollTop = 0;
  });

  let startY = 0;
  let moved = false;

  function down(event: PointerEvent) {
    startY = event.clientY;
    moved = false;
  }
  function move(event: PointerEvent) {
    if (event.buttons === 0 && event.pointerType === "mouse") return;
    if (!(event.currentTarget instanceof HTMLElement)) return;
    const dy = event.clientY - startY;
    if (!moved && Math.abs(dy) > 8) {
      moved = true;
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    if (moved) dragDy = dy;
  }
  function up() {
    if (!moved) return;
    const target = live;
    dragDy = null;
    const order: Snap[] = ["peek", "half", "full"];
    snap = order.reduce((best, s) => (Math.abs(heights[s] - target) < Math.abs(heights[best] - target) ? s : best), snap);
  }
  /** A click right after a drag is not a tap on a tab. */
  function swallow(event: MouseEvent) {
    if (moved) {
      event.stopPropagation();
      event.preventDefault();
      moved = false;
    }
  }

  function cycle() {
    snap = snap === "peek" ? "half" : snap === "half" ? "full" : "peek";
  }
  function key(event: KeyboardEvent) {
    if (event.key === "ArrowUp") snap = snap === "peek" ? "half" : "full";
    else if (event.key === "ArrowDown") snap = snap === "full" ? "half" : "peek";
  }
</script>

<svelte:window bind:innerHeight={viewH} />

<div class="zone" bind:clientHeight={zoneHeight}>
  <section
    class="sheet"
    class:dragging={dragDy !== null}
    style="height: {live}px"
    aria-label="Fahrzeuge, Gebiete und Werkzeuge"
    data-testid="sheet"
    data-snap={snap}
  >
    <div class="header" role="group" aria-label="Panel" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onclickcapture={swallow}>
      <button
        type="button"
        class="grip"
        aria-label={snap === "peek" ? "Panel öffnen" : snap === "half" ? "Panel ganz öffnen" : "Panel schliessen"}
        aria-expanded={snap !== "peek"}
        data-testid="sheet-grip"
        onclick={cycle}
        onkeydown={key}
      >
        <span class="bar"></span>
      </button>
      <div class="tabs" role="tablist">{@render tabs()}</div>
    </div>
    <div class="content" bind:this={contentEl} inert={snap === "peek" && dragDy === null}>
      <div class="inner" bind:this={innerEl} bind:clientHeight={innerHeight}>{@render children()}</div>
    </div>
  </section>
</div>

<style>
  .zone {
    position: fixed;
    z-index: 10;
    top: var(--hud-h);
    bottom: var(--dock-h);
    left: env(safe-area-inset-left, 0px);
    width: var(--zone-w);
    pointer-events: none;
  }
  .sheet {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    pointer-events: auto;
    display: flex;
    flex-direction: column;
    background: #fff;
    border-radius: 22px 22px 0 0;
    box-shadow: 0 -2px 14px rgba(0, 0, 0, 0.35);
    overflow: hidden;
    transition: height 0.18s ease-out;
  }
  .sheet.dragging {
    transition: none;
  }
  @media (min-width: 700px), (orientation: landscape) and (min-width: 560px) and (max-height: 500px) {
    .sheet {
      border-radius: 0 22px 0 0;
    }
  }
  .header {
    flex: none;
    touch-action: none;
  }
  .grip {
    display: flex;
    width: 100%;
    height: 44px;
    min-height: 44px;
    padding: 0;
    border: 0;
    border-radius: 22px 22px 0 0;
    background: transparent;
    align-items: center;
    justify-content: center;
  }
  .bar {
    width: 48px;
    height: 6px;
    border-radius: 3px;
    background: #5d6a75;
  }
  .tabs {
    display: flex;
    gap: 6px;
    padding: 0 8px 8px;
    height: 52px;
  }
  .inner {
    position: relative;
    display: flow-root;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    padding: 4px 14px 16px;
    border-top: 2px solid #e1e7ec;
  }
</style>
