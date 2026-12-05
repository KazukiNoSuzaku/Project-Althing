import { useQuery } from "@tanstack/react-query";

import { api, type AuthorView, type NotificationFilter, type NotificationKind } from "../../api/client";

export const notificationKeys = {
  all: ["notifications"] as const,
  unread: ["notifications", "unread"] as const,
  lists: ["notifications", "list"] as const,
  list: (filter: NotificationFilter) => ["notifications", "list", filter] as const,
};

/**
 * Unread notification groups (at most 100). Kept current by the realtime
 * connection; fetched on its own only when the page loads.
 */
export function useUnreadCount(): number {
  const { data } = useQuery({
    queryKey: notificationKeys.unread,
    queryFn: async () => (await api.unreadCount()).count,
    staleTime: 60_000,
  });
  return data ?? 0;
}

/** "99+" past 99. */
export function badgeText(count: number): string {
  return count > 99 ? "99+" : String(count);
}

const VERBS: Record<NotificationKind, string> = {
  like: "liked your post",
  repost: "reposted your post",
  follow: "followed you",
  reply: "replied to your post",
  quote: "quoted your post",
  mention: "mentioned you",
};

export function verb(kind: NotificationKind): string {
  return VERBS[kind];
}

/** "Ada", "Ada and Bob", "Ada and 12 others". */
export function namesText(actors: AuthorView[], total: number): { first: string; rest: string } {
  const first = actors[0]?.display_name ?? "Someone";
  if (total <= 1) return { first, rest: "" };
  if (total === 2 && actors[1]) return { first, rest: ` and ${actors[1].display_name}` };
  const others = total - 1;
  return { first, rest: ` and ${others.toLocaleString()} ${others === 1 ? "other" : "others"}` };
}
