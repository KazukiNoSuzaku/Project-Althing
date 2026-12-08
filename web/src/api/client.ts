/**
 * Typed client for the Althing API.
 *
 * All request/response types are generated from the Rust structs (ts-rs) in
 * ./generated — never edit those by hand; run `cargo test` to regenerate.
 *
 * Every non-2xx response becomes an `ApiError` carrying the server's stable
 * `code`, a user-safe `message`, and per-field errors for forms.
 */

import type { AccountSuggestion } from "./generated/AccountSuggestion";
import type { AccountSuggestionList } from "./generated/AccountSuggestionList";
import type { ApiErrorBody } from "./generated/ApiErrorBody";
import type { HashtagList } from "./generated/HashtagList";
import type { HashtagView } from "./generated/HashtagView";
import type { SearchResults } from "./generated/SearchResults";
import type { SearchSuggestions } from "./generated/SearchSuggestions";
import type { TrendList } from "./generated/TrendList";
import type { TrendView } from "./generated/TrendView";
import type { AuthorView } from "./generated/AuthorView";
import type { ClientEvent } from "./generated/ClientEvent";
import type { ConversationFolder } from "./generated/ConversationFolder";
import type { ConversationPage } from "./generated/ConversationPage";
import type { ConversationView } from "./generated/ConversationView";
import type { CreateConversationRequest } from "./generated/CreateConversationRequest";
import type { InboxCounts } from "./generated/InboxCounts";
import type { MemberView } from "./generated/MemberView";
import type { MessagePage } from "./generated/MessagePage";
import type { MessageView } from "./generated/MessageView";
import type { PeopleResult } from "./generated/PeopleResult";
import type { ReactionView } from "./generated/ReactionView";
import type { CurrentUser } from "./generated/CurrentUser";
import type { FieldError } from "./generated/FieldError";
import type { HealthResponse } from "./generated/HealthResponse";
import type { LoginRequest } from "./generated/LoginRequest";
import type { CreatedPosts } from "./generated/CreatedPosts";
import type { CreatePostsRequest } from "./generated/CreatePostsRequest";
import type { DraftPost } from "./generated/DraftPost";
import type { EngagementView } from "./generated/EngagementView";
import type { FeedItem } from "./generated/FeedItem";
import type { FeedReason } from "./generated/FeedReason";
import type { StoryGroup } from "./generated/StoryGroup";
import type { StoryTray } from "./generated/StoryTray";
import type { StoryView } from "./generated/StoryView";
import type { StoryViewerList } from "./generated/StoryViewerList";
import type { StoryViewerView } from "./generated/StoryViewerView";
import type { ListedProfile } from "./generated/ListedProfile";
import type { MediaView } from "./generated/MediaView";
import type { NewPostView } from "./generated/NewPostView";
import type { NotificationFilter } from "./generated/NotificationFilter";
import type { NotificationKind } from "./generated/NotificationKind";
import type { NotificationPage } from "./generated/NotificationPage";
import type { NotificationPreview } from "./generated/NotificationPreview";
import type { NotificationView } from "./generated/NotificationView";
import type { PostPage } from "./generated/PostPage";
import type { PostView } from "./generated/PostView";
import type { ProfilePage } from "./generated/ProfilePage";
import type { ProfileView } from "./generated/ProfileView";
import type { PublicProfile } from "./generated/PublicProfile";
import type { RelationshipView } from "./generated/RelationshipView";
import type { RepostedBy } from "./generated/RepostedBy";
import type { ServerEvent } from "./generated/ServerEvent";
import type { ThreadView } from "./generated/ThreadView";
import type { SignupRequest } from "./generated/SignupRequest";
import type { UnreadCount } from "./generated/UnreadCount";
import type { UpdateProfileRequest } from "./generated/UpdateProfileRequest";
import type { UsernameAvailability } from "./generated/UsernameAvailability";
import type { LinkPreviewView } from "./generated/LinkPreviewView";
import type { MutedWordList } from "./generated/MutedWordList";
import type { MutedWordView } from "./generated/MutedWordView";
import type { ReplyPolicyView } from "./generated/ReplyPolicyView";
import type { ReportReasonView } from "./generated/ReportReasonView";
import type { ReportRequest } from "./generated/ReportRequest";

