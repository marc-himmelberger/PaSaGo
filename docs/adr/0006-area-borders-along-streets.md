---
status: accepted
---

# Area borders are drawn as snapped and free points; the polygon stays the truth

Inside a village the Platform Admin draws an area's border along streets: a point within 24 px of a street snaps to it, and between two consecutive snapped points the app takes the shortest way along the street network (`domain::border_route`, the same piece graph as the GPS interpretation, connected at shared vertices). The pieces on that way are Border Pieces: their halves go to the area on each side (PRD FR-4). At the outskirts the admin continues with free points joined by straight lines, as before. A border is therefore a polyline of mixed points (glossary: Border Point).

## Decisions

- **The area stays a polygon.** The ring of the polygon is the resolved border (street vertices for routed segments, the free points otherwise), closed from the last to the first point. Which pieces lie in an area is still decided by the polygon (FR-3). The layout export format does not change its meaning, so `format_version` stays 1.
- **The border is stored with the area** (`area.border`, JSON `[{lon, lat, snapped}]`; nullable, added by a column migration; also exported as optional `areas[].border`, ignored by older readers). It lets the editor show how an area was drawn; it is not needed to evaluate a layout. Old layouts and exports without it load unchanged.
- **The server resolves the border, the browser only previews it.** Both call the same domain functions (`plan_border`, `border_assignment`); the browser through WASM for instant feedback, the server when the area is saved (`POST /layouts/{id}/areas` with `border` instead of `polygon`). The client never sends pieces or halves.
- **Halves on save:** the side of a route piece that faces the polygon (tested in the direction of the piece's geometry) goes to the new area. The other side keeps what the piece had there (its half, or the whole area it belonged to) or, if it had none, the area whose polygon covers that side. This is decided before the new polygon takes over the pieces inside it, and is why a second area drawn along the same street fills the free half.
- **A detour is not a route:** a way longer than four times the straight distance plus 120 m is not taken; the segment is drawn straight (free) and the admin adds a point.
- **Ties** are broken by node order, so the same points always give the same route.

## "Ganze Strasse wählen"

"Whole street" was one OSM way. A named street is usually split into several ways (and a roundabout interrupts it), and ways run in either direction, so selecting a street changed only a part, and "left" meant different sides on different ways. A street is now the connected chain of pieces with one name (`domain::street::street_of`), with each piece's direction relative to the selected one. Assigning, excluding and assigning halves (`PUT /layouts/{id}/streets/{way}/{index}/halves`) act on all of them; a chosen side is the same physical side on every piece.

## Consequences

Redrawing a saved area (`PUT .../areas/{id}`) still takes a plain polygon and clears the stored border. Dragging single points of a saved border is not built yet.
