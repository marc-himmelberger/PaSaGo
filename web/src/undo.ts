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

/** The toast after a marking: what was marked, and one tap to take it back. */
export function markedToast(log: OperationLog, text: string, id: string | undefined, queued?: boolean) {
  showToast({
    text: queued ? `${text} · gespeichert, wird bei Netz gesendet` : text,
    testid: "mark-feedback",
    ...(id ? { action: { label: "Rückgängig", run: () => undoAction(log, id) } } : {}),
  });
}
