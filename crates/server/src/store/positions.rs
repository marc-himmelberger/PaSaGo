//! Vehicle positions and tracks (PRD FR-30, NFR-6). Kept outside the operation
//! log on purpose (see `docs/collections.md`): the latest position per vehicle
//! is overwritten in place, and every position is also appended to the
//! vehicle's track. Both belong to the vehicle, never to a participant.

use domain::position::Fix;
use rusqlite::params;

use super::{Store, StoreError};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS vehicle_position (
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    vehicle_id TEXT NOT NULL,
    lon REAL NOT NULL,
    lat REAL NOT NULL,
    accuracy_m REAL,
    received_at INTEGER NOT NULL,
    PRIMARY KEY (collection_id, vehicle_id)
);
CREATE TABLE IF NOT EXISTS vehicle_track (
    id INTEGER PRIMARY KEY,
    collection_id INTEGER NOT NULL REFERENCES collection(id),
    vehicle_id TEXT NOT NULL,
    lon REAL NOT NULL,
    lat REAL NOT NULL,
    accuracy_m REAL,
    received_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS vehicle_track_by_vehicle ON vehicle_track (collection_id, vehicle_id, id);
";

/// A stored position of a vehicle: where, and when the server received it (Unix seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredPosition {
    pub vehicle_id: String,
    pub fix: Fix,
    pub received_at: i64,
}

impl Store {
    /// Records a position of a vehicle: it becomes the vehicle's latest position
    /// and is appended to its track. The time is the store's clock.
    ///
    /// # Errors
    /// On database errors.
    pub fn record_position(
        &mut self,
        collection_id: i64,
        vehicle_id: &str,
        fix: &Fix,
    ) -> Result<(), StoreError> {
        let now = self.now();
        self.record_position_at(collection_id, vehicle_id, fix, now)
    }

    /// Like [`Store::record_position`] for a position recorded earlier (sent from the
    /// offline queue): `recorded_at` is Unix seconds. It always joins the track, but only
    /// becomes the latest position if it is not older than the current one.
    ///
    /// # Errors
    /// On database errors.
    pub fn record_position_at(
        &mut self,
        collection_id: i64,
        vehicle_id: &str,
        fix: &Fix,
        recorded_at: i64,
    ) -> Result<(), StoreError> {
        let now = recorded_at;
        let tx = self.conn.transaction()?;
        let values = params![
            collection_id,
            vehicle_id,
            fix.lon,
            fix.lat,
            fix.accuracy_m,
            now
        ];
        tx.execute(
            "INSERT INTO vehicle_position (collection_id, vehicle_id, lon, lat, accuracy_m, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (collection_id, vehicle_id) DO UPDATE SET
                lon = excluded.lon, lat = excluded.lat,
                accuracy_m = excluded.accuracy_m, received_at = excluded.received_at
             WHERE excluded.received_at >= vehicle_position.received_at",
            values,
        )?;
        tx.execute(
            "INSERT INTO vehicle_track (collection_id, vehicle_id, lon, lat, accuracy_m, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            values,
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The latest position of every vehicle of the collection that shares its location.
    ///
    /// # Errors
    /// On database errors.
    pub fn latest_positions(&self, collection_id: i64) -> Result<Vec<StoredPosition>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT vehicle_id, lon, lat, accuracy_m, received_at FROM vehicle_position
             WHERE collection_id = ?1 ORDER BY vehicle_id",
        )?;
        let rows = q.query_map([collection_id], row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The whole track of a vehicle, oldest position first.
    ///
    /// # Errors
    /// On database errors.
    pub fn vehicle_track(
        &self,
        collection_id: i64,
        vehicle_id: &str,
    ) -> Result<Vec<StoredPosition>, StoreError> {
        let mut q = self.conn.prepare(
            "SELECT vehicle_id, lon, lat, accuracy_m, received_at FROM vehicle_track
             WHERE collection_id = ?1 AND vehicle_id = ?2 ORDER BY id",
        )?;
        let rows = q.query_map(params![collection_id, vehicle_id], row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredPosition> {
    Ok(StoredPosition {
        vehicle_id: r.get(0)?,
        fix: Fix {
            lon: r.get(1)?,
            lat: r.get(2)?,
            accuracy_m: r.get(3)?,
        },
        received_at: r.get(4)?,
    })
}
