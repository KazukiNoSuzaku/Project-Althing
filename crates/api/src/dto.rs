//! Request and response bodies.
//!
//! Every type marked `#[ts(export)]` is also generated as a TypeScript type in
//! `web/src/api/generated/` when `cargo test` runs, so the frontend and the
//! backend can't drift apart.

use althing_storage::users::UserRecord;
use axum::{extract::FromRequest, response::IntoResponse};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ApiError;

/// `axum::Json`, but malformed bodies produce our JSON error format.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct ApiJson<T>(pub T);

impl<T: Serialize> IntoResponse for ApiJson<T> {
    fn into_response(self) -> axum::response::Response {
        axum::Json(self.0).into_response()
    }
}

// ---------------------------------------------------------------- errors

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ApiErrorBody {
    pub error: ApiErrorDetail,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ApiErrorDetail {
    /// Stable, machine-readable error code, e.g. `validation`.
    pub code: String,
    /// Message safe to show to users.
    pub message: String,
    /// Per-field problems (empty unless `code` is `validation`).
    pub fields: Vec<FieldError>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

// ---------------------------------------------------------------- users

/// A profile as anyone can see it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PublicProfile {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub location: String,
    pub website: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub joined_at: i64,
}

/// The logged-in user: their public profile plus private account details.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct CurrentUser {
    pub profile: PublicProfile,
    pub email: String,
}

fn media_url(path: Option<String>) -> Option<String> {
    path.map(|path| format!("/media/{path}"))
}

impl From<UserRecord> for PublicProfile {
    fn from(user: UserRecord) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            bio: user.bio,
            location: user.location,
            website: user.website,
            avatar_url: media_url(user.avatar_path),
            banner_url: media_url(user.banner_path),
            joined_at: user.created_at,
        }
    }
}

impl From<UserRecord> for CurrentUser {
    fn from(user: UserRecord) -> Self {
        let email = user.email.clone();
        Self {
            profile: user.into(),
            email,
        }
    }
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct UpdateProfileRequest {
    pub display_name: String,
    pub bio: String,
    pub location: String,
    pub website: String,
}

// ---------------------------------------------------------------- auth

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SignupRequest {
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub password: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct LoginRequest {
    /// Username or email address.
    pub login: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct UsernameQuery {
    pub username: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct UsernameAvailability {
    pub available: bool,
    /// Why it isn't available (or `null` when it is).
    pub message: Option<String>,
}

// ---------------------------------------------------------------- system

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub database: String,
    #[ts(type = "number")]
    pub uptime_secs: u64,
}