export type {
  CreatePostsRequest,
  LinkPreviewView,
  MutedWordList,
  MutedWordView,
  ReplyPolicyView,
  ReportReasonView,
  ReportRequest,
  AccountSuggestion,
  AuthorView,
  HashtagView,
  SearchResults,
  SearchSuggestions,
  TrendList,
  TrendView,
  ClientEvent,
  ConversationFolder,
  ConversationPage,
  ConversationView,
  CurrentUser,
  InboxCounts,
  MemberView,
  MessagePage,
  MessageView,
  ReactionView,
  DraftPost,
  EngagementView,
  FeedItem,
  FeedReason,
  StoryGroup,
  StoryTray,
  StoryView,
  StoryViewerList,
  StoryViewerView,
  ListedProfile,
  LoginRequest,
  MediaView,
  NewPostView,
  NotificationFilter,
  NotificationKind,
  NotificationPage,
  NotificationPreview,
  NotificationView,
  PostPage,
  PostView,
  ProfilePage,
  ProfileView,
  PublicProfile,
  RelationshipView,
  RepostedBy,
  ServerEvent,
  SignupRequest,
  ThreadView,
  UpdateProfileRequest,
};

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly fields: FieldError[] = [],
  ) {
    super(message);
    this.name = "ApiError";
  }

  /** Field errors as `{ fieldName: message }`, for showing next to inputs. */
  fieldErrors(): Record<string, string> {
    return Object.fromEntries(this.fields.map((f) => [f.field, f.message]));
  }
}

const BASE = "/api/v1";

/** Sent on every request; the server rejects writes without it (CSRF protection). */
const CSRF_HEADERS = { "X-Althing-CSRF": "1" };

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const isForm = body instanceof FormData;
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      method,
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        ...CSRF_HEADERS,
        ...(body !== undefined && !isForm ? { "Content-Type": "application/json" } : {}),
      },
      body: body === undefined ? undefined : isForm ? body : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, "network", "Can't reach Althing. Check your connection and try again.");
  }

  if (!response.ok) {
    const payload = (await response.json().catch(() => null)) as ApiErrorBody | null;
    throw new ApiError(
      response.status,
      payload?.error.code ?? "unknown",
      payload?.error.message ?? "Something went wrong. Please try again.",
      payload?.error.fields ?? [],
    );
  }

  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export type ImageSlot = "avatar" | "banner";
export type ProfileTab = "posts" | "replies" | "media" | "likes";
export type Reaction = "like" | "repost" | "bookmark";
export type FollowListKind = "followers" | "following";
export type SearchKind = "top" | "latest" | "people";

const enc = encodeURIComponent;

/** `?cursor=…` when there is one. */
function pageQuery(cursor: string | null | undefined, extra: Record<string, string> = {}): string {
  const params = new URLSearchParams(extra);
  if (cursor) params.set("cursor", cursor);
  const query = params.toString();
  return query ? `?${query}` : "";
}

