//! Request and response bodies.
//!
//! Every type marked `#[ts(export)]` is also generated as a TypeScript type in
//! `web/src/api/generated/` when `cargo test` runs, so the frontend and the
//! backend can't drift apart.

use althing_storage::{
    engagement::Engagement,
    graph::{ListedUser, Relationship},
    media::MediaRecord,
    notifications::{NotificationActor, NotificationKind as Kind, NotificationRecord},
    posts::{FeedEntry, PostRecord, Thread},
    users::UserRecord,
};
use axum::{
    extract::{FromRequest, FromRequestParts},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ApiError;

/// `axum::Json`, but malformed bodies produce our JSON error format.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct ApiJson<T>(pub T);

impl<T: Serialize> IntoResponse for ApiJson<T> {
    fn into_response(self) -> axum::response::Response {
        axum::Json(self.0).into_response()
    }
}

/// `axum::extract::Query`, but a bad query string produces our JSON error format.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub struct ApiQuery<T>(pub T);

// ---------------------------------------------------------------- errors

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ApiErrorBody {
    pub error: ApiErrorDetail,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ApiErrorDetail {
    /// Stable, machine-readable error code, e.g. `validation`.
    pub code: String,
    /// Message safe to show to users.
    pub message: String,
    /// Per-field problems (empty unless `code` is `validation`).
    pub fields: Vec<FieldError>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

// ---------------------------------------------------------------- users

/// A profile as anyone can see it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PublicProfile {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub location: String,
    pub website: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub joined_at: i64,
}

/// The logged-in user: their public profile plus private account details.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct CurrentUser {
    pub profile: PublicProfile,
    pub email: String,
}

pub(crate) fn media_url(path: Option<String>) -> Option<String> {
    path.map(|path| format!("/media/{path}"))
}

impl From<UserRecord> for PublicProfile {
    fn from(user: UserRecord) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            bio: user.bio,
            location: user.location,
            website: user.website,
            avatar_url: media_url(user.avatar_path),
            banner_url: media_url(user.banner_path),
            joined_at: user.created_at,
        }
    }
}

impl From<UserRecord> for CurrentUser {
    fn from(user: UserRecord) -> Self {
        let email = user.email.clone();
        Self {
            profile: user.into(),
            email,
        }
    }
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct UpdateProfileRequest {
    pub display_name: String,
    pub bio: String,
    pub location: String,
    pub website: String,
}

/// A profile with counts and how the viewer relates to it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ProfileView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub profile: PublicProfile,
    #[ts(type = "number")]
    pub followers_count: i64,
    #[ts(type = "number")]
    pub following_count: i64,
    #[ts(type = "number")]
    pub posts_count: i64,
    pub viewer: RelationshipView,
}

/// How the viewer relates to an account (all `false` when logged out).
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct RelationshipView {
    /// The viewer follows them.
    pub following: bool,
    /// They follow the viewer.
    pub followed_by: bool,
    /// The viewer blocks them.
    pub blocking: bool,
    /// They block the viewer.
    pub blocked_by: bool,
}

impl From<Relationship> for RelationshipView {
    fn from(r: Relationship) -> Self {
        Self {
            following: r.following,
            followed_by: r.followed_by,
            blocking: r.blocking,
            blocked_by: r.blocked_by,
        }
    }
}

/// An account in a followers/following list.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ListedProfile {
    pub profile: PublicProfile,
    pub viewer: RelationshipView,
}

