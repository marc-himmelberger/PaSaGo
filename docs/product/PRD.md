# PaSaGo – Product Requirements Document

Status: Draft v0.1 (MVP scope agreed in discussion, pending review)
Language: English (UI language of the MVP: German, Swiss spelling)

> **Tagline:** PaSaGo – Die digitale Karte deiner Papiersammlung.

This document contains product requirements only. Technology and architecture decisions are deliberately out of scope and are made later.

---

## 1. Problem Statement

Paper collections ("Papiersammlung") in Swiss municipalities are run by volunteer associations (Vereine). On a collection day several vehicles drive through the municipality while other volunteers wait at the collection point and unload. Coordination today relies on physical area maps, phone calls and memory:

- Nobody has a shared, current picture of which streets are done, which are still open and where the other vehicles are.
- Areas are handed out on paper; re-distributing work during the day is slow.
- Control drives (re-driving finished areas, today by swapping the paper maps between teams) are manual and unstructured.
- Streets and paper bundles get forgotten, and nobody notices until residents complain.

Volunteers are not professionals: they use the tool a few times a year, so it must work without training.

## 2. Solution

PaSaGo is a shared, map-based coordination tool, used in a phone browser without installation or accounts.

- All participants see one live map of the municipality: progress per street piece, vehicle positions, area ownership.
- Vehicles claim areas themselves. Progress is recorded either automatically (GPS between Start and Stop) or manually (tapping streets, or marking a whole area done for traditionally collected areas). Both mechanisms are independent and feed the same progress.
- Control drives run as a vehicle mode in parallel to collecting and mark pieces as controlled.
- A plain overall progress bar and a per-area progress bar show whether anything has been missed.

## 3. Product Principles

| Principle | Meaning |
|---|---|
| Map first | The map is the central surface. |
| Team first | The app coordinates a group, not single drivers. |
| Hybrid by design | Digital and traditional collection work together. |
| Flexible workflows | No fixed route or prescribed way of working. |
| Completion focused | The goal is a complete collection, not maximum GPS data. |
| Simple to use | Volunteers can start without any introduction. |

## 4. Glossary

| Term | Definition |
|---|---|
| **Municipality** (Gemeinde) | A political municipality. Permanent entity that holds the street data, the areas and street markings. Maintained by a Platform Admin. |
| **Collection** (Sammlung) | One collection day in exactly one municipality. Gets a snapshot of the municipality's setup when created. Has exactly one collection point. Closes automatically at the end of the day. |
| **Area** (Gebiet) | A part of the municipality, defined by a polygon. Typically 4–6 per municipality. |
| **Street Section** (Strassenabschnitt) | A street between two intersections. The group that is ticked off manually. |
| **Piece** (Stück) | Smallest unit with a status. A street of up to 20 m is one piece; a longer street is divided automatically into equal pieces of about 10 m. |
| **Half** | At a border street between two areas, a piece has two halves (one per street side), each belonging to one area. Everywhere else a piece covers both street sides. |
| **Vehicle** (Fahrzeug) | A team with one tracking device. Has a team name and an icon, and a mode: Collect or Control. |
| **Collection Point** (Sammelplatz) | Where bundles are unloaded. Participants who join without choosing a vehicle are automatically at the collection point (implicit unloading team). It is not a separate option to choose. |
| **Participant** | Anyone who joined a collection via the join link, identified by a nickname per browser session. |
| **Platform Admin** | Operator who sets up municipalities, areas and collections. |
| **Collected / Controlled** | Piece statuses (see 7.4). |
| **Demo mode** | A collection with simulated, keyboard-steered vehicles on the fictional demo municipality. Doubles as an interactive demo and as the basis for automated end-to-end tests. |

## 5. Roles and Access

There are **no user accounts**.

| Role | Access | Capabilities |
|---|---|---|
| Platform Admin | Protected admin access (mechanism decided later) | Maintain municipalities, areas and street markings; create collections; close a collection earlier or later than automatic closing. |
| Participant | Collection join link, nickname per browser session | Everything else: choose vehicle, claim area, start/stop, mark, undo, view. |

A "collection lead" role is possible later (see 11) but is not part of the MVP. All participants are equal; every action is logged with nickname and time.

## 6. User Stories

