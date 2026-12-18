//! The operation log (ADR 0003): every action is a small, uniquely identified,
//! repeatable [`Operation`]; the server puts operations in a fixed order
//! ([`LogEntry::seq`]) and the [`State`] is derived from that log.
//!
//! Rules every operation kind follows, so later kinds (claims, marking, undo,
//! positions) can be added the same way:
//! - It has a client-generated unique `id`. Applying an id a second time has
//!   no effect ([`Outcome::Duplicate`]); this makes resending after offline
//!   phases safe.
//! - [`State::apply`] is deterministic: the same log always gives the same
//!   state, on the server (native) and in the browser (WASM).
//! - An operation that breaks a rule is [`Outcome::Rejected`] and changes
//!   nothing. The server does not put rejected operations in the log.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{PieceStatus, Side};

/// At most this many vehicles per collection (PRD FR-12).
pub const MAX_VEHICLES: usize = 8;
/// Longest team name, in characters.
pub const TEAM_NAME_MAX_CHARS: usize = 40;
/// Longest operation id, in characters.
pub const OPERATION_ID_MAX_CHARS: usize = 64;
/// Most pieces one marking operation may name (a long street section, a few streets in a row).
pub const MAX_MARK_PIECES: usize = 500;
/// Most pieces one Mark Area operation may name (all remaining pieces of an area).
pub const MAX_MARK_AREA_PIECES: usize = 20_000;

/// A piece of the collection's street data version: OSM way and index within the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PieceRef {
    pub way: i64,
    pub index: i64,
}

/// What an operation marks: a whole piece (`side` absent) or one half of a border piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceTarget {
    pub way: i64,
    pub index: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
}

impl PieceTarget {
    #[must_use]
    pub fn piece(self) -> PieceRef {
        PieceRef {
            way: self.way,
            index: self.index,
        }
    }
}

/// The status of both halves of a piece. A piece without halves has the same status on both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HalfStatuses {
    pub left: PieceStatus,
    pub right: PieceStatus,
}

impl HalfStatuses {
    pub const OPEN: Self = Self {
        left: PieceStatus::Open,
        right: PieceStatus::Open,
    };

    fn side(&mut self, side: Side) -> &mut PieceStatus {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
}

/// One status change an operation caused: the data for history and undo (PRD FR-39, #18).
/// `side` absent means both halves (the whole piece) changed from the same status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusChange {
    pub way: i64,
    pub index: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    pub before: PieceStatus,
    pub after: PieceStatus,
}

/// One of the 8 funny vehicle icons; unique per collection. The web page maps them to pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleIcon {
    Duck,
    Hedgehog,
    Snail,
    Frog,
    Penguin,
    Owl,
    Octopus,
    Pig,
}

impl VehicleIcon {
    /// All icons, in display order.
    pub const ALL: [Self; 8] = [
        Self::Duck,
        Self::Hedgehog,
        Self::Snail,
        Self::Frog,
        Self::Penguin,
        Self::Owl,
        Self::Octopus,
        Self::Pig,
    ];
}

/// What an operation does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OperationKind {
    /// Creates a vehicle and puts the author in it. The vehicle's id is the operation's id.
    CreateVehicle {
        team_name: String,
        icon: VehicleIcon,
    },
    /// The author joins an existing vehicle, leaving the one they were in.
    JoinVehicle { vehicle_id: String },
    /// The author leaves their vehicle and is at the collection point again.
    LeaveVehicle,
    /// The author's vehicle claims an area (PRD FR-14), releasing its previous claim.
    /// Informational only: it never blocks anyone. The server checks that the area
    /// belongs to the collection.
    ClaimArea { area_id: i64 },
    /// Marks pieces (or halves) as Collected, by hand (PRD FR-24) or later by GPS. Only
    /// Open pieces change: Collected wins over Open and a piece never goes back (FR-39).
    /// The server checks that the pieces belong to the collection.
    MarkCollected { pieces: Vec<PieceTarget> },
    /// Marks a whole area (PRD FR-25): the client names the area and the remaining Open,
    /// relevant pieces and halves of it (see `domain::area_marking`). Applies like
    /// [`OperationKind::MarkCollected`] but is its own action in the History. The server checks
    /// that the area and the pieces belong to the collection and that every piece (half) is in
    /// the area.
    MarkArea {
        area_id: i64,
        pieces: Vec<PieceTarget>,
    },
    /// Marks pieces (or halves) as Controlled by a control run (PRD FR-22). Only Collected
    /// pieces change: Open stays Open (nothing was collected to control) and Controlled
    /// stays Controlled, so applying it twice, or after someone else did, is harmless.
    /// The server checks that the pieces belong to the collection.
    MarkControlled { pieces: Vec<PieceTarget> },
    /// Undoes one of the author's own earlier actions (PRD FR-33, FR-34, ADR 0003: undo is
    /// an operation in the log). Only pieces still in the state that action created are
    /// reverted; the others are skipped and counted (see [`UndoInfo`]).
    Undo { target: String },
    /// Redoes an undone action of the author's own (the undo of the undo): it restores what
    /// the undo reverted, and only the pieces still in the state the undo left them in; the
    /// others were changed meanwhile and are skipped and counted (see [`RedoInfo`]). `target`
    /// is the id of the original action (the one the History lists), not of the undo.
    Redo { target: String },
}

/// An operation as a client sends it: a unique id and what to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOperation {
    pub id: String,
    #[serde(flatten)]
    pub kind: OperationKind,
}

/// An operation with its author (the participant id, set by the server from the session).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub id: String,
    pub author: i64,
    #[serde(flatten)]
    pub kind: OperationKind,
}

impl NewOperation {
    /// Attaches the author.
    #[must_use]
    pub fn by(self, author: i64) -> Operation {
        Operation {
            id: self.id,
            author,
            kind: self.kind,
        }
    }
}

/// An operation at its place in the log. `seq` starts at 1 and is assigned by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    #[serde(flatten)]
    pub operation: Operation,
}

