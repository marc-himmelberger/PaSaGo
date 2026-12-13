// The real position source. This is the ONLY module that uses the browser
// location APIs (Geolocation and Screen Wake Lock); see AGENTS.md.
import type { PositionSource, PositionSourceError } from "./positionSource";

type WakeLockLike = { release(): Promise<void> };
type WithWakeLock = Navigator & { wakeLock?: { request(type: "screen"): Promise<WakeLockLike> } };

export function geolocationSource(): PositionSource {
  let watchId: number | undefined;
  let wakeLock: WakeLockLike | undefined;
  let running = false;

  // The screen must stay on while positions are shared; the lock is lost when the page is hidden.
  async function holdWakeLock() {
    try {
      if (running && !wakeLock && document.visibilityState === "visible") {
        wakeLock = await (navigator as WithWakeLock).wakeLock?.request("screen");
      }
    } catch {
      // Not supported or refused: positions are still shared, the screen may turn off.
    }
  }
  const onVisible = () => {
    wakeLock = undefined;
    void holdWakeLock();
  };

  return {
    start(onFix, onError) {
      if (running) return;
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
