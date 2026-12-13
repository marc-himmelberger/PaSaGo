//! Creating and listing collections (PRD FR-7, FR-8). Routes are registered in
//! [`super::router`], so they are protected by the admin password.

use axum::{Json, extract::State, http::StatusCode};
use domain::Coord;
use serde::{Deserialize, Serialize};

use super::{AdminState, ApiError};
use crate::store::{Collection, CreateOutcome, Store, StoreError};
use crate::token::random_hex;

#[derive(Serialize)]
pub(super) struct CollectionView {
    id: i64,
    municipality: String,
    layout_name: String,
    day: String,
    /// The secret part of the join link.
    token: String,
    /// The join link relative to the page's origin.
    join_path: String,
    collection_point: [f64; 2],
    participant_count: usize,
}

fn view(store: &Store, c: Collection) -> Result<CollectionView, StoreError> {
    Ok(CollectionView {
        participant_count: store.participants(c.id)?.len(),
        join_path: format!("/#join/{}", c.token),
        collection_point: [c.collection_point.lon, c.collection_point.lat],
        id: c.id,
        municipality: c.municipality_name,
        layout_name: c.layout_name,
        day: c.day,
        token: c.token,
    })
}

/// `YYYY-MM-DD` with a plausible month and day.
fn is_day(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    let number = |s: &str, len: usize, max: u32| {
        s.len() == len
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<u32>().is_ok_and(|n| (1..=max).contains(&n))
    };
    year.len() == 4
        && year.bytes().all(|b| b.is_ascii_digit())
        && number(month, 2, 12)
        && number(day, 2, 31)
}

pub(super) async fn list(
    State(state): State<AdminState>,
) -> Result<Json<Vec<CollectionView>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::Internal)?;
    let all = store
        .collections()?
        .into_iter()
        .map(|c| view(&store, c))
        .collect::<Result<_, _>>()?;
    Ok(Json(all))
}

#[derive(Deserialize)]
pub(super) struct NewCollection {
    layout_id: i64,
    /// `YYYY-MM-DD`.
    day: String,
    /// `[lon, lat]`; defaults to the middle of the layout's street data.
    collection_point: Option<[f64; 2]>,
}

pub(super) async fn create(
    State(state): State<AdminState>,
    Json(new): Json<NewCollection>,
) -> Result<(StatusCode, Json<CollectionView>), ApiError> {
    if !is_day(&new.day) {
        return Err(ApiError::BadRequest);
    }
    let point = new.collection_point.map(|[lon, lat]| Coord { lon, lat });
    if point.is_some_and(|p| !(-180.0..=180.0).contains(&p.lon) || !(-90.0..=90.0).contains(&p.lat))
    {
        return Err(ApiError::BadRequest);
    }
    let mut store = state.store.lock().map_err(|_| ApiError::Internal)?;
    match store.create_collection(new.layout_id, &new.day, point, &random_hex())? {
        CreateOutcome::Created(c) => Ok((StatusCode::CREATED, Json(view(&store, c)?))),
        CreateOutcome::LayoutNotFound => Err(ApiError::NotFound),
        CreateOutcome::NoCollectionPoint => Err(ApiError::BadRequest),
    }
}

#[cfg(test)]
mod tests {
    use super::is_day;

    #[test]
    fn days_are_iso_dates() {
        assert!(is_day("2027-05-08"));
        for bad in [
            "",
            "tomorrow",
            "2027-5-8",
            "2027-13-01",
            "2027-00-10",
            "2027-05-32",
            "27-05-08",
        ] {
            assert!(!is_day(bad), "{bad}");
        }
    }
}
