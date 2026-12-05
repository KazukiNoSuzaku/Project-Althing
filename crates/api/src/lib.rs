//! HTTP API for Althing.

pub mod auth;
pub mod csrf;
mod dto;
mod error;
mod media_store;
mod middleware;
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
pub use state::{ApiConfig, AppState};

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
