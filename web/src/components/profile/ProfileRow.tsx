import type { ReactNode } from "react";
import { Link } from "react-router";

import type { ListedProfile } from "../../api/client";
import { FollowButton } from "../../features/social/FollowButton";
import { Avatar } from "../ui/Avatar";

/** An account in a list: name, handle, bio and a follow button. */
export function ProfileRow({ item, isMe, context }: { item: ListedProfile; isMe: boolean; context?: ReactNode }) {
  const { profile, viewer } = item;
  return (
    <li className="relative flex gap-3 border-b border-line px-4 py-3.5 transition-colors hover:bg-surface/60 sm:px-6">
      <Avatar user={profile} className="size-11" />
      <div className="min-w-0 flex-1">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0 leading-tight">
            {/* The whole row is clickable through this link's ::after. */}
            <Link to={`/${profile.username}`} className="block truncate text-[15px] font-semibold after:absolute after:inset-0 hover:underline underline-offset-4">
              {profile.display_name}
            </Link>
            <p className="mt-0.5 flex items-center gap-2 truncate text-[14px] text-muted">
              @{profile.username}
              {viewer.followed_by && !isMe && (
                <span className="rounded-sm bg-surface px-1.5 py-0.5 text-[11px] font-medium">Follows you</span>
              )}
            </p>
          </div>
          {!isMe && <FollowButton username={profile.username} viewer={viewer} size="sm" className="relative z-10 shrink-0" />}
        </div>
        {profile.bio && <p className="mt-1.5 line-clamp-2 text-[15px] break-words">{profile.bio}</p>}
        {context && <p className="mt-1.5 text-[13px] text-muted">{context}</p>}
      </div>
    </li>
  );
}
