//! CSRF protection.
//!
//! Two layers:
//! 1. The session cookie is `SameSite=Lax`, so browsers don't attach it to
//!    cross-site POST/PATCH/DELETE requests.
//! 2. Every request that changes data must carry the `X-Althing-CSRF` header.
//!    A page on another site can't add custom headers to a cross-origin
//!    request without a CORS preflight, which this server never approves.
//!    Our own frontend adds the header to every request.

use axum::{extract::Request, middleware::Next, response::Response};

use crate::ApiError;

pub const CSRF_HEADER: &str = "x-althing-csrf";

pub(crate) async fn require_csrf_header(
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !request.method().is_safe() && !request.headers().contains_key(CSRF_HEADER) {
        return Err(ApiError::CsrfRejected);
    }
    Ok(next.run(request).await)
}
