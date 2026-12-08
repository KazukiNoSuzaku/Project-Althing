//! Request and response bodies.
//!
//! Every type marked `#[ts(export)]` is also generated as a TypeScript type in
//! `web/src/api/generated/` when `cargo test` runs, so the frontend and the
//! backend can't drift apart.

use althing_domain::safety::{ReplyPolicy, ReportReason};
use althing_storage::{
    discovery::HashtagRecord,
    engagement::Engagement,
    graph::{ListedUser, Relationship},
    links::LinkPreviewRecord,
    media::MediaRecord,
    messages::{
        ConversationKind as StoredConversationKind, InboxCounts as StoredInboxCounts,
        MessageKind as StoredMessageKind, MessageRecord, Participant,
    },
    notifications::{NotificationActor, NotificationKind as Kind, NotificationRecord},
    posts::{FeedEntry, PostRecord, Thread},
    safety::MutedWordRecord,
    stories::{StoryRecord, StoryViewer},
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
    /// The viewer mutes them.
    pub muting: bool,
}

impl From<Relationship> for RelationshipView {
    fn from(r: Relationship) -> Self {
        Self {
            following: r.following,
            followed_by: r.followed_by,
            blocking: r.blocking,
            blocked_by: r.blocked_by,
            muting: r.muting,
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
#[derive(Debug, Clone, Serialize, TS)]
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
    /// Who can reply to this conversation.
    pub reply_policy: ReplyPolicyView,
    /// Whether the viewer may reply.
    pub can_reply: bool,
    /// A card for the first link in the body, once it has been fetched.
    pub link_preview: Option<LinkPreviewView>,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub created_at: i64,
    /// A deleted post kept as a placeholder because it has replies. Its
    /// body and media are empty.
    pub deleted: bool,
}

/// A preview card for a link. The image is a copy served from our own
/// media, never the linked site.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LinkPreviewView {
    pub url: String,
    /// The host, without `www.`, for the card's footer.
    pub domain: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    pub image_url: Option<String>,
    #[ts(type = "number | null")]
    pub image_width: Option<i64>,
    #[ts(type = "number | null")]
    pub image_height: Option<i64>,
}

impl LinkPreviewView {
    /// A card, or `None` when there's nothing worth showing.
    #[must_use]
    pub fn new(record: LinkPreviewRecord) -> Option<Self> {
        if record.title.is_none() && record.description.is_none() {
            return None;
        }
        let domain = althing_unfurl::Url::parse(&record.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .map(|host| host.strip_prefix("www.").map(str::to_owned).unwrap_or(host))
            .unwrap_or_default();
        Some(Self {
            domain,
            url: record.url,
            title: record.title,
            description: record.description,
            site_name: record.site_name,
            image_url: media_url(record.image_path),
            image_width: record.image_width,
            image_height: record.image_height,
        })
    }
}

/// Who can reply to a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReplyPolicyView {
    #[default]
    Everyone,
    /// Accounts the author follows.
    Following,
    /// Accounts @mentioned in the first post.
    Mentioned,
}

impl From<ReplyPolicyView> for ReplyPolicy {
    fn from(view: ReplyPolicyView) -> Self {
        match view {
            ReplyPolicyView::Everyone => Self::Everyone,
            ReplyPolicyView::Following => Self::Following,
            ReplyPolicyView::Mentioned => Self::Mentioned,
        }
    }
}

impl From<ReplyPolicy> for ReplyPolicyView {
    fn from(policy: ReplyPolicy) -> Self {
        match policy {
            ReplyPolicy::Everyone => Self::Everyone,
            ReplyPolicy::Following => Self::Following,
            ReplyPolicy::Mentioned => Self::Mentioned,
        }
    }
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
    /// In For You: why a post from outside your network is shown.
    pub reason: Option<FeedReason>,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FeedReasonKind {
    /// Accounts you follow liked it (`username` is one of them).
    LikedBy,
    /// It's about a topic you engage with (`tag`).
    Topic,
    /// It's popular right now.
    Popular,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct FeedReason {
    pub kind: FeedReasonKind,
    pub username: Option<String>,
    pub tag: Option<String>,
}

impl From<FeedEntry> for FeedItem {
    fn from(entry: FeedEntry) -> Self {
        Self {
            post: entry.post.into(),
            reason: None,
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
            reply_policy: ReplyPolicy::from_db(&post.reply_policy).into(),
            can_reply: post.can_reply,
            link_preview: post.link_url.and_then(|url| {
                LinkPreviewView::new(LinkPreviewRecord {
                    url,
                    title: post.link_title,
                    description: post.link_description,
                    site_name: post.link_site_name,
                    image_path: post.link_image_path,
                    image_width: post.link_image_width,
                    image_height: post.link_image_height,
                })
            }),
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
    /// For a new conversation: who can reply (default everyone). Ignored
    /// for replies, which follow their conversation's.
    #[serde(default)]
    pub reply_policy: ReplyPolicyView,
    /// Chosen by the client for this publish. Sending the same one again
    /// (a retry) returns the posts made the first time instead of new ones.
    #[serde(default)]
    pub client_id: Option<String>,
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

// ---------------------------------------------------------------- messages

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConversationKind {
    Direct,
    Group,
}

impl From<StoredConversationKind> for ConversationKind {
    fn from(kind: StoredConversationKind) -> Self {
        match kind {
            StoredConversationKind::Direct => Self::Direct,
            StoredConversationKind::Group => Self::Group,
        }
    }
}

/// The viewer's own place in a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConversationStatus {
    /// In the inbox.
    Accepted,
    /// From someone the viewer doesn't follow: accept it, or delete it.
    Request,
    /// A request the viewer deleted.
    Declined,
}

/// Where another member is. A request that was deleted still shows as
/// `pending`, so nobody learns that theirs was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemberState {
    Joined,
    Pending,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MessageKind {
    Text,
    /// "added Bob", "left the group", …: show after the sender's name.
    System,
}

impl From<StoredMessageKind> for MessageKind {
    fn from(kind: StoredMessageKind) -> Self {
        match kind {
            StoredMessageKind::Text => Self::Text,
            StoredMessageKind::System => Self::System,
        }
    }
}

impl From<Participant> for AuthorView {
    fn from(user: Participant) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar_url: media_url(user.avatar_path),
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MemberView {
    pub user: AuthorView,
    pub state: MemberState,
    /// The newest message they've read. Only for members who have joined
    /// (a pending request sends no read receipts).
    pub last_read_id: Option<String>,
    /// One-to-one conversations only, once both have joined.
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ReactionView {
    pub user_id: String,
    pub emoji: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MessageView {
    pub id: String,
    pub conversation_id: String,
    /// Look the sender up in the conversation's `members`.
    pub sender_id: String,
    pub kind: MessageKind,
    /// Empty when `deleted`.
    pub body: String,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub created_at: i64,
    /// Unsent by the sender.
    pub deleted: bool,
    /// One per person, oldest first.
    pub reactions: Vec<ReactionView>,
}

impl From<MessageRecord> for MessageView {
    fn from(m: MessageRecord) -> Self {
        Self {
            id: m.id,
            conversation_id: m.conversation_id,
            sender_id: m.sender_id,
            kind: m.kind.into(),
            body: m.body,
            created_at: m.created_at,
            deleted: m.deleted,
            reactions: m
                .reactions
                .into_iter()
                .map(|r| ReactionView {
                    user_id: r.user_id,
                    emoji: r.emoji,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ConversationView {
    pub id: String,
    pub kind: ConversationKind,
    /// Groups only; empty when unnamed (show the members' names).
    pub title: String,
    pub status: ConversationStatus,
    /// Everyone, the viewer and people who left included, in joining order.
    pub members: Vec<MemberView>,
    pub last_message: Option<MessageView>,
    /// Messages from others the viewer hasn't read.
    #[ts(type = "number")]
    pub unread_count: i64,
    /// `false` when one of the two people blocks the other.
    pub can_send: bool,
    #[ts(type = "number")]
    pub created_at: i64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ConversationPage {
    pub items: Vec<ConversationView>,
    pub next_cursor: Option<String>,
}

/// Newest first.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MessagePage {
    pub items: Vec<MessageView>,
    pub next_cursor: Option<String>,
}

/// The Messages badge.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct InboxCounts {
    /// Conversations with unread messages.
    #[ts(type = "number")]
    pub unread: i64,
    /// Message requests waiting.
    #[ts(type = "number")]
    pub requests: i64,
}

impl From<StoredInboxCounts> for InboxCounts {
    fn from(c: StoredInboxCounts) -> Self {
        Self {
            unread: c.unread,
            requests: c.requests,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConversationFolder {
    #[default]
    Inbox,
    Requests,
}

#[derive(Debug, Deserialize)]
pub struct ConversationQuery {
    #[serde(default)]
    pub folder: ConversationFolder,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl ConversationQuery {
    pub fn page(&self) -> PageQuery {
        PageQuery {
            cursor: self.cursor.clone(),
            limit: self.limit,
        }
    }
}

/// One username: the one-to-one conversation with them (opened if new).
/// Two or more: a new group.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct CreateConversationRequest {
    pub usernames: Vec<String>,
    /// Groups only.
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageRequest {
    pub body: String,
    /// The client's own ID for this message (a UUID, say). Sending again
    /// with the same one returns the original instead of a duplicate.
    #[serde(default)]
    pub client_id: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct ReactRequest {
    pub emoji: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct RenameConversationRequest {
    pub title: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct AddMembersRequest {
    pub usernames: Vec<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct MarkReadRequest {
    /// The newest message the reader has seen.
    pub message_id: String,
}

#[derive(Debug, Deserialize)]
pub struct PeopleQuery {
    #[serde(default)]
    pub q: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PeopleResult {
    pub items: Vec<AuthorView>,
}

// ---------------------------------------------------------------- discovery

/// What `GET /search` looks for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    /// Posts by relevance, newer ones favoured.
    #[default]
    Top,
    /// Posts, newest first.
    Latest,
    /// Accounts.
    People,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default, rename = "type")]
    pub kind: SearchKind,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

/// One page of search results: `posts` for Top and Latest, `people` for People.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SearchResults {
    pub posts: Vec<PostView>,
    pub people: Vec<ListedProfile>,
    /// Pass as `cursor` to get the next page; `null` at the end.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct HashtagView {
    /// Lowercase, without '#'.
    pub tag: String,
    #[ts(type = "number")]
    pub post_count: i64,
}

impl From<HashtagRecord> for HashtagView {
    fn from(record: HashtagRecord) -> Self {
        Self {
            tag: record.tag,
            post_count: record.post_count,
        }
    }
}

/// What the search box suggests while typing.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SearchSuggestions {
    pub people: Vec<AuthorView>,
    pub hashtags: Vec<HashtagView>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct HashtagList {
    pub items: Vec<HashtagView>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TrendView {
    pub tag: String,
    /// Posts in the last 24 hours.
    #[ts(type = "number")]
    pub posts_today: i64,
    /// Posts carrying it, ever.
    #[ts(type = "number")]
    pub post_count: i64,
    /// Used much more than usual today (otherwise just popular this week).
    pub rising: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TrendList {
    pub items: Vec<TrendView>,
    /// When the data was taken (ms since the Unix epoch); `null` before the
    /// first snapshot.
    #[ts(type = "number | null")]
    pub as_of: Option<i64>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AccountSuggestion {
    pub profile: PublicProfile,
    pub viewer: RelationshipView,
    /// How many accounts you follow follow them.
    #[ts(type = "number")]
    pub mutuals: i64,
    /// One of them, for "Followed by …".
    pub followed_by: Option<AuthorView>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AccountSuggestionList {
    pub items: Vec<AccountSuggestion>,
}

// ---------------------------------------------------------------- stories

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct StoryView {
    pub id: String,
    pub image_url: String,
    pub width: u32,
    pub height: u32,
    pub blurhash: String,
    pub caption: String,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub expires_at: i64,
    /// You've seen it (always `true` for your own).
    pub seen: bool,
    /// How many people have seen it; only for your own stories.
    #[ts(type = "number | null")]
    pub view_count: Option<i64>,
}

impl StoryView {
    pub(crate) fn new(record: &StoryRecord, own: bool) -> Self {
        Self {
            id: record.id.clone(),
            image_url: format!("/media/{}", record.image_path),
            width: u32::try_from(record.width).unwrap_or(0),
            height: u32::try_from(record.height).unwrap_or(0),
            blurhash: record.blurhash.clone(),
            caption: record.caption.clone(),
            created_at: record.created_at,
            expires_at: record.expires_at,
            seen: own || record.seen,
            view_count: own.then_some(record.view_count),
        }
    }
}

/// One person's live stories, oldest first.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct StoryGroup {
    pub author: AuthorView,
    pub stories: Vec<StoryView>,
    /// Every story in the group has been seen.
    pub all_seen: bool,
}

impl StoryGroup {
    /// Groups records (sorted by author, then time) by author.
    pub(crate) fn group(records: &[StoryRecord], viewer: &str) -> Vec<Self> {
        let mut groups: Vec<Self> = Vec::new();
        for record in records {
            let own = record.author_id == viewer;
            let story = StoryView::new(record, own);
            match groups.last_mut() {
                Some(group) if group.author.id == record.author_id => group.stories.push(story),
                _ => groups.push(Self {
                    author: AuthorView {
                        id: record.author_id.clone(),
                        username: record.author_username.clone(),
                        display_name: record.author_display_name.clone(),
                        avatar_url: media_url(record.author_avatar_path.clone()),
                    },
                    stories: vec![story],
                    all_seen: false,
                }),
            }
        }
        for group in &mut groups {
            group.all_seen = group.stories.iter().all(|s| s.seen);
        }
        groups
    }

    pub(crate) fn latest_at(&self) -> i64 {
        self.stories.last().map_or(0, |s| s.created_at)
    }
}

/// The story tray: your own first, then unseen, then seen; most recent first.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct StoryTray {
    pub items: Vec<StoryGroup>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct StoryViewerView {
    pub user: AuthorView,
    #[ts(type = "number")]
    pub viewed_at: i64,
}

impl From<StoryViewer> for StoryViewerView {
    fn from(viewer: StoryViewer) -> Self {
        Self {
            user: AuthorView {
                id: viewer.id,
                username: viewer.username,
                display_name: viewer.display_name,
                avatar_url: media_url(viewer.avatar_path),
            },
            viewed_at: viewer.viewed_at,
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct StoryViewerList {
    pub items: Vec<StoryViewerView>,
}

// ---------------------------------------------------------------- realtime

/// A message the server pushes over the WebSocket (`/api/v1/ws`).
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
        inbox: InboxCounts,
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
    /// A new message in one of your conversations (yours too, from
    /// another tab).
    Message {
        message: MessageView,
        /// The sender's `client_id`, to match it with a message being sent.
        client_id: Option<String>,
        /// Your Messages badge afterwards.
        inbox: InboxCounts,
    },
    /// A message was unsent, or its reactions changed.
    MessageUpdated { message: MessageView },
    /// A conversation's name or members changed, or you left it: refetch.
    ConversationUpdated { conversation_id: String },
    /// Someone read a conversation up to `message_id` (read receipts).
    Read {
        conversation_id: String,
        user_id: String,
        message_id: String,
    },
    /// Your Messages badge changed (you read or accepted something,
    /// perhaps in another tab).
    Inbox { inbox: InboxCounts },
    /// Someone is typing. Show it for a few seconds unless repeated.
    Typing {
        conversation_id: String,
        user_id: String,
    },
    /// Someone you talk to one-to-one came online or went offline.
    Presence { user_id: String, online: bool },
    /// This connection fell behind and missed messages: refetch.
    Resync,
}

/// What a client may send over the WebSocket.
#[derive(Debug, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ClientEvent {
    /// The user is typing in a conversation. Send at most every few seconds.
    Typing { conversation_id: String },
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

// ---------------------------------------------------------------- safety

/// A muted word or phrase.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MutedWordView {
    pub word: String,
    #[ts(type = "number")]
    pub created_at: i64,
}

impl From<MutedWordRecord> for MutedWordView {
    fn from(record: MutedWordRecord) -> Self {
        Self {
            word: record.word,
            created_at: record.created_at,
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MutedWordList {
    pub items: Vec<MutedWordView>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct MuteWordRequest {
    pub word: String,
}

/// What's being reported.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReportKind {
    Post,
    User,
}

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReportReasonView {
    Spam,
    Harassment,
    Hate,
    Violence,
    SelfHarm,
    Impersonation,
    Other,
}

impl From<ReportReasonView> for ReportReason {
    fn from(view: ReportReasonView) -> Self {
        match view {
            ReportReasonView::Spam => Self::Spam,
            ReportReasonView::Harassment => Self::Harassment,
            ReportReasonView::Hate => Self::Hate,
            ReportReasonView::Violence => Self::Violence,
            ReportReasonView::SelfHarm => Self::SelfHarm,
            ReportReasonView::Impersonation => Self::Impersonation,
            ReportReasonView::Other => Self::Other,
        }
    }
}

/// `kind` and `id` say what's reported: a post ID, or a username.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct ReportRequest {
    pub kind: ReportKind,
    pub id: String,
    pub reason: ReportReasonView,
    #[serde(default)]
    pub details: String,
}
