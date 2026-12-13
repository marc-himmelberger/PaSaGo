//! Overpass API: the query for the streets of a municipality and the parsing of its answer.
//!
//! Only this module knows the Overpass JSON format. See `docs/street-import.md`.

use domain::Coord;
use serde::Deserialize;

use crate::import::SourceStreet;

/// The public Overpass endpoint used unless another one is configured.
pub const DEFAULT_ENDPOINT: &str = "https://overpass-api.de/api/interpreter";

/// `highway` values that are streets a collection vehicle may drive or that
/// have house entrances. Footways, paths, tracks, steps etc. are left out.
const HIGHWAY_CLASSES: &str = "primary|secondary|tertiary|unclassified|residential|living_street|service|pedestrian|primary_link|secondary_link|tertiary_link";

/// OSM relation ids become Overpass area ids by adding this offset.
const AREA_ID_OFFSET: i64 = 3_600_000_000;

/// Overpass QL for all streets inside the boundary relation of a municipality.
///
/// `out geom` returns the node coordinates with each way, so no second query
/// for nodes is needed. Private driveways and parking aisles are excluded.
#[must_use]
pub fn query(osm_relation_id: i64) -> String {
    format!(
        "[out:json][timeout:120];\n\
         area(id:{area})->.municipality;\n\
         way(area.municipality)[\"highway\"~\"^({HIGHWAY_CLASSES})$\"]\
         [\"access\"!~\"^(private|no)$\"][\"service\"!~\"^(driveway|parking_aisle)$\"];\n\
         out geom tags;",
        area = AREA_ID_OFFSET + osm_relation_id
    )
}

/// The answer of Overpass was not usable.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("the answer is not Overpass JSON: {0}")]
    NotJson(#[from] serde_json::Error),
    #[error("Overpass reported a problem: {0}")]
    Remark(String),
}

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    elements: Vec<Element>,
    remark: Option<String>,
}

#[derive(Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    id: i64,
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
    #[serde(default)]
    geometry: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    lat: f64,
    lon: f64,
}

/// Parses an Overpass JSON answer into streets.
///
/// Tolerant by design: elements that are not ways, ways without geometry, and
/// missing names are accepted (the street then has no name). Whether a way has
/// any length is decided later by the piece division.
///
/// # Errors
/// If the text is not Overpass JSON, or Overpass reports a runtime error
/// (for example a timeout) in its `remark`, which would otherwise look like an
/// empty municipality.
pub fn parse_response(text: &str) -> Result<Vec<SourceStreet>, ParseError> {
    let response: Response = serde_json::from_str(text)?;
    if let Some(remark) = response.remark {
        return Err(ParseError::Remark(remark));
    }
    Ok(response
        .elements
        .into_iter()
        .filter(|e| e.kind == "way")
        .map(|e| SourceStreet {
            osm_way_id: e.id,
            name: e.tags.get("name").filter(|n| !n.trim().is_empty()).cloned(),
            geometry: e
                .geometry
                .iter()
                .map(|n| Coord {
                    lon: n.lon,
                    lat: n.lat,
                })
                .collect(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_asks_for_the_area_of_the_relation() {
        let q = query(1_683_388);
        assert!(q.contains("area(id:3601683388)"));
        assert!(q.contains("out geom"));
    }

    #[test]
    fn a_runtime_error_remark_is_not_an_empty_municipality() {
        let text = r#"{"elements": [], "remark": "runtime error: Query timed out"}"#;
        assert!(matches!(parse_response(text), Err(ParseError::Remark(_))));
    }
}
