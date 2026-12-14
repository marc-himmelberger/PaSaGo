// The 8 Vehicle Icons as inline SVG (same look on every device, no emoji font needed).
// Names are the glossary's: duck, hedgehog, snail, frog, penguin, owl, octopus, pig.
import type { VehicleIconId } from "./oplog";

const O = 'stroke="#14202b" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"';
const EYE = (x: number, y: number, r = 1.7) => `<circle cx="${x}" cy="${y}" r="${r}" fill="#14202b"/>`;

const DRAWINGS: Record<VehicleIconId, string> = {
  duck: `<circle cx="14" cy="19" r="11" fill="#ffd23f" ${O}/><circle cx="18" cy="11" r="7" fill="#ffd23f" ${O}/>
    <path d="M23 10 L30 12.5 L23 15Z" fill="#ff8a00" ${O}/>${EYE(18, 9.5)}<path d="M6 19 q6 8 12 1" fill="none" ${O}/>`,
  hedgehog: `<path d="M3 24 L4 14 L7 17 L8 8 L12 13 L15 5 L18 12 L22 8 L23 16 L27 24Z" fill="#7a4e2a" ${O}/>
    <ellipse cx="22" cy="21" rx="8" ry="6.5" fill="#f3d1a5" ${O}/>${EYE(24, 19)}<circle cx="30" cy="22" r="1.8" fill="#14202b"/>`,
  snail: `<path d="M2 26 H29" stroke="#8aa04a" stroke-width="6" stroke-linecap="round"/><path d="M24 26 L26 12" ${O} fill="none"/>
    <path d="M28 26 L30 13" ${O} fill="none"/><circle cx="26" cy="11" r="2" fill="#8aa04a" ${O}/><circle cx="30" cy="12" r="2" fill="#8aa04a" ${O}/>
    <circle cx="13" cy="15" r="10" fill="#e8742a" ${O}/><path d="M13 15 a2 2 0 1 1 3 2 a5 5 0 1 1 -7 -5 a8 8 0 1 1 10 8" fill="none" ${O}/>`,
  frog: `<circle cx="9" cy="9" r="5" fill="#4fbf5f" ${O}/><circle cx="23" cy="9" r="5" fill="#4fbf5f" ${O}/>
    <circle cx="16" cy="19" r="12" fill="#4fbf5f" ${O}/><circle cx="9" cy="9" r="2.6" fill="#fff"/><circle cx="23" cy="9" r="2.6" fill="#fff"/>
    ${EYE(9, 9, 1.3)}${EYE(23, 9, 1.3)}<path d="M8 21 q8 6 16 0" fill="none" ${O}/>`,
  penguin: `<ellipse cx="16" cy="17" rx="11" ry="14" fill="#14202b"/><ellipse cx="16" cy="20" rx="7" ry="9.5" fill="#fff"/>
    <circle cx="12.5" cy="11" r="2.2" fill="#fff"/><circle cx="19.5" cy="11" r="2.2" fill="#fff"/>${EYE(12.5, 11, 1)}${EYE(19.5, 11, 1)}
    <path d="M13 14.5 L16 18 L19 14.5Z" fill="#ff8a00" ${O}/>`,
  owl: `<path d="M5 10 L9 4 L13 8 L19 8 L23 4 L27 10 L27 22 q0 8 -11 8 q-11 0 -11 -8Z" fill="#9b6b43" ${O}/>
    <circle cx="11.5" cy="14" r="5" fill="#fff" ${O}/><circle cx="20.5" cy="14" r="5" fill="#fff" ${O}/>${EYE(11.5, 14, 2.1)}${EYE(20.5, 14, 2.1)}
    <path d="M14 19 L16 23 L18 19Z" fill="#ff8a00" ${O}/>`,
  octopus: `<path d="M4 17 a12 12 0 0 1 24 0 v3 H4Z" fill="#b265d6" ${O}/>
    <path d="M4 20 q-2 7 3 8 M10 20 q-1 8 3 8 M16 20 v8 M22 20 q1 8 -3 8 M28 20 q2 7 -3 8" fill="none" stroke="#b265d6" stroke-width="3.4" stroke-linecap="round"/>
    <circle cx="11.5" cy="15" r="2.6" fill="#fff"/><circle cx="20.5" cy="15" r="2.6" fill="#fff"/>${EYE(11.5, 15, 1.3)}${EYE(20.5, 15, 1.3)}`,
  pig: `<path d="M6 8 L12 7 L10 14Z M26 8 L20 7 L22 14Z" fill="#ff8fb0" ${O}/><circle cx="16" cy="17" r="12" fill="#ffb3c7" ${O}/>
    <ellipse cx="16" cy="21" rx="6.5" ry="4.6" fill="#ff8fb0" ${O}/><circle cx="13.5" cy="21" r="1.2" fill="#14202b"/><circle cx="18.5" cy="21" r="1.2" fill="#14202b"/>
    ${EYE(11, 14)}${EYE(21, 14)}`,
};

/** The icon as an SVG string (for map markers and `{@html}`); decorative, the name is always next to it. */
export function iconSvg(id: VehicleIconId, size = 28): string {
  return `<svg viewBox="0 0 32 32" width="${size}" height="${size}" aria-hidden="true" focusable="false">${DRAWINGS[id]}</svg>`;
}
