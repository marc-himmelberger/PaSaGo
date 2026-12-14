/**
 * Svelte action: moves the element to the root of the participant page (`.pa`), so a modal layer
 * (dialog, menu page) is not trapped under the stacking context of the bar or sheet it is declared in.
 */
export function portal(node: HTMLElement) {
  const root = node.closest(".pa") ?? document.querySelector(".pa") ?? document.body;
  root.appendChild(node);
  return {
    destroy() {
      node.remove();
    },
  };
}
