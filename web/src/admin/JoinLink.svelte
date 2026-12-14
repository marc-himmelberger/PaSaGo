<script lang="ts">
  // The Join Link of a collection, ready to hand out: copy, share (where the browser has a share
  // sheet), a QR code, and a large display for projecting it or holding the tablet up (PRD FR-8, FR-11).
  import QrCode from "./QrCode.svelte";
  import { toast } from "./toast.svelte";

  let { url, title }: { url: string; title: string } = $props();

  let copied = $state(false);
  let big = $state(false);
  let bigDialog: HTMLDialogElement;
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";

  async function copy() {
    try {
      await navigator.clipboard.writeText(url);
    } catch {
      // No clipboard permission (or an insecure page): select the text so the admin can copy it by hand.
      const range = document.createRange();
      range.selectNodeContents(document.querySelector('[data-testid="join-link"]')!);
      getSelection()?.removeAllRanges();
      getSelection()?.addRange(range);
      toast.show("Kopieren war nicht möglich. Der Link ist markiert: kopiere ihn mit Strg+C.", true);
      return;
    }
    copied = true;
    toast.show("Link kopiert");
    setTimeout(() => (copied = false), 3000);
  }

  async function share() {
    try {
      await navigator.share({ title: `PaSaGo: ${title}`, url });
    } catch {
      // Dismissed by the admin: nothing to do.
    }
  }

  $effect(() => {
    if (big && !bigDialog.open) bigDialog.showModal();
    if (!big && bigDialog.open) bigDialog.close();
  });
</script>

<div class="join">
  <div class="qr" data-testid="join-qr">
    <QrCode text={url} size={168} />
  </div>
  <div class="stack">
    <div>
      <p class="label">Beitrittslink</p>
      <output class="url" data-testid="join-link">{url}</output>
      <p class="hint">Wer den Link öffnet, wählt einen Spitznamen und sieht die Karte. Ein Konto braucht niemand.</p>
    </div>
    <div class="row">
      <button type="button" class="btn primary" data-testid="copy-link" onclick={copy}>
        {copied ? "Link kopiert" : "Link kopieren"}
      </button>
      {#if canShare}
        <button type="button" class="btn" data-testid="share-link" onclick={share}>Teilen</button>
      {/if}
      <button type="button" class="btn" data-testid="show-big" onclick={() => (big = true)}>Gross anzeigen</button>
    </div>
  </div>
</div>

<dialog bind:this={bigDialog} class="adm-dialog wide bigjoin" data-testid="join-big" onclose={() => (big = false)}>
  <h2>{title}</h2>
  <div class="bigqr"><QrCode text={url} size={640} /></div>
  <p class="bigurl">{url}</p>
  <div class="actions">
    <button type="button" class="btn primary" onclick={() => (big = false)}>Schliessen</button>
  </div>
</dialog>

<style>
  .join {
    display: flex;
    flex-wrap: wrap;
    gap: 20px;
    align-items: flex-start;
  }
  .qr {
    flex: 0 0 auto;
    padding: 6px;
    border: 1.5px solid var(--line);
    border-radius: 8px;
    background: #fff;
    line-height: 0;
  }
  .stack {
    flex: 1 1 18rem;
    min-width: 0;
  }
  .label {
    font-weight: 600;
    margin: 0 0 4px;
  }
  .url {
    display: block;
    padding: 10px 12px;
    border-radius: 8px;
    background: #f3f5f7;
    border: 1px solid var(--line);
    font: 0.95rem/1.4 ui-monospace, SFMono-Regular, Menlo, monospace;
    overflow-wrap: anywhere;
    user-select: all;
  }
  .hint {
    margin: 8px 0 0;
  }
  .bigjoin {
    text-align: center;
  }
  .bigqr {
    line-height: 0;
    margin: 0 auto 16px;
  }
  .bigqr :global(svg) {
    width: min(70vh, 100%);
    height: auto;
    max-width: 640px;
  }
  .bigurl {
    font: 1.3rem/1.4 ui-monospace, SFMono-Regular, Menlo, monospace;
    overflow-wrap: anywhere;
  }
</style>
