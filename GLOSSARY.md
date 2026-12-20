# PaSaGo

PaSaGo coordinates paper collections (Papiersammlungen) in Swiss municipalities on one shared map. Volunteer teams see which streets are done, where vehicles are, and which areas still need collecting or controlling.

## Language

### Places and structure

**Municipality** (Gemeinde):
A political municipality with its permanent street data and one or more area layouts.
_Avoid_: Town, village, Ort

**Street Data Version** (Strassendaten-Version):
A snapshot of a municipality's streets from one import of public map data. An area layout belongs to exactly one version.
_Avoid_: Map version, OSM data

**Re-import** (Neuimport):
Importing the street data of a municipality again. It creates a further street data version and never changes existing versions, layouts or collections.
_Avoid_: Update, refresh, sync

**Changed Piece** (Geändertes Stück):
A piece of a layout export that has no counterpart with the same street name and the same geometry in the street data version the export is imported onto. It is listed to the Platform Admin for review and is not assigned in the new layout.
_Avoid_: Broken piece, orphan, conflict

**Area Layout** (Gebietsaufteilung):
A named division of a municipality into areas, with its own border halves and street markings, e.g. one per association. A municipality can have several.
_Avoid_: Setup, configuration, plan

**Layout Export** (Export der Gebietsaufteilung):
A file in PaSaGo's open, documented format (`docs/layout-export.md`) holding an area layout's areas, piece and half assignments and markings. Importing one always adds a new area layout.
_Avoid_: Backup, dump, template

**Collection** (Sammlung):
One collection day in exactly one municipality, using exactly one area layout, with one collection point.
_Avoid_: Event, round, tour

**Collection Overview** (Sammlungsübersicht):
The Platform Admin's read-only page for one collection: its join link, progress overall and per area, vehicles, participants, closing time, the live map and the action log. Closing is the only thing it changes.
_Avoid_: Dashboard, monitor, control center

**Area** (Gebiet):
A part of an area layout, defined by a polygon, that a vehicle can claim. Typically 4–6 per municipality.
_Avoid_: Zone, district, region, route

**Street Section** (Strassenabschnitt):
A street between two intersections. The group of pieces that one tap marks (within the tapped area).
_Avoid_: Route, segment, road

**Street** (Strasse):
The pieces of one street name that are connected (over shared end points, or over a gap of up to 60 m such as a roundabout) – whatever number of OpenStreetMap ways it is split into. What "Ganze Strasse wählen" (admin editor) and the marking tool "Ganze Strasse" select. Not the same as a Street Section.
_Avoid_: Way (OSM term), road

**Piece** (Stück):
The smallest unit with a status: a street up to 20 m, or one of the roughly 10 m parts of a longer street. Streets are cut at junctions first; no piece is shorter than 5 m because of a junction.
_Avoid_: Segment, chunk

**Half** (Strassenseite):
One street side of a piece on a border street between two areas, belonging to one of them.
_Avoid_: Side segment

**Border Piece** (Grenzstück):
A piece on or near the boundary between two areas, which the Platform Admin can assign individually to one area regardless of the polygons.
_Avoid_: Edge piece, boundary segment

**Border Street** (Grenzstrasse):
A street an area's border runs along. Its pieces are Border Pieces; each Half belongs to the area on its side.
_Avoid_: Boundary street

**Border Point** (Grenzpunkt):
A point of the border the Platform Admin draws for an area. A snapped point lies on a street (it "rastet ein", see Snapping) and is joined to the next snapped point by the shortest way along the streets; a free point is joined by a straight line.
_Avoid_: Vertex (in UI texts), corner

**Marking** (Markierung):
A label of an area layout on a piece or street section – "no house entrances", "not relevant" or "not drivable" – that makes it Excluded in that layout. In the UI the Platform Admin "schliesst ein Stück aus" (Stück ausschliessen) and removes it with "Ausschluss aufheben"; the verb "markieren" is reserved for Mark.
_Avoid_: Flag, tag, blocklist

**Mark** (markieren):
To set Open pieces to Collected by hand (a tap on a street section) or later by GPS. It is an operation in the operation log; it never lowers a status. Not to be confused with a Marking, which is a label of an area layout.
_Avoid_: Tick (in code), check off, flag

**Range** (Bereich; the marking tool is called "Abschnitte" in the UI):
The pieces that a one-finger drag along the streets covers: on each street the finger follows, from the piece at the start of its run to the piece at its end, within the area where that run started. A drag may change streets (round a corner, over an intersection); it is still one range. It is marked like a street section.
_Avoid_: Stretch, interval, slice