impl From<ListedUser> for ListedProfile {
    fn from(listed: ListedUser) -> Self {
        Self {
            profile: listed.user.into(),
            viewer: listed.relationship.into(),
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ProfilePage {
    pub items: Vec<ListedProfile>,
    /// Pass as `cursor` to get the next page; `null` at the end.
    pub next_cursor: Option<String>,
}

// ---------------------------------------------------------------- posts

/// The author shown on a post.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AuthorView {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

/// An image on a post.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MediaView {
    pub id: String,
    /// Full size (longest edge at most 2048 px).
    pub url: String,
    /// Smaller variant for feeds (longest edge at most 1080 px).
    pub feed_url: String,
    pub width: u32,
    pub height: u32,
    /// Placeholder to paint while the image loads.
    pub blurhash: String,
    /// Description for screen readers (may be empty).
    pub alt: String,
}

impl From<MediaRecord> for MediaView {
    fn from(media: MediaRecord) -> Self {
        Self {
            id: media.id,
            url: format!("/media/{}", media.full_path),
            feed_url: format!("/media/{}", media.feed_path),
            width: u32::try_from(media.width).unwrap_or(0),
            height: u32::try_from(media.height).unwrap_or(0),
            blurhash: media.blurhash,
            alt: media.alt,
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PostView {
    pub id: String,
    pub author: AuthorView,
    pub body: String,
    pub media: Vec<MediaView>,
    /// The post this replies to, if any.
    pub reply_to_id: Option<String>,
    /// Username of the account being replied to (for "Replying to @…").
    pub reply_to_username: Option<String>,
    /// Top post of the conversation (its own ID for top-level posts).
    pub root_id: String,
    #[ts(type = "number")]
    pub reply_count: i64,
    #[ts(type = "number")]
    pub like_count: i64,
    #[ts(type = "number")]
    pub repost_count: i64,
    #[ts(type = "number")]
    pub quote_count: i64,
    /// The quoted post's ID. When set but `quote` is `null`, the quoted
    /// post was deleted or can't be seen.
    pub quote_of_id: Option<String>,
    /// The quoted post (one level deep: its own `quote` is always `null`).
    pub quote: Option<Box<PostView>>,
    pub viewer: PostViewerState,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub created_at: i64,
    /// A deleted post kept as a placeholder because it has replies. Its
    /// body and media are empty.
    pub deleted: bool,
}

/// The viewer's own engagement with a post (all `false` when logged out).
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct PostViewerState {
    pub liked: bool,
    pub reposted: bool,
    pub bookmarked: bool,
}

/// Counters and the viewer's state after liking, reposting or bookmarking.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct EngagementView {
    #[ts(type = "number")]
    pub reply_count: i64,
    #[ts(type = "number")]
    pub like_count: i64,
    #[ts(type = "number")]
    pub repost_count: i64,
    #[ts(type = "number")]
    pub quote_count: i64,
    pub viewer: PostViewerState,
}

impl From<Engagement> for EngagementView {
    fn from(e: Engagement) -> Self {
        Self {
            reply_count: e.reply_count,
            like_count: e.like_count,
            repost_count: e.repost_count,
            quote_count: e.quote_count,
            viewer: PostViewerState {
                liked: e.liked,
                reposted: e.reposted,
                bookmarked: e.bookmarked,
            },
        }
    }
}

/// Who reposted a post that appears in a feed.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct RepostedBy {
    pub username: String,
    pub display_name: String,
}

/// One entry of a feed or timeline.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct FeedItem {
    pub post: PostView,
    /// Set when the post is shown because someone reposted it.
    pub reposted_by: Option<RepostedBy>,
}

impl From<FeedEntry> for FeedItem {
    fn from(entry: FeedEntry) -> Self {
        Self {
            post: entry.post.into(),
            reposted_by: entry.reposted_by.map(|r| RepostedBy {
                username: r.username,
                display_name: r.display_name,
            }),
        }
    }
}

impl From<PostRecord> for PostView {
    fn from(post: PostRecord) -> Self {
        Self {
            id: post.id,
            author: AuthorView {
                id: post.author_id,
                username: post.author_username,
                display_name: post.author_display_name,
                avatar_url: media_url(post.author_avatar_path),
            },
            body: post.body,
            media: post.media.into_iter().map(MediaView::from).collect(),
            reply_to_id: post.reply_to_id,
            reply_to_username: post.reply_to_username,
            root_id: post.root_id,
            reply_count: post.reply_count,
            like_count: post.like_count,
            repost_count: post.repost_count,
            quote_count: post.quote_count,
            quote_of_id: post.quote_of_id,
            quote: post.quote.map(|quote| Box::new(PostView::from(*quote))),
            viewer: PostViewerState {
                liked: post.liked,
                reposted: post.reposted,
                bookmarked: post.bookmarked,
            },
            created_at: post.created_at,
            deleted: post.deleted_at.is_some(),
        }
    }
}

fn views(posts: Vec<PostRecord>) -> Vec<PostView> {
    posts.into_iter().map(PostView::from).collect()
}

/// A page of a feed, newest first.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PostPage {
    pub items: Vec<FeedItem>,
    /// Pass as `cursor` to get the next page; `null` at the end.
    pub next_cursor: Option<String>,
}

/// A post with its conversation, for the post page.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ThreadView {
    /// From the top of the conversation down to the post's parent.
    pub ancestors: Vec<PostView>,
    pub post: PostView,
    /// The author's own follow-ups (the rest of a thread they wrote).
    pub continuation: Vec<PostView>,
    /// Replies, oldest first.
    pub replies: Vec<PostView>,
}

