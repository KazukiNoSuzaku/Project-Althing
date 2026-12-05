use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use althing_storage::Db;

/// Shared application state handed to every handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    started_at: Instant,
}

impl AppState {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                started_at: Instant::now(),
            }),
        }
    }

    #[must_use]
    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    #[must_use]
    pub fn uptime(&self) -> Duration {
        self.inner.started_at.elapsed()
    }
}
