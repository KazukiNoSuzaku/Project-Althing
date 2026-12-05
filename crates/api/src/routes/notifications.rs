use althing_storage::notifications::NotificationFilter as Filter;
use axum::{
    Router,
    extract::State,
    routing::{get, post},
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{
        ApiJson, ApiQuery, NotificationFilter, NotificationPage, NotificationQuery, ServerEvent,
        UnreadCount,
    },
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/notifications", get(list))
        .route("/notifications/unread-count", get(unread_count))
        .route("/notifications/read", post(mark_read))
}

/// `GET /notifications?filter=all|mentions|follows` — grouped, most recently
/// active first.
async fn list(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<NotificationQuery>,
) -> Result<ApiJson<NotificationPage>, ApiError> {
    let filter = match query.filter {
        NotificationFilter::All => Filter::All,
        NotificationFilter::Mentions => Filter::Mentions,
        NotificationFilter::Follows => Filter::Follows,
    };
    let page = query.page();
    let result = state
        .db()
        .notifications()
        .list(&user.id, filter, page.cursor.as_deref(), page.limit())
        .await?;
    Ok(ApiJson(NotificationPage {
        items: result.items.into_iter().map(Into::into).collect(),
        next_cursor: result.next_cursor,
    }))
}

/// `GET /notifications/unread-count` — for the badge.
async fn unread_count(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
) -> Result<ApiJson<UnreadCount>, ApiError> {
    let count = state.db().notifications().unread_count(&user.id).await?;
    Ok(ApiJson(UnreadCount { count }))
}

/// `POST /notifications/read` — marks everything read, and clears the badge
/// in the user's other tabs too.
async fn mark_read(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
) -> Result<ApiJson<UnreadCount>, ApiError> {
    if state.db().notifications().mark_all_read(&user.id).await? > 0 {
        state.push(
            &user.id,
            &ServerEvent::Notification {
                unread_notifications: 0,
                preview: None,
            },
        );
    }
    Ok(ApiJson(UnreadCount { count: 0 }))
}