### Setup (Platform Admin)
1. As a Platform Admin, I want to select a municipality and load its streets from public map data, so that I do not have to draw streets by hand.
2. As a Platform Admin, I want the streets to be divided automatically into pieces, so that I never have to split streets manually.
3. As a Platform Admin, I want to draw a polygon per area, so that all pieces inside it belong to that area.
4. As a Platform Admin, I want to assign border pieces individually, and to give each side of a border street to a different area, so that boundaries along streets match how teams actually work.
5. As a Platform Admin, I want to mark streets as "no house entrances", "not relevant" or "not drivable", so that they do not count towards progress.
6. As a Platform Admin, I want to create a collection for a municipality with a date and a collection point, so that volunteers have something to join.
7. As a Platform Admin, I want a collection to get a snapshot of the municipality setup, so that later changes do not affect a running collection.
8. As a Platform Admin, I want to share a single join link, so that volunteers can join without registration.
9. As a Platform Admin, I want a collection to close automatically at the end of the day, so that I do not have to remember to close it.
10. As a Platform Admin, I want to close a collection manually, so that I can end it earlier or react to problems.
11. As a Platform Admin, I want closed collections to remain viewable together with their tracks, so that results can be reviewed later.
12. As a Platform Admin, I want to be able to delete a collection and its tracks (optional function), so that I can clean up if needed.

### Joining and teams (Participants)
13. As a participant, I want to join via a link, choose a nickname and start immediately, so that I need no account or introduction.
14. As a participant, I want to be at the collection point by default, so that unloading volunteers do not need any extra setup.
15. As a driver, I want to create a vehicle with a team name and pick one of 8 funny car icons, so that my team is recognisable on the map.
16. As a driver, I want icons already taken by other vehicles to be disabled, so that every vehicle is unambiguous on the map.
17. As a participant, I want to join an existing vehicle, so that I am part of that team.
18. As a participant, I want to see which participants belong to which vehicle in a menu, so that I know who is on which team.
19. As a driver, I want to claim a free area myself, so that nobody has to assign areas to me.
20. As a driver, I want to see which areas are already claimed, so that I choose an unclaimed one.
21. As a driver, I want to remain free to collect anywhere, even outside my claimed area, so that I can help others.
22. As a driver who finished my area, I want to claim another one, so that I can keep contributing.

### Collecting
23. As a driver, I want a large Start/Stop button and a mode selector (Collect / Control), so that I can operate it with one tap.
24. As a driver, I want streets I drive between Start and Stop to be marked as collected automatically, so that I do not have to operate the phone while driving.
25. As a participant in a vehicle, I want to tap a street to mark the whole street section as collected, so that vehicles without GPS contribute to the same progress.
26. As a participant, I want to drag my finger along a street to mark only part of it, so that partly collected streets are recorded correctly.
27. As a participant, I want to select several streets in a row and confirm them as one trip, so that I can record a whole trip at once.
28. As a participant, I want to mark a whole area as done and be warned how much of it is still open, so that traditionally collected areas are recorded without mistakes.
29. As a participant, I want to see on the map which pieces are open, collected, controlled or excluded, so that I know where to go.
30. As a participant, I want each border-street half to be recordable separately or both together, so that area boundaries along streets are handled correctly.

### Control drives
31. As a driver, I want to start a control drive at any time, even while other areas are still being collected, so that control can begin as soon as areas are finished.
32. As a driver in Control mode, I want only already collected pieces to turn "controlled" when I drive over them, so that open pieces are never wrongly shown as done.
33. As a driver, I want to claim an area for control and see a notice if it is my own team's area, so that controls are preferably done by another team.
34. As a participant, I want to see which areas are already fully collected, so that I know where a control drive can start.

### Live overview
35. As a participant, I want to see all vehicles live on the map with their team name and icon, so that I know where everybody is.
36. As a participant, I want vehicle positions to be visible as soon as their device shares its location, including the drive from the collection point to the start, so that I always see where vehicles are.
37. As a participant, I want an old position to be recognisable as outdated, so that I do not rely on stale data.
38. As a participant, I want to see the vehicles that do not use GPS in the vehicle list, so that the team picture is complete.
39. As a participant, I want an overall progress bar (controlled / collected / open) always visible, so that I see at a glance whether everything is done.
40. As a participant, I want a per-area progress bar, so that I see which areas are done.
41. As a participant, I want an area ranking in the overflow menu, so that I can see the progress of the claimed areas without it cluttering the main screen.

