# UX guidelines and how we review UX

Distilled from the UX rounds of December 2026 (audit → rebuild → re-audit, five rounds). Read this before touching participant or admin UI. The glossary ([GLOSSARY.md](../GLOSSARY.md)) stays binding for all texts.

## Context that drives every decision

Volunteers use PaSaGo a few times a year, outdoors in sunlight, one-handed, often in a moving vehicle. They get no introduction (NFR-4: join and understand within one minute) and the driver must not operate the phone (NFR-5). Phones first (iOS Safari, Android Chrome); the Platform Admin works on laptop or tablet.

## Participant phone layout (decided and tested)

- Full-screen map (`100dvh`, `viewport-fit=cover`, `env(safe-area-inset-*)`, no page scroll). Never put a side panel over the map on a phone.
- Four parts that never overlap: top bar (three-part progress with percent, sync chip, overflow menu), bottom sheet (peek / half / full, drag handle **and** a button alternative), docked action bar (Sammeln/Kontrollieren + Start/Stop, ≥ 56 px, thumb zone), map-side buttons. From 700 px width (and landscape phones ≥ 560 px) the sheet and action bar become a left column.
- Progressive disclosure: after joining exactly one next step is shown: vehicle, then position (share the GPS "Ja, GPS nutzen" or "Überspringen (nur von Hand)"; the answer is remembered per collection on the device, `pasago-position-<token>`, and the permanent "Position teilen" control stays on the vehicle tab), then area claim ("Schritt n von 3", 2 steps without areas). While the position step is open it sits above the vehicle card and puts the two buttons before the explanation so they stay visible at 360×640. Keep at least 40 % of the map visible in every guided step (360×640 and 390×844; asserted in e2e).
- The map marking tool (Markieren tab) is "Aus" by default: taps and drags only pan the map. The participant chooses "Ganze Strasse" (a tap marks the whole street in the tapped area) or "Abschnitte" (a drag marks the pieces under the finger, also around corners) explicitly; there is no separate "several streets" option. Opening Gebiete or Fahrzeug (or the position step) switches it back to "Aus", so no stray tap marks a street. The tab label shows the chosen tool with its icon; every area has an icon (an area shape in its colour). The yellow highlight shows exactly what will be marked and nothing while a touch is a pan (e2e: marking-highlight). In the demo the own simulated vehicle is a navigation arrow turned to its heading; it keeps its place when sharing stops and turns grey with the team name once the position is outdated (no heading for real GPS yet). The centring button is icon only and centres in the visible part of the map. The OpenStreetMap attribution is in the overflow menu ("Info und Karte"), not on the map.
- Ranking, history and info live in the overflow menu only (PRD FR-20).
- Toasts sit above all docked bars and the attribution button; marking gives a toast with one-tap "Rückgängig" (undo over confirm). Only "Gebiet als gesammelt markieren" asks first. An undone History entry shows "Wiederholen" (44 px) instead of "Rückgängig"; it ends in the same kind of toast with one-tap "Rückgängig", and says how many pieces were skipped because someone changed them meanwhile.
- Statuses differ in lightness **and** line style, never colour alone (Open thin dark grey, Collected thick bright green with outline, Controlled blue double line, Excluded dashes), same look in map, bars and legend.
- Streets are hit with the nearest-street rule and a 24 px tolerance; if two streets are within 8 px (`domain::tap::choose_tap`, `CLEAR_GAP_PX`) the app asks "Meintest du A oder B?". A tap far from every street marks nothing.
- Start must wait for a real position; a blocked position shows an error instead of "Fahrt läuft".
- Copy: German (Swiss spelling, no «ß»), informal "du" for everyone including admins, short imperative labels, error text says what to do.

## Admin layout (decided and tested)

Hash routes under `#admin`: Gemeinden → Gemeinde (Strassendaten, Gebietsaufteilungen, Sammlungen) → Editor / new collection / collection overview / GPS-Diagnose. Controls ≥ 44 px, destructive actions confirm, collection day defaults to today in Switzerland and past days are refused by the server, the collection point is set on the map, the join link has copy, share and QR code. The editor picks the nearest piece and offers previous/next piece and whole-street selection (a street is the connected chain of pieces with one name, not one OSM way). Areas are drawn as border points that snap to streets within 24 px (blue point: on a street, white: free; solid blue line: along the street, dashed: straight), with a toggle to force free points, undo of the last point and a preview of the border pieces and the area on each side (ADR 0006). Dense real data (2590 pieces) is the stress case, not the fictional fixture.

