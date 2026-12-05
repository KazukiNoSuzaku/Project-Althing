use axum::{Json, extract::State};
use serde::Serialize;

use crate::{ApiError, AppState};

#[derive(Debug, Serialize)]
pub(crate) struct HealthResponse {
    status: &'static str,
    version: &'static str,
    database: &'static str,
    uptime_secs: u64,
}

/// `GET /api/v1/health` — liveness and readiness in one cheap call.
pub(crate) async fn health(
    State(state): State<AppState>,
) -> Result<Json<HealthResponse>, ApiError> {
    state.db().ping().await?;

    Ok(Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        database: "ok",
        uptime_secs: state.uptime().as_secs(),
    }))
}
