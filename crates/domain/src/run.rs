//! A run and what it marks (PRD FR-21, FR-23, FR-26): the positions between Start
//! and Stop are interpreted ([`crate::interpretation`]) and the driven pieces become
//! the targets of a marking operation (`OperationKind::MarkCollected`).
//!
//! Pure and without I/O. The interpretation of one run lives with the device that
//! reports the positions (the browser, through WASM); its result is operations in the
//! operation log, so everyone gets it live and sending one twice has the effect of
//! once (`docs/collections.md`, "Live GPS marking"). A [`Run`] reports every piece
//! at most once, so a run produces few, small operations.
//!
//! A run is in [`RunMode::Collect`] or [`RunMode::Control`] (FR-22). Both report the
//! pieces driven; the mode only decides the operation they go into
//! ([`RunMode::operation`]), and the operation decides which pieces change: Collect moves
//! Open to Collected, Control moves Collected to Controlled and leaves Open alone.

use std::collections::HashSet;

use crate::interpretation::{PieceNetwork, TrackInterpreter};
use crate::oplog::{OperationKind, PieceTarget};
use crate::position::Fix;
use crate::{Coord, PieceAssignment, Side};

/// What a run does to the pieces it drives (glossary: Collect mode, Control mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunMode {
    /// Driven Open pieces become Collected.
    #[default]
    Collect,
    /// Driven Collected pieces become Controlled; Open pieces stay Open.
    Control,
}

impl RunMode {
    /// The mode named as in the JSON of the page (`"collect"`, `"control"`).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "collect" => Some(Self::Collect),
            "control" => Some(Self::Control),
            _ => None,
        }
    }

    /// The operation that marks `pieces` driven in this mode.
    #[must_use]
    pub fn operation(self, pieces: Vec<PieceTarget>) -> OperationKind {
        match self {
            Self::Collect => OperationKind::MarkCollected { pieces },
            Self::Control => OperationKind::MarkControlled { pieces },
        }
    }
}

/// A piece of the collection as a run needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct RunPiece {
    pub way: i64,
    pub index: i64,
    pub geometry: Vec<Coord>,
    pub assignment: PieceAssignment,
}

/// What marking `piece` means for a vehicle that claimed `claim` (FR-23): on a border piece
/// the half belonging to the claimed area, both halves if the vehicle has no claim, claims a
/// third area or the claimed area owns both halves. Other pieces are marked as a whole.
#[must_use]
pub fn target_for(piece: &RunPiece, claim: Option<i64>) -> PieceTarget {
    let side = match (piece.assignment, claim) {
        (PieceAssignment::Halves { left, right }, Some(area)) => {
            match (left == Some(area), right == Some(area)) {
                (true, false) => Some(Side::Left),
                (false, true) => Some(Side::Right),
                _ => None,
            }
        }
        _ => None,
    };
    PieceTarget {
        way: piece.way,
        index: piece.index,
        side,
    }
}

/// One run of one vehicle. Feed it the positions in order.
pub struct Run {
    mode: RunMode,
    pieces: Vec<RunPiece>,
    network: PieceNetwork,
    interpreter: TrackInterpreter,
    reported: HashSet<usize>,
}

impl Run {
    /// A run just started in `mode` on the pieces of the collection.
    #[must_use]
    pub fn new(mode: RunMode, pieces: Vec<RunPiece>) -> Self {
        let geometries: Vec<Vec<Coord>> = pieces.iter().map(|p| p.geometry.clone()).collect();
        Self {
            mode,
            pieces,
            network: PieceNetwork::new(&geometries),
            interpreter: TrackInterpreter::new(),
            reported: HashSet::new(),
        }
    }

    /// Stop and Start again in `mode`: what was driven before is forgotten.
    pub fn restart(&mut self, mode: RunMode) {
        self.mode = mode;
        self.interpreter = TrackInterpreter::new();
        self.reported.clear();
    }

    /// The mode of this run.
    #[must_use]
    pub fn mode(&self) -> RunMode {
        self.mode
    }

