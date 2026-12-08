use althing_domain::{
    ids::MediaId,
    user::{Bio, DisplayName, Location, Website},
    validation::Validator,
};
use althing_media::{ImageKind, MAX_UPLOAD_BYTES, ProcessedImage};
use althing_storage::{
    graph::{FollowError, FollowList, ListedUser},
    users::{ImageSlot, ProfileUpdate, UserRecord},
};
use axum::{
    Router,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    routing::{get, patch, post},
};

use crate::{
    ApiError, AppState,
    auth::{AuthUser, MaybeAuthUser},
    dto::{
        ApiJson, ApiQuery, CurrentUser, PageQuery, ProfilePage, ProfileView, UpdateProfileRequest,
    },
    routes::read_upload,
};

pub(crate) fn router() -> Router<AppState> {
    // Uploads need a bigger body limit than axum's 2 MB default.
    let upload_limit = DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 64 * 1024);

    Router::new()
        .route("/users/{username}", get(get_profile))
        .route("/users/{username}/follow", post(follow).delete(unfollow))
        .route("/users/{username}/block", post(block).delete(unblock))
        .route("/users/{username}/mute", post(mute).delete(unmute))
        .route("/users/me/muted", get(muted))
        .route("/users/{username}/followers", get(followers))
        .route("/users/{username}/following", get(following))
        .route("/users/me", patch(update_profile))
        .route(
            "/users/me/avatar",
            post(upload_avatar)
                .delete(remove_avatar)
                .layer(upload_limit),
        )
        .route(
            "/users/me/banner",
            post(upload_banner)
                .delete(remove_banner)
                .layer(upload_limit),
        )
}

/// `GET /users/{username}` — a profile with counts and the viewer's
/// relationship to it (username is case-insensitive).
async fn get_profile(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let user = find_user(&state, &username).await?;
    Ok(ApiJson(profile_view(&state, viewer.id(), user).await?))
}

async fn find_user(state: &AppState, username: &str) -> Result<UserRecord, ApiError> {
    state
        .db()
        .users()
        .find_by_username(username)
        .await?
        .ok_or(ApiError::NotFound("user"))
}

async fn profile_view(
    state: &AppState,
    viewer: &str,
    user: UserRecord,
) -> Result<ProfileView, ApiError> {
    let graph = state.db().graph();
    let posts = state.db().posts();
    let (counts, relationship, posts_count) = tokio::try_join!(
        graph.counts(&user.id),
        graph.relationship(viewer, &user.id),
        posts.count_by_author(&user.id),
    )?;
    Ok(ProfileView {
        profile: user.into(),
        followers_count: counts.followers,
        following_count: counts.following,
        posts_count,
        viewer: relationship.into(),
    })
}

