//! Stories: post a photo for 24 hours, see who watched.

use althing_domain::{
    ids::StoryId,
    story::{STORY_LIFETIME_MS, StoryCaption},
    time::now_ms,
};
use althing_media::{MAX_UPLOAD_BYTES, ProcessedImage};
use althing_storage::stories::{CreateStoryError, NewStory};
use axum::{
    Router,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{ApiJson, StoryGroup, StoryTray, StoryViewerList, StoryViewerView},
    routes::multipart_error,
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/stories",
            get(tray)
                .post(create)
                .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 64 * 1024)),
        )
        .route("/stories/{id}", delete(remove))
        .route("/stories/{id}/view", post(view))
        .route("/stories/{id}/viewers", get(viewers))
        .route("/users/{username}/stories", get(user_stories))
}

/// `GET /stories` — your stories, then those of people you follow: unseen
/// before seen, most recent first.
async fn tray(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
) -> Result<ApiJson<StoryTray>, ApiError> {
    let records = state.db().stories().tray(&user.id).await?;
    let mut items = StoryGroup::group(&records, &user.id);
    items.sort_by(|a, b| {
        let own = |g: &StoryGroup| g.author.id != user.id;
        own(a)
            .cmp(&own(b))
            .then(a.all_seen.cmp(&b.all_seen))
            .then(b.latest_at().cmp(&a.latest_at()))
    });
    Ok(ApiJson(StoryTray { items }))
}

/// `GET /users/{username}/stories` — one account's live stories (`null`
/// if none), for the ring around their avatar.
async fn user_stories(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<Option<StoryGroup>>, ApiError> {
    let author = state
        .db()
        .users()
        .find_by_username(&username)
        .await?
        .ok_or(ApiError::NotFound("user"))?;
    let records = state.db().stories().by_author(&user.id, &author.id).await?;
    Ok(ApiJson(StoryGroup::group(&records, &user.id).pop()))
}

/// `POST /stories` — multipart: `file` (the photo) and optional `caption`.
async fn create(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    mut multipart: Multipart,
) -> Result<(StatusCode, ApiJson<StoryGroup>), ApiError> {
    state.limits().posts_per_user.hit(&user.id)?;
    let mut upload = None;
    let mut caption = String::new();
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("file") => upload = Some(field.bytes().await.map_err(multipart_error)?),
            Some("caption") => caption = field.text().await.map_err(multipart_error)?,
            _ => {}
        }
    }
    let caption = StoryCaption::parse(&caption).map_err(|e| ApiError::Validation(vec![e]))?;
    let upload = upload.ok_or_else(|| ApiError::BadRequest("No image was uploaded.".into()))?;
    let image = tokio::task::spawn_blocking(move || althing_media::process_story_image(&upload))
        .await
        .map_err(ApiError::internal)??;

    let id = StoryId::new().to_string();
    let image_path = format!("stories/{id}.{}", ProcessedImage::EXTENSION);
    let (width, height) = (image.image.width, image.image.height);
    state.media().save(&image_path, image.image.bytes).await?;
    let now = now_ms();
    let created = state
        .db()
        .stories()
        .create(NewStory {
            id,
            author_id: user.id.clone(),
            image_path: image_path.clone(),
            width,
            height,
            blurhash: image.blurhash,
            caption: caption.as_str().to_owned(),
            created_at: now,
            expires_at: now + STORY_LIFETIME_MS,
        })
        .await;
    match created {
        Ok(()) => {}
        Err(error) => {
            state.media().remove(&image_path).await;
            return Err(match error {
                CreateStoryError::TooMany => ApiError::Conflict(
                    "You have too many stories up. Delete one or wait for one to expire.".into(),
                ),
                CreateStoryError::Storage(error) => error.into(),
            });
        }
    }
    let records = state.db().stories().by_author(&user.id, &user.id).await?;
    let group = StoryGroup::group(&records, &user.id)
        .pop()
        .ok_or_else(|| ApiError::internal("new story not found"))?;
    Ok((StatusCode::CREATED, ApiJson(group)))
}

/// `POST /stories/{id}/view` — mark a story seen (no-op for your own).
async fn view(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.db().stories().get(&user.id, &id).await?.is_none() {
        return Err(ApiError::NotFound("story"));
    }
    state.db().stories().mark_viewed(&user.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /stories/{id}/viewers` — who saw your story, most recent first.
async fn viewers(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<StoryViewerList>, ApiError> {
    let viewers = state
        .db()
        .stories()
        .viewers(&user.id, &id)
        .await?
        .ok_or(ApiError::NotFound("story"))?;
    Ok(ApiJson(StoryViewerList {
        items: viewers.into_iter().map(StoryViewerView::from).collect(),
    }))
}

/// `DELETE /stories/{id}` — take down your story before it expires.
async fn remove(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let path = state
        .db()
        .stories()
        .delete(&user.id, &id)
        .await?
        .ok_or(ApiError::NotFound("story"))?;
    state.media().remove(&path).await;
    Ok(StatusCode::NO_CONTENT)
}
