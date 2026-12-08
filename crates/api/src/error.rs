use althing_domain::validation::ValidationError;
use althing_media::MediaError;
use althing_storage::StorageError;
use axum::{
    Json,
    extract::rejection::{JsonRejection, QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::dto::{ApiErrorBody, ApiErrorDetail, FieldError};

/// Every error an API handler can return.
///
/// Serialized as `{"error": {"code", "message", "fields"}}`. The `code` is
/// stable and machine-readable; the `message` is safe to show to users;
/// `fields` lists per-field problems for forms. Internal details are logged,
/// never sent to the client.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{0}")]
    BadRequest(String),

    #[error("Please fix the highlighted fields.")]
    Validation(Vec<ValidationError>),

    #[error("That username/email and password don't match.")]
    InvalidCredentials,

    #[error("You need to log in to do that.")]
    Unauthorized,

    #[error("You don't have permission to do that.")]
    Forbidden,

    /// Forbidden, with a reason worth showing.
    #[error("{0}")]
    NotAllowed(String),

    #[error("This request was blocked for your security. Refresh the page and try again.")]
    CsrfRejected,

    #[error("{0} not found")]
    NotFound(&'static str),

    #[error("{0}")]
    Conflict(String),

    #[error("That file is too large. The maximum is 10 MB.")]
    PayloadTooLarge,

    #[error("{0}")]
    InvalidImage(String),

    #[error("{}", rate_limit_message(*retry_after))]
    RateLimited { retry_after: std::time::Duration },

    #[error("Something went wrong on our side. Please try again.")]
    Storage(#[from] StorageError),

    #[error("Something went wrong on our side. Please try again.")]
    Internal(String),
}

impl ApiError {
    /// Wraps an unexpected internal failure; the detail is logged, not returned.
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        Self::Internal(detail.to_string())
    }

    /// A single-field validation error.
    pub fn field(field: &'static str, message: impl Into<String>) -> Self {
        Self::Validation(vec![ValidationError::new(field, message)])
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Validation(_) | Self::InvalidImage(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::InvalidCredentials | Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden | Self::NotAllowed(_) | Self::CsrfRejected => StatusCode::FORBIDDEN,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Storage(_) | Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "bad_request",
            Self::Validation(_) => "validation",
            Self::InvalidCredentials => "invalid_credentials",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden | Self::NotAllowed(_) => "forbidden",
            Self::CsrfRejected => "csrf",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::PayloadTooLarge => "payload_too_large",
            Self::InvalidImage(_) => "invalid_image",
            Self::RateLimited { .. } => "rate_limited",
            Self::Storage(_) | Self::Internal(_) => "internal",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match &self {
            Self::Storage(source) => tracing::error!(error = %source, "storage error"),
            Self::Internal(detail) => tracing::error!(%detail, "internal error"),
            _ => {}
        }

        let fields = match &self {
            Self::Validation(errors) => errors
                .iter()
                .map(|e| FieldError {
                    field: e.field.to_string(),
                    message: e.message.clone(),
                })
                .collect(),
            _ => Vec::new(),
        };

        let body = ApiErrorBody {
            error: ApiErrorDetail {
                code: self.code().to_owned(),
                message: self.to_string(),
                fields,
            },
        };

        let mut response = (self.status(), Json(body)).into_response();
        if let Self::RateLimited { retry_after } = &self {
            // Whole seconds, rounded up (0 would invite an instant retry).
            let seconds = retry_after.as_secs() + u64::from(retry_after.subsec_nanos() > 0);
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, seconds.max(1).into());
        }
        response
    }
}

fn rate_limit_message(retry_after: std::time::Duration) -> String {
    let seconds = retry_after.as_secs().max(1);
    let wait = if seconds < 60 {
        format!("{seconds} second{}", if seconds == 1 { "" } else { "s" })
    } else {
        let minutes = seconds.div_ceil(60);
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    };
    format!("You're doing that too often. Try again in {wait}.")
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self::BadRequest(rejection.body_text())
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self::BadRequest(rejection.body_text())
    }
}

impl From<MediaError> for ApiError {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::TooLarge => Self::PayloadTooLarge,
            MediaError::Encode => Self::internal(error),
            other => Self::InvalidImage(capitalize(&other.to_string())),
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Fallback for unknown `/api/v1/*` routes: JSON 404 instead of the SPA page.
pub(crate) async fn api_not_found() -> ApiError {
    ApiError::NotFound("endpoint")
}