/// Why an operation was not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// The id is empty or too long.
    InvalidId,
    /// The team name is empty (after trimming) or too long.
    InvalidTeamName,
    /// Another vehicle already has this icon.
    IconTaken,
    /// There are already [`MAX_VEHICLES`] vehicles.
    TooManyVehicles,
    /// The vehicle does not exist.
    UnknownVehicle,
    /// The author is in no vehicle, so there is nobody to claim for.
    NoVehicle,
    /// The area is not part of the collection (checked by the server).
    UnknownArea,
    /// A marking names no piece.
    NoPieces,
    /// A marking names more than [`MAX_MARK_PIECES`] pieces.
    TooManyPieces,
    /// A piece is not part of the collection (checked by the server).
    UnknownPiece,
    /// A half is named for a piece without halves (checked by the server).
    InvalidHalf,
    /// A Mark Area operation names a piece (or half) that is not in the area (checked by the
    /// server against the collection's assignment).
    PieceNotInArea,
    /// An undo names no earlier action with an effect (unknown id, an action that changed
    /// nothing, or another undo).
    UnknownAction,
    /// An undo names an action of another participant.
    NotYourAction,
    /// The action was undone before.
    AlreadyUndone,
    /// A redo names an action that is not undone (or was never undone).
    NotUndone,
    /// A redo would restore nothing, because every piece was changed since the undo.
    NothingToRedo,
}

/// What [`State::apply`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    /// This operation id was applied before; nothing changed.
    Duplicate,
    Rejected(Rejection),
}

/// A vehicle with the participants in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: String,
    pub team_name: String,
    pub icon: VehicleIcon,
    /// Participant ids, in the order they joined.
    pub members: Vec<i64>,
}

/// The collection state derived from the log. Participants who are in no vehicle are at the collection point.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct State {
    /// Vehicles in creation order.
    pub vehicles: Vec<Vehicle>,
    /// Sequence number of the last applied entry (0 for the empty log).
    pub last_seq: u64,
    /// The area each vehicle has claimed (vehicle id to area id); several vehicles may claim one area.
    pub claims: BTreeMap<String, i64>,
    /// The status of every piece that is not Open everywhere (derived from the markings in the log).
    #[serde(serialize_with = "serialize_pieces")]
    pub pieces: BTreeMap<PieceRef, HalfStatuses>,
    /// What each marking operation changed, by operation id (before and after, for undo).
    #[serde(skip)]
    pub changes: BTreeMap<String, Vec<StatusChange>>,
    /// The actions that were undone, by the id of the undone action.
    pub undone: BTreeMap<String, UndoInfo>,
    /// The actions that were redone after an undo, by the id of the original action. The entry
    /// stays when the action is undone again (the next redo replaces it).
    pub redone: BTreeMap<String, RedoInfo>,
    /// What an action still stands for after a redo: only the pieces the redo restored, so a
    /// further undo never touches pieces someone else changed. Replaces `changes` of the action.
    #[serde(skip)]
    effective: BTreeMap<String, Vec<StatusChange>>,
    /// The author of every operation with changes (who may undo it).
    #[serde(skip)]
    authors: BTreeMap<String, i64>,
    /// The vehicle the author was in when a Collect marking was applied (operation id to
    /// vehicle id). Input of the own-area notice (PRD FR-28, `domain::own_areas`).
    #[serde(skip)]
    collecting_vehicles: BTreeMap<String, String>,
    #[serde(skip)]
    applied: BTreeSet<String>,
}

/// What an undo did: the undoing operation and how many pieces it reverted or skipped
/// because they changed since (PRD FR-34).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoInfo {
    /// Id of the undo operation.
    pub by: String,
    pub reverted: usize,
    pub skipped: usize,
}

/// What a redo did: the redoing operation and how many pieces it restored or skipped because
/// they were changed since the undo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedoInfo {
    /// Id of the redo operation.
    pub by: String,
    pub restored: usize,
    pub skipped: usize,
}

/// JSON objects need text keys: `"way:index"`.
fn serialize_pieces<S: serde::Serializer>(
    pieces: &BTreeMap<PieceRef, HalfStatuses>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(Some(pieces.len()))?;
    for (piece, statuses) in pieces {
        map.serialize_entry(&format!("{}:{}", piece.way, piece.index), statuses)?;
    }
    map.end()
}

impl State {
    /// Derives the state from a log, in order. Entries that are rejected or repeated change nothing.
    #[must_use]
    pub fn from_log(log: &[LogEntry]) -> Self {
        let mut state = Self::default();
        for entry in log {
            state.apply_entry(entry);
        }
        state
    }

    /// Applies a logged entry and remembers its position.
    pub fn apply_entry(&mut self, entry: &LogEntry) -> Outcome {
        let outcome = self.apply(&entry.operation);
        self.last_seq = self.last_seq.max(entry.seq);
        outcome
    }

    /// Applies one operation (see the module documentation).
    pub fn apply(&mut self, operation: &Operation) -> Outcome {
        if operation.id.is_empty() || operation.id.chars().count() > OPERATION_ID_MAX_CHARS {
            return Outcome::Rejected(Rejection::InvalidId);
        }
        if self.applied.contains(&operation.id) {
            return Outcome::Duplicate;
        }
        let result = match &operation.kind {
            OperationKind::CreateVehicle { team_name, icon } => {
                self.create_vehicle(&operation.id, operation.author, team_name, *icon)
            }
            OperationKind::JoinVehicle { vehicle_id } => {
                self.join_vehicle(operation.author, vehicle_id)
            }
            OperationKind::LeaveVehicle => {
                self.leave(operation.author);
                Ok(())
            }
            OperationKind::ClaimArea { area_id } => self.claim_area(operation.author, *area_id),
            OperationKind::MarkCollected { pieces } | OperationKind::MarkArea { pieces, .. } => {
                let max = if matches!(operation.kind, OperationKind::MarkArea { .. }) {
                    MAX_MARK_AREA_PIECES
                } else {
                    MAX_MARK_PIECES
                };
                self.mark_pieces(
                    &operation.id,
                    pieces,
                    max,
                    PieceStatus::Open,
                    PieceStatus::Collected,
                )
                .inspect(|()| {
                    self.authors.insert(operation.id.clone(), operation.author);
                    if let Some(vehicle) = self.vehicle_of(operation.author) {
                        let vehicle = vehicle.id.clone();
                        self.collecting_vehicles
                            .insert(operation.id.clone(), vehicle);
                    }
                })
            }
            OperationKind::MarkControlled { pieces } => self
                .mark_pieces(
                    &operation.id,
                    pieces,
                    MAX_MARK_PIECES,
                    PieceStatus::Collected,
                    PieceStatus::Controlled,
                )
                .inspect(|()| {
                    self.authors.insert(operation.id.clone(), operation.author);
                }),
            OperationKind::Undo { target } => self.undo(&operation.id, operation.author, target),
            OperationKind::Redo { target } => self.redo(&operation.id, operation.author, target),
        };
        match result {
            Ok(()) => {
                self.applied.insert(operation.id.clone());
                Outcome::Applied
            }
            Err(rejection) => Outcome::Rejected(rejection),
        }
    }

