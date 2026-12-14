// Why sharing the position can fail, in words that say what to do (shared by the position switch
// and the Start button).
export const SHARE_ERRORS = {
  denied:
    "Die Position ist blockiert. Erlaube sie in den Einstellungen deines Browsers für diese Seite und versuche es nochmals.",
  unavailable: "Die Position ist gerade nicht verfügbar. Gehe ins Freie oder warte kurz und versuche es nochmals.",
  unsupported: "Dieses Gerät kann die Position nicht bestimmen.",
  no_vehicle: "Lege zuerst ein Fahrzeug an oder tritt einem Fahrzeug bei.",
  closed: "Diese Sammlung ist geschlossen.",
} as const;

/** How starting the position source ended: the first position is there (or needs none), or why not. */
export type ShareResult = "ok" | keyof typeof SHARE_ERRORS;
