import { useMutation, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { useEffect, useState } from "react";

import { ApiError, api, type RelationshipView } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { applyProfileUpdate } from "../posts/queries";

/**
 * Follow / Following. Updates instantly and rolls back if the server says
 * no. Hovering "Following" previews the action: "Unfollow".
 */
export function FollowButton({
  username,
  viewer,
  size = "md",
  className,
}: {
  username: string;
  viewer: RelationshipView;
  size?: "sm" | "md";
  className?: string;
}) {
  const queryClient = useQueryClient();
  const toast = useToast();
  // Optimistic state; `null` means "trust the server's value".
  const [optimistic, setOptimistic] = useState<boolean | null>(null);
  const following = optimistic ?? viewer.following;
  // Once fresh data arrives, it's the source of truth again.
  useEffect(() => setOptimistic(null), [viewer.following]);

  const mutation = useMutation({
    mutationFn: (follow: boolean) => (follow ? api.follow(username) : api.unfollow(username)),
    onMutate: (follow) => setOptimistic(follow),
    onSuccess: (profile) => applyProfileUpdate(queryClient, profile),
    onError: (error) => {
      setOptimistic(null);
      toast(error instanceof ApiError && error.status === 403 ? `You can't follow @${username}.` : "Something went wrong. Try again.", "error");
    },
  });

  if (viewer.blocking || viewer.blocked_by) return null;

  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation();
        mutation.mutate(!following);
      }}
      aria-pressed={following}
      className={clsx(
        "btn group min-w-[104px]",
        size === "sm" && "btn-sm",
        following ? "btn-secondary hover:border-danger hover:text-danger" : "btn-primary",
        className,
      )}
    >
      {following ? (
        <>
          <span className="group-hover:hidden">Following</span>
          <span className="hidden group-hover:inline">Unfollow</span>
        </>
      ) : viewer.followed_by ? (
        "Follow back"
      ) : (
        "Follow"
      )}
    </button>
  );
}
