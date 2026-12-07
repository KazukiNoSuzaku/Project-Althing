import { Link } from "react-router";

import type { AccountSuggestion } from "../../api/client";
import { ProfileRow } from "../../components/profile/ProfileRow";
import { Avatar } from "../../components/ui/Avatar";
import { Skeleton } from "../../components/ui/Skeleton";
import { FollowButton } from "../social/FollowButton";
import { useSuggestedAccounts } from "./queries";

/** Why an account is suggested: "Followed by @bob and 3 others". */
export function suggestionReason(suggestion: AccountSuggestion): string {
  const by = suggestion.followed_by;
  if (!by) return "Popular on Althing";
  const others = suggestion.mutuals - 1;
  return others > 0 ? `Followed by @${by.username} and ${others} other${others === 1 ? "" : "s"}` : `Followed by @${by.username}`;
}

/** The right rail's short list: name, handle, why, and a follow button. */
export function WhoToFollowCompact({ limit }: { limit: number }) {
  const accounts = useSuggestedAccounts(limit);
  if (accounts.isPending) {
    return (
      <div role="status" aria-label="Loading suggestions" className="mt-3 space-y-4">
        {Array.from({ length: limit }, (_, i) => (
          <div key={i} className="flex items-center gap-3">
            <Skeleton className="size-10 rounded-md" />
            <div className="flex-1 space-y-2">
              <Skeleton className="h-3.5 w-28" />
              <Skeleton className="h-3 w-20" />
            </div>
          </div>
        ))}
      </div>
    );
  }
  const items = accounts.data?.items ?? [];
  if (items.length === 0) {
    return <p className="mt-3 text-[15px] leading-relaxed text-muted">You're following everyone we'd suggest.</p>;
  }
  return (
    <ul className="-mx-3 mt-2">
      {items.map((suggestion) => {
        const { profile, viewer } = suggestion;
        return (
          <li key={profile.id} className="relative flex items-center gap-3 rounded-md px-3 py-2.5 transition-colors hover:bg-surface/60">
            <Avatar user={profile} className="size-10" />
            <div className="min-w-0 flex-1 leading-tight">
              <Link
                to={`/${profile.username}`}
                className="block truncate text-[15px] font-semibold after:absolute after:inset-0 hover:underline underline-offset-4"
              >
                {profile.display_name}
              </Link>
              <p className="truncate text-[13px] text-muted">@{profile.username}</p>
              <p className="mt-0.5 truncate text-[12px] text-faint">{suggestionReason(suggestion)}</p>
            </div>
            <FollowButton username={profile.username} viewer={viewer} size="sm" className="relative z-10 shrink-0" />
          </li>
        );
      })}
    </ul>
  );
}

/** Explore's list: full profile rows with the reason underneath. */
export function WhoToFollowList({ limit, meId }: { limit: number; meId: string }) {
  const accounts = useSuggestedAccounts(limit);
  const items = accounts.data?.items ?? [];
  if (accounts.isPending || items.length === 0) return null;
  return (
    <ul>
      {items.map((suggestion) => (
        <ProfileRow
          key={suggestion.profile.id}
          item={{ profile: suggestion.profile, viewer: suggestion.viewer }}
          isMe={suggestion.profile.id === meId}
          context={suggestionReason(suggestion)}
        />
      ))}
    </ul>
  );
}
