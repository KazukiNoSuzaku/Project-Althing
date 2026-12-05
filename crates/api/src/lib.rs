//! HTTP API for Althing.

mod error;
mod middleware;
mod routes;
mod state;

use std::path::Path;

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};

pub use error::ApiError;
pub use state::AppState;

/// Builds the complete HTTP application.
///
/// * `/api/v1/*` — JSON API.
/// * everything else — the built frontend from `static_dir`, falling back to
///   `index.html` so client-side routes work on reload.
pub fn app(state: AppState, static_dir: Option<&Path>) -> Router {
    let api = routes::router().fallback(error::api_not_found);

    let mut app = Router::new().nest("/api/v1", api).with_state(state);

    if let Some(dir) = static_dir {
        let spa = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
        app = app.fallback_service(spa);
    }

    middleware::apply(app)
}