    /// The vehicle this participant is in, if any.
    #[must_use]
    pub fn vehicle_of(&self, participant: i64) -> Option<&Vehicle> {
        self.vehicles
            .iter()
            .find(|v| v.members.contains(&participant))
    }

    /// Icons no vehicle has yet.
    #[must_use]
    pub fn free_icons(&self) -> Vec<VehicleIcon> {
        VehicleIcon::ALL
            .into_iter()
            .filter(|i| self.vehicles.iter().all(|v| v.icon != *i))
            .collect()
    }

    fn create_vehicle(
        &mut self,
        id: &str,
        author: i64,
        team_name: &str,
        icon: VehicleIcon,
    ) -> Result<(), Rejection> {
        let team_name = team_name.trim();
        if team_name.is_empty() || team_name.chars().count() > TEAM_NAME_MAX_CHARS {
            return Err(Rejection::InvalidTeamName);
        }
        if self.vehicles.len() >= MAX_VEHICLES {
            return Err(Rejection::TooManyVehicles);
        }
        if self.vehicles.iter().any(|v| v.icon == icon) {
            return Err(Rejection::IconTaken);
        }
        self.leave(author);
        self.vehicles.push(Vehicle {
            id: id.to_owned(),
            team_name: team_name.to_owned(),
            icon,
            members: vec![author],
        });
        Ok(())
    }

    fn join_vehicle(&mut self, author: i64, vehicle_id: &str) -> Result<(), Rejection> {
        if !self.vehicles.iter().any(|v| v.id == vehicle_id) {
            return Err(Rejection::UnknownVehicle);
        }
        if self.vehicle_of(author).is_some_and(|v| v.id == vehicle_id) {
            return Ok(());
        }
        self.leave(author);
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id) {
            v.members.push(author);
        }
        Ok(())
    }

    fn claim_area(&mut self, author: i64, area_id: i64) -> Result<(), Rejection> {
        let vehicle = self
            .vehicle_of(author)
            .ok_or(Rejection::NoVehicle)?
            .id
            .clone();
        self.claims.insert(vehicle, area_id);
        Ok(())
    }

    /// Moves the targeted halves that are in state `from` to `to`; the others stay as they are.
    fn mark_pieces(
        &mut self,
        id: &str,
        targets: &[PieceTarget],
        max: usize,
        from: PieceStatus,
        to: PieceStatus,
    ) -> Result<(), Rejection> {
        if targets.is_empty() {
            return Err(Rejection::NoPieces);
        }
        if targets.len() > max {
            return Err(Rejection::TooManyPieces);
        }
        let mut changes = Vec::new();
        for target in targets {
            let sides = target
                .side
                .map_or(vec![Side::Left, Side::Right], |side| vec![side]);
            let mut statuses = self
                .pieces
                .get(&target.piece())
                .copied()
                .unwrap_or(HalfStatuses::OPEN);
            let changed: Vec<Side> = sides
                .into_iter()
                .filter(|side| *statuses.side(*side) == from)
                .collect();
            for side in &changed {
                *statuses.side(*side) = to;
            }
            if changed.is_empty() {
                continue;
            }
            self.pieces.insert(target.piece(), statuses);
            // Both halves of a whole piece change in the same way: one change.
            let side = if changed.len() == 2 {
                None
            } else {
                changed.first().copied()
            };
            changes.push(StatusChange {
                way: target.way,
                index: target.index,
                side,
                before: from,
                after: to,
            });
        }
        self.changes.insert(id.to_owned(), changes);
        Ok(())
    }

    /// What the operation with this id changed (empty if it changed nothing or is unknown).
    #[must_use]
    pub fn changes_of(&self, operation_id: &str) -> &[StatusChange] {
        self.changes.get(operation_id).map_or(&[], Vec::as_slice)
    }

    /// Reverts the pieces of one of the author's own actions that are still in the state it
    /// created (PRD FR-34); the rest is skipped. The reverted pieces are recorded as the
    /// changes of the undo operation, like any other action.
    fn undo(&mut self, id: &str, author: i64, target: &str) -> Result<(), Rejection> {
        let original = match self
            .effective
            .get(target)
            .or_else(|| self.changes.get(target))
        {
            Some(changes) if !changes.is_empty() && self.authors.contains_key(target) => {
                changes.clone()
            }
            _ => return Err(Rejection::UnknownAction),
        };
        if self.authors.get(target) != Some(&author) {
            return Err(Rejection::NotYourAction);
        }
        if self.undone.contains_key(target) {
            return Err(Rejection::AlreadyUndone);
        }
        let mut changes = Vec::new();
        let mut skipped = 0;
        for change in &original {
            let sides = change
                .side
                .map_or(vec![Side::Left, Side::Right], |side| vec![side]);
            let mut statuses = self
                .pieces
                .get(&PieceRef {
                    way: change.way,
                    index: change.index,
                })
                .copied()
                .unwrap_or(HalfStatuses::OPEN);
            let reverted: Vec<Side> = sides
                .iter()
                .copied()
                .filter(|side| *statuses.side(*side) == change.after)
                .collect();
            if reverted.len() < sides.len() {
                skipped += 1;
            }
            for side in &reverted {
                *statuses.side(*side) = change.before;
            }
            if reverted.is_empty() {
                continue;
            }
            let piece = PieceRef {
                way: change.way,
                index: change.index,
            };
            if statuses == HalfStatuses::OPEN {
                self.pieces.remove(&piece);
            } else {
                self.pieces.insert(piece, statuses);
            }
            changes.push(StatusChange {
                way: change.way,
                index: change.index,
                side: if reverted.len() == 2 {
                    None
                } else {
                    reverted.first().copied()
                },
                before: change.after,
                after: change.before,
            });
        }
        self.undone.insert(
            target.to_owned(),
            UndoInfo {
                by: id.to_owned(),
                reverted: original.len() - skipped,
                skipped,
            },
        );
        self.changes.insert(id.to_owned(), changes);
        Ok(())
    }

    /// Restores what the undo of the author's own action `target` reverted (the undo of the
    /// undo). Only halves still in the status the undo left them in change; a piece with any
    /// other half is skipped and counted. Nothing restored at all is rejected. The restored
    /// pieces become the action's effect again, so it can be undone again.
    fn redo(&mut self, id: &str, author: i64, target: &str) -> Result<(), Rejection> {
        if !self.authors.contains_key(target) {
            return Err(Rejection::UnknownAction);
        }
        if self.authors.get(target) != Some(&author) {
            return Err(Rejection::NotYourAction);
        }
        let Some(undo_changes) = self
            .undone
            .get(target)
            .map(|info| self.changes_of(&info.by).to_vec())
        else {
            return Err(Rejection::NotUndone);
        };
        let mut changes = Vec::new();
        let mut skipped = 0;
        let mut after = self.pieces.clone();
        for change in &undo_changes {
            let sides = change
                .side
                .map_or(vec![Side::Left, Side::Right], |side| vec![side]);
            let piece = PieceRef {
                way: change.way,
                index: change.index,
            };
            let mut statuses = after.get(&piece).copied().unwrap_or(HalfStatuses::OPEN);
            // The undo's `after` is the status it left; `before` is what the action had made.
            let restore: Vec<Side> = sides
                .iter()
                .copied()
                .filter(|side| *statuses.side(*side) == change.after)
                .collect();
            if restore.len() < sides.len() {
                skipped += 1;
            }
            if restore.is_empty() {
                continue;
            }
            for side in &restore {
                *statuses.side(*side) = change.before;
            }
            after.insert(piece, statuses);
            changes.push(StatusChange {
                way: change.way,
                index: change.index,
                side: if restore.len() == 2 {
                    None
                } else {
                    restore.first().copied()
                },
                before: change.after,
                after: change.before,
            });
        }
        if changes.is_empty() {
            return Err(Rejection::NothingToRedo);
        }
        self.pieces = after;
        self.undone.remove(target);
        self.redone.insert(
            target.to_owned(),
            RedoInfo {
                by: id.to_owned(),
                restored: undo_changes.len() - skipped,
                skipped,
            },
        );
        self.effective.insert(target.to_owned(), changes.clone());
        self.changes.insert(id.to_owned(), changes);
        Ok(())
    }

    /// The Collect markings (taps, GPS runs in Collect mode, Mark Area) that changed something
    /// and were not undone, as `(vehicle id, operation id)`: the vehicle is the one the author
    /// was in at that time.
    pub(crate) fn collecting_operations(&self) -> impl Iterator<Item = (&str, &str)> {
        self.collecting_vehicles
            .iter()
            .filter(|(op, _)| !self.undone.contains_key(*op) && !self.changes_of(op).is_empty())
            .map(|(op, vehicle)| (vehicle.as_str(), op.as_str()))
    }

    /// The author of an action with changes (empty if unknown).
    #[must_use]
    pub fn author_of(&self, operation_id: &str) -> Option<i64> {
        self.authors.get(operation_id).copied()
    }

    fn leave(&mut self, author: i64) {
        for v in &mut self.vehicles {
            v.members.retain(|m| *m != author);
        }
    }
}

