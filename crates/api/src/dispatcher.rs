//! The outbox dispatcher: turns committed domain events into notifications
//! and realtime pushes.
//!
//! Writes record events in the `outbox_events` table in the same transaction
//! as the change itself. This worker picks them up (woken by the writer's
//! commit signal, with a slow timer as a fallback), and for each one:
//!
//! 1. applies it in one transaction that also marks it processed, so its
//!    effects happen exactly once even if the worker crashes and retries;
//! 2. then pushes what changed to the connections of users who are online.
//!
//! Step 2 is best-effort: a client that misses a push catches up from the
//! database when it reconnects.

use std::time::Duration;

use althing_storage::{
    StorageError,
    notifications::{Delivery, Handled, Published},
    outbox::OutboxEvent,
};
use tokio::sync::watch;

use crate::{
    AppState,
    dto::{AuthorView, NewPostView, NotificationPreview, ServerEvent},
};

/// Events read per query.
const BATCH: u32 = 200;

/// Fallback wake-up: retries failed events, and covers events written by
/// another process (such as the seed tool).
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Runs until `shutdown` fires (or its sender is dropped).
pub async fn run(state: AppState, mut shutdown: watch::Receiver<()>) {
    let mut committed = state.db().writer().commit_signal();
    loop {
        match drain(&state).await {
            Ok(0) => {}
            Ok(count) => tracing::debug!(count, "dispatched outbox events"),
            Err(error) => tracing::warn!(%error, "outbox dispatch failed"),
        }
        tokio::select! {
            Ok(()) = committed.changed() => {}
            () = tokio::time::sleep(POLL_INTERVAL) => {}
            _ = shutdown.changed() => break,
        }
    }
    tracing::debug!("outbox dispatcher stopped");
}

/// Processes every pending event. Returns how many were handled. An event
/// that fails is recorded and retried on a later call (up to a limit).
pub async fn drain(state: &AppState) -> Result<usize, StorageError> {
    let mut handled = 0;
    loop {
        let events = state.db().outbox().pending(BATCH).await?;
        let full = events.len() == BATCH as usize;
        let mut failed = 0;
        for event in events {
            match state.db().notifications().handle(&event).await {
                Ok(result) => {
                    handled += 1;
                    deliver(state, result).await;
                }
                Err(error) => {
                    failed += 1;
                    report_failure(state, &event, &error).await;
                }
            }
        }
        // Stop when caught up, or when a whole batch failed (don't spin on it).
        if !full || failed == BATCH as usize {
            return Ok(handled);
        }
    }
}

async fn report_failure(state: &AppState, event: &OutboxEvent, error: &StorageError) {
    tracing::warn!(id = %event.id, kind = %event.kind, attempt = event.attempts + 1, %error, "outbox event failed");
    if let Err(error) = state
        .db()
        .outbox()
        .record_failure(&event.id, &error.to_string())
        .await
    {
        tracing::error!(%error, "couldn't record an outbox failure");
    }
}

async fn deliver(state: &AppState, handled: Handled) {
    for delivery in handled.deliveries {
        if let Err(error) = push_notification(state, delivery).await {
            tracing::warn!(%error, "couldn't push a notification");
        }
    }
    if let Some(published) = handled.published
        && let Err(error) = push_new_post(state, published).await
    {
        tracing::warn!(%error, "couldn't push a new post");
    }
}

async fn push_notification(state: &AppState, delivery: Delivery) -> Result<(), StorageError> {
    if !state.hub().is_online(&delivery.recipient_id) {
        return Ok(());
    }
    let db = state.db();
    let unread_notifications = db
        .notifications()
        .unread_count(&delivery.recipient_id)
        .await?;
    let preview = db
        .users()
        .find_by_id(&delivery.actor_id)
        .await?
        .map(|actor| NotificationPreview {
            kind: delivery.kind.into(),
            actor: actor.into(),
        });
    state.push(
        &delivery.recipient_id,
        &ServerEvent::Notification {
            unread_notifications,
            preview,
        },
    );
    Ok(())
}

/// Tells the author's followers who are online. Asks the database only about
/// online users, so a post by someone with 40,000 followers costs no more
/// than one by someone with 40.
async fn push_new_post(state: &AppState, published: Published) -> Result<(), StorageError> {
    let online = state.hub().online_users();
    if online.is_empty() {
        return Ok(());
    }
    let followers = state
        .db()
        .graph()
        .followers_among(&published.author_id, &online)
        .await?;
    if followers.is_empty() {
        return Ok(());
    }
    let Some(author) = state.db().users().find_by_id(&published.author_id).await? else {
        return Ok(());
    };
    let event = ServerEvent::NewPost {
        post: NewPostView {
            id: published.post_id.clone(),
            author: AuthorView::from(author),
        },
        cursor: published.post_id,
    };
    for follower in followers {
        state.push(&follower, &event);
    }
    Ok(())
}