### Correction and traceability
42. As a participant, I want a history of my own changes in a menu, so that I can see what I did.
43. As a participant, I want to open a single history entry and undo it, so that I can correct mistakes.
44. As a participant, I want an undo to skip pieces that have changed since, with a notice of how many were skipped, so that I never overwrite someone else's later work.
45. As a participant, I want my own GPS-marked trip to appear in the history as one action, so that I can undo a trip.
46. As a Platform Admin, I want every action to be logged with nickname and time, so that problems can be traced.

### Offline and robustness
47. As a participant, I want the app to keep working during short connection losses, so that dead spots do not interrupt the collection.
48. As a participant, I want my changes to be sent automatically when the connection returns, so that nothing is lost.
49. As a participant, I want to see a sync status (online / offline / syncing), so that I know whether my changes have been shared.
50. As a participant, I want a conflict between "open" and "collected" to resolve to "collected", so that work is never lost silently.

### Privacy and trust
51. As a driver, I want a clear notice that my device's position is shared with all participants when I join, so that I know what I consent to.
52. As a volunteer, I want to use a nickname of my choice, so that no personal data is required.
53. As a municipality or association member, I want to read the collection afterwards (closed collections stay readable), so that I can review what happened.

## 7. Functional Requirements

Each requirement has an ID and acceptance criteria (AC). MVP requirements are marked **[MVP]**.

### 7.1 Municipality and area setup **[MVP]**

**FR-1** The Platform Admin can create a municipality by selecting it and importing its streets from public map data.
- AC: Given a municipality is selected, when the import finishes, then its streets are shown on the map and divided into pieces.

**FR-2** Piece division is automatic: a street up to 20 m is one piece; a longer street is divided into equal pieces of about 10 m.
- AC: Given a 100 m street, then it has 10 pieces of equal length. Given an 18 m street, then it has 1 piece. Given a 25 m street, then it has pieces of roughly 10 m (equal length, not leaving a tiny remainder).

**FR-3** The Platform Admin defines areas by drawing polygons; all pieces within a polygon belong to the area. Border pieces can be reassigned individually.
- AC: Given a polygon, when it is saved, then every piece inside it belongs to that area and the area is shown on the map.
- AC: Given a piece on the boundary, when the admin reassigns it, then it belongs to the chosen area only.

**FR-4** Where an area boundary runs along a street, the two sides can belong to different areas (two halves).
- AC: Given a border street, when its halves are assigned to areas A and B, then each half counts only for its area's progress.

**FR-5** Street sections can be marked "no house entrances", "not relevant" or "not drivable". Marked pieces are excluded from progress and cannot be collected or controlled.
- AC: Given an excluded street, then it is shown differently on the map and its length is not counted in any progress bar.

**FR-6** Setup is only possible for Platform Admins.
- AC: Given a participant link, then no setup function is reachable.

### 7.2 Collections **[MVP]**

**FR-7** A Platform Admin creates a collection for exactly one municipality and one day, with one collection point. The collection copies a snapshot of the municipality's areas and markings.
- AC: Given a changed municipality setup, then already created collections remain unchanged.

**FR-8** Each collection has its own join link. Parallel collections do not influence each other.
- AC: Given two collections on the same day, then participants, vehicles, progress and positions of one are not visible in the other.

**FR-9** A collection closes automatically at the end of its day. The Platform Admin may close it earlier or later. A closed collection is read-only and remains viewable including GPS tracks.
- AC: Given a closed collection, then no marking, claiming or undo is possible and all data remains viewable.

**FR-10** A Platform Admin may optionally delete a collection and its tracks.

### 7.3 Joining, vehicles and areas **[MVP]**

**FR-11** A participant joins by link, chooses a nickname and is immediately at the collection point. No account is needed.
- AC: Given a valid link, when a user opens it, then within one minute and without instructions the user can see the map and choose a nickname.

**FR-12** A participant can create a vehicle (team name, one of 8 icons) or join an existing vehicle. Icons are unique per collection. At most 8 vehicles per collection.
- AC: Given an icon already used, then it is not selectable. Given 8 vehicles, then no further vehicle can be created.

**FR-13** A participant can see which participants belong to which vehicle and who is at the collection point.

