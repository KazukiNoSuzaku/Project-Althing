//! Muted words and reports. (Muting accounts lives with the other
//! relationship routes, under `/users`.)

use althing_domain::{
    ids::PostId,
    safety::{MutedWord, ReportDetails},
};
use althing_storage::safety::{MuteWordError, NewReport, ReportSubject};
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{ApiJson, MuteWordRequest, MutedWordList, ReportKind, ReportRequest},
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/settings/muted-words", get(list_words).post(mute_word))
        .route("/settings/muted-words/{word}", delete(unmute_word))
        .route("/reports", post(report))
}

/// `GET /settings/muted-words` — newest first.
async fn list_words(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
) -> Result<ApiJson<MutedWordList>, ApiError> {
    words(&state, &user.id).await.map(ApiJson)
}

async fn words(state: &AppState, user: &str) -> Result<MutedWordList, ApiError> {
    let records = state.db().safety().muted_words(user).await?;
    Ok(MutedWordList {
        items: records.into_iter().map(Into::into).collect(),
    })
}

/// `POST /settings/muted-words` — returns the updated list.
async fn mute_word(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiJson(request): ApiJson<MuteWordRequest>,
) -> Result<(StatusCode, ApiJson<MutedWordList>), ApiError> {
    let word = MutedWord::parse(&request.word).map_err(|e| ApiError::Validation(vec![e]))?;
    state
        .db()
        .safety()
        .mute_word(&user.id, &word)
        .await
        .map_err(|error| match error {
            MuteWordError::TooMany => ApiError::field(
                "word",
                format!(
                    "You can mute up to {} words. Remove some first.",
                    althing_domain::safety::MAX_MUTED_WORDS
                ),
            ),
            MuteWordError::Storage(error) => error.into(),
        })?;
    Ok((StatusCode::CREATED, ApiJson(words(&state, &user.id).await?)))
}

/// `DELETE /settings/muted-words/{word}`
async fn unmute_word(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(word): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.db().safety().unmute_word(&user.id, &word).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /reports` — flag a post or an account for moderators. The reporter
/// isn't revealed to the person reported.
async fn report(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiJson(request): ApiJson<ReportRequest>,
) -> Result<StatusCode, ApiError> {
    let details =
        ReportDetails::parse(&request.details).map_err(|e| ApiError::Validation(vec![e]))?;
    let (subject, subject_id) = match request.kind {
        ReportKind::Post => {
            if request.id.parse::<PostId>().is_err() {
                return Err(ApiError::NotFound("post"));
            }
            let post = state
                .db()
                .posts()
                .get(&user.id, &request.id)
                .await?
                .filter(|post| post.deleted_at.is_none())
                .ok_or(ApiError::NotFound("post"))?;
            if post.author_id == user.id {
                return Err(ApiError::BadRequest(
                    "You can't report your own post.".into(),
                ));
            }
            (ReportSubject::Post, post.id)
        }
        ReportKind::User => {
            let them = state
                .db()
                .users()
                .find_by_username(&request.id)
                .await?
                .ok_or(ApiError::NotFound("user"))?;
            if them.id == user.id {
                return Err(ApiError::BadRequest("You can't report yourself.".into()));
            }
            (ReportSubject::User, them.id)
        }
    };
    state
        .db()
        .safety()
        .report(NewReport {
            reporter_id: user.id.clone(),
            subject,
            subject_id,
            reason: request.reason.into(),
            details,
        })
        .await?;
    tracing::info!(reporter = %user.id, kind = ?request.kind, "report filed");
    Ok(StatusCode::NO_CONTENT)
}
