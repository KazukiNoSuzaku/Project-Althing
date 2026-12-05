use axum::extract::State;

use crate::{
    ApiError, AppState,
    dto::{ApiJson, HealthResponse},
};

/// `GET /api/v1/health` — liveness and readiness in one cheap call.
pub(crate) async fn health(
    State(state): State<AppState>,
) -> Result<ApiJson<HealthResponse>, ApiError> {
    state.db().ping().await?;

    Ok(ApiJson(HealthResponse {
        status: "ok".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        database: "ok".into(),
        uptime_secs: state.uptime().as_secs(),
    }))
}