    /// Takes the next position (`time_s` in seconds, any epoch) and returns the pieces that
    /// have just reached the driven share and were not returned before. `claim` is the area
    /// the vehicle claims now (FR-23). Whether a piece is still Open is decided when the
    /// operation is applied: only Open pieces change.
    pub fn push(&mut self, time_s: f64, fix: &Fix, claim: Option<i64>) -> Vec<PieceTarget> {
        self.interpreter.push(&self.network, time_s, fix);
        let mut targets = Vec::new();
        for piece in self.interpreter.driven_pieces(&self.network) {
            if self.reported.insert(piece) {
                targets.push(target_for(&self.pieces[piece], claim));
            }
        }
        targets
    }
}

impl From<crate::tap::WirePiece> for RunPiece {
    fn from(w: crate::tap::WirePiece) -> Self {
        let s = crate::tap::SectionPiece::from(w);
        Self {
            way: s.way,
            index: s.index,
            geometry: s.geometry,
            assignment: s.assignment,
        }
    }
}

/// For the browser: a [`Run`] on a JSON list of pieces (the properties of the collection's
/// pieces plus `geometry`, as for the tap).
///
/// # Errors
/// If the pieces are not valid JSON of the expected shape.
pub fn run_from_json(mode: RunMode, pieces_json: &str) -> Result<Run, serde_json::Error> {
    let wire: Vec<crate::tap::WirePiece> = serde_json::from_str(pieces_json)?;
    Ok(Run::new(
        mode,
        wire.into_iter().map(RunPiece::from).collect(),
    ))
}

