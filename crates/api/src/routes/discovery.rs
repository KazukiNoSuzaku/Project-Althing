//! Search, hashtags, trends and who to follow.

use std::collections::HashMap;

use althing_domain::time::now_ms;
use althing_search::{Hits, PostOrder};
use althing_storage::posts::Timeline;
use axum::{
    Router,
    extract::{Path, State},
    routing::get,
};
use serde::Deserialize;

use crate::{
    ApiError, AppState,
    auth::{AuthUser, MaybeAuthUser},
    dto::{
        AccountSuggestion, AccountSuggestionList, ApiJson, ApiQuery, AuthorView, HashtagList,
        HashtagView, ListedProfile, PageQuery, PostPage, PostView, SearchKind, SearchQuery,
        SearchResults, SearchSuggestions, TrendList, TrendView,
    },
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/search", get(search))
        .route("/search/suggest", get(suggest))
        .route("/hashtags", get(hashtags))
        .route("/hashtags/{tag}", get(hashtag))
        .route("/hashtags/{tag}/posts", get(hashtag_posts))
        .route("/trends", get(trends))
        .route("/suggestions/accounts", get(suggested_accounts))
}

/// Longest query looked at.
const MAX_QUERY_CHARS: usize = 100;
/// People and hashtags suggested while typing.
const SUGGESTIONS: usize = 5;

fn clean_query(q: &str) -> String {
    q.trim().chars().take(MAX_QUERY_CHARS).collect()
}

/// A hashtag as typed (`#Rust`, `rust`) in stored form (`rust`), if valid.
fn normalize_tag(input: &str) -> Option<String> {
    let tag = input.trim().trim_start_matches('#').to_lowercase();
    (!tag.is_empty()
        && tag.chars().count() <= althing_domain::post::MAX_HASHTAG_CHARS
        && tag.chars().all(|c| c.is_alphanumeric() || c == '_'))
    .then_some(tag)
}

async fn run_search<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, althing_search::SearchError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)
}

/// `GET /search?q=&type=top|latest|people&cursor=` — the cursor is an offset.
async fn search(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    ApiQuery(query): ApiQuery<SearchQuery>,
) -> Result<ApiJson<SearchResults>, ApiError> {
    let q = clean_query(&query.q);
    let offset: usize = query
        .cursor
        .as_deref()
        .and_then(|cursor| cursor.parse().ok())
        .unwrap_or(0);
    let limit = PageQuery {
        cursor: None,
        limit: query.limit,
    }
    .limit() as usize;
    let mut results = SearchResults {
        posts: Vec::new(),
        people: Vec::new(),
        next_cursor: None,
    };
    if q.is_empty() {
        return Ok(ApiJson(results));
    }

    let index = state.discovery().search();
    let hits: Hits = match query.kind {
        SearchKind::People => run_search(move || index.search_users(&q, offset, limit)).await?,
        kind => {
            let order = if kind == SearchKind::Latest {
                PostOrder::Latest
            } else {
                PostOrder::Top
            };
            let now = now_ms();
            run_search(move || index.search_posts(&q, order, offset, limit, now)).await?
        }
    };
    if hits.more {
        results.next_cursor = Some((offset + limit).to_string());
    }
    // Load from the database: drops what was deleted or blocked since.
    match query.kind {
        SearchKind::People => {
            results.people = state
                .db()
                .graph()
                .listed(viewer.id(), &hits.ids)
                .await?
                .into_iter()
                .map(ListedProfile::from)
                .collect();
        }
        _ => {
            // Muted accounts stay out of results; muted words don't apply
            // (searching for something is asking to see it).
            let filter = state.db().safety().filter(viewer.id()).await?;
            results.posts = state
                .db()
                .posts()
                .get_many(viewer.id(), &hits.ids)
                .await?
                .into_iter()
                .filter(|post| post.deleted_at.is_none() && !filter.mutes_user(&post.author_id))
                .map(PostView::from)
                .collect();
        }
    }
    Ok(ApiJson(results))
}

#[derive(Debug, Deserialize)]
struct PrefixQuery {
    #[serde(default)]
    q: String,
}

/// `GET /search/suggest?q=` — people and hashtags for the search box.
/// A query starting with '#' only suggests hashtags.
async fn suggest(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    ApiQuery(query): ApiQuery<PrefixQuery>,
) -> Result<ApiJson<SearchSuggestions>, ApiError> {
    let q = clean_query(&query.q);
    let mut suggestions = SearchSuggestions {
        people: Vec::new(),
        hashtags: Vec::new(),
    };
    if q.is_empty() {
        return Ok(ApiJson(suggestions));
    }
    if let Some(prefix) = normalize_tag(&q) {
        suggestions.hashtags = state
            .db()
            .discovery()
            .hashtags(&prefix, SUGGESTIONS as u32)
            .await?
            .into_iter()
            .map(Into::into)
            .collect();
    }
    if !q.starts_with('#') {
        let index = state.discovery().search();
        let hits = run_search(move || index.search_users(&q, 0, SUGGESTIONS)).await?;
        suggestions.people = state
            .db()
            .graph()
            .listed(viewer.id(), &hits.ids)
            .await?
            .into_iter()
            .map(|listed| AuthorView::from(listed.user))
            .collect();
    }
    Ok(ApiJson(suggestions))
}

