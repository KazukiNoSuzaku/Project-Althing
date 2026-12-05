//! Passwords, session tokens, session cookies and the [`AuthUser`] extractor.
//!
//! * Passwords are hashed with Argon2id (the OWASP-recommended defaults) on
//!   Tokio's blocking pool, because hashing is deliberately slow.
//! * A session is a random 256-bit token in an `HttpOnly`, `SameSite=Lax`
//!   cookie. The database stores only its SHA-256 hash.

use std::sync::LazyLock;

use althing_domain::{time::now_ms, user::Password};
use althing_storage::{sessions::NewSession, users::UserRecord};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, HeaderValue, header, request::Parts},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

use crate::{ApiError, AppState};

pub const SESSION_COOKIE: &str = "althing_session";
const SESSION_TTL_SECS: i64 = 30 * 24 * 60 * 60;

// ---------------------------------------------------------------- passwords

/// Hashes a new password with Argon2id.
pub async fn hash_password(password: Password) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.expose().as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(ApiError::internal)
    })
    .await
    .map_err(ApiError::internal)?
}

/// A real Argon2 hash of a random value, checked when the account doesn't
/// exist so that "no such user" and "wrong password" take the same time
/// (otherwise response timing would reveal which usernames exist).
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(&random, &salt)
        .map(|hash| hash.to_string())
        .unwrap_or_default()
});

/// Checks `password` against `stored_hash`. With `None` (unknown account) it
/// still does the full amount of work and returns `false`.
pub async fn verify_password(
    password: Password,
    stored_hash: Option<String>,
) -> Result<bool, ApiError> {
    tokio::task::spawn_blocking(move || {
        let account_exists = stored_hash.is_some();
        let hash = stored_hash.unwrap_or_else(|| DUMMY_HASH.clone());
        let parsed = PasswordHash::new(&hash).map_err(ApiError::internal)?;
        let matches = Argon2::default()
            .verify_password(password.expose().as_bytes(), &parsed)
            .is_ok();
        Ok(account_exists && matches)
    })
    .await
    .map_err(ApiError::internal)?
}

// ---------------------------------------------------------------- tokens

fn new_session_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Hex SHA-256 of a session token: what the database stores.
pub fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Reads the session token from the request's `Cookie` header(s).
pub fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SESSION_COOKIE)
        .map(|(_, value)| value.to_owned())
        .filter(|value| !value.is_empty())
}

// ---------------------------------------------------------------- cookies

fn cookie_header(value: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    let cookie = format!(
        "{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}"
    );
    // Only ASCII from base64url and fixed text: always a valid header value.
    HeaderValue::from_str(&cookie).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// `Set-Cookie` value that removes the session cookie.
pub fn clear_session_cookie(secure: bool) -> HeaderValue {
    cookie_header("", 0, secure)
}

/// Creates a session for `user_id` and returns the `Set-Cookie` header value.
pub async fn start_session(
    state: &AppState,
    user_id: &str,
    headers: &HeaderMap,
) -> Result<HeaderValue, ApiError> {
    let token = new_session_token();
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(255).collect());

    state
        .db()
        .sessions()
        .create(NewSession {
            token_hash: hash_token(&token),
            user_id: user_id.to_owned(),
            expires_at: now_ms() + SESSION_TTL_SECS * 1000,
            user_agent,
        })
        .await?;

    Ok(cookie_header(
        &token,
        SESSION_TTL_SECS,
        state.config().secure_cookies,
    ))
}

// ---------------------------------------------------------------- extractor

/// The logged-in user. Add it as a handler argument to require login; the
/// request is rejected with 401 if there's no valid session.
pub struct AuthUser {
    pub user: UserRecord,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = session_token(&parts.headers).ok_or(ApiError::Unauthorized)?;
        let user = state
            .db()
            .sessions()
            .find_user(&hash_token(&token))
            .await?
            .ok_or(ApiError::Unauthorized)?;
        Ok(Self { user })
    }
}

/// The logged-in user if there is one. For reads that work logged out but
/// change with the viewer (block filtering, "you follow them").
pub struct MaybeAuthUser(pub Option<UserRecord>);

impl MaybeAuthUser {
    /// The viewer's user ID, or `""` when logged out (matches no rows).
    #[must_use]
    pub fn id(&self) -> &str {
        self.0.as_ref().map_or("", |user| user.id.as_str())
    }
}

impl FromRequestParts<AppState> for MaybeAuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Some(token) = session_token(&parts.headers) else {
            return Ok(Self(None));
        };
        let user = state.db().sessions().find_user(&hash_token(&token)).await?;
        Ok(Self(user))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_session_cookie_among_others() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; althing_session=abc123; other=1"),
        );
        assert_eq!(session_token(&headers).as_deref(), Some("abc123"));
    }

    #[test]
    fn tokens_are_unique_and_hash_is_stable() {
        let a = new_session_token();
        let b = new_session_token();
        assert_ne!(a, b);
        assert_eq!(a.len(), 43); // 32 bytes, base64url without padding
        assert_eq!(hash_token(&a), hash_token(&a));
        assert_eq!(hash_token(&a).len(), 64);
    }

    #[tokio::test]
    async fn password_round_trip() {
        let hash = hash_password(Password::parse_new("correct horse battery".into()).unwrap())
            .await
            .unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(
            verify_password(
                Password::for_login("correct horse battery".into()),
                Some(hash.clone())
            )
            .await
            .unwrap()
        );
        assert!(
            !verify_password(Password::for_login("wrong".into()), Some(hash))
                .await
                .unwrap()
        );
        assert!(
            !verify_password(Password::for_login("anything".into()), None)
                .await
                .unwrap()
        );
    }
}
