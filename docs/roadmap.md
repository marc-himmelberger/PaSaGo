# Roadmap

Milestones for the MVP, in order. Each ends in something visible and testable, and each is verified end-to-end through demo mode and automated browser tests wherever possible. Requirement IDs refer to [the PRD](product/PRD.md).

The browser's real GPS behaviour is **not** a blocking spike. It needs HTTPS and a reachable host, so it is assessed with the GPS diagnostics page (FR-44) once the app is deployed. The result becomes an ADR.

| # | Milestone | Content (PRD) |
|---|---|---|
| M0 | Browser scaffold and test harness | `web/` (Svelte, MapLibre) and `e2e/` (Playwright) in CI; WASM domain code running in the browser and on the server. |
| M1 | Map and street data | OSM import, street data versions, pieces, PMTiles (FR-1, FR-1a, FR-2); fictional demo municipality; map shows pieces with status. |
| M2 | Area layouts | Admin password, layouts, polygons, border halves, markings, export and import (FR-3 to FR-6a, FR-10, FR-10a). |
| M3 | Collections and live map | Collection, join link, nickname, vehicles with team name and icon, claiming areas, live positions, operation log and sync (FR-7 to FR-15, FR-30 to FR-32). |
| M4 | Simulator and demo mode | Position source interface, keyboard simulator with seeded noise, script interface for Playwright (FR-41 to FR-43). Created early so later milestones can be verified end to end. |
| M5 | Recording progress | Manual marking, progress bars, history and undo, action log (FR-16 to FR-20, FR-24 to FR-26, FR-33 to FR-36). |
| M6 | GPS marking and control | Plausibility, snapping, 50 % rule, Start/Stop, border halves, control mode (FR-21 to FR-23, FR-27 to FR-29). |
| M7 | Offline and closing | Offline queue, sync status, pre-loaded map, automatic closing (FR-37 to FR-40, FR-9). |
| M8 | Operations | Dockerfile, deployment on a small VM in Switzerland, backup, location sharing notice, GPS diagnostics page (FR-44, FR-32). |
| M9 | Pilot | Pilot collection with an association; GPS assessment on real phones; ADR on GPS in the browser (Capacitor if needed). |