/// `GET /hashtags?q=` — hashtags starting with `q`, most used first (for
/// the composer's autocomplete).
async fn hashtags(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<PrefixQuery>,
) -> Result<ApiJson<HashtagList>, ApiError> {
    let items = match normalize_tag(&query.q) {
        Some(prefix) => state
            .db()
            .discovery()
            .hashtags(&prefix, 8)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
        None => Vec::new(),
    };
    Ok(ApiJson(HashtagList { items }))
}

/// `GET /hashtags/{tag}` — a hashtag's post count (0 if unused).
async fn hashtag(
    State(state): State<AppState>,
    Path(tag): Path<String>,
) -> Result<ApiJson<HashtagView>, ApiError> {
    let tag = normalize_tag(&tag).ok_or(ApiError::NotFound("hashtag"))?;
    let record = state.db().discovery().hashtag(&tag).await?;
    Ok(ApiJson(HashtagView {
        post_count: record.map_or(0, |r| r.post_count),
        tag,
    }))
}

/// `GET /hashtags/{tag}/posts?cursor=` — posts with the hashtag, newest first.
async fn hashtag_posts(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    Path(tag): Path<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    let tag = normalize_tag(&tag).ok_or(ApiError::NotFound("hashtag"))?;
    super::posts::page(&state, &viewer, Timeline::Hashtag(&tag), &query).await
}

#[derive(Debug, Deserialize)]
struct LimitQuery {
    limit: Option<usize>,
}

/// `GET /trends?limit=` — hashtags that are up today, as of the last
/// analytics snapshot.
async fn trends(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<LimitQuery>,
) -> Result<ApiJson<TrendList>, ApiError> {
    let limit = query.limit.unwrap_or(10).clamp(1, 30);
    let cached = state.discovery().trends();
    let tags: Vec<String> = cached.iter().map(|t| t.tag.clone()).collect();
    // Current counts; a tag whose posts were all deleted since disappears.
    let counts: HashMap<String, i64> = state
        .db()
        .discovery()
        .hashtags_by_name(&tags)
        .await?
        .into_iter()
        .map(|r| (r.tag, r.post_count))
        .collect();
    let items = cached
        .iter()
        .filter_map(|trend| {
            Some(TrendView {
                post_count: *counts.get(&trend.tag)?,
                tag: trend.tag.clone(),
                posts_today: trend.day,
                rising: trend.rising(),
            })
        })
        .take(limit)
        .collect();
    Ok(ApiJson(TrendList {
        items,
        as_of: state.discovery().analytics().info().map(|i| i.taken_at),
    }))
}

/// `GET /suggestions/accounts?limit=` — who to follow: accounts your
/// follows follow, then popular ones.
async fn suggested_accounts(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<LimitQuery>,
) -> Result<ApiJson<AccountSuggestionList>, ApiError> {
    let limit = query.limit.unwrap_or(3).clamp(1, 20);
    let analytics = state.discovery().analytics();
    let viewer = user.id.clone();
    // Extra candidates: some are filtered out below (followed since the
    // snapshot, blocked).
    let candidates =
        tokio::task::spawn_blocking(move || analytics.suggested_accounts(&viewer, limit * 3 + 10))
            .await
            .map_err(ApiError::internal)?
            .map_err(ApiError::internal)?;

    let ids: Vec<String> = candidates.iter().map(|c| c.user_id.clone()).collect();
    let mut allowed = state.db().discovery().suggestable(&user.id, &ids).await?;
    allowed.truncate(limit);
    let mut profiles: HashMap<String, ListedProfile> = state
        .db()
        .graph()
        .listed(&user.id, &allowed)
        .await?
        .into_iter()
        .map(|listed| (listed.user.id.clone(), ListedProfile::from(listed)))
        .collect();

    let via_ids: Vec<String> = candidates
        .iter()
        .filter(|c| allowed.contains(&c.user_id))
        .filter_map(|c| c.via.clone())
        .collect();
    let via: HashMap<String, AuthorView> = state
        .db()
        .graph()
        .listed(&user.id, &via_ids)
        .await?
        .into_iter()
        .map(|listed| (listed.user.id.clone(), AuthorView::from(listed.user)))
        .collect();

    let items = candidates
        .into_iter()
        .filter_map(|candidate| {
            let listed = profiles.remove(&candidate.user_id)?;
            Some(AccountSuggestion {
                profile: listed.profile,
                viewer: listed.viewer,
                mutuals: candidate.mutuals,
                followed_by: candidate.via.and_then(|id| via.get(&id).cloned()),
            })
        })
        .collect();
    Ok(ApiJson(AccountSuggestionList { items }))
}
