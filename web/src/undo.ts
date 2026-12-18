// Undo in one tap (research brief rule 31): every marking offers "Rückgängig" in its toast.
// What the undo does to the pieces is decided by the server and the domain code; this only
// sends it and says the result in words.
import type { OperationLog } from "./oplog";
import { showToast } from "./toast.svelte";

export const piecesText = (n: number) => `${n} ${n === 1 ? "Stück" : "Stücke"}`;

/** "Rückgängig gemacht: 5 Stücke, 6 übersprungen, weil inzwischen verändert." */
export function undoneText(info?: { reverted: number; skipped: number }): string {
  if (!info) return "Rückgängig gemacht.";
  return info.skipped > 0
    ? `Rückgängig gemacht: ${piecesText(info.reverted)}, ${info.skipped} übersprungen, weil inzwischen verändert.`
    : `Rückgängig gemacht: ${piecesText(info.reverted)}.`;
}

/** Sends the undo of the action `id` and reports the outcome as a toast. */
export async function undoAction(log: OperationLog, id: string) {
  const result = await log.send({ type: "undo", target: id });
  if (result.ok) {
    showToast({
      text: result.queued ? "Rückgängig gemacht · gespeichert, wird bei Netz gesendet." : undoneText(log.state.undone?.[id]),
      testid: "undo-toast",
    });
  } else {
    showToast({ text: "Rückgängig machen hat nicht geklappt. Versuche es nochmals.", error: true });
  }
}

/** "Wiederholt: 5 Stücke, 1 übersprungen, weil inzwischen verändert." */
export function redoneText(info?: { restored: number; skipped: number }): string {
  if (!info) return "Wiederholt.";
  return info.skipped > 0
    ? `Wiederholt: ${piecesText(info.restored)}, ${info.skipped} übersprungen, weil inzwischen verändert.`
    : `Wiederholt: ${piecesText(info.restored)}.`;
}

/** Why a redo was refused, in words (the pieces were all changed, or the collection closed). */
const redoRefusal = (rejected?: string) =>
  rejected === "nothing_to_redo"
    ? "Nichts wiederholt: alle Stücke wurden inzwischen verändert."
    : "Wiederholen hat nicht geklappt. Versuche es nochmals.";

/**
 * Sends the redo of the undone action `id`. A toast says the outcome and, like after marking,
 * offers one tap "Rückgängig" to take the action back again. Returns the text for the page.
 */
export async function redoAction(log: OperationLog, id: string): Promise<{ ok: boolean; text: string }> {
  const result = await log.send({ type: "redo", target: id });
  if (!result.ok) {
    const text = redoRefusal(result.rejected);
    showToast({ text, error: true });
    return { ok: false, text };
  }
  const text = result.queued ? "Wiederholt · gespeichert, wird bei Netz gesendet." : redoneText(log.state.redone?.[id]);
  showToast({ text, testid: "redo-toast", action: { label: "Rückgängig", run: () => undoAction(log, id) } });
  return { ok: true, text };
}

/** The toast after a marking: what was marked, and one tap to take it back. */
export function markedToast(log: OperationLog, text: string, id: string | undefined, queued?: boolean) {
  showToast({
    text: queued ? `${text} · gespeichert, wird bei Netz gesendet` : text,
    testid: "mark-feedback",
    ...(id ? { action: { label: "Rückgängig", run: () => undoAction(log, id) } } : {}),
  });
}
