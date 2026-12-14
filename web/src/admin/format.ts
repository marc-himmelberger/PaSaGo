// Swiss formats for dates, times and lengths (Europe/Zurich, de-CH). Presentation only.
const ZONE = "Europe/Zurich";

/** `2026-12-20` as "So., 20.12.2026". */
export function dayLabel(day: string): string {
  const date = new Date(`${day}T12:00:00Z`);
  if (Number.isNaN(date.getTime())) return day;
  return date.toLocaleDateString("de-CH", {
    weekday: "short",
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    timeZone: "UTC",
  });
}

/** Unix seconds as "20.12.2026, 00:00 Uhr" (no seconds). */
export function dateTime(unixSeconds: number): string {
  const d = new Date(unixSeconds * 1000);
  const date = d.toLocaleDateString("de-CH", { day: "2-digit", month: "2-digit", year: "numeric", timeZone: ZONE });
  const time = d.toLocaleTimeString("de-CH", { hour: "2-digit", minute: "2-digit", timeZone: ZONE });
  return `${date}, ${time} Uhr`;
}

/** Unix seconds as "20.12.2026, 14:03:27" (with seconds, for the Action Log). */
export function dateTimeSeconds(unixSeconds: number): string {
  const d = new Date(unixSeconds * 1000);
  const date = d.toLocaleDateString("de-CH", { day: "2-digit", month: "2-digit", year: "numeric", timeZone: ZONE });
  const time = d.toLocaleTimeString("de-CH", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false, timeZone: ZONE });
  return `${date}, ${time}`;
}

/** 1250.4 as "1’250 m". */
export function metres(m: number): string {
  return `${Math.round(m).toLocaleString("de-CH")} m`;
}

/** The share of `part` in `total` as a whole percentage; 0 for an empty total. */
export function percent(part: number, total: number): number {
  return total > 0 ? Math.round((part / total) * 100) : 0;
}
