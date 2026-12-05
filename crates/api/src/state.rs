use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use althing_storage::Db;

use crate::media_store::MediaStore;

/// Settings the API needs at runtime.
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// Directory where uploaded media is stored and served from.
    pub media_dir: PathBuf,
    /// Mark the session cookie `Secure` (HTTPS only). Turn off only for
    /// plain-HTTP local development.
    pub secure_cookies: bool,
}

/// Shared application state handed to every handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    config: ApiConfig,
    media: MediaStore,
    started_at: Instant,
}

impl AppState {
    #[must_use]
    pub fn new(db: Db, config: ApiConfig) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                media: MediaStore::new(config.media_dir.clone()),
                config,
                started_at: Instant::now(),
            }),
        }
    }

    #[must_use]
    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    #[must_use]
    pub fn config(&self) -> &ApiConfig {
        &self.inner.config
    }

    #[must_use]
    pub fn media(&self) -> &MediaStore {
        &self.inner.media
    }

    #[must_use]
    pub fn uptime(&self) -> Duration {
        self.inner.started_at.elapsed()
    }
}
