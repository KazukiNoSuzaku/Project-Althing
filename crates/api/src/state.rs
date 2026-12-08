use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use althing_realtime::Hub;
use althing_storage::Db;

use crate::{
    discovery::{Discovery, DiscoveryError},
    dto::ServerEvent,
    foryou::ForYouState,
    links::LinkPreviews,
    media_store::MediaStore,
    rate_limit::{Limiters, RateLimits},
};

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
    /// Directory of the search index (derived data: safe to delete).
    pub search_dir: PathBuf,
    /// Directory of the analytics snapshot (Parquet files).
    pub analytics_dir: PathBuf,
    /// Take the client's address from `X-Forwarded-For` (set this only
    /// behind a reverse proxy that sets it; otherwise clients could pick
    /// their own address and dodge per-address limits).
    pub trust_proxy: bool,
    pub rate_limits: RateLimits,
    /// Let link previews fetch from loopback and private addresses. Only
    /// for tests that serve pages locally: in production this would let
    /// anyone who can post make the server request internal services.
    pub allow_private_links: bool,
}

/// Why the app state couldn't be built.
#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error(transparent)]
    Discovery(#[from] DiscoveryError),
    #[error("couldn't build the link preview client: {0}")]
    Links(#[from] althing_unfurl::FetchError),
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
    discovery: Discovery,
    for_you: ForYouState,
    limits: Limiters,
    links: LinkPreviews,
    started_at: Instant,
}

impl AppState {
    /// Opens the search index and analytics snapshot named in `config`.
    pub fn new(db: Db, config: ApiConfig) -> Result<Self, StartupError> {
        let discovery = Discovery::open(&config.search_dir, &config.analytics_dir)?;
        let links = LinkPreviews::new(config.allow_private_links)?;
        Ok(Self {
            inner: Arc::new(Inner {
                db,
                media: MediaStore::new(config.media_dir.clone()),
                limits: Limiters::new(&config.rate_limits),
                links,
                config,
                hub: Hub::new(CONNECTION_BUFFER),
                discovery,
                for_you: ForYouState::default(),
                started_at: Instant::now(),
            }),
        })
    }

    /// Link preview fetching.
    #[must_use]
    pub fn links(&self) -> &LinkPreviews {
        &self.inner.links
    }

    /// Rate limiters.
    #[must_use]
    pub fn limits(&self) -> &Limiters {
        &self.inner.limits
    }

    /// Ranked For You sessions.
    #[must_use]
    pub fn for_you(&self) -> &ForYouState {
        &self.inner.for_you
    }

    /// Search and analytics.
    #[must_use]
    pub fn discovery(&self) -> &Discovery {
        &self.inner.discovery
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
