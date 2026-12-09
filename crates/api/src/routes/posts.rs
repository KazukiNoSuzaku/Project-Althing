use althing_domain::{
    ids::{MediaId, PostId},
    post::{
        AltText, MAX_IMAGES_PER_POST, MAX_POSTS_PER_THREAD, PostBody, extract_first_link,
        extract_hashtags, extract_mentions,
    },
    validation::Validator,
};
use althing_media::{MAX_UPLOAD_BYTES, ProcessedImage};
use althing_storage::{
    engagement::{ReactError, Reaction},
    media::NewMedia,
    posts::{CreatePostError, DeletePostError, NewPost, PostRecord, Timeline},
};
use axum::{
    Router,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::StatusCode,
    routing::{get, post},
};

use std::collections::HashMap;

use althing_ranking::Reason;

use crate::{
    ApiError, AppState,
    auth::{AuthUser, MaybeAuthUser},
    dto::{
        ApiJson, ApiQuery, CreatePostsRequest, CreatedPosts, EngagementView, FeedItem, FeedReason,
        FeedReasonKind, MediaView, PageQuery, PostPage, ThreadView,
    },
    foryou,
    routes::read_upload,
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/media",
            post(upload_media).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 64 * 1024)),
        )
        .route("/posts", post(create_posts))
        .route("/posts/{id}", get(get_thread).delete(delete_post))
        .route("/posts/{id}/like", post(like).delete(unlike))
        .route("/posts/{id}/repost", post(repost).delete(unrepost))
        .route("/posts/{id}/bookmark", post(bookmark).delete(unbookmark))
        .route("/bookmarks", get(bookmarks))
        .route("/users/{username}/posts", get(user_posts))
        .route("/feed/following", get(following_feed))
        .route("/feed/latest", get(latest_feed))
        .route("/feed/for-you", get(for_you_feed))
}

/// `POST /media` — upload one image for a post (multipart `file` field).
/// Returns its ID, to pass when creating the post.
async fn upload_media(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    mut multipart: Multipart,
) -> Result<(StatusCode, ApiJson<MediaView>), ApiError> {
    let upload = read_upload(&mut multipart).await?;
    let image = tokio::task::spawn_blocking(move || althing_media::process_post_image(&upload))
        .await
        .map_err(ApiError::internal)??;

    let id = MediaId::new().to_string();
    let full_path = format!("posts/{id}.{}", ProcessedImage::EXTENSION);
    let feed_path = format!("posts/{id}_feed.{}", ProcessedImage::EXTENSION);
    let (width, height) = (image.full.width, image.full.height);
    state.media().save(&full_path, image.full.bytes).await?;
    state.media().save(&feed_path, image.feed.bytes).await?;

    let record = state
        .db()
        .media()
        .create(NewMedia {
            id,
            owner_id: user.id,
            full_path,
            feed_path,
            width,
            height,
            blurhash: image.blurhash,
        })
        .await?;
    Ok((StatusCode::CREATED, ApiJson(record.into())))
}

