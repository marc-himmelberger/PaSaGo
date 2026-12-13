//! Area ranking (PRD FR-20): all areas ordered by progress, with the vehicles that claimed them.
//!
//! The ranking ranks *completion*, not speed: an area counts by the share of its relevant
//! length that is Collected or Controlled. Claims are informational and never change the order.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The progress of one area, input of [`rank_areas`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct AreaProgress {
    pub area_id: i64,
    pub controlled_m: f64,
    pub collected_m: f64,
    pub open_m: f64,
}

/// One row of the ranking.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankedArea {
    /// 1 for the most complete area; areas with equal completion share a rank.
    pub rank: usize,
    pub area_id: i64,
    /// Share of the relevant length that is Collected or Controlled, 0.0 to 1.0.
    pub completion: f64,
    /// Ids of the vehicles that claimed the area (empty if unclaimed), sorted.
    pub vehicle_ids: Vec<String>,
}

/// Completion of an area: the Collected and Controlled share of the relevant length.
/// An area without relevant length counts as 0.
fn completion(area: &AreaProgress) -> f64 {
    let total = area.controlled_m + area.collected_m + area.open_m;
    if total <= 0.0 {
        0.0
    } else {
        (area.controlled_m + area.collected_m) / total
    }
}

/// Ranks all areas by completion, most complete first; ties keep ascending area id.
/// `claims` maps vehicle id to claimed area id (`State.claims`).
#[must_use]
pub fn rank_areas(areas: &[AreaProgress], claims: &BTreeMap<String, i64>) -> Vec<RankedArea> {
    let mut rows: Vec<RankedArea> = areas
        .iter()
        .map(|a| RankedArea {
            rank: 0,
            area_id: a.area_id,
            completion: completion(a),
            vehicle_ids: claims
                .iter()
                .filter(|(_, area)| **area == a.area_id)
                .map(|(vehicle, _)| vehicle.clone())
                .collect(),
        })
        .collect();
    rows.sort_by(|a, b| {
        b.completion
            .total_cmp(&a.completion)
            .then(a.area_id.cmp(&b.area_id))
    });
    let mut previous: Option<(f64, usize)> = None;
    for (position, row) in rows.iter_mut().enumerate() {
        row.rank = match previous {
            Some((value, rank)) if (value - row.completion).abs() < 1e-9 => rank,
            _ => position + 1,
        };
        previous = Some((row.completion, row.rank));
    }
    rows
}

/// JSON form for the WASM bridge: `areas_json` is `[AreaProgress]`, `claims_json` is
/// `State.claims` (`{vehicle: area}`); returns `[RankedArea]` as JSON.
///
/// # Errors
/// If an argument is not valid JSON of the expected shape.
pub fn rank_areas_json(areas_json: &str, claims_json: &str) -> Result<String, serde_json::Error> {
    let areas: Vec<AreaProgress> = serde_json::from_str(areas_json)?;
    let claims: BTreeMap<String, i64> = serde_json::from_str(claims_json)?;
    serde_json::to_string(&rank_areas(&areas, &claims))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(area_id: i64, controlled_m: f64, collected_m: f64, open_m: f64) -> AreaProgress {
        AreaProgress {
            area_id,
            controlled_m,
            collected_m,
            open_m,
        }
    }

    fn claims(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
        pairs.iter().map(|(v, a)| ((*v).to_string(), *a)).collect()
    }

    fn order(ranking: &[RankedArea]) -> Vec<(usize, i64)> {
        ranking.iter().map(|r| (r.rank, r.area_id)).collect()
    }

    #[test]
    fn areas_are_ordered_by_completion() {
        let ranking = rank_areas(
            &[
                area(1, 0.0, 100.0, 300.0),
                area(2, 200.0, 200.0, 0.0),
                area(3, 0.0, 0.0, 50.0),
            ],
            &claims(&[]),
        );
        assert_eq!(order(&ranking), vec![(1, 2), (2, 1), (3, 3)]);
        assert!((ranking[0].completion - 1.0).abs() < 1e-9);
        assert!((ranking[1].completion - 0.25).abs() < 1e-9);
    }

    #[test]
    fn completion_not_collected_metres_decides() {
        // A small area that is half done beats a big one that is a third done, however many
        // metres the big one has collected.
        let ranking = rank_areas(
            &[area(1, 0.0, 900.0, 1800.0), area(2, 0.0, 50.0, 50.0)],
            &claims(&[]),
        );
        assert_eq!(ranking[0].area_id, 2);
    }

    #[test]
    fn unclaimed_areas_have_no_vehicle_and_claimed_ones_list_all_claimants() {
        let ranking = rank_areas(
            &[area(1, 0.0, 10.0, 10.0), area(2, 0.0, 0.0, 10.0)],
            &claims(&[("v2", 1), ("v1", 1)]),
        );
        assert_eq!(ranking[0].vehicle_ids, vec!["v1", "v2"]);
        assert!(ranking[1].vehicle_ids.is_empty());
    }

    #[test]
    fn claims_do_not_change_the_order() {
        let areas = [area(1, 0.0, 0.0, 10.0), area(2, 0.0, 5.0, 5.0)];
        let ranking = rank_areas(&areas, &claims(&[("v", 1)]));
        assert_eq!(ranking[0].area_id, 2);
    }

    #[test]
    fn equal_completion_shares_a_rank_and_empty_areas_count_as_zero() {
        let ranking = rank_areas(
            &[
                area(1, 0.0, 5.0, 5.0),
                area(2, 0.0, 50.0, 50.0),
                area(3, 0.0, 0.0, 0.0),
            ],
            &claims(&[]),
        );
        assert_eq!(order(&ranking), vec![(1, 1), (1, 2), (3, 3)]);
    }

    #[test]
    fn json_bridge_round_trips() {
        let out = rank_areas_json(
            r#"[{"area_id":1,"controlled_m":0,"collected_m":5,"open_m":5}]"#,
            r#"{"v":1}"#,
        )
        .unwrap_or_default();
        assert!(out.contains(r#""vehicle_ids":["v"]"#));
    }
}
