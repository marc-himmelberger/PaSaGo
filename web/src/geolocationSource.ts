// The real position source. This is the ONLY module that uses the browser
// location APIs (Geolocation and Screen Wake Lock); see AGENTS.md.
import type { PositionSource, PositionSourceError, SourceEvent } from "./positionSource";

type WakeLockLike = { release(): Promise<void>; addEventListener?(type: "release", listener: () => void): void };
type WithWakeLock = Navigator & { wakeLock?: { request(type: "screen"): Promise<WakeLockLike> } };

export function geolocationSource(): PositionSource {
  let watchId: number | undefined;
  let wakeLock: WakeLockLike | undefined;
  let running = false;
  let emit: (event: SourceEvent) => void = () => {};

  // The screen must stay on while positions are shared; the lock is lost when the page is hidden.
  async function holdWakeLock() {
    try {
      if (running && !wakeLock && document.visibilityState === "visible") {
        const lock = await (navigator as WithWakeLock).wakeLock?.request("screen");
        if (!lock) return emit("wake-lock-unavailable");
        wakeLock = lock;
        lock.addEventListener?.("release", () => {
          if (wakeLock === lock) wakeLock = undefined;
          if (running) emit("wake-lock-released");
        });
        emit("wake-lock-held");
      }
    } catch {
      // Not supported or refused: positions are still shared, the screen may turn off.
      emit("wake-lock-unavailable");
    }
  }
  const onVisible = () => {
    const visible = document.visibilityState === "visible";
    emit(visible ? "page-visible" : "page-hidden");
    if (!visible) return;
    wakeLock = undefined;
    void holdWakeLock();
  };

  return {
    start(onFix, onError, onEvent) {
      if (running) return;
      emit = onEvent ?? (() => {});
      if (!("geolocation" in navigator)) return onError("unsupported");
      running = true;
      void holdWakeLock();
      document.addEventListener("visibilitychange", onVisible);
      watchId = navigator.geolocation.watchPosition(
        (p) =>
          onFix({
            lon: p.coords.longitude,
            lat: p.coords.latitude,
            at_s: p.timestamp / 1000,
            ...(Number.isFinite(p.coords.accuracy) ? { accuracy_m: p.coords.accuracy } : {}),
          }),
        (e) => {
          const kind: PositionSourceError = e.code === e.PERMISSION_DENIED ? "denied" : "unavailable";
          onError(kind);
        },
        { enableHighAccuracy: true, maximumAge: 2000, timeout: 20000 },
      );
    },
    stop() {
      running = false;
      document.removeEventListener("visibilitychange", onVisible);
      if (watchId !== undefined) navigator.geolocation.clearWatch(watchId);
      watchId = undefined;
      void wakeLock?.release().catch(() => {});
      wakeLock = undefined;
    },
  };
}