/// For the browser: [`Run::push`] with the fix as JSON; returns the targets as JSON.
///
/// # Errors
/// If the fix is not valid JSON of the expected shape.
pub fn push_json(
    run: &mut Run,
    time_s: f64,
    fix_json: &str,
    claim: Option<i64>,
) -> Result<String, serde_json::Error> {
    let fix: Fix = serde_json::from_str(fix_json)?;
    serde_json::to_string(&run.push(time_s, &fix, claim))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divide_street;
    use crate::simulation::offset;

    const BASE: (f64, f64) = (8.0, 47.0);

    fn at(x: f64, y: f64) -> Coord {
        let (lon, lat) = offset(BASE.0, BASE.1, x, y);
        Coord { lon, lat }
    }

    fn fix_at(x: f64, y: f64) -> Fix {
        let c = at(x, y);
        Fix {
            lon: c.lon,
            lat: c.lat,
            accuracy_m: None,
        }
    }

    /// A 100 m street east along y = 0 (way 1, ten pieces), then a parallel one 80 m north (way 2).
    fn pieces(assignment: PieceAssignment) -> Vec<RunPiece> {
        let mut pieces = Vec::new();
        for (way, y) in [(1, 0.0), (2, 80.0)] {
            let line = [at(0.0, y), at(100.0, y)];
            for (index, geometry) in divide_street(&line).into_iter().enumerate() {
                pieces.push(RunPiece {
                    way,
                    index: i64::try_from(index).unwrap_or(0),
                    geometry,
                    assignment,
                });
            }
        }
        pieces
    }

    fn whole() -> PieceAssignment {
        PieceAssignment::Whole(1)
    }

    #[test]
    fn a_control_run_reports_driven_pieces_and_marks_with_its_own_operation() {
        let mut run = Run::new(RunMode::Control, pieces(whole()));
        assert_eq!(run.mode(), RunMode::Control);
        let mut seen = 0;
        for i in 0..=10 {
            seen += run
                .push(f64::from(i), &fix_at(f64::from(i) * 10.0, 0.0), None)
                .len();
        }
        assert_eq!(seen, 10);
        assert_eq!(RunMode::parse("control"), Some(RunMode::Control));
        assert_eq!(RunMode::parse("collect"), Some(RunMode::Collect));
        assert_eq!(RunMode::parse("x"), None);
        assert!(matches!(
            RunMode::Control.operation(vec![]),
            OperationKind::MarkControlled { .. }
        ));
        assert!(matches!(
            RunMode::Collect.operation(vec![]),
            OperationKind::MarkCollected { .. }
        ));
    }

    #[test]
    fn driving_along_a_street_reports_each_piece_once() {
        let mut run = Run::new(RunMode::Collect, pieces(whole()));
        let mut seen = Vec::new();
        for i in 0..=10 {
            let t = f64::from(i);
            for target in run.push(t, &fix_at(f64::from(i) * 10.0, 0.0), None) {
                seen.push((target.way, target.index));
            }
        }
        assert_eq!(seen, (0..10).map(|i| (1, i)).collect::<Vec<_>>());
        // Standing still or driving back reports nothing again.
        assert!(run.push(11.0, &fix_at(100.0, 0.0), None).is_empty());
        assert!(run.push(12.0, &fix_at(90.0, 0.0), None).is_empty());
    }

    #[test]
    fn a_piece_is_reported_when_half_of_it_is_driven() {
        let mut run = Run::new(RunMode::Collect, pieces(whole()));
        assert!(run.push(0.0, &fix_at(2.0, 0.0), None).is_empty());
        // 2 m to 14 m: piece 0 has 8 of 10 m, piece 1 only 4 of 10 m.
        let targets = run.push(1.0, &fix_at(14.0, 0.0), None);
        assert_eq!(targets.len(), 1);
        assert_eq!((targets[0].way, targets[0].index), (1, 0));
    }

    #[test]
    fn an_impossible_jump_and_a_parallel_street_mark_nothing() {
        let mut run = Run::new(RunMode::Collect, pieces(whole()));
        assert!(run.push(0.0, &fix_at(5.0, 0.0), None).is_empty());
        // One second later 80 m away on the parallel street: faster than 60 km/h, ignored.
        assert!(run.push(1.0, &fix_at(15.0, 80.0), None).is_empty());
        let targets = run.push(2.0, &fix_at(25.0, 0.0), None);
        assert!(targets.iter().all(|t| t.way == 1));
        assert!(!targets.is_empty());
    }

    fn halves(left: Option<i64>, right: Option<i64>) -> RunPiece {
        RunPiece {
            way: 1,
            index: 0,
            geometry: vec![at(0.0, 0.0), at(10.0, 0.0)],
            assignment: PieceAssignment::Halves { left, right },
        }
    }

    #[test]
    fn a_border_piece_marks_the_half_of_the_claimed_area() {
        let p = halves(Some(1), Some(2));
        assert_eq!(target_for(&p, Some(1)).side, Some(Side::Left));
        assert_eq!(target_for(&p, Some(2)).side, Some(Side::Right));
    }

    #[test]
    fn a_border_piece_marks_both_halves_without_claim_or_with_a_third_area() {
        let p = halves(Some(1), Some(2));
        assert_eq!(target_for(&p, None).side, None);
        assert_eq!(target_for(&p, Some(3)).side, None);
        // The claimed area owns both halves: both are marked.
        assert_eq!(target_for(&halves(Some(1), Some(1)), Some(1)).side, None);
    }

    #[test]
    fn a_border_piece_with_one_unassigned_half_marks_the_half_of_the_claim() {
        let p = halves(Some(1), None);
        assert_eq!(target_for(&p, Some(1)).side, Some(Side::Left));
        assert_eq!(target_for(&p, Some(2)).side, None);
    }

    #[test]
    fn whole_pieces_are_marked_whole_whatever_the_claim() {
        let p = RunPiece {
            assignment: PieceAssignment::Whole(1),
            ..halves(None, None)
        };
        assert_eq!(target_for(&p, Some(2)).side, None);
    }

    #[test]
    fn the_claim_at_the_time_of_reporting_decides_the_half() {
        let border = vec![halves(Some(1), Some(2))];
        let mut run = Run::new(RunMode::Collect, border);
        run.push(0.0, &fix_at(0.0, 0.0), Some(2));
        let targets = run.push(1.0, &fix_at(10.0, 0.0), Some(2));
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].side, Some(Side::Right));
    }
}
