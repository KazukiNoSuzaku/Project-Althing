use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use althing_realtime::Hub;
use althing_storage::Db;

use crate::{dto::ServerEvent, media_store::MediaStore};

/// Messages are serialized once and shared by every connection they go to.
pub type RealtimeHub = Hub<Arc<str>>;

/// How many messages a connection may fall behind before it's told to resync.
const CONNECTION_BUFFER: usize = 64;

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
    hub: RealtimeHub,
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
                hub: Hub::new(CONNECTION_BUFFER),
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

    /// Users' open WebSocket connections.
    #[must_use]
    pub fn hub(&self) -> &RealtimeHub {
        &self.inner.hub
    }

    /// Sends `event` to every open connection of `user` (none if offline).
    pub fn push(&self, user: &str, event: &ServerEvent) {
        if !self.hub().is_online(user) {
            return;
        }
        match serde_json::to_string(event) {
            Ok(json) => {
                self.hub().send(user, Arc::from(json));
            }
            Err(error) => tracing::error!(%error, "couldn't serialize a realtime event"),
        }
    }

    #[must_use]
    pub fn uptime(&self) -> Duration {
        self.inner.started_at.elapsed()
    }
}
