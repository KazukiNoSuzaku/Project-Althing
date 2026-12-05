import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { ApiError, api, type EngagementView, type PostView, type Reaction } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { useMe } from "../auth/session";
import { postKeys } from "./queries";

type Patch = (post: PostView) => PostView;

/** Applies `patch` to every copy of a post (and quotes of it) in a cached value. */
function patchValue(value: unknown, id: string, patch: Patch): unknown {
  if (Array.isArray(value)) {
    let changed = false;
    const next = value.map((item) => {
      const patched = patchValue(item, id, patch);
      if (patched !== item) changed = true;
      return patched;
    });
    return changed ? next : value;
  }
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    // A post: it has an author and a body.
    let current = record;
    if ("author" in record && "body" in record && "viewer" in record) {
      if (record.id === id) current = patch(record as unknown as PostView) as unknown as Record<string, unknown>;
    }
    let changed = current !== record;
    const next: Record<string, unknown> = { ...current };
    for (const [key, child] of Object.entries(current)) {
      if (child && typeof child === "object") {
        const patched = patchValue(child, id, patch);
        if (patched !== child) {
          next[key] = patched;
          changed = true;
        }
      }
    }
    return changed ? next : value;
  }
  return value;
}

/** Every feed, timeline and thread that contains the post gets the change. */
export function patchPostEverywhere(queryClient: QueryClient, id: string, patch: Patch) {
  queryClient.setQueriesData({ queryKey: postKeys.all }, (data: unknown) => patchValue(data, id, patch));
}

const FIELD: Record<Reaction, { flag: "liked" | "reposted" | "bookmarked"; count?: "like_count" | "repost_count" }> = {
  like: { flag: "liked", count: "like_count" },
  repost: { flag: "reposted", count: "repost_count" },
  bookmark: { flag: "bookmarked" },
};

function toggled(post: PostView, reaction: Reaction, on: boolean): PostView {
  const { flag, count } = FIELD[reaction];
  if (post.viewer[flag] === on) return post;
  const next = { ...post, viewer: { ...post.viewer, [flag]: on } };
  if (count) next[count] = Math.max(0, post[count] + (on ? 1 : -1));
  return next;
}

function withServerCounts(post: PostView, engagement: EngagementView): PostView {
  return {
    ...post,
    reply_count: engagement.reply_count,
    like_count: engagement.like_count,
    repost_count: engagement.repost_count,
    quote_count: engagement.quote_count,
    viewer: engagement.viewer,
  };
}

/**
 * Like, repost or bookmark with no waiting: the change shows everywhere the
 * post appears at once, then the server's counts replace the guess. If the
 * request fails, the change is undone and a toast explains.
 */
export function useReaction() {
  const queryClient = useQueryClient();
  const toast = useToast();
  const me = useMe();

  return useMutation({
    mutationFn: ({ post, reaction, on }: { post: PostView; reaction: Reaction; on: boolean }) =>
      api.react(post.id, reaction, on),
    onMutate: async ({ post, reaction, on }) => {
      await queryClient.cancelQueries({ queryKey: postKeys.all });
      patchPostEverywhere(queryClient, post.id, (p) => toggled(p, reaction, on));
    },
    onSuccess: (engagement, { post, reaction, on }) => {
      patchPostEverywhere(queryClient, post.id, (p) => withServerCounts(p, engagement));
      if (reaction === "repost") {
        void queryClient.invalidateQueries({ queryKey: postKeys.timeline(me.profile.username, "posts") });
        toast(on ? "Reposted" : "Repost removed");
      }
      if (reaction === "bookmark") toast(on ? "Added to bookmarks" : "Removed from bookmarks");
    },
    onError: (error, { post, reaction, on }) => {
      patchPostEverywhere(queryClient, post.id, (p) => toggled(p, reaction, !on));
      toast(
        error instanceof ApiError && error.status === 404 ? "That post is no longer available." : "Couldn't save that. Try again.",
        "error",
      );
    },
  });
}