## How to review UX (the method that worked)

1. **Audits are read-only agents** that drive the real demo with Playwright touch emulation at 360×640, 390×844, 412×915 and landscape 667×375 / 844×390, take screenshots at every step and **look at them**. They measure instead of guessing: touch targets with `getBoundingClientRect` (≥ 44 px), input font size ≥ 16 px, overlaps by bounding boxes, contrast and a colour-blind matrix on screenshots, load time at 4× CPU and 1.6 Mbit / 150 ms, ARIA snapshot, time and taps for the first-use path.
2. Split audits by role: participant join, collecting, admin + PRD table. Each writes a prioritised list (blocker / major / minor, PRD reference, screenshot, concrete fix).
3. Implement in **two branches with disjoint files** (participant UI vs admin UI), then combine on an integration branch, then **re-audit with fresh agents** against the old findings (fixed / partly / not fixed / regressed). Do this until a real user says it feels better. Expect 3 to 5 rounds.
4. Test on **real data**, not only the fixture: the local demo loads Niederrohrdorf from OpenStreetMap into the gitignored `local/` folder (`scripts/demo-local.sh up`). Dense streets exposed hit-area problems the fixture never showed.
5. Run **real WebKit** for the iOS engine: Playwright's official Docker image (the host glibc is too old for WebKit). It is not iOS Safari: the Safari toolbar, safe-area insets and touch sheet drag still need a real iPhone and Android phone.
6. Design research for the rules above is in the review notes; primary sources: WCAG 2.2 (2.5.8 target size, 2.5.7 dragging, 1.4.1 use of colour, 1.4.11 non-text contrast), Apple HIG (44 pt), Material 3 (48 dp, bottom sheets, snackbars), web.dev (viewport units, Wake Lock), NN/g (progressive disclosure, visibility of system status), MapLibre docs (touch handlers, `queryRenderedFeatures`).

## Engineering lessons from the UX rounds

- Parallel agents share one machine: e2e ports are configurable (`PASAGO_E2E_PORT`, `PASAGO_E2E_OVERPASS_PORT`, `PASAGO_E2E_DEMO_PORT`) and never reuse a foreign server; give each agent its own range. Under load (software WebGL, 16 workers) tests time out: the expect timeout is 20 s and the test timeout 45 s (see `docs/ci.md`), and a run at `--workers=2` is the reference when the machine is busy. Diagnose a flaky test before re-running it; real races found this way: clicks ignored for 400 ms after a drag, sheet still settling, pieces still loading.
- Each worktree has its own `target/` (2–5 GB): remove merged worktrees right after the merge, set `CARGO_INCREMENTAL=0`, watch `df -h /`.
- A shared `target/` symlinked between worktrees overwrites the WASM artifact with an older build: never do that.
- Rules (tap disambiguation, own-area detection, progress percent, undo) belong in the Rust `domain` crate and the shell only displays them (ADR 0001). Reviews caught device-local `sessionStorage` logic twice.
- The production bundle must contain no demo or simulator code (FR-43); `e2e/tests/production-build.spec.ts` checks it.
- Real location data never enters the repository: real municipalities are downloaded on first start into `local/` (gitignored). Fictional Musterhausen stays the fixture.

## Known gaps (not yet done)

Border-piece side chooser instead of finger side; manual "kontrolliert" by tap; vertex dragging of saved areas; Swiss date picker (date inputs follow the browser locale); wake-lock and "Fahrer: nicht bedienen" hints; a manifest / standalone mode; WebGL context-loss handling; real-device checks on iOS Safari and Android Chrome.

## Demo start page

`/#demo` with several municipalities: a full-screen map of all of them and a panel (bottom sheet up to 50 % of the height on a phone, 26 rem side panel from 900 px) with the layouts, the embedded layout editor and two docked 56 px buttons, "Selber sammeln" and "Simulation anschauen". Each municipality is selectable by map tap (44 px reach) and by a button, so the map is not the only way. Embedded on a phone the editor starts with its tools collapsed so the map gets the screen. Checked at 360×640, 390×844 and 1280×800 on the local data (`docs/base-map.md`).