/// For the browser: derives the state from a JSON log (`[LogEntry]`) and returns it as JSON.
///
/// # Errors
/// If the log is not valid JSON of the expected shape.
pub fn state_from_json(log_json: &str) -> Result<String, serde_json::Error> {
    let log: Vec<LogEntry> = serde_json::from_str(log_json)?;
    serde_json::to_string(&State::from_log(&log))
}

/// How many halves of the targeted pieces a marking would change: a Collect marking changes the
/// Open halves, a Control marking the Collected ones (`controlling`). `pieces_json` is the
/// `pieces` map of the state (`"way:index"` to both halves). 0 means the marking would change
/// nothing, so the page says so instead of reporting a marking that did not happen.
///
/// # Errors
/// If a JSON input is not of the expected shape.
pub fn halves_to_change_json(
    pieces_json: &str,
    targets_json: &str,
    controlling: bool,
) -> Result<usize, serde_json::Error> {
    let known: BTreeMap<String, HalfStatuses> = serde_json::from_str(pieces_json)?;
    let targets: Vec<PieceTarget> = serde_json::from_str(targets_json)?;
    let from = if controlling {
        PieceStatus::Collected
    } else {
        PieceStatus::Open
    };
    Ok(targets
        .iter()
        .map(|t| {
            let statuses = known
                .get(&format!("{}:{}", t.way, t.index))
                .copied()
                .unwrap_or(HalfStatuses::OPEN);
            match t.side {
                Some(Side::Left) => usize::from(statuses.left == from),
                Some(Side::Right) => usize::from(statuses.right == from),
                None => usize::from(statuses.left == from) + usize::from(statuses.right == from),
            }
        })
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_marking_of_collected_pieces_would_change_nothing() {
        let known = r#"{"1:0":{"left":"collected","right":"collected"},"1:1":{"left":"collected","right":"open"}}"#;
        let n = |targets: &str, controlling| {
            halves_to_change_json(known, targets, controlling).unwrap()
        };
        // Collect: an untouched piece (2 halves) and the open half of 1:1 change; 1:0 does not.
        assert_eq!(n(r#"[{"way":1,"index":0}]"#, false), 0);
        assert_eq!(
            n(
                r#"[{"way":1,"index":0},{"way":1,"index":1},{"way":9,"index":0}]"#,
                false
            ),
            3
        );
        assert_eq!(n(r#"[{"way":1,"index":1,"side":"left"}]"#, false), 0);
        // Control: only collected halves change.
        assert_eq!(n(r#"[{"way":1,"index":0},{"way":9,"index":0}]"#, true), 2);
        assert_eq!(n(r#"[{"way":9,"index":0}]"#, true), 0);
    }

    fn op(id: &str, author: i64, kind: OperationKind) -> Operation {
        Operation {
            id: id.to_owned(),
            author,
            kind,
        }
    }

    fn create(id: &str, author: i64, name: &str, icon: VehicleIcon) -> Operation {
        op(
            id,
            author,
            OperationKind::CreateVehicle {
                team_name: name.to_owned(),
                icon,
            },
        )
    }

    fn join(id: &str, author: i64, vehicle: &str) -> Operation {
        op(
            id,
            author,
            OperationKind::JoinVehicle {
                vehicle_id: vehicle.to_owned(),
            },
        )
    }

    #[test]
    fn creating_a_vehicle_puts_the_author_in_it() {
        let mut s = State::default();
        assert_eq!(
            s.apply(&create("a", 1, " Rote Raben ", VehicleIcon::Duck)),
            Outcome::Applied
        );
        assert_eq!(s.vehicles[0].team_name, "Rote Raben");
        assert_eq!(s.vehicle_of(1).unwrap().id, "a");
        assert_eq!(s.vehicle_of(2), None);
    }

    #[test]
    fn applying_an_operation_twice_equals_once() {
        let mut once = State::default();
        once.apply(&create("a", 1, "Raben", VehicleIcon::Duck));
        let mut twice = once.clone();
        assert_eq!(
            twice.apply(&create("a", 1, "Raben", VehicleIcon::Duck)),
            Outcome::Duplicate
        );
        assert_eq!(once, twice);
    }

    #[test]
    fn icons_are_unique_and_at_most_eight_vehicles() {
        let mut s = State::default();
        s.apply(&create("a", 1, "A", VehicleIcon::Duck));
        assert_eq!(
            s.apply(&create("b", 2, "B", VehicleIcon::Duck)),
            Outcome::Rejected(Rejection::IconTaken)
        );
        for (i, icon) in VehicleIcon::ALL.into_iter().enumerate().skip(1) {
            let id = format!("v{i}");
            assert_eq!(
                s.apply(&create(&id, 10 + i as i64, "T", icon)),
                Outcome::Applied
            );
        }
        assert_eq!(s.vehicles.len(), 8);
        assert!(s.free_icons().is_empty());
        assert_eq!(
            s.apply(&create("x", 99, "Neun", VehicleIcon::Duck)),
            Outcome::Rejected(Rejection::TooManyVehicles)
        );
    }

    #[test]
    fn rejects_bad_names_ids_and_unknown_vehicles() {
        let mut s = State::default();
        assert_eq!(
            s.apply(&create("a", 1, "  ", VehicleIcon::Pig)),
            Outcome::Rejected(Rejection::InvalidTeamName)
        );
        assert_eq!(
            s.apply(&create("", 1, "A", VehicleIcon::Pig)),
            Outcome::Rejected(Rejection::InvalidId)
        );
        assert_eq!(
            s.apply(&join("j", 1, "nope")),
            Outcome::Rejected(Rejection::UnknownVehicle)
        );
        assert!(s.vehicles.is_empty());
    }

    #[test]
    fn joining_moves_the_participant_and_leaving_returns_to_the_collection_point() {
        let mut s = State::default();
        s.apply(&create("a", 1, "A", VehicleIcon::Duck));
        s.apply(&create("b", 2, "B", VehicleIcon::Frog));
        s.apply(&join("j1", 3, "a"));
        s.apply(&join("j2", 3, "b"));
        assert_eq!(s.vehicles[0].members, [1]);
        assert_eq!(s.vehicles[1].members, [2, 3]);
        s.apply(&op("l", 3, OperationKind::LeaveVehicle));
        assert_eq!(s.vehicle_of(3), None);
    }

    #[test]
    fn the_state_is_rebuilt_from_the_log() {
        let log: Vec<LogEntry> = [
            create("a", 1, "A", VehicleIcon::Duck),
            join("j", 2, "a"),
            create("a", 1, "A", VehicleIcon::Duck),
            create("b", 3, "B", VehicleIcon::Duck),
        ]
        .into_iter()
        .zip(1..)
        .map(|(operation, seq)| LogEntry { seq, operation })
        .collect();
        let state = State::from_log(&log);
        assert_eq!(state.vehicles.len(), 1);
        assert_eq!(state.vehicles[0].members, [1, 2]);
        assert_eq!(state.last_seq, 4);
        let json = state_from_json(&serde_json::to_string(&log).unwrap()).unwrap();
        assert_eq!(json, serde_json::to_string(&state).unwrap());
    }

    fn claim(id: &str, author: i64, area_id: i64) -> Operation {
        op(id, author, OperationKind::ClaimArea { area_id })
    }

    #[test]
    fn a_claim_belongs_to_the_vehicle_and_replaces_the_previous_one() {
        let mut s = State::default();
        s.apply(&create("a", 1, "A", VehicleIcon::Duck));
        s.apply(&create("b", 2, "B", VehicleIcon::Frog));
        assert_eq!(s.apply(&claim("c1", 1, 7)), Outcome::Applied);
        assert_eq!(s.claims["a"], 7);
        s.apply(&claim("c2", 1, 8));
        assert_eq!(s.claims["a"], 8);
        assert_eq!(s.claims.len(), 1);
        // Another vehicle may claim the same area; both are kept.
        assert_eq!(s.apply(&claim("c3", 2, 8)), Outcome::Applied);
        assert_eq!(s.claims.len(), 2);
        // Members of the vehicle share its claim.
        s.apply(&join("j", 3, "a"));
        s.apply(&claim("c4", 3, 9));
        assert_eq!(s.claims["a"], 9);
    }

    #[test]
    fn claiming_needs_a_vehicle_and_repeating_is_harmless() {
        let mut s = State::default();
        assert_eq!(
            s.apply(&claim("c", 1, 7)),
            Outcome::Rejected(Rejection::NoVehicle)
        );
        s.apply(&create("a", 1, "A", VehicleIcon::Duck));
        s.apply(&claim("c", 1, 7));
        assert_eq!(s.apply(&claim("c", 1, 7)), Outcome::Duplicate);
    }

    fn mark_area(
        id: &str,
        author: i64,
        area_id: i64,
        pieces: &[(i64, i64, Option<Side>)],
    ) -> Operation {
        op(
            id,
            author,
            OperationKind::MarkArea {
                area_id,
                pieces: pieces
                    .iter()
                    .map(|&(way, index, side)| PieceTarget { way, index, side })
                    .collect(),
            },
        )
    }

    #[test]
    fn marking_an_area_is_one_undoable_action_with_its_changes() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        let many: Vec<_> = (0..600).map(|i| (10, i, None)).collect();
        assert_eq!(s.apply(&mark_area("a", 2, 4, &many)), Outcome::Applied);
        assert_eq!(s.changes_of("a").len(), 599);
        assert_eq!(status_of(&s, 10, 599).0, PieceStatus::Collected);
        assert_eq!(
            s.apply(&mark_area("e", 2, 4, &[])),
            Outcome::Rejected(Rejection::NoPieces)
        );
        let undo = op("u", 2, OperationKind::Undo { target: "a".into() });
        assert_eq!(s.apply(&undo), Outcome::Applied);
        assert_eq!(status_of(&s, 10, 599).0, PieceStatus::Open);
        // The tap-marked piece stays Collected.
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Collected);
    }

    fn mark(id: &str, author: i64, pieces: &[(i64, i64, Option<Side>)]) -> Operation {
        op(
            id,
            author,
            OperationKind::MarkCollected {
                pieces: pieces
                    .iter()
                    .map(|&(way, index, side)| PieceTarget { way, index, side })
                    .collect(),
            },
        )
    }

    fn status_of(s: &State, way: i64, index: i64) -> (PieceStatus, PieceStatus) {
        s.pieces
            .get(&PieceRef { way, index })
            .map_or((PieceStatus::Open, PieceStatus::Open), |h| {
                (h.left, h.right)
            })
    }

    #[test]
    fn marking_sets_open_pieces_to_collected_and_records_before_and_after() {
        let mut s = State::default();
        assert_eq!(
            s.apply(&mark("m", 1, &[(10, 0, None), (10, 1, None)])),
            Outcome::Applied
        );
        assert_eq!(
            status_of(&s, 10, 1),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!(status_of(&s, 10, 2).0, PieceStatus::Open);
        let change = |index| StatusChange {
            way: 10,
            index,
            side: None,
            before: PieceStatus::Open,
            after: PieceStatus::Collected,
        };
        assert_eq!(s.changes_of("m"), [change(0), change(1)]);
    }

    #[test]
    fn marking_twice_has_the_effect_of_once_and_collected_is_never_lowered() {
        let mut s = State::default();
        s.apply(&mark("m1", 1, &[(10, 0, None)]));
        let once = s.clone();
        assert_eq!(
            s.apply(&mark("m1", 1, &[(10, 0, None)])),
            Outcome::Duplicate
        );
        assert_eq!(s, once);
        // The same piece again under another id (another participant, concurrently): no change.
        assert_eq!(
            s.apply(&mark("m2", 2, &[(10, 0, None), (10, 1, None)])),
            Outcome::Applied
        );
        assert_eq!(s.changes_of("m2").len(), 1);
        assert_eq!(s.changes_of("m2")[0].index, 1);
        // A controlled piece stays controlled.
        s.pieces.insert(
            PieceRef { way: 10, index: 5 },
            HalfStatuses {
                left: PieceStatus::Controlled,
                right: PieceStatus::Controlled,
            },
        );
        s.apply(&mark("m3", 1, &[(10, 5, None)]));
        assert_eq!(status_of(&s, 10, 5).0, PieceStatus::Controlled);
        assert!(s.changes_of("m3").is_empty());
    }

    #[test]
    fn halves_are_marked_one_side_at_a_time() {
        let mut s = State::default();
        s.apply(&mark("m1", 1, &[(10, 0, Some(Side::Left))]));
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Collected, PieceStatus::Open)
        );
        assert_eq!(s.changes_of("m1")[0].side, Some(Side::Left));
        // Marking the whole piece afterwards only changes what is still open.
        s.apply(&mark("m2", 2, &[(10, 0, None)]));
        assert_eq!(s.changes_of("m2")[0].side, Some(Side::Right));
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
    }

    #[test]
    fn marking_needs_pieces_but_not_too_many() {
        let mut s = State::default();
        assert_eq!(
            s.apply(&mark("m", 1, &[])),
            Outcome::Rejected(Rejection::NoPieces)
        );
        let many: Vec<_> = (0..=MAX_MARK_PIECES as i64).map(|i| (1, i, None)).collect();
        assert_eq!(
            s.apply(&mark("m", 1, &many)),
            Outcome::Rejected(Rejection::TooManyPieces)
        );
        assert!(s.pieces.is_empty());
    }

    #[test]
    fn marks_survive_a_rebuild_from_the_log_and_have_a_json_shape() {
        let log: Vec<LogEntry> = [mark("m", 1, &[(10, 0, None), (11, 2, Some(Side::Right))])]
            .into_iter()
            .zip(1..)
            .map(|(operation, seq)| LogEntry { seq, operation })
            .collect();
        let json = state_from_json(&serde_json::to_string(&log).unwrap()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["pieces"]["10:0"]["left"], "collected");
        assert_eq!(value["pieces"]["11:2"]["left"], "open");
        assert_eq!(value["pieces"]["11:2"]["right"], "collected");
        let op = r#"{"id":"x","type":"mark_collected","pieces":[{"way":1,"index":2},{"way":1,"index":3,"side":"left"}]}"#;
        let parsed: NewOperation = serde_json::from_str(op).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), op);
    }

    #[test]
    fn operations_have_a_flat_json_shape() {
        let json = r#"{"id":"x","type":"create_vehicle","team_name":"A","icon":"owl"}"#;
        let op: NewOperation = serde_json::from_str(json).unwrap();
        assert_eq!(
            op.kind,
            OperationKind::CreateVehicle {
                team_name: "A".into(),
                icon: VehicleIcon::Owl
            }
        );
        assert_eq!(serde_json::to_string(&op).unwrap(), json);
    }

    fn undo(id: &str, author: i64, target: &str) -> Operation {
        op(
            id,
            author,
            OperationKind::Undo {
                target: target.to_owned(),
            },
        )
    }

    fn controlled(s: &mut State, way: i64, index: i64) {
        s.pieces.insert(
            PieceRef { way, index },
            HalfStatuses {
                left: PieceStatus::Controlled,
                right: PieceStatus::Controlled,
            },
        );
    }

    #[test]
    fn undo_reopens_the_pieces_an_action_collected() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None), (10, 1, None)]));
        assert_eq!(s.apply(&undo("u", 1, "m")), Outcome::Applied);
        assert!(s.pieces.is_empty());
        assert_eq!(
            s.undone["m"],
            UndoInfo {
                by: "u".into(),
                reverted: 2,
                skipped: 0
            }
        );
        // The undo is itself recorded like an action.
        assert_eq!(s.changes_of("u").len(), 2);
        assert_eq!(s.changes_of("u")[0].after, PieceStatus::Open);
    }

    #[test]
    fn undo_skips_pieces_that_were_controlled_meanwhile_and_counts_them() {
        let mut s = State::default();
        s.apply(&mark(
            "m",
            1,
            &[(10, 0, None), (10, 1, None), (10, 2, None)],
        ));
        controlled(&mut s, 10, 1);
        assert_eq!(s.apply(&undo("u", 1, "m")), Outcome::Applied);
        assert_eq!(status_of(&s, 10, 1).0, PieceStatus::Controlled);
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Open);
        assert_eq!(status_of(&s, 10, 2).0, PieceStatus::Open);
        assert_eq!((s.undone["m"].reverted, s.undone["m"].skipped), (2, 1));
        assert_eq!(s.changes_of("u").len(), 2);
    }

    #[test]
    fn undo_of_a_half_touches_only_that_half_and_a_changed_half_is_skipped() {
        let mut s = State::default();
        s.apply(&mark("m1", 1, &[(10, 0, Some(Side::Left))]));
        s.apply(&mark("m2", 2, &[(10, 0, None)]));
        // m2 only collected the right half; undoing m1 leaves it alone.
        s.apply(&undo("u", 1, "m1"));
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Open, PieceStatus::Collected)
        );
        assert_eq!(s.changes_of("u")[0].side, Some(Side::Left));
        // A whole-piece action with one half changed meanwhile counts as skipped.
        let mut t = State::default();
        t.apply(&mark("m", 1, &[(10, 0, None)]));
        t.pieces.insert(
            PieceRef { way: 10, index: 0 },
            HalfStatuses {
                left: PieceStatus::Collected,
                right: PieceStatus::Controlled,
            },
        );
        t.apply(&undo("u", 1, "m"));
        assert_eq!(
            status_of(&t, 10, 0),
            (PieceStatus::Open, PieceStatus::Controlled)
        );
        assert_eq!((t.undone["m"].reverted, t.undone["m"].skipped), (0, 1));
    }

    fn redo(id: &str, author: i64, target: &str) -> Operation {
        op(
            id,
            author,
            OperationKind::Redo {
                target: target.to_owned(),
            },
        )
    }

    #[test]
    fn redo_restores_exactly_what_the_undo_reverted_and_can_be_undone_again() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None), (10, 1, None)]));
        s.apply(&undo("u", 1, "m"));
        assert!(s.pieces.is_empty());
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Applied);
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!(
            status_of(&s, 10, 1),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        // The action is normal again: no longer undone, and the redo is recorded like an action.
        assert!(!s.undone.contains_key("m"));
        assert_eq!(
            s.redone["m"],
            RedoInfo {
                by: "r".into(),
                restored: 2,
                skipped: 0
            }
        );
        assert_eq!(s.changes_of("r").len(), 2);
        // Undo, redo, undo: every round trip works.
        assert_eq!(s.apply(&undo("u2", 1, "m")), Outcome::Applied);
        assert!(s.pieces.is_empty());
        assert_eq!(s.apply(&redo("r2", 1, "m")), Outcome::Applied);
        assert_eq!(s.redone["m"].by, "r2");
        assert_eq!(s.apply(&undo("u3", 1, "m")), Outcome::Applied);
        assert!(s.pieces.is_empty());
    }

    #[test]
    fn redo_skips_pieces_somebody_else_changed_meanwhile_and_counts_them() {
        let mut s = State::default();
        s.apply(&mark(
            "m",
            1,
            &[(10, 0, None), (10, 1, None), (10, 2, None)],
        ));
        s.apply(&undo("u", 1, "m"));
        // Ben collects piece 1 himself while Anna's action is undone.
        s.apply(&mark("b", 2, &[(10, 1, None)]));
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Applied);
        assert_eq!((s.redone["m"].restored, s.redone["m"].skipped), (2, 1));
        assert_eq!(s.changes_of("r").len(), 2);
        // Undoing it again takes back only what the redo restored, never Ben's piece.
        s.apply(&undo("u2", 1, "m"));
        assert_eq!(status_of(&s, 10, 0), (PieceStatus::Open, PieceStatus::Open));
        assert_eq!(status_of(&s, 10, 2), (PieceStatus::Open, PieceStatus::Open));
        assert_eq!(
            status_of(&s, 10, 1),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!((s.undone["m"].reverted, s.undone["m"].skipped), (2, 0));
    }

    #[test]
    fn redo_does_not_restore_pieces_the_undo_had_skipped() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None), (10, 1, None)]));
        controlled(&mut s, 10, 1);
        s.apply(&undo("u", 1, "m")); // piece 1 was Controlled: skipped
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Applied);
        assert_eq!((s.redone["m"].restored, s.redone["m"].skipped), (1, 0));
        assert_eq!(
            status_of(&s, 10, 1),
            (PieceStatus::Controlled, PieceStatus::Controlled)
        );
    }

    #[test]
    fn redo_of_a_half_touches_only_that_half() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, Some(Side::Left))]));
        s.apply(&undo("u", 1, "m"));
        s.apply(&mark("b", 2, &[(10, 0, Some(Side::Right))]));
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Applied);
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!(s.changes_of("r")[0].side, Some(Side::Left));
    }

    #[test]
    fn redo_of_a_control_run_and_of_a_mark_area_works_like_marking() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        s.apply(&op(
            "c",
            2,
            OperationKind::MarkControlled {
                pieces: vec![PieceTarget {
                    way: 10,
                    index: 0,
                    side: None,
                }],
            },
        ));
        s.apply(&undo("u", 2, "c"));
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!(s.apply(&redo("r", 2, "c")), Outcome::Applied);
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Controlled, PieceStatus::Controlled)
        );
        let mut a = State::default();
        a.apply(&op(
            "a",
            1,
            OperationKind::MarkArea {
                area_id: 3,
                pieces: vec![
                    PieceTarget {
                        way: 10,
                        index: 0,
                        side: None,
                    },
                    PieceTarget {
                        way: 11,
                        index: 0,
                        side: None,
                    },
                ],
            },
        ));
        a.apply(&undo("u", 1, "a"));
        assert_eq!(a.apply(&redo("r", 1, "a")), Outcome::Applied);
        assert_eq!(a.redone["a"].restored, 2);
    }

    #[test]
    fn redo_rules_own_undone_restoring_something_and_idempotent() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        assert_eq!(
            s.apply(&redo("r", 1, "m")),
            Outcome::Rejected(Rejection::NotUndone)
        );
        assert_eq!(
            s.apply(&redo("r", 1, "nope")),
            Outcome::Rejected(Rejection::UnknownAction)
        );
        s.apply(&undo("u", 1, "m"));
        assert_eq!(
            s.apply(&redo("r", 2, "m")),
            Outcome::Rejected(Rejection::NotYourAction)
        );
        assert_eq!(
            s.apply(&redo("r", 1, "u")),
            Outcome::Rejected(Rejection::UnknownAction)
        );
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Applied);
        let once = s.clone();
        assert_eq!(s.apply(&redo("r", 1, "m")), Outcome::Duplicate);
        assert_eq!(s, once);
        assert_eq!(
            s.apply(&redo("r2", 1, "m")),
            Outcome::Rejected(Rejection::NotUndone)
        );
        // Everything was changed by somebody else: nothing to restore.
        let mut t = State::default();
        t.apply(&mark("m", 1, &[(10, 0, None)]));
        t.apply(&undo("u", 1, "m"));
        t.apply(&mark("b", 2, &[(10, 0, None)]));
        assert_eq!(
            t.apply(&redo("r", 1, "m")),
            Outcome::Rejected(Rejection::NothingToRedo)
        );
        assert!(t.undone.contains_key("m"));
    }

    #[test]
    fn a_redone_marking_counts_for_the_own_area_again_and_replays_the_same_from_the_log() {
        let log: Vec<LogEntry> = [
            mark("m", 1, &[(10, 0, None), (10, 1, None)]),
            undo("u", 1, "m"),
            redo("r", 1, "m"),
            undo("u2", 1, "m"),
            redo("r2", 1, "m"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, operation)| LogEntry {
            seq: i as u64 + 1,
            operation,
        })
        .collect();
        let s = State::from_log(&log);
        assert_eq!(
            status_of(&s, 10, 1),
            (PieceStatus::Collected, PieceStatus::Collected)
        );
        assert_eq!(s.collecting_operations().count(), 0); // no vehicle: nothing to count
        assert!(s.undone.is_empty());
        let json = serde_json::to_string(&OperationKind::Redo { target: "m".into() }).unwrap();
        assert_eq!(json, r#"{"type":"redo","target":"m"}"#);
    }

    #[test]
    fn undo_rules_own_known_once_and_idempotent() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        s.apply(&mark("none", 1, &[(10, 0, None)])); // changes nothing
        assert_eq!(
            s.apply(&undo("u", 2, "m")),
            Outcome::Rejected(Rejection::NotYourAction)
        );
        assert_eq!(
            s.apply(&undo("u", 1, "nope")),
            Outcome::Rejected(Rejection::UnknownAction)
        );
        assert_eq!(
            s.apply(&undo("u", 1, "none")),
            Outcome::Rejected(Rejection::UnknownAction)
        );
        assert_eq!(s.apply(&undo("u", 1, "m")), Outcome::Applied);
        let once = s.clone();
        assert_eq!(s.apply(&undo("u", 1, "m")), Outcome::Duplicate);
        assert_eq!(s, once);
        assert_eq!(
            s.apply(&undo("u2", 1, "m")),
            Outcome::Rejected(Rejection::AlreadyUndone)
        );
        assert_eq!(
            s.apply(&undo("u3", 1, "u")),
            Outcome::Rejected(Rejection::UnknownAction)
        );
    }

    #[test]
    fn an_undone_piece_can_be_collected_again() {
        let mut s = State::default();
        s.apply(&mark("m1", 1, &[(10, 0, None)]));
        s.apply(&undo("u", 1, "m1"));
        s.apply(&mark("m2", 2, &[(10, 0, None)]));
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Collected);
        // m1 stays undone; m2 can be undone by its author.
        assert_eq!(s.apply(&undo("u2", 2, "m2")), Outcome::Applied);
        assert!(s.pieces.is_empty());
    }

    fn control(id: &str, author: i64, pieces: &[(i64, i64, Option<Side>)]) -> Operation {
        let OperationKind::MarkCollected { pieces } = mark(id, author, pieces).kind else {
            unreachable!()
        };
        op(id, author, OperationKind::MarkControlled { pieces })
    }

    #[test]
    fn control_changes_only_collected_pieces() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        // Piece 1 is Open and stays Open; piece 0 is Collected and becomes Controlled.
        assert_eq!(
            s.apply(&control("c", 2, &[(10, 0, None), (10, 1, None)])),
            Outcome::Applied
        );
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Controlled);
        assert_eq!(status_of(&s, 10, 1).0, PieceStatus::Open);
        assert_eq!(s.changes_of("c").len(), 1);
        // Collecting does not touch a Controlled piece, and control is idempotent.
        s.apply(&mark("m2", 1, &[(10, 0, None)]));
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Controlled);
        s.apply(&control("c2", 2, &[(10, 0, None)]));
        assert!(s.changes_of("c2").is_empty());
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Controlled);
        let once = s.clone();
        assert_eq!(
            s.apply(&control("c", 2, &[(10, 0, None)])),
            Outcome::Duplicate
        );
        assert_eq!(s, once);
    }

    #[test]
    fn control_of_a_half_changes_only_that_half() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None)]));
        s.apply(&control("c", 2, &[(10, 0, Some(Side::Left))]));
        assert_eq!(
            status_of(&s, 10, 0),
            (PieceStatus::Controlled, PieceStatus::Collected)
        );
    }

    #[test]
    fn undo_of_a_control_run_restores_collected_and_skips_changed_pieces() {
        let mut s = State::default();
        s.apply(&mark("m", 1, &[(10, 0, None), (10, 1, None)]));
        s.apply(&control("c", 2, &[(10, 0, None), (10, 1, None)]));
        // Only the author can undo it; the other author cannot.
        assert_eq!(
            s.apply(&undo("u0", 1, "c")),
            Outcome::Rejected(Rejection::NotYourAction)
        );
        assert_eq!(s.apply(&undo("u", 2, "c")), Outcome::Applied);
        assert_eq!(status_of(&s, 10, 0).0, PieceStatus::Collected);
        assert_eq!(status_of(&s, 10, 1).0, PieceStatus::Collected);
        // The undo of the collecting then reopens them.
        assert_eq!(s.apply(&undo("u2", 1, "m")), Outcome::Applied);
        assert!(s.pieces.is_empty());
    }
}
