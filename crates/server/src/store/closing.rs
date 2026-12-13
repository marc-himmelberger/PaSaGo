//! Closed collections are read-only (PRD FR-9, FR-35).
//!
//! A collection closes at the end of its day in Swiss time unless the Platform
//! Admin set another closing time (`collection.closes_at`). Nothing is ever
//! deleted: closing only stops changes. The rules live in [`domain::closing`];
//! this module reads the stored override and the injected clock.
//!
//! **Every route that changes a collection's data (marking, claiming, undo,
//! joining, vehicles, positions, ...) must call [`Store::ensure_open`] first.**

use std::sync::Arc;

use domain::closing::{self, Clock, UnixSeconds};
use rusqlite::params;

use super::{Collection, Store, StoreError};

/// Why a collection cannot be changed.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("collection not found")]
    NotFound,
    #[error("collection is closed")]
    Closed,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Collection {
    /// When this collection closes: the admin's choice, else the end of its day.
    #[must_use]
    pub fn closes_at(&self) -> Option<UnixSeconds> {
        closing::closing_time(&self.day, self.admin_closes_at)
    }

    /// Whether this collection is closed (read-only) at `now`.
    #[must_use]
    pub fn is_closed(&self, now: UnixSeconds) -> bool {
        closing::is_closed(&self.day, self.admin_closes_at, now)
    }
}

impl Store {
    /// Replaces the clock (tests inject a fixed one).
    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = clock;
    }

    /// The current time according to the store's clock.
    #[must_use]
    pub fn now(&self) -> UnixSeconds {
        self.clock.now()
    }

    /// Whether a loaded collection is closed right now.
    #[must_use]
    pub fn is_closed(&self, collection: &Collection) -> bool {
        collection.is_closed(self.now())
    }

    /// The shared guard for every change to a collection: `Ok` while it is open.
    ///
    /// # Errors
    /// [`OpenError::Closed`] once closed, [`OpenError::NotFound`] for an unknown id.
    pub fn ensure_open(&self, collection_id: i64) -> Result<(), OpenError> {
        let collection = self.collection(collection_id)?.ok_or(OpenError::NotFound)?;
        if self.is_closed(&collection) {
            Err(OpenError::Closed)
        } else {
            Ok(())
        }
    }

    /// Sets (or with `None` clears, back to the end of the day) the closing time
    /// the Platform Admin chose. Returns `false` for an unknown collection.
    ///
    /// # Errors
    /// On database errors.
    pub fn set_closes_at(
        &mut self,
        collection_id: i64,
        closes_at: Option<UnixSeconds>,
    ) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE collection SET closes_at = ?2 WHERE id = ?1",
            params![collection_id, closes_at],
        )?;
        Ok(changed > 0)
    }

    /// Closes the collection now (earlier than its day ends, or again after it was reopened).
    ///
    /// # Errors
    /// On database errors.
    pub fn close_collection_now(&mut self, collection_id: i64) -> Result<bool, StoreError> {
        let now = self.now();
        self.set_closes_at(collection_id, Some(now))
    }
}
