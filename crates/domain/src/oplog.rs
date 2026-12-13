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

/// At most this many vehicles per collection (PRD FR-12).
pub const MAX_VEHICLES: usize = 8;
/// Longest team name, in characters.
pub const TEAM_NAME_MAX_CHARS: usize = 40;
/// Longest operation id, in characters.
pub const OPERATION_ID_MAX_CHARS: usize = 64;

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
    #[serde(skip)]
    applied: BTreeSet<String>,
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
