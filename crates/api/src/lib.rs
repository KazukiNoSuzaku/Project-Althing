//! HTTP API for Althing.

pub mod auth;
pub mod csrf;
pub mod discovery;
pub mod dispatcher;
mod dto;
mod error;
pub mod foryou;
pub mod links;
mod media_store;
mod middleware;
pub mod rate_limit;
mod routes;
mod state;

use std::path::Path;

use axum::{
    Router,
    http::{HeaderValue, header},
};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

pub use error::ApiError;
pub use rate_limit::RateLimits;
pub use state::{ApiConfig, AppState, StartupError};

/// Periodic housekeeping: deletes expired sessions, post images that were
/// uploaded but never posted (after a day), and outbox events processed more
/// than a week ago. Safe to run at any time.
pub async fn run_maintenance(state: &AppState) {
    match state.db().sessions().delete_expired().await {
        Ok(0) => {}
        Ok(count) => tracing::info!(count, "deleted expired sessions"),
        Err(error) => tracing::warn!(%error, "session cleanup failed"),
    }
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    match state.db().media().delete_unattached(DAY_MS).await {
        Ok(files) => {
            if !files.is_empty() {
                tracing::info!(count = files.len() / 2, "deleted unused uploads");
            }
            for file in files {
                state.media().remove(&file).await;
            }
        }
        Err(error) => tracing::warn!(%error, "upload cleanup failed"),
    }
    const WEEK_MS: i64 = 7 * DAY_MS;
    match state.db().outbox().delete_processed(WEEK_MS).await {
        Ok(0) => {}
        Ok(count) => tracing::info!(count, "deleted processed outbox events"),
        Err(error) => tracing::warn!(%error, "outbox cleanup failed"),
    }
}

/// Deletes expired stories and their images. Reads already hide expired
/// stories; this reclaims the space. Run every minute or so.
pub async fn expire_stories(state: &AppState, now: i64) {
    match state.db().stories().delete_expired(now).await {
        Ok(paths) => {
            if !paths.is_empty() {
                tracing::info!(count = paths.len(), "deleted expired stories");
            }
            for path in paths {
                state.media().remove(&path).await;
            }
        }
        Err(error) => tracing::warn!(%error, "story expiry failed"),
    }
}

/// Builds the complete HTTP application.
///
/// * `/api/v1/*` — JSON API.
/// * `/media/*` — uploaded images (immutable: every file has a unique name).
/// * everything else — the built frontend from `static_dir`, falling back to
///   `index.html` so client-side routes work on reload.
pub fn app(state: AppState, static_dir: Option<&Path>) -> Router {
    let api = routes::router()
        .fallback(error::api_not_found)
        .layer(axum::middleware::from_fn(csrf::require_csrf_header));

    let media = Router::new()
        .fallback_service(ServeDir::new(state.media().root()))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        ));

    let mut app = Router::new()
        .nest("/api/v1", api)
        .nest("/media", media)
        .with_state(state);

    if let Some(dir) = static_dir {
        let spa = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
        app = app.fallback_service(spa);
    }

    middleware::apply(app)
}