export const api = {
  health: () => request<HealthResponse>("GET", "/health"),

  // auth
  me: () => request<CurrentUser>("GET", "/auth/me"),
  signup: (body: SignupRequest) => request<CurrentUser>("POST", "/auth/signup", body),
  login: (body: LoginRequest) => request<CurrentUser>("POST", "/auth/login", body),
  logout: () => request<void>("POST", "/auth/logout"),
  usernameAvailable: (username: string) =>
    request<UsernameAvailability>("GET", `/auth/username-available?username=${encodeURIComponent(username)}`),

  // users
  profile: (username: string) => request<ProfileView>("GET", `/users/${enc(username)}`),
  updateProfile: (body: UpdateProfileRequest) => request<CurrentUser>("PATCH", "/users/me", body),
  uploadImage: (slot: ImageSlot, image: Blob) => {
    const form = new FormData();
    form.append("file", image, slot);
    return request<CurrentUser>("POST", `/users/me/${slot}`, form);
  },
  removeImage: (slot: ImageSlot) => request<CurrentUser>("DELETE", `/users/me/${slot}`),

  // social graph
  follow: (username: string) => request<ProfileView>("POST", `/users/${enc(username)}/follow`),
  unfollow: (username: string) => request<ProfileView>("DELETE", `/users/${enc(username)}/follow`),
  block: (username: string) => request<ProfileView>("POST", `/users/${enc(username)}/block`),
  unblock: (username: string) => request<ProfileView>("DELETE", `/users/${enc(username)}/block`),
  mute: (username: string) => request<ProfileView>("POST", `/users/${enc(username)}/mute`),
  unmute: (username: string) => request<ProfileView>("DELETE", `/users/${enc(username)}/mute`),
  mutedAccounts: (cursor?: string | null) => request<ProfilePage>("GET", `/users/me/muted${pageQuery(cursor)}`),
  followList: (username: string, kind: FollowListKind, cursor?: string | null) =>
    request<ProfilePage>("GET", `/users/${enc(username)}/${kind}${pageQuery(cursor)}`),

  // posts
  uploadMedia: (image: Blob) => {
    const form = new FormData();
    form.append("file", image, "image");
    return request<MediaView>("POST", "/media", form);
  },
  createPosts: (body: CreatePostsRequest) => request<CreatedPosts>("POST", "/posts", body),
  deletePost: (id: string) => request<void>("DELETE", `/posts/${enc(id)}`),
  thread: (id: string) => request<ThreadView>("GET", `/posts/${enc(id)}`),
  userPosts: (username: string, tab: ProfileTab, cursor?: string | null) =>
    request<PostPage>("GET", `/users/${enc(username)}/posts${pageQuery(cursor, { tab })}`),
  latestFeed: (cursor?: string | null) => request<PostPage>("GET", `/feed/latest${pageQuery(cursor)}`),
  followingFeed: (cursor?: string | null) => request<PostPage>("GET", `/feed/following${pageQuery(cursor)}`),
  forYouFeed: (cursor?: string | null) => request<PostPage>("GET", `/feed/for-you${pageQuery(cursor)}`),
  bookmarks: (cursor?: string | null) => request<PostPage>("GET", `/bookmarks${pageQuery(cursor)}`),
  react: (id: string, reaction: Reaction, on: boolean) =>
    request<EngagementView>(on ? "POST" : "DELETE", `/posts/${enc(id)}/${reaction}`),

  linkPreview: (url: string) => request<LinkPreviewView | null>("GET", `/link-preview?url=${enc(url)}`),

  // safety
  mutedWords: () => request<MutedWordList>("GET", "/settings/muted-words"),
  muteWord: (word: string) => request<MutedWordList>("POST", "/settings/muted-words", { word }),
  unmuteWord: (word: string) => request<void>("DELETE", `/settings/muted-words/${enc(word)}`),
  report: (body: ReportRequest) => request<void>("POST", "/reports", body),

  // stories
  stories: () => request<StoryTray>("GET", "/stories"),
  userStories: (username: string) => request<StoryGroup | null>("GET", `/users/${enc(username)}/stories`),
  createStory: (image: Blob, caption: string) => {
    const form = new FormData();
    form.append("file", image, "story");
    form.append("caption", caption);
    return request<StoryGroup>("POST", "/stories", form);
  },
  viewStory: (id: string) => request<void>("POST", `/stories/${enc(id)}/view`),
  storyViewers: (id: string) => request<StoryViewerList>("GET", `/stories/${enc(id)}/viewers`),
  deleteStory: (id: string) => request<void>("DELETE", `/stories/${enc(id)}`),

  // notifications
  notifications: (filter: NotificationFilter, cursor?: string | null) =>
    request<NotificationPage>("GET", `/notifications${pageQuery(cursor, { filter })}`),
  unreadCount: () => request<UnreadCount>("GET", "/notifications/unread-count"),
  markNotificationsRead: () => request<UnreadCount>("POST", "/notifications/read"),

  // messages
  conversations: (folder: ConversationFolder, cursor?: string | null) =>
    request<ConversationPage>("GET", `/conversations${pageQuery(cursor, { folder })}`),
  conversation: (id: string) => request<ConversationView>("GET", `/conversations/${enc(id)}`),
  openConversation: (body: CreateConversationRequest) => request<ConversationView>("POST", "/conversations", body),
  renameConversation: (id: string, title: string) =>
    request<ConversationView>("PATCH", `/conversations/${enc(id)}`, { title }),
  addMembers: (id: string, usernames: string[]) =>
    request<ConversationView>("POST", `/conversations/${enc(id)}/members`, { usernames }),
  leaveConversation: (id: string) => request<void>("POST", `/conversations/${enc(id)}/leave`),
  acceptConversation: (id: string) => request<ConversationView>("POST", `/conversations/${enc(id)}/accept`),
  declineConversation: (id: string) => request<void>("POST", `/conversations/${enc(id)}/decline`),
  markConversationRead: (id: string, messageId: string) =>
    request<InboxCounts>("POST", `/conversations/${enc(id)}/read`, { message_id: messageId }),
  messages: (id: string, cursor?: string | null) =>
    request<MessagePage>("GET", `/conversations/${enc(id)}/messages${pageQuery(cursor)}`),
  sendMessage: (id: string, body: string, clientId: string) =>
    request<MessageView>("POST", `/conversations/${enc(id)}/messages`, { body, client_id: clientId }),
  unsendMessage: (id: string) => request<MessageView>("DELETE", `/messages/${enc(id)}`),
  reactToMessage: (id: string, emoji: string | null) =>
    emoji
      ? request<MessageView>("PUT", `/messages/${enc(id)}/reaction`, { emoji })
      : request<MessageView>("DELETE", `/messages/${enc(id)}/reaction`),
  inboxCounts: () => request<InboxCounts>("GET", "/messages/unread-count"),
  people: (q: string) => request<PeopleResult>("GET", `/people?q=${enc(q)}`),

  // discovery
  search: (q: string, kind: SearchKind, cursor?: string | null) =>
    request<SearchResults>("GET", `/search${pageQuery(cursor, { q, type: kind })}`),
  searchSuggestions: (q: string) => request<SearchSuggestions>("GET", `/search/suggest?q=${enc(q)}`),
  hashtags: (prefix: string) => request<HashtagList>("GET", `/hashtags?q=${enc(prefix)}`),
  hashtag: (tag: string) => request<HashtagView>("GET", `/hashtags/${enc(tag)}`),
  hashtagPosts: (tag: string, cursor?: string | null) =>
    request<PostPage>("GET", `/hashtags/${enc(tag)}/posts${pageQuery(cursor)}`),
  trends: (limit: number) => request<TrendList>("GET", `/trends?limit=${limit}`),
  suggestedAccounts: (limit: number) => request<AccountSuggestionList>("GET", `/suggestions/accounts?limit=${limit}`),
};

/** The realtime WebSocket's URL (same origin; `since` resumes after a disconnect). */
export function realtimeUrl(since: string | null): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  return `${protocol}//${window.location.host}${BASE}/ws${since ? `?since=${enc(since)}` : ""}`;
}

/** Link to a post's page. */
export function postPath(post: { id: string; author: { username: string } }): string {
  return `/${post.author.username}/post/${post.id}`;
}