/// `POST /users/{username}/follow`
async fn follow(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    state
        .db()
        .graph()
        .follow(&me.id, &them.id)
        .await
        .map_err(|error| match error {
            FollowError::Blocked => ApiError::Forbidden,
            FollowError::SelfFollow => ApiError::BadRequest("You can't follow yourself.".into()),
            FollowError::Storage(error) => error.into(),
        })?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `DELETE /users/{username}/follow`
async fn unfollow(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    state.db().graph().unfollow(&me.id, &them.id).await?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `POST /users/{username}/block` — also removes follows both ways.
async fn block(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    if them.id == me.id {
        return Err(ApiError::BadRequest("You can't block yourself.".into()));
    }
    state.db().graph().block(&me.id, &them.id).await?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `DELETE /users/{username}/block`
async fn unblock(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    state.db().graph().unblock(&me.id, &them.id).await?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `POST /users/{username}/mute` — hide their posts from your feeds and
/// their activity from your notifications. They aren't told.
async fn mute(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    if them.id == me.id {
        return Err(ApiError::BadRequest("You can't mute yourself.".into()));
    }
    state.db().graph().mute(&me.id, &them.id).await?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `DELETE /users/{username}/mute`
async fn unmute(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    Path(username): Path<String>,
) -> Result<ApiJson<ProfileView>, ApiError> {
    let them = find_user(&state, &username).await?;
    state.db().graph().unmute(&me.id, &them.id).await?;
    Ok(ApiJson(profile_view(&state, &me.id, them).await?))
}

/// `GET /users/me/muted?cursor=` — accounts you mute, latest first.
async fn muted(
    State(state): State<AppState>,
    AuthUser { user: me }: AuthUser,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<ProfilePage>, ApiError> {
    let before = parse_list_cursor(query.cursor.as_deref());
    let limit = query.limit();
    let rows = state.db().graph().muted(&me.id, before, limit + 1).await?;
    Ok(ApiJson(list_page(rows, limit)))
}

/// Cursor format: "<listed_at>.<user id>" of the previous page's last row.
fn parse_list_cursor(cursor: Option<&str>) -> Option<(i64, String)> {
    let (time, id) = cursor?.split_once('.')?;
    Some((time.parse().ok()?, id.to_owned()))
}

/// A page from `limit + 1` rows (the extra one says there's more).
fn list_page(mut rows: Vec<ListedUser>, limit: u32) -> ProfilePage {
    let next_cursor = if rows.len() > limit as usize {
        rows.truncate(limit as usize);
        rows.last()
            .map(|row| format!("{}.{}", row.listed_at, row.user.id))
    } else {
        None
    };
    ProfilePage {
        items: rows.into_iter().map(Into::into).collect(),
        next_cursor,
    }
}

/// `GET /users/{username}/followers?cursor=`
async fn followers(
    state: State<AppState>,
    viewer: MaybeAuthUser,
    username: Path<String>,
    query: ApiQuery<PageQuery>,
) -> Result<ApiJson<ProfilePage>, ApiError> {
    follow_list(state, viewer, username, query, FollowList::Followers).await
}

/// `GET /users/{username}/following?cursor=`
async fn following(
    state: State<AppState>,
    viewer: MaybeAuthUser,
    username: Path<String>,
    query: ApiQuery<PageQuery>,
) -> Result<ApiJson<ProfilePage>, ApiError> {
    follow_list(state, viewer, username, query, FollowList::Following).await
}

async fn follow_list(
    State(state): State<AppState>,
    viewer: MaybeAuthUser,
    Path(username): Path<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
    list: FollowList,
) -> Result<ApiJson<ProfilePage>, ApiError> {
    let user = find_user(&state, &username).await?;
    let before = parse_list_cursor(query.cursor.as_deref());
    let limit = query.limit();
    let rows = state
        .db()
        .graph()
        .list(viewer.id(), &user.id, list, before, limit + 1)
        .await?;
    Ok(ApiJson(list_page(rows, limit)))
}

/// `PATCH /users/me` — edit name, bio, location and website.
async fn update_profile(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiJson(request): ApiJson<UpdateProfileRequest>,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    let mut validator = Validator::new();
    let display_name = validator.check(DisplayName::parse(&request.display_name));
    let bio = validator.check(Bio::parse(&request.bio));
    let location = validator.check(Location::parse(&request.location));
    let website = validator.check(Website::parse(&request.website));
    validator.finish().map_err(ApiError::Validation)?;

    let (Some(display_name), Some(bio), Some(location), Some(website)) =
        (display_name, bio, location, website)
    else {
        unreachable!("the validator reported no errors");
    };

    let updated = state
        .db()
        .users()
        .update_profile(
            &user.id,
            ProfileUpdate {
                display_name,
                bio,
                location,
                website,
            },
        )
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(ApiJson(updated.into()))
}

async fn upload_avatar(
    state: State<AppState>,
    auth: AuthUser,
    multipart: Multipart,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    upload_image(state, auth, multipart, ImageSlot::Avatar).await
}

async fn upload_banner(
    state: State<AppState>,
    auth: AuthUser,
    multipart: Multipart,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    upload_image(state, auth, multipart, ImageSlot::Banner).await
}

async fn remove_avatar(
    state: State<AppState>,
    auth: AuthUser,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    replace_image(&state, &auth, ImageSlot::Avatar, None).await
}

async fn remove_banner(
    state: State<AppState>,
    auth: AuthUser,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    replace_image(&state, &auth, ImageSlot::Banner, None).await
}

/// `POST /users/me/{avatar,banner}` — multipart upload with a `file` field.
async fn upload_image(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
    slot: ImageSlot,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    let upload = read_upload(&mut multipart).await?;

    let kind = match slot {
        ImageSlot::Avatar => ImageKind::Avatar,
        ImageSlot::Banner => ImageKind::Banner,
    };
    // Decoding and encoding are CPU-heavy: keep them off the async runtime.
    let processed = tokio::task::spawn_blocking(move || althing_media::process(&upload, kind))
        .await
        .map_err(ApiError::internal)??;

    let folder = match slot {
        ImageSlot::Avatar => "avatars",
        ImageSlot::Banner => "banners",
    };
    let relative = format!("{folder}/{}.{}", MediaId::new(), ProcessedImage::EXTENSION);
    state.media().save(&relative, processed.bytes).await?;

    replace_image(&state, &auth, slot, Some(relative)).await
}

/// Points the profile at a new image (or none) and deletes the old file.
async fn replace_image(
    state: &AppState,
    auth: &AuthUser,
    slot: ImageSlot,
    path: Option<String>,
) -> Result<ApiJson<CurrentUser>, ApiError> {
    let (user, previous) = state
        .db()
        .users()
        .set_image(&auth.user.id, slot, path)
        .await?
        .ok_or(ApiError::Unauthorized)?;

    if let Some(previous) = previous {
        state.media().remove(&previous).await;
    }
    Ok(ApiJson(user.into()))
}
