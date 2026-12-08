//! Link previews for the composer.

use althing_domain::post::extract_first_link;
use axum::{
    Router,
    extract::{Query, State},
    routing::get,
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{ApiJson, LinkPreviewView},
};

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/link-preview", get(link_preview))
}

#[derive(Debug, serde::Deserialize)]
struct PreviewQuery {
    url: String,
}

/// `GET /link-preview?url=` — the card a post linking `url` would show, or
/// `null`. Fetching goes through the same SSRF-safe client as posts.
async fn link_preview(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Query(query): Query<PreviewQuery>,
) -> Result<ApiJson<Option<LinkPreviewView>>, ApiError> {
    // Only URLs a post could link, spelled the way a post would store them,
    // so the composer's preview and the published post share one row.
    let url = extract_first_link(&query.url)
        .filter(|url| *url == query.url)
        .ok_or_else(|| ApiError::BadRequest("That isn't a link Althing can preview.".into()))?;
    state.limits().previews_per_user.hit(&user.id)?;
    let record = crate::links::preview(&state, &url).await?;
    Ok(ApiJson(record.and_then(LinkPreviewView::new)))
}