impl From<Thread> for ThreadView {
    fn from(thread: Thread) -> Self {
        Self {
            ancestors: views(thread.ancestors),
            post: thread.post.into(),
            continuation: views(thread.continuation),
            replies: views(thread.replies),
        }
    }
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct DraftMedia {
    /// ID returned by `POST /media`.
    pub id: String,
    #[serde(default)]
    pub alt: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct DraftPost {
    pub body: String,
    #[serde(default)]
    pub media: Vec<DraftMedia>,
}

/// One post, or a thread of several, optionally replying to a post.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct CreatePostsRequest {
    #[serde(default)]
    pub reply_to: Option<String>,
    /// Quote this post (embedded in the first post of the thread).
    #[serde(default)]
    pub quote_of: Option<String>,
    pub posts: Vec<DraftPost>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct CreatedPosts {
    /// The new posts in thread order.
    pub posts: Vec<PostView>,
}

impl CreatedPosts {
    pub(crate) fn new(posts: Vec<PostRecord>) -> Self {
        Self {
            posts: views(posts),
        }
    }
}

/// Query string for paged lists.
#[derive(Debug, Deserialize)]
pub struct PageQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl PageQuery {
    pub const DEFAULT_LIMIT: u32 = 20;
    pub const MAX_LIMIT: u32 = 50;

    pub fn limit(&self) -> u32 {
        self.limit
            .unwrap_or(Self::DEFAULT_LIMIT)
            .clamp(1, Self::MAX_LIMIT)
    }
}

// ---------------------------------------------------------------- notifications

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NotificationKind {
    Like,
    Repost,
    Follow,
    Reply,
    Quote,
    Mention,
}

impl From<Kind> for NotificationKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Like => Self::Like,
            Kind::Repost => Self::Repost,
            Kind::Follow => Self::Follow,
            Kind::Reply => Self::Reply,
            Kind::Quote => Self::Quote,
            Kind::Mention => Self::Mention,
        }
    }
}

impl From<NotificationActor> for AuthorView {
    fn from(actor: NotificationActor) -> Self {
        Self {
            id: actor.id,
            username: actor.username,
            display_name: actor.display_name,
            avatar_url: media_url(actor.avatar_path),
        }
    }
}

impl From<UserRecord> for AuthorView {
    fn from(user: UserRecord) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar_url: media_url(user.avatar_path),
        }
    }
}

/// "Ada and 12 others liked your post": one group of activity.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct NotificationView {
    pub id: String,
    pub kind: NotificationKind,
    /// The most recent few people, newest first.
    pub actors: Vec<AuthorView>,
    /// Everyone in the group (`actors` shows at most three).
    #[ts(type = "number")]
    pub actor_count: i64,
    /// Like and repost: your post. Reply, quote and mention: their post.
    /// Follow: `null`.
    pub post: Option<PostView>,
    /// When the group last changed, in milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub updated_at: i64,
    pub read: bool,
}

impl From<NotificationRecord> for NotificationView {
    fn from(n: NotificationRecord) -> Self {
        Self {
            id: n.id,
            kind: n.kind.into(),
            actors: n.actors.into_iter().map(AuthorView::from).collect(),
            actor_count: n.actor_count,
            post: n.post.map(PostView::from),
            updated_at: n.updated_at,
            read: n.read,
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct NotificationPage {
    pub items: Vec<NotificationView>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NotificationFilter {
    #[default]
    All,
    Mentions,
    Follows,
}

#[derive(Debug, Deserialize)]
pub struct NotificationQuery {
    #[serde(default)]
    pub filter: NotificationFilter,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl NotificationQuery {
    pub fn page(&self) -> PageQuery {
        PageQuery {
            cursor: self.cursor.clone(),
            limit: self.limit,
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct UnreadCount {
    /// Unread notification groups, at most 100 (shown as "99+").
    #[ts(type = "number")]
    pub count: i64,
}

// ---------------------------------------------------------------- realtime

/// A message the server pushes over the WebSocket (`/api/v1/ws`). The
/// client never needs to send anything.
#[derive(Debug, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ServerEvent {
    /// The first message on every connection.
    Hello {
        #[ts(type = "number")]
        unread_notifications: i64,
        /// Posts from people you follow that arrived while you were away
        /// (only when reconnecting with `?since=`), newest first.
        new_posts: Vec<NewPostView>,
        /// Send back as `?since=` when reconnecting.
        cursor: String,
    },
    /// Your notifications changed. `preview` is set when something new
    /// happened (not when they were read in another tab).
    Notification {
        #[ts(type = "number")]
        unread_notifications: i64,
        preview: Option<NotificationPreview>,
    },
    /// Someone you follow posted.
    NewPost {
        post: NewPostView,
        /// Send back as `?since=` when reconnecting.
        cursor: String,
    },
    /// This connection fell behind and missed messages: refetch.
    Resync,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct NewPostView {
    pub id: String,
    pub author: AuthorView,
}

/// Enough to show "Ada liked your post" in a toast.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct NotificationPreview {
    pub kind: NotificationKind,
    pub actor: AuthorView,
}

// ---------------------------------------------------------------- auth

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SignupRequest {
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub password: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct LoginRequest {
    /// Username or email address.
    pub login: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct UsernameQuery {
    pub username: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct UsernameAvailability {
    pub available: bool,
    /// Why it isn't available (or `null` when it is).
    pub message: Option<String>,
}

// ---------------------------------------------------------------- system

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub database: String,
    #[ts(type = "number")]
    pub uptime_secs: u64,
}
