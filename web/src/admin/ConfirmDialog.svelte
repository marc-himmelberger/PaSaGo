<script lang="ts">
  // A confirmation for irreversible or far-reaching actions. The buttons are labelled with the verb,
  // the safe choice is on the left and as large as the other (Apple HIG alerts, Material dialogs).
  let {
    open,
    title,
    text,
    confirmLabel,
    cancelLabel = "Abbrechen",
    danger = false,
    onconfirm,
    oncancel,
  }: {
    open: boolean;
    title: string;
    text: string;
    confirmLabel: string;
    cancelLabel?: string;
    danger?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  } = $props();

  let dialog: HTMLDialogElement;

  $effect(() => {
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  });
</script>

<dialog bind:this={dialog} class="adm-dialog" data-testid="confirm-dialog" oncancel={(e) => { e.preventDefault(); oncancel(); }}>
  <h2>{title}</h2>
  <p>{text}</p>
  <div class="actions">
    <button type="button" class="btn" onclick={oncancel}>{cancelLabel}</button>
    <button type="button" class="btn {danger ? 'danger solid' : 'primary'}" data-testid="confirm-yes" onclick={onconfirm}>{confirmLabel}</button>
  </div>
</dialog>