**Mark Area** (Gebiet als gesammelt markieren):
To Mark all remaining Open, relevant (not Excluded) pieces and halves of one Area in a single operation, after the participant confirmed how much of the Area is still open. It is one undoable History entry and leaves the same state as driving the Area with GPS.
_Avoid_: Complete area, finish area, close area

**Collection Point** (Sammelplatz):
Where bundles are unloaded; everyone not in a vehicle is automatically there as the unloading team.
_Avoid_: Depot, base, drop-off

### People and vehicles

**Participant** (Teilnehmer):
Anyone who joined a collection via its link, identified by a nickname per browser (the page keeps the session per collection on the device).
_Avoid_: User, member, volunteer

**Nickname** (Spitzname):
The name a participant chooses when joining; the only personal information stored. It is unique within a collection and tied to the browser (per collection, kept on the device).
_Avoid_: Username, account name, real name

**Join Link** (Beitrittslink):
The link of one collection that participants open to join it; it contains the collection's secret token and needs no account.
_Avoid_: Invitation, share link, participant link

**Vehicle** (Fahrzeug):
A team with one tracking device, a team name, an icon and a mode.
_Avoid_: Car, team (when meaning the device)

**Team Name** (Teamname):
The name a vehicle's team gives itself when creating the vehicle, 1 to 40 characters.
_Avoid_: Vehicle name, group name

**Vehicle Icon** (Fahrzeug-Symbol):
One of 8 funny pictures (duck, hedgehog, snail, frog, penguin, owl, octopus, pig) that marks a vehicle; unique within a collection.
_Avoid_: Avatar, emoji, symbol (in code)

**Platform Admin** (Plattform-Admin):
The operator who sets up municipalities, areas and collections.
_Avoid_: Admin, organiser, coordinator

**Claim** (Gebiet beitreten):
A vehicle's informational choice of an area; it never blocks anyone from marking elsewhere.
_Avoid_: Assignment, allocation, beanspruchen, zuweisen

### Positions

**Position** (Position):
The latest known location of a vehicle (longitude, latitude, accuracy) with the time the server received it. Only vehicles whose device shares its location have one.
_Avoid_: Location (for the stored fact), GPS point, coordinates

**Position Source** (Positionsquelle):
The one interface through which the app gets positions: the real device location, the keyboard simulator or a script. Nothing else reads the device location.
_Avoid_: Location provider, GPS service

**GPS Diagnostics Page** (GPS-Diagnose):
A page only for the Platform Admin that shows what the position source delivers on the device in hand: current position and accuracy, update frequency, whether the screen is kept awake and the interruptions. It reads positions through the position source and sends nothing to the server.
_Avoid_: Debug page, GPS test, location test

**Interruption** (Unterbrechung):
A moment in which the page goes to the background or the screen is switched off, so that the device may stop delivering positions and the page loses its hold on the screen (wake lock). The GPS diagnostics page lists each with its time.
_Avoid_: Dropout, gap, crash

**Outdated Position** (veraltete Position):
A position older than 30 seconds; it stays on the map but is shown as outdated.
_Avoid_: Stale position, lost signal

**Track** (Spur):
All positions of a vehicle over time, stored permanently with the vehicle, never with a person.
_Avoid_: Trace, trail, route (a route is planned)

### Synchronisation

**Operation** (Operation):
A small, uniquely identified, repeatable action of a participant (e.g. create a vehicle). Sending it twice has the effect of once.
_Avoid_: Event, command, message, update

**Operation Log** (Operationslog):
The ordered list of all operations of one collection; the server assigns the order (sequence number) and the collection's state is derived from it.
_Avoid_: Event log, history (the user-facing list is the History), action log (the user-facing list is the Action Log)

**Action** (Aktion):
What a participant did with one tap, drag or run, as one entry in the History and the Action Log: marking a street, later a GPS-marked run or a marked area. One action is one operation in the operation log and can change many pieces.
_Avoid_: Step, edit, change (a change is what happens to one piece)

**History** (Verlauf):
A participant's own actions in this browser, newest first, in the Overflow Menu. Each entry can be opened and undone, and an undone entry redone, until the collection closes; afterwards the History is read-only.
_Avoid_: Journal, recent actions, undo list

**Undo** (Rückgängig machen):
Takes back one action of one's own, as a new operation in the operation log. It only affects pieces still in the status the action created; the other pieces are skipped and their number is reported.
_Avoid_: Revert, rollback, delete

**Redo** (Wiederholen):
Takes back an Undo: re-applies, as a new operation in the operation log, what the undo reverted. It only affects pieces still in the status the undo left them in; the other pieces were changed since and are skipped and their number is reported. The action is then a normal History entry again and can be undone again.
_Avoid_: Restore, Wiederherstellen, undo the undo, reapply

