mod auth;
mod health;
mod users;

use axum::{Router, routing::get};

use crate::AppState;

/// All `/api/v1` routes.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .merge(auth::router())
        .merge(users::router())
}