/// `POST /posts` — publish a post or a thread, optionally as a reply.
async fn create_posts(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiJson(request): ApiJson<CreatePostsRequest>,
) -> Result<(StatusCode, ApiJson<CreatedPosts>), ApiError> {
    if request.posts.is_empty() {
        return Err(ApiError::BadRequest("Nothing to post.".into()));
    }
    if request.posts.len() > MAX_POSTS_PER_THREAD {
        return Err(ApiError::BadRequest(format!(
            "A thread can have at most {MAX_POSTS_PER_THREAD} posts."
        )));
    }
    if let Some(client_id) = &request.client_id
        && (client_id.is_empty()
            || client_id.len() > 64
            || !client_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    {
        return Err(ApiError::BadRequest(
            "client_id must be 1–64 letters, digits, '-' or '_'.".into(),
        ));
    }
    for id in [&request.reply_to, &request.quote_of].into_iter().flatten() {
        if id.parse::<PostId>().is_err() {
            return Err(ApiError::NotFound("post"));
        }
    }

    // Validate every post up front so the composer can mark all problems.
    let mut validator = Validator::new();
    let mut drafts = Vec::with_capacity(request.posts.len());
    for (index, draft) in request.posts.into_iter().enumerate() {
        if draft.media.len() > MAX_IMAGES_PER_POST {
            validator.push(
                althing_domain::validation::ValidationError::new(
                    "media",
                    format!("A post can have at most {MAX_IMAGES_PER_POST} images."),
                )
                .at(format!("posts.{index}.media")),
            );
            continue;
        }
        let body = validator.check(
            PostBody::parse(&draft.body, !draft.media.is_empty())
                .map_err(|e| e.at(format!("posts.{index}.body"))),
        );
        let mut media = Vec::with_capacity(draft.media.len());
        for (position, item) in draft.media.into_iter().enumerate() {
            let alt = validator.check(
                AltText::parse(&item.alt)
                    .map_err(|e| e.at(format!("posts.{index}.media.{position}.alt"))),
            );
            if let Some(alt) = alt {
                media.push((item.id, alt));
            }
        }
        if let Some(body) = body {
            let mentions = extract_mentions(body.as_str());
            let hashtags = extract_hashtags(body.as_str());
            let link_url = extract_first_link(body.as_str());
            drafts.push(NewPost {
                body,
                media,
                mentions,
                hashtags,
                link_url,
            });
        }
    }
    validator.finish().map_err(ApiError::Validation)?;

    // Charged only for a real publish: an invalid request costs nothing,
    // and a retry of one that went through (same client_id) only gets the
    // earlier posts back.
    let retry = match &request.client_id {
        Some(client_id) => {
            state
                .db()
                .posts()
                .client_id_used(&user.id, client_id)
                .await?
        }
        None => false,
    };
    if !retry {
        state.limits().posts_per_user.hit(&user.id)?;
    }

    let ids = state
        .db()
        .posts()
        .create_thread(
            &user.id,
            request.reply_to,
            request.quote_of,
            request.reply_policy.into(),
            request.client_id,
            drafts,
        )
        .await
        .map_err(|error| match error {
            CreatePostError::ParentNotFound => {
                ApiError::Conflict("That post was deleted, so you can't reply to it.".into())
            }
            CreatePostError::Blocked => ApiError::Forbidden,
            CreatePostError::RepliesRestricted => ApiError::NotAllowed(
                "The author limited who can reply to this conversation.".into(),
            ),
            CreatePostError::QuoteNotFound => {
                ApiError::Conflict("The post you're quoting is no longer available.".into())
            }
            CreatePostError::MediaNotFound { post } => ApiError::field(
                "media",
                format!(
                    "An image in post {} is no longer available. Remove it and add it again.",
                    post + 1
                ),
            ),
            CreatePostError::Storage(error) => error.into(),
        })?;

    let posts = state.db().posts().get_many(&user.id, &ids).await?;
    if posts.iter().any(|post| post.link_url.is_some()) {
        state.links().wake();
    }
    Ok((StatusCode::CREATED, ApiJson(CreatedPosts::new(posts))))
}

/// `GET /posts/{id}` — a post with its conversation.
async fn get_thread(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<ThreadView>, ApiError> {
    if id.parse::<PostId>().is_err() {
        return Err(ApiError::NotFound("post"));
    }
    let thread = state
        .db()
        .posts()
        .thread(viewer.id(), &id)
        .await?
        .ok_or(ApiError::NotFound("post"))?;
    Ok(ApiJson(thread.into()))
}

/// `DELETE /posts/{id}` — delete one of your own posts.
async fn delete_post(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let files = state
        .db()
        .posts()
        .delete(&user.id, &id)
        .await
        .map_err(|error| match error {
            DeletePostError::NotFound => ApiError::NotFound("post"),
            DeletePostError::NotAuthor => ApiError::Forbidden,
            DeletePostError::Storage(error) => error.into(),
        })?;
    for file in files {
        state.media().remove(&file).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

// Not `#[serde(flatten)]` with `PageQuery`: flattening makes the query-string
// decoder treat every value as a string, so `limit=2` would be rejected.
#[derive(Debug, serde::Deserialize)]
struct ProfileTimelineQuery {
    #[serde(default)]
    tab: ProfileTab,
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Debug, Default, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum ProfileTab {
    #[default]
    Posts,
    Replies,
    Media,
    Likes,
}

/// `GET /users/{username}/posts?tab=posts|replies|media&cursor=`
async fn user_posts(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    Path(username): Path<String>,
    ApiQuery(query): ApiQuery<ProfileTimelineQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    let author = state
        .db()
        .users()
        .find_by_username(&username)
        .await?
        .ok_or(ApiError::NotFound("user"))?;
    let timeline = match query.tab {
        ProfileTab::Posts => Timeline::AuthorPosts(&author.id),
        ProfileTab::Replies => Timeline::AuthorReplies(&author.id),
        ProfileTab::Media => Timeline::AuthorMedia(&author.id),
        ProfileTab::Likes => Timeline::AuthorLikes(&author.id),
    };
    let paging = PageQuery {
        cursor: query.cursor,
        limit: query.limit,
    };
    page(&state, &viewer, timeline, &paging).await
}

/// `GET /feed/following` — you and the accounts you follow, newest first.
async fn following_feed(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    page(
        &state,
        &MaybeAuthUser(Some(user)),
        Timeline::Following,
        &query,
    )
    .await
}

/// `GET /feed/latest` — every top-level post, newest first. (Phase 3
/// replaces this with a ranked "For you" feed.)
async fn latest_feed(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    page(&state, &viewer, Timeline::Latest, &query).await
}

pub(super) async fn page(
    state: &AppState,
    viewer: &MaybeAuthUser,
    timeline: Timeline<'_>,
    query: &PageQuery,
) -> Result<ApiJson<PostPage>, ApiError> {
    let page = state
        .db()
        .posts()
        .timeline(
            viewer.id(),
            timeline,
            query.cursor.as_deref(),
            query.limit(),
        )
        .await?;
    Ok(ApiJson(PostPage {
        items: page.entries.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
    }))
}

/// `GET /feed/for-you?cursor=` — ranked posts from your network and
/// beyond. The cursor is `session:offset`; without one, a new session is
/// ranked (pull to refresh).
async fn for_you_feed(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    let limit = query.limit() as usize;
    let parsed = query.cursor.as_deref().and_then(|cursor| {
        let (session, offset) = cursor.split_once(':')?;
        Some((session.to_owned(), offset.parse::<usize>().ok()?))
    });
    let (session, offset) = match parsed {
        Some((id, offset)) => match state.for_you().session(&user.id, &id) {
            Some(session) => (session, offset),
            // Expired: rank again, and carry on from about the same depth.
            None => (foryou::build(&state, &user.id).await?, offset),
        },
        None => (foryou::build(&state, &user.id).await?, 0),
    };

    let slice = session.items.get(offset..).unwrap_or_default();
    let slice = &slice[..slice.len().min(limit)];
    let ids: Vec<String> = slice.iter().map(|r| r.post_id.clone()).collect();
    // Loaded now: drops what was deleted, blocked or muted since ranking
    // (muted accounts are left out of ranking; muted words are caught here).
    let filter = state.db().safety().filter(&user.id).await?;
    let mut posts: HashMap<String, PostRecord> = state
        .db()
        .posts()
        .get_many(&user.id, &ids)
        .await?
        .into_iter()
        .filter(|post| post.deleted_at.is_none() && !filter.hides(post))
        .map(|post| (post.id.clone(), post))
        .collect();

    let liker_ids: Vec<String> = slice
        .iter()
        .filter_map(|r| match &r.reason {
            Some(Reason::LikedBy(id)) => Some(id.clone()),
            _ => None,
        })
        .collect();
    let likers: HashMap<String, String> = state
        .db()
        .graph()
        .listed(&user.id, &liker_ids)
        .await?
        .into_iter()
        .map(|listed| (listed.user.id, listed.user.username))
        .collect();

    let items = slice
        .iter()
        .filter_map(|ranked| {
            let post = posts.remove(&ranked.post_id)?;
            let reason = match &ranked.reason {
                None => None,
                Some(Reason::LikedBy(id)) => Some(FeedReason {
                    kind: FeedReasonKind::LikedBy,
                    username: likers.get(id).cloned(),
                    tag: None,
                }),
                Some(Reason::Topic(tag)) => Some(FeedReason {
                    kind: FeedReasonKind::Topic,
                    username: None,
                    tag: Some(tag.clone()),
                }),
                Some(Reason::Popular) => Some(FeedReason {
                    kind: FeedReasonKind::Popular,
                    username: None,
                    tag: None,
                }),
            };
            Some(FeedItem {
                post: post.into(),
                reposted_by: None,
                reason,
            })
        })
        .collect();
    let next = offset + slice.len();
    Ok(ApiJson(PostPage {
        items,
        next_cursor: (next < session.items.len()).then(|| format!("{}:{next}", session.id)),
    }))
}

/// `GET /bookmarks` — your saved posts, most recently saved first.
async fn bookmarks(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<PostPage>, ApiError> {
    page(
        &state,
        &MaybeAuthUser(Some(user)),
        Timeline::Bookmarks,
        &query,
    )
    .await
}

macro_rules! reaction_handlers {
    ($on:ident, $off:ident, $reaction:expr) => {
        async fn $on(
            state: State<AppState>,
            auth: AuthUser,
            id: Path<String>,
        ) -> Result<ApiJson<EngagementView>, ApiError> {
            react(state, auth, id, $reaction, true).await
        }

        async fn $off(
            state: State<AppState>,
            auth: AuthUser,
            id: Path<String>,
        ) -> Result<ApiJson<EngagementView>, ApiError> {
            react(state, auth, id, $reaction, false).await
        }
    };
}

reaction_handlers!(like, unlike, Reaction::Like);
reaction_handlers!(repost, unrepost, Reaction::Repost);
reaction_handlers!(bookmark, unbookmark, Reaction::Bookmark);

/// `POST` turns a reaction on, `DELETE` turns it off; both are idempotent
/// and return the post's fresh counters.
async fn react(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    reaction: Reaction,
    on: bool,
) -> Result<ApiJson<EngagementView>, ApiError> {
    if id.parse::<PostId>().is_err() {
        return Err(ApiError::NotFound("post"));
    }
    let engagement = state
        .db()
        .engagement()
        .set(&user.id, &id, reaction, on)
        .await
        .map_err(|error| match error {
            ReactError::NotFound => ApiError::NotFound("post"),
            ReactError::Storage(error) => error.into(),
        })?;
    Ok(ApiJson(engagement.into()))
}
