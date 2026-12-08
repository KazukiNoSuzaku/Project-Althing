import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { api, type FollowListKind, type ProfileTab, type ProfileView } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { profileQueryKey } from "../auth/session";

/** Every post list lives under ["posts", …] so one invalidation refreshes them all. */
export const postKeys = {
  all: ["posts"] as const,
  feed: (kind: "latest" | "following" | "for-you") => ["posts", "feed", kind] as const,
  timeline: (username: string, tab: ProfileTab) => ["posts", "timeline", username.toLowerCase(), tab] as const,
  thread: (id: string) => ["posts", "thread", id] as const,
  bookmarks: ["posts", "bookmarks"] as const,
};

export const followListKey = (username: string, kind: FollowListKind) =>
  ["follows", username.toLowerCase(), kind] as const;

/**
 * After writing or deleting: refetch post lists and the author's post count.
 * For You is left alone: refetching it would rank it again and reshuffle the
 * feed being read (it refreshes on the next visit, or pull to refresh).
 */
export function refreshAfterPostChange(queryClient: QueryClient, username: string) {
  void queryClient.invalidateQueries({
    queryKey: postKeys.all,
    predicate: (query) => query.queryKey[2] !== "for-you",
  });
  void queryClient.invalidateQueries({ queryKey: profileQueryKey(username) });
}

export function useDeletePost(username: string, onDeleted?: () => void) {
  const queryClient = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: (id: string) => api.deletePost(id),
    onSuccess: () => {
      refreshAfterPostChange(queryClient, username);
      toast("Post deleted");
      onDeleted?.();
    },
    onError: () => toast("Couldn't delete that post. Try again.", "error"),
  });
}

/** Stores a fresh profile from a follow/block response and refreshes lists that depend on it. */
export function applyProfileUpdate(queryClient: QueryClient, profile: ProfileView) {
  queryClient.setQueryData(profileQueryKey(profile.username), profile);
  void queryClient.invalidateQueries({ queryKey: ["follows"] });
  void queryClient.invalidateQueries({ queryKey: postKeys.feed("following") });
}

export async function copyPostLink(path: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(new URL(path, window.location.origin).toString());
    return true;
  } catch {
    return false;
  }
}
