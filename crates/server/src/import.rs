//! The street data import (PRD FR-1, FR-1a, FR-2; ADR 0005).

use domain::{Coord, divide_street_at, polyline_length_m};

use crate::overpass::{self, ParseError};
use crate::store::{MunicipalityRef, NewPiece, Store, StoreError, StreetDataVersion};

/// A street (an OSM way) as delivered by the source, before piece division.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceStreet {
    pub osm_way_id: i64,
    pub name: Option<String>,
    pub geometry: Vec<Coord>,
}

/// Where the streets of a municipality come from (the network in production, a fixture in tests).
pub trait StreetSource {
    /// All streets inside the boundary relation of the municipality.
    ///
    /// # Errors
    /// If the source cannot be reached or its answer is not usable.
    fn fetch_streets(&self, osm_relation_id: i64) -> Result<Vec<SourceStreet>, ImportError>;
}

/// The import failed; then no version is created.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("could not fetch street data: {0}")]
    Fetch(String),
    #[error("the source contains no streets for this municipality")]
    NoStreets,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Fetches the current streets and stores them as a new street data version.
///
/// Every call creates a further version and never changes existing ones, so a
/// re-import is safe to repeat. A source without any usable street is an error
/// (most likely a wrong relation id or a failed query), not an empty version.
///
/// # Errors
/// See [`ImportError`].
pub fn import_municipality(
    store: &mut Store,
    source: &dyn StreetSource,
    municipality: &MunicipalityRef,
) -> Result<StreetDataVersion, ImportError> {
    let streets = source.fetch_streets(municipality.osm_relation_id)?;
    let pieces = divide_into_pieces(&streets);
    if pieces.is_empty() {
        return Err(ImportError::NoStreets);
    }
    Ok(store.create_version(municipality, &pieces)?)
}

/// Divides each street into pieces (FR-2); streets without length are dropped.
#[must_use]
pub fn divide_into_pieces(streets: &[SourceStreet]) -> Vec<NewPiece> {
    // A point of a street where another street has a point too is a junction: pieces do not run
    // across it. (OpenStreetMap ways meet at shared nodes, so equal coordinates are the nodes.)
    let key = |c: Coord| ((c.lon * 1e7).round() as i64, (c.lat * 1e7).round() as i64);
    let mut ways_at: std::collections::HashMap<(i64, i64), std::collections::HashSet<i64>> =
        std::collections::HashMap::new();
    for street in streets {
        for &c in &street.geometry {
            ways_at.entry(key(c)).or_default().insert(street.osm_way_id);
        }
    }
    let is_junction = |c: Coord| ways_at.get(&key(c)).is_some_and(|w| w.len() >= 2);
    let mut pieces = Vec::new();
    for street in streets {
        for (index, geometry) in divide_street_at(&street.geometry, &is_junction)
            .into_iter()
            .enumerate()
        {
            pieces.push(NewPiece {
                osm_way_id: street.osm_way_id,
                street_name: street.name.clone(),
                index: i64::try_from(index).expect("piece index fits"),
                length_m: polyline_length_m(&geometry),
                geometry,
            });
        }
    }
    pieces
}

/// Reads streets from a file in the Overpass JSON shape (`out geom`), for example streets cut
/// from an OSM extract by `scripts/` (docs/street-import.md). The relation id is not used: the
/// file already is the municipality.
pub struct FileSource {
    path: std::path::PathBuf,
}

impl FileSource {
    #[must_use]
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl StreetSource for FileSource {
    fn fetch_streets(&self, _osm_relation_id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        let text = std::fs::read_to_string(&self.path)
            .map_err(|e| ImportError::Fetch(format!("{}: {e}", self.path.display())))?;
        Ok(overpass::parse_response(&text)?)
    }
}

/// Reads streets from an Overpass API over HTTP.
pub struct OverpassSource {
    endpoint: String,
}

impl OverpassSource {
    #[must_use]
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }
}

impl Default for OverpassSource {
    fn default() -> Self {
        Self::new(overpass::DEFAULT_ENDPOINT)
    }
}

impl StreetSource for OverpassSource {
    fn fetch_streets(&self, osm_relation_id: i64) -> Result<Vec<SourceStreet>, ImportError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(180)))
            .user_agent("PaSaGo-street-import (+https://github.com/marc-himmelberger/PaSaGo)")
            .build()
            .into();
        let mut response = agent
            .post(&self.endpoint)
            .send_form([("data", overpass::query(osm_relation_id))])
            .map_err(|e| ImportError::Fetch(e.to_string()))?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| ImportError::Fetch(e.to_string()))?;
        Ok(overpass::parse_response(&text)?)
    }
}