**FR-14** A vehicle can claim one free area at a time. A claim is informational: it does not block anyone from marking anywhere. Claiming another area releases the previous claim.
- AC: Given an area claimed by vehicle 1, when vehicle 2 collects there, then pieces are still marked, but the area's ranking continues to refer to vehicle 1's claim.
- AC: Given more vehicles than areas, then several vehicles may share an area and both are shown.

**FR-15** Vehicles without GPS are possible: they appear in the vehicle list without a position, can claim an area and are ticked off manually.

### 7.4 Progress and status **[MVP]**

**FR-16** Each piece (or half) has a status: **Open → Collected → Controlled**, or **Excluded**. There is no separate status for traditionally collected areas; the result is the same as for a fully driven GPS trip.

**FR-17** Progress is measured by **length in metres**, not by piece count. Excluded pieces are not counted.
- AC: Given two pieces of 10 m and 2 m, then they weigh 10:2 in progress.

**FR-18** The overall progress bar (controlled / collected / open) is always visible on the main screen. Each area has the same three-part bar.

**FR-19** An area is considered "finished" when its bar is full; this is a derived display, not a separate state or gate.

**FR-20** The ranking of areas by progress (with claiming vehicle) is shown in the overflow menu, not on the main screen. It ranks completion, not speed.

### 7.5 Recording progress **[MVP]**

**FR-21 GPS marking.** Between Start and Stop, pieces that the vehicle's track sufficiently covers are marked immediately for everyone. The coverage threshold is fixed (value defined later). Start/Stop only controls marking, not position sharing.
- AC: Given a vehicle in Collect mode between Start and Stop, when it drives along a street, then the covered open pieces become Collected for all participants without further input.
- AC: Given a vehicle that has not pressed Start, when it drives, then no piece changes.

**FR-22 Control mode.** A vehicle chooses Collect or Control per run. In Control mode, driving over a **Collected** piece sets it to **Controlled**; Open pieces stay Open.
- AC: Given a vehicle in Control mode, when it drives over an Open piece, then the piece stays Open.

**FR-23 Border streets.** When a vehicle drives over a border piece, it marks the half belonging to its claimed area; if it has no claim or claims a third area, both halves are marked. Manually, each half or both can be ticked.

**FR-24 Manual marking.** Tapping a street marks the whole street section in the current area; dragging along a street marks a range; several streets can be selected in a row and confirmed as one trip.
- AC: Given a tap on a street section, then all its open pieces become Collected, shown immediately for everyone.

**FR-25 Mark area as done.** A participant can mark a whole area as done: all remaining open, relevant pieces become Collected. A confirmation dialog shows how much of the area is still open.
- AC: Given an area with 23 % open, when the user starts the action, then the dialog states 23 % open and requires confirmation.

**FR-26** GPS and manual marking are independent mechanisms; either can be used by any vehicle, both change the same progress.

### 7.6 Control drives **[MVP]**

**FR-27** Control can start at any time, also while other areas or the other end of the same area are still being collected.

**FR-28** A control vehicle claims an area. The app shows a notice if it is the vehicle's own area, but does not forbid it.

**FR-29** Control drivers take everything they find. Deliberately left bundles are not part of the MVP (see 11).

### 7.7 Live overview **[MVP]**

**FR-30** Vehicles are shown on the map with team name and icon as long as their device shares its location, including before Start. Vehicles without location sharing appear in the list only.

**FR-31** Positions update about every few seconds; a timestamp or visual cue shows outdated positions.

**FR-32** When joining, participants are told clearly that vehicle positions are shared with all participants of the collection.

### 7.8 History and undo **[MVP]**

**FR-33** Each participant has a history of their own changes (per browser session), including their GPS trip as one action per run. Each entry can be opened individually and undone.

**FR-34** Undo affects only pieces that are still in the state the action created. Others are skipped, and the user is told how many.
- AC: Given a street I marked as collected that has meanwhile been Controlled, when I undo, then those pieces stay Controlled and the app reports the number skipped.

**FR-35** The history can be used until the collection closes; afterwards it is read-only.

**FR-36** An action log records every action with nickname and time (viewable by Platform Admin).

### 7.9 Offline and sync **[MVP]**

**FR-37** The map of the collection area is available in advance after joining, so short connection losses do not blank the map.

**FR-38** Changes and GPS tracks made while offline are stored and sent automatically on reconnection. A sync status (online / offline / syncing) is visible; the number of waiting changes is not shown.

