use althing_domain::{
    ids::MediaId,
    user::{Bio, DisplayName, Location, Website},
    validation::Validator,
};
use althing_media::{ImageKind, MAX_UPLOAD_BYTES, ProcessedImage};
use althing_storage::users::{ImageSlot, ProfileUpdate};
use axum::{
    Router,
    extract::{DefaultBodyLimit, Multipart, Path, State, multipart::MultipartError},
    http::StatusCode,
    routing::{get, patch, post},
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{ApiJson, CurrentUser, PublicProfile, UpdateProfileRequest},
};

pub(crate) fn router() -> Router<AppState> {
    // Uploads need a bigger body limit than axum's 2 MB default.
    let upload_limit = DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 64 * 1024);

    Router::new()
        .route("/users/{username}", get(get_profile))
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

/// `GET /users/{username}` — a public profile (username is case-insensitive).
async fn get_profile(
    State(state): State<AppState>,
    Path(username): Path<String>,
) -> Result<ApiJson<PublicProfile>, ApiError> {
    let user = state
        .db()
        .users()
        .find_by_username(&username)
        .await?
        .ok_or(ApiError::NotFound("user"))?;
    Ok(ApiJson(user.into()))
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
    let mut upload = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() == Some("file") {
            upload = Some(field.bytes().await.map_err(multipart_error)?);
            break;
        }
    }
    let upload = upload.ok_or_else(|| ApiError::BadRequest("No image was uploaded.".into()))?;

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

fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::PayloadTooLarge
    } else {
        ApiError::BadRequest(error.body_text())
    }
}
