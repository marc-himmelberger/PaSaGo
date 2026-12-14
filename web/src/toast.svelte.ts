// One feedback message at a time (snackbar): shown after every marking with a one-tap
// "Rückgängig", announced to screen readers (aria-live in Toast.svelte). Only presentation.

export type ToastAction = { label: string; run: () => void | Promise<void> };
export type ToastMessage = {
  text: string;
  /** An error needs attention: it stays until dismissed and is announced at once. */
  error?: boolean;
  action?: ToastAction;
  testid?: string;
  /** Milliseconds until it disappears; 0 keeps it. Default: 8 s (long enough in a moving vehicle). */
  ms?: number;
};

export const toast = $state<{ current: (ToastMessage & { key: number }) | null }>({ current: null });

let key = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

export function showToast(message: ToastMessage) {
  clearTimeout(timer);
  toast.current = { ...message, key: ++key };
  const ms = message.ms ?? (message.error ? 0 : 8000);
  if (ms > 0) {
    const mine = key;
    timer = setTimeout(() => {
      if (toast.current?.key === mine) toast.current = null;
    }, ms);
  }
  // A short buzz where the browser allows it (Android); iOS ignores it, the visual cue stays.
  if (!message.error) navigator.vibrate?.(30);
}

export function hideToast() {
  clearTimeout(timer);
  toast.current = null;
}