**FR-39** On conflict, "Collected" wins over "Open". Only an explicit undo resets a piece.
- AC: Given a piece marked Collected offline by A and left Open online by B, then after sync it is Collected.

**FR-40** Full offline operation of a whole collection is not required.

### 7.10 Demo mode **[MVP]**

**FR-41** A collection can run in **demo mode**: it uses only the fictional demo municipality, and vehicles can be simulated without real GPS devices. A simulated vehicle is steered interactively with the keyboard (e.g. WASD) and produces the same effects as a real vehicle's GPS track (live position, marking between Start and Stop, Collect and Control mode).
- AC: Given a demo collection, when a user steers a simulated vehicle along a street between Start and Stop, then the covered pieces become Collected for all participants exactly as with a real GPS track.
- AC: Given two browser windows in the same demo collection, then a simulated vehicle moved in one is visible live in the other.

**FR-42** Everything a user can do interactively in demo mode can also be driven by scripts, so that automated end-to-end tests can play through a complete collection (joining, vehicles, claiming, GPS driving, manual marking, control drives, undo, offline phases, closing) without manual input.
- AC: Given a scripted run, when it simulates a vehicle track and manual ticks, then the resulting progress is identical to the interactive result for the same inputs.

**FR-43** Demo mode is available **locally and in automated tests only** in the MVP. It is not reachable in the production environment.
- AC: Given the production environment, then no demo collection can be created and no simulated vehicle can be added.

## 8. Non-Functional Requirements

| ID | Requirement |
|---|---|
| NFR-1 | **No installation, no account.** Runs in a current phone browser (iOS Safari, Android Chrome); the Platform Admin works on laptop or tablet. |
| NFR-2 | **Scale.** Up to 8 vehicles and 60 participants per collection; about 10 collections in parallel on the same day. |
| NFR-3 | **Latency.** Markings and positions of one participant appear for the others typically within a few seconds when online. |
| NFR-4 | **Usability.** Volunteers join and understand the map within 1 minute without instructions. Main actions (Start/Stop, tick street) need one tap. Large controls, readable in sunlight. |
| NFR-5 | **Driver safety.** The driver does not have to operate the phone while driving: GPS marking is automatic; manual ticking is for passengers or at standstill. |
| NFR-6 | **Privacy.** Only nicknames and vehicle tracks are stored; no real names or e-mail addresses. Tracks belong to a vehicle, not a person. A notice about location sharing is shown at join. Retention period for tracks is defined later; deletion by the Platform Admin is optional. |
| NFR-7 | **Language and region.** UI in German (Swiss spelling, no "ß"); Switzerland only in the MVP. |
| NFR-8 | **Data attribution.** The map shows the attribution required by its open-data license (OpenStreetMap). |
| NFR-9 | **Public repository.** The repository contains no real personal, location or access data; demo data uses a fictional municipality. License: MIT. |
| NFR-10 | **Isolation.** Parallel collections are fully isolated from each other from the start. |

## 9. MVP Scope

| Priority | Function |
|---|---|
| MVP | Shared map with streets divided into pieces |
| MVP | Municipality setup by Platform Admin (import, area polygons, border halves, exclusions) |
| MVP | Collections: create, join by link, automatic closing, snapshot of setup |
| MVP | Vehicles with team name and icon, claim an area |
| MVP | Live positions of vehicles |
| MVP | GPS marking between Start/Stop and manual marking (street, range, trip, whole area) |
| MVP | Control mode and status Controlled |
| MVP | Progress bars (overall and per area), ranking in overflow menu |
| MVP | History of own changes with undo; action log |
| MVP | Short offline tolerance with sync status |
| MVP | Demo mode with keyboard-steered simulated vehicles, scriptable for automated end-to-end tests (local and tests only) |

## 10. Success Criteria (MVP)

Measured in a real pilot collection:
1. A Platform Admin creates a collection in under 10 minutes (municipality already set up).
2. Participants join by link in under a minute without explanation.
3. After the collection, every relevant street piece is either Collected or visibly still Open; the association confirms that nothing was forgotten that was forgotten before.
4. The association would use PaSaGo again for the next collection.

## 11. Out of Scope for the MVP / Later

