mod auth;
mod discovery;
mod health;
mod links;
mod messages;
mod notifications;
mod posts;
mod realtime;
mod safety;
mod stories;
mod users;

use axum::{
    Router,
    body::Bytes,
    extract::{Multipart, multipart::MultipartError},
    http::StatusCode,
    routing::get,
};

use crate::{ApiError, AppState};

/// All `/api/v1` routes.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .merge(auth::router())
        .merge(users::router())
        .merge(posts::router())
        .merge(notifications::router())
        .merge(messages::router())
        .merge(discovery::router())
        .merge(stories::router())
        .merge(safety::router())
        .merge(links::router())
        .merge(realtime::router())
}

/// Reads the multipart field named `file`.
async fn read_upload(multipart: &mut Multipart) -> Result<Bytes, ApiError> {
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() == Some("file") {
            return field.bytes().await.map_err(multipart_error);
        }
    }
    Err(ApiError::BadRequest("No image was uploaded.".into()))
}

pub(crate) fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::PayloadTooLarge
    } else {
        ApiError::BadRequest(error.body_text())
    }
}
