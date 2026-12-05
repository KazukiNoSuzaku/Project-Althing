import { useInfiniteQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { Heart, Repeat2, UserPlus, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";

import { api, postPath, type NotificationFilter, type NotificationKind, type NotificationView } from "../api/client";
import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { PostCard } from "../components/post/PostCard";
import { FeedSkeleton } from "../components/post/PostFeed";
import { Avatar } from "../components/ui/Avatar";
import { Button } from "../components/ui/Button";
import { EmptyState } from "../components/ui/EmptyState";
import { Spinner } from "../components/ui/Spinner";
import { useMe } from "../features/auth/session";
import { namesText, notificationKeys, useUnreadCount, verb } from "../features/notifications/queries";
import { useLoadMore } from "../lib/useLoadMore";
import { fullTimestamp, shortAge } from "../lib/time";

const TABS = [
  { id: "all", label: "All" },
  { id: "mentions", label: "Mentions" },
  { id: "follows", label: "Follows" },
] as const satisfies readonly { id: NotificationFilter; label: string }[];

const EMPTY: Record<NotificationFilter, { title: string; description: string }> = {
  all: {
    title: "No notifications yet",
    description: "Likes, reposts, replies, mentions and new followers show up here as they happen.",
  },
  mentions: {
    title: "Nobody's talking to you yet",
    description: "When someone replies to you, quotes you or @mentions you, it shows up here.",
  },
  follows: { title: "No new followers yet", description: "When someone follows you, you'll see it here." },
};

/** Delay before marking read, so a list refetched for a new arrival still shows it as new. */
const MARK_READ_DELAY_MS = 1500;

export function NotificationsPage() {
  const [tab, setTab] = useState<NotificationFilter>("all");
  useMarkReadWhileOpen();
  return (
    <>
      <PageHeader title="Notifications">
        <HeaderTabs tabs={TABS} active={tab} onChange={setTab} />
      </PageHeader>
      <NotificationList key={tab} filter={tab} />
    </>
  );
}

/** While this page is open, whatever arrives counts as seen. */
function useMarkReadWhileOpen() {
  const queryClient = useQueryClient();
  const unread = useUnreadCount();
  const { mutate } = useMutation({
    mutationFn: api.markNotificationsRead,
    onSuccess: ({ count }) => queryClient.setQueryData(notificationKeys.unread, count),
  });
  useEffect(() => {
    if (unread === 0) return;
    const timer = window.setTimeout(() => document.visibilityState === "visible" && mutate(), MARK_READ_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [unread, mutate]);
}

function NotificationList({ filter }: { filter: NotificationFilter }) {
  const query = useInfiniteQuery({
    queryKey: notificationKeys.list(filter),
    queryFn: ({ pageParam }) => api.notifications(filter, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
  });
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  const sentinel = useLoadMore({ hasMore: hasNextPage, loading: isFetchingNextPage, loadMore: fetchNextPage });

  // Unread stays highlighted for this visit, even after it's marked read.
  const seenUnread = useRef(new Set<string>());
  const items = query.data?.pages.flatMap((page) => page.items) ?? [];
  for (const item of items) if (!item.read) seenUnread.current.add(item.id);

  if (query.isPending) return <FeedSkeleton />;
  if (query.isError) {
    return (
      <div className="px-6 py-10">
        <p className="text-muted">Couldn't load notifications.</p>
        <Button variant="secondary" size="sm" className="mt-4" onClick={() => void query.refetch()}>
          Try again
        </Button>
      </div>
    );
  }
  if (items.length === 0) return <EmptyState {...EMPTY[filter]} />;

  return (
    <div>
      {items.map((item) => (
        <NotificationRow key={item.id} notification={item} unread={seenUnread.current.has(item.id)} />
      ))}
      <div ref={sentinel} className="grid h-20 place-items-center">
        {isFetchingNextPage && <Spinner className="size-5 text-muted" />}
        {!hasNextPage && items.length > 8 && <span className="text-[13px] text-faint">That's everything</span>}
      </div>
    </div>
  );
}

function NotificationRow({ notification, unread }: { notification: NotificationView; unread: boolean }) {
  const marker = unread && (
    <span aria-hidden className="absolute top-0 bottom-0 left-0 z-10 w-0.5 bg-accent" title="New" />
  );
  // People talking to you: show their post itself.
  if (notification.post && !isGrouped(notification.kind)) {
    return (
      <div className="relative">
        {marker}
        {unread && <span className="sr-only">New: </span>}
        <PostCard post={notification.post} />
      </div>
    );
  }
  return <ActivityRow notification={notification} unread={unread} marker={marker} />;
}

function isGrouped(kind: NotificationKind): boolean {
  return kind === "like" || kind === "repost" || kind === "follow";
}

const ICONS: Partial<Record<NotificationKind, { icon: LucideIcon; className: string }>> = {
  like: { icon: Heart, className: "fill-current text-like" },
  repost: { icon: Repeat2, className: "text-repost" },
  follow: { icon: UserPlus, className: "text-accent-ink" },
};

/** "Ada and 12 others liked your post", with their faces and the post. */
function ActivityRow({
  notification,
  unread,
  marker,
}: {
  notification: NotificationView;
  unread: boolean;
  marker: ReactNode;
}) {
  const navigate = useNavigate();
  const me = useMe();
  const { icon: Icon, className } = ICONS[notification.kind] ?? ICONS.like!;
  const { first, rest } = namesText(notification.actors, notification.actor_count);
  const [firstActor] = notification.actors;
  const target = notification.post
    ? postPath(notification.post)
    : notification.actor_count === 1 && firstActor
      ? `/${firstActor.username}`
      : `/${me.profile.username}/followers`;

  const open = (event: MouseEvent) => {
    if ((event.target as HTMLElement).closest("a, button")) return;
    navigate(target);
  };

  return (
    <article
      onClick={open}
      className={clsx(
        "relative flex cursor-pointer gap-3 border-b border-line px-4 py-3.5 transition-colors duration-150 hover:bg-surface/60 sm:px-6",
        unread && "bg-accent-soft/40",
      )}
    >
      {marker}
      <div className="flex w-10 shrink-0 justify-end pt-1">
        <Icon className={clsx("size-[22px]", className)} strokeWidth={1.9} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5">
          {notification.actors.map((actor) => (
            <Link key={actor.id} to={`/${actor.username}`} aria-label={`${actor.display_name}'s profile`}>
              <Avatar user={actor} className="size-8" />
            </Link>
          ))}
          {notification.actor_count > notification.actors.length && (
            <span className="ml-1 font-mono text-[12px] text-muted tnum">
              +{(notification.actor_count - notification.actors.length).toLocaleString()}
            </span>
          )}
        </div>
        <p className="mt-2 text-[15px] leading-snug">
          {unread && <span className="sr-only">New: </span>}
          {firstActor ? (
            <Link to={`/${firstActor.username}`} className="font-semibold hover:underline underline-offset-4">
              {first}
            </Link>
          ) : (
            <span className="font-semibold">{first}</span>
          )}
          {rest} {verb(notification.kind)}
          <span className="text-muted">
            {" · "}
            <time
              dateTime={new Date(notification.updated_at).toISOString()}
              title={fullTimestamp(notification.updated_at)}
            >
              {shortAge(notification.updated_at)}
            </time>
          </span>
        </p>
        {notification.post && (
          <p className="mt-1 line-clamp-3 text-[15px] break-words whitespace-pre-wrap text-muted">
            {notification.post.body ||
              (notification.post.media.length > 0 ? "Your post with images" : "Your post")}
          </p>
        )}
      </div>
    </article>
  );
}