| Item | Note |
|---|---|
| Collection lead role | Only if the flat model turns out to be insufficient. |
| "Deliberately left" pins | A marker with a reason (loose in box or bag, not bundled / tape, wrong material, too heavy, other). Control drives skip these. Reasons come from the municipal rules (see 13). |
| Automatic route suggestions | |
| Optimising the area division | |
| Statistics and analysis of past collections, hot spots | GPS tracks are stored in the MVP but not analysed. |
| Import of existing area data (swisstopo, GeoJSON) | To be decided. |
| "Jump to the next open piece" | |
| Retention period and deletion rules for tracks | |
| Multiple languages / outside Switzerland | |
| Native apps, user accounts, multi-organisation management | |
| Duplicating a collection | Not needed: a new collection copies the current municipality setup. |
| Full offline operation | |
| Demo mode in production (e.g. for presentations to municipalities) | MVP: local and tests only. |

## 12. Product Decisions Summary

- Hierarchy: Municipality → Collection (one day) → Areas → Street Sections → Pieces.
- One collection point per collection; unloading team is implicit.
- No accounts; nicknames per browser session; Platform Admin plus equal participants.
- Streets imported from public map data; pieces by automatic division; progress by length.
- Statuses: Open → Collected → Controlled (+ Excluded). GPS and manual marking are independent mechanisms; the origin is only recorded in history and log.
- Area claims are informational and self-service.
- Control is a per-run vehicle mode, runs in parallel to collecting.
- Ranking sorts areas by progress and lives in the overflow menu.
- Collection closes automatically at the end of the day; data remains readable.

## 13. Normative References

The collecting rules are set by the municipalities. Findings relevant to later features (e.g. pins with reasons):

- Niederrohrdorf, "Papier/Karton": paper and cardboard as separate stacks tied with string (no adhesive tape); loose items in boxes or bags are not taken; non-paper items belong to household waste. Collection dates per waste calendar. https://www.niederrohrdorf.ch/de/abfallwirtschaft/detail/detail.php?i=2
- Oberrohrdorf, Entsorgungsreglement 2018: special collections (incl. paper and cardboard) may be delegated to organisations or associations. The municipality may support such collections financially. https://www.oberrohrdorf.ch/fileadmin/00_website/Online-Schalter/datasheet/Rechtserlasse/Gemeindereglemente/Entsorgungsreglement_2018_01.pdf
- Remetschwil, Abfuhrkalender 2027: paper and cardboard bundled separately; collections are done by associations, hence no excessively heavy bundles; cardboard above 10 kg excluded; Saturday dates. https://www.remetschwil.ch/fileadmin/00_website/05_UmweltVerkehr/Abfuhrkalender_2027.pdf

Only the sections about paper collection were read; the Oberrohrdorf regulation was not fully reviewed.

## 14. Testing Decisions

- **Seam:** One seam at the highest level: observable product behaviour, expressed as the acceptance criteria in section 7 (end-to-end user scenarios, including two or more participants seeing the same state). No lower-level seams are prescribed in this document. Demo mode (7.10) is the means by which these scenarios are played through, interactively and automatically; the choice of tools is made in the technical phase.
- **A good test** checks only behaviour that a participant or admin can observe (map state, progress bars, vehicle list, history), not internals.
- **Must be covered:** piece division rule; progress by length; GPS marking in Collect and Control mode and without Start; border halves; manual marking (tap, drag, multi-street trip, whole area with warning); undo with skipped pieces; claims being informational; conflict rule "Collected wins"; isolation of parallel collections; automatic closing; offline queue and sync status.
- **Prior art:** none (new product).
- Test data uses a fictional municipality only.

## 15. Assumptions (please review)

1. The GPS coverage threshold is fixed and will be set later (value open).
2. Without accounts, a participant who clears browser data loses access to their own history.
3. The Platform Admin access mechanism (password or secret link) is decided later.
4. For the pilot, the municipality setup is done by the Platform Admin before the collection day.
5. A vehicle device may send positions as soon as its owner enables location sharing after joining.
6. The ranking of areas is only shown for areas with a claim; unclaimed areas appear with their progress and no vehicle.

## 16. Open Items

- Value of the GPS coverage threshold.
- Retention period for tracks; whether deletion is offered at all.
- Access mechanism for the Platform Admin.
- Import of existing area data (swisstopo and similar).
- Whether a collection lead role is needed after the pilot.
