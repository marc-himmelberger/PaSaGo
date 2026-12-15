// What the History shows on the big map for one action (shell only: the street sections, their
// names and lengths come from the domain code, `domain::history::focus_sections`).

export type FocusSection = { street: string | null; length_m: number; lines: [number, number][][] };

/** One action to show on the map: its street sections and, for Mark Area, the area outline. */
export type Focus = {
  /** The History entry shown (it flashes when the focus closes). */
  entryId: string;
  /** What was done, e.g. "Als gesammelt markiert". */
  title: string;
  sections: FocusSection[];
  /** The area of a Mark Area action: its name and polygon ring (`[lon, lat]`). */
  area?: { name: string; polygon: [number, number][] };
};

/** "40 m" or "1.2 km" (Swiss decimal point). */
export function lengthText(m: number): string {
  return m >= 1000 ? `${(m / 1000).toFixed(1)} km` : `${Math.max(1, Math.round(m))} m`;
}

export const streetName = (s: FocusSection) => s.street ?? "Strasse ohne Namen";

/** "Mellingerstrasse, 40 m" for one section. */
export const sectionText = (s: FocusSection) => `${streetName(s)}, ${lengthText(s.length_m)}`;

/** The sections named in a line: the first `max`, then "und 3 weitere". */
export function sectionsText(sections: FocusSection[], max = 2): string {
  const shown = sections.slice(0, max).map(sectionText).join(" · ");
  return sections.length > max ? `${shown} und ${sections.length - max} weitere` : shown;
}

/** The corners of the box around everything the focus draws, `[[west, south], [east, north]]`. */
export function focusBounds(focus: Focus): [[number, number], [number, number]] | null {
  const points = [...focus.sections.flatMap((s) => s.lines.flat()), ...(focus.area?.polygon ?? [])];
  if (points.length === 0) return null;
  const lons = points.map((p) => p[0]);
  const lats = points.map((p) => p[1]);
  return [
    [Math.min(...lons), Math.min(...lats)],
    [Math.max(...lons), Math.max(...lats)],
  ];
}

/** The GeoJSON the map draws for a focus: the sections as lines, the area as a polygon. */
export function focusGeoJson(focus: Focus) {
  const features: unknown[] = focus.sections.flatMap((s) =>
    s.lines.map((coordinates) => ({ type: "Feature", properties: { kind: "section" }, geometry: { type: "LineString", coordinates } })),
  );
  if (focus.area) {
    const ring = focus.area.polygon;
    const closed = ring.length > 0 && (ring[0][0] !== ring.at(-1)![0] || ring[0][1] !== ring.at(-1)![1]) ? [...ring, ring[0]] : ring;
    features.push({ type: "Feature", properties: { kind: "area" }, geometry: { type: "Polygon", coordinates: [closed] } });
  }
  return { type: "FeatureCollection", features };
}
