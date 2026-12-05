import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { ArrowLeft } from "lucide-react";
import { useEffect, useRef } from "react";
import { Link, NavLink, useNavigate, useParams } from "react-router";

import { api, type FollowListKind, type ListedProfile } from "../api/client";
import { Avatar } from "../components/ui/Avatar";
import { EmptyState } from "../components/ui/EmptyState";
import { Skeleton } from "../components/ui/Skeleton";
import { Spinner } from "../components/ui/Spinner";
import { profileQueryKey, useMe } from "../features/auth/session";
import { followListKey } from "../features/posts/queries";
import { FollowButton } from "../features/social/FollowButton";

export function FollowListPage({ kind }: { kind: FollowListKind }) {
  const { username = "" } = useParams();
  const navigate = useNavigate();
  const me = useMe();
  const isMe = me.profile.username.toLowerCase() === username.toLowerCase();
  const profile = useQuery({ queryKey: profileQueryKey(username), queryFn: () => api.profile(username) });

  const list = useInfiniteQuery({
    queryKey: followListKey(username, kind),
    queryFn: ({ pageParam }) => api.followList(username, kind, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
  });

  const sentinel = useRef<HTMLDivElement>(null);
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = list;
  useEffect(() => {
    const element = sentinel.current;
    if (!element || !hasNextPage) return;
    const observer = new IntersectionObserver(([entry]) => entry?.isIntersecting && !isFetchingNextPage && void fetchNextPage(), {
      rootMargin: "600px 0px",
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);

  const items = list.data?.pages.flatMap((page) => page.items) ?? [];
  const name = profile.data?.display_name ?? `@${username}`;

  return (
    <>
      <div className="sticky top-0 z-20 border-b border-line bg-bg">
        <div className="flex h-14 items-center gap-2 px-2 sm:px-3">
          <button
            type="button"
            onClick={() => (window.history.length > 1 ? navigate(-1) : navigate(`/${username}`))}
            className="icon-btn"
            aria-label="Back"
          >
            <ArrowLeft className="size-5" strokeWidth={1.8} />
          </button>
          <div className="min-w-0 leading-tight">
            <h1 className="truncate text-[17px] font-semibold tracking-[-0.02em]">{name}</h1>
            <p className="truncate text-[13px] text-muted">@{profile.data?.username ?? username}</p>
          </div>
        </div>
        <nav className="flex gap-7 px-4 sm:px-6" aria-label="Lists">
          {(["followers", "following"] as const).map((target) => (
            <NavLink
              key={target}
              to={`/${username}/${target}`}
              replace
              className={({ isActive }) =>
                clsx("relative h-11 content-center text-[15px]", isActive ? "font-semibold text-fg" : "font-medium text-muted hover:text-fg")
              }
            >
              {({ isActive }) => (
                <>
                  {target === "followers" ? "Followers" : "Following"}
                  {isActive && <span aria-hidden className="absolute inset-x-0 -bottom-px h-0.5 bg-accent" />}
                </>
              )}
            </NavLink>
          ))}
        </nav>
      </div>

      {list.isPending ? (
        <ListSkeleton />
      ) : items.length === 0 ? (
        <EmptyState
          title={
            kind === "followers"
              ? isMe
                ? "No followers yet"
                : `@${username} has no followers yet`
              : isMe
                ? "You aren't following anyone"
                : `@${username} isn't following anyone`
          }
          description={
            kind === "followers"
              ? "When someone follows this account, they're listed here."
              : "Accounts they follow are listed here, most recent first."
          }
        />
      ) : (
        <ul>
          {items.map((item) => (
            <ProfileRow key={item.profile.id} item={item} isMe={item.profile.id === me.profile.id} />
          ))}
        </ul>
      )}
      <div ref={sentinel} className="grid h-16 place-items-center">
        {isFetchingNextPage && <Spinner className="size-5 text-muted" />}
      </div>
    </>
  );
}

function ProfileRow({ item, isMe }: { item: ListedProfile; isMe: boolean }) {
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
      </div>
    </li>
  );
}

function ListSkeleton() {
  return (
    <div role="status" aria-label="Loading">
      {Array.from({ length: 5 }, (_, i) => (
        <div key={i} className="flex gap-3 border-b border-line px-4 py-4 sm:px-6">
          <Skeleton className="size-11 rounded-md" />
          <div className="flex-1 space-y-2 pt-1">
            <Skeleton className="h-3.5 w-36" />
            <Skeleton className="h-3 w-24" />
          </div>
        </div>
      ))}
    </div>
  );
}
