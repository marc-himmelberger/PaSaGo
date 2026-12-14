// One short message at a time, shown at the bottom of the page for a few seconds.
class Toast {
  text = $state("");
  error = $state(false);
  private timer: ReturnType<typeof setTimeout> | undefined;

  show(text: string, error = false) {
    this.text = text;
    this.error = error;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => (this.text = ""), error ? 12_000 : 8_000);
  }

  clear() {
    clearTimeout(this.timer);
    this.text = "";
  }
}

export const toast = new Toast();