**Action Log** (Aktionslog):
The list of every action of a collection with nickname and time, visible to the Platform Admin.
_Avoid_: Audit log, history (that is the participant's own list)

**Offline Queue** (Warteschlange):
The ordered list, kept on the device, of operations and track positions made without a connection. It is sent automatically on reconnection; an operation keeps its id so sending it again is harmless. It is never shown as a number.
_Avoid_: Outbox, buffer, backlog, pending count

**Sync Status** (Synchronisierungsstatus):
What the participant sees about the connection: online, offline or syncing (the offline queue is being sent). It never shows how many changes are waiting.
_Avoid_: Connection indicator, upload progress

### Progress

**Status** (Status):
The state of a piece: Open, Collected, Controlled, or Excluded.

**Open** (offen):
A piece that has not been collected yet; the initial status of every piece.
_Avoid_: Todo, pending, uncollected

**Collected** (gesammelt):
A piece has been collected, by GPS or by hand; there is no separate state for traditional collection.
_Avoid_: Done, finished, cleared

**Controlled** (kontrolliert):
A collected piece has been re-checked by a control drive.
_Avoid_: Verified, checked

**Excluded** (ausgeschlossen):
A piece marked "no house entrances", "not relevant" or "not drivable"; it does not count towards progress.
_Avoid_: Ignored, skipped

**Progress** (Fortschritt):
The share of relevant street length per status, shown as a three-part bar (controlled / collected / open).
_Avoid_: Score, completion rate

**Ranking** (Rangliste):
All areas ordered by completion (the Collected plus Controlled share of an area's relevant length), most complete first, each with the vehicles that claimed it. It ranks completion, not speed, and lives in the overflow menu, not on the main screen.
_Avoid_: Leaderboard, scoreboard, highscore

**Overflow Menu** (Menü):
The menu behind the "⋮" button that holds features that must not clutter the main screen (history, ranking, about the map).
_Avoid_: Hamburger menu, burger menu, settings menu

### Driving

**Snapping** (Einrasten):
Assigning a position to the nearest point on a piece of the street network, if that point is within the snapping distance. A position with no piece within the snapping distance is not snapped and marks nothing.
_Avoid_: Map matching, rounding

**Snapping Distance** (Einrastdistanz):
The one tunable maximum distance between a position and a piece for snapping (normal GPS error).

**Implausible Position** (unplausible Position):
A position that cannot be reached from the previous plausible position at the maximum plausible speed (60 km/h), measured along the street network, not in a straight line. It is ignored.
_Avoid_: Outlier, bad fix

**Driven Share** (gefahrener Anteil):
The part of a piece's length that a vehicle has measurably driven in one run. At least 50 % marks the piece.
_Avoid_: Coverage, progress (progress is a different term)

**Run** (Fahrt):
One drive of a vehicle between Start and Stop, in either Collect or Control mode.
_Avoid_: Trip, session

**Collect mode** (Sammeln):
Run mode in which driven Open pieces become Collected.

**Control mode** (Kontrollieren):
Run mode in which driven Collected pieces become Controlled; Open pieces stay Open.

**Demo mode** (Demo-Modus):
A collection with keyboard-steered simulated vehicles on the fictional demo municipality, for demos and automated tests.
_Avoid_: Test mode, simulation

**Simulated Vehicle** (simuliertes Fahrzeug):
A vehicle whose position comes from the simulator instead of a real device: steered with the keyboard, reporting through the position source interface like a real one, or driving by itself in Show Mode. Only exists in demo mode.
_Avoid_: Fake vehicle, bot, dummy

**Show Mode** (Schaumodus):
A demo-mode page on which Simulated Vehicles carry out a whole collection by themselves, in a loop, for watching. Started with "Simulation anschauen" (next to "Selber sammeln").
_Avoid_: Screensaver, autoplay

**Script interface** (Skript-Schnittstelle):
`window.pasagoScript` in demo builds: lets automated tests drive a simulated vehicle (keys, jump, ticks instead of the clock) like the keyboard does. Everything else a user does is done on the normal page.
_Avoid_: Test hook, backdoor, automation API

**Position Noise** (Positionsrauschen):
The random inaccuracy the simulator adds to the true position of a simulated vehicle, as real GPS does. It is reproducible: the same seed gives the same noise.
_Avoid_: Jitter, error

**Jump** (Sprung):
A deliberately injected implausible position of a simulated vehicle (far away from the previous one within a moment), used to test that implausible positions mark nothing.
_Avoid_: Teleport, glitch
