import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { ArrowLeft, Ban, Bookmark, CalendarDays, Flag, Link2, Mail, MapPin, Volume2, VolumeX } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";

import { ApiError, api, type ProfileTab, type ProfileView } from "../api/client";
import { HeaderTabs } from "../components/layout/PageHeader";
import { PostFeed } from "../components/post/PostFeed";
import { Avatar } from "../components/ui/Avatar";
import { Button } from "../components/ui/Button";
import { ConfirmDialog } from "../components/ui/ConfirmDialog";
import { EmptyState } from "../components/ui/EmptyState";
import { Menu, type MenuItem } from "../components/ui/Menu";
import { Skeleton } from "../components/ui/Skeleton";
import { useToast } from "../components/ui/Toaster";
import { profileQueryKey, useMe } from "../features/auth/session";
import { messageKeys } from "../features/messages/queries";
import { applyProfileUpdate, postKeys } from "../features/posts/queries";
import { EditProfileDialog } from "../features/profile/EditProfileDialog";
import { ReportDialog } from "../features/safety/ReportDialog";
import { useMute } from "../features/safety/queries";
import { FollowButton } from "../features/social/FollowButton";
import { useUserStories } from "../features/stories/queries";
import { StoryViewer } from "../features/stories/StoryViewer";
import { compactNumber } from "../lib/time";

const TABS = [
  { id: "posts", label: "Posts" },
  { id: "replies", label: "Replies" },
  { id: "media", label: "Media" },
  { id: "likes", label: "Likes" },
] as const satisfies readonly { id: ProfileTab; label: string }[];

export function ProfilePage() {
  const { username = "" } = useParams();
  const me = useMe();
  const isMe = me.profile.username.toLowerCase() === username.toLowerCase();

  const query = useQuery({
    queryKey: profileQueryKey(username),
    queryFn: () => api.profile(username),
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 2,
  });

  const [tab, setTab] = useState<ProfileTab>("posts");
  const [editing, setEditing] = useState(false);

  if (query.error instanceof ApiError && query.error.status === 404) {
    return (
      <>
        <ProfileTopBar title="Profile" />
        <div className="aspect-[3/1] bg-surface" />
        <EmptyState title="This account doesn't exist" description={`No one is using @${username}. Check the spelling and try again.`} />
      </>
    );
  }

  const profile = query.data;
  const hidden = profile && (profile.viewer.blocking || profile.viewer.blocked_by);

  return (
    <>
      <ProfileTopBar
        title={profile?.display_name ?? `@${username}`}
        subtitle={profile && !hidden ? `${compactNumber(profile.posts_count)} ${profile.posts_count === 1 ? "post" : "posts"}` : undefined}
      />
      {profile ? (
        <ProfileHeader
          profile={profile}
          isMe={isMe}
          action={
            isMe ? (
              <div className="flex items-center gap-2">
                {/* The phone tab bar has no Bookmarks tab; this is the way in. */}
                <Link to="/bookmarks" aria-label="Bookmarks" className="btn btn-secondary w-11 px-0 sm:hidden">
                  <Bookmark className="size-[18px]" strokeWidth={1.8} />
                </Link>
                <Button variant="secondary" onClick={() => setEditing(true)}>
                  Edit profile
                </Button>
              </div>
            ) : (
              <div className="flex items-center gap-2">
                <ProfileMenu profile={profile} />
                {!profile.viewer.blocking && !profile.viewer.blocked_by && <MessageButton username={profile.username} />}
                <FollowButton username={profile.username} viewer={profile.viewer} />
              </div>
            )
          }
        />
      ) : (
        <ProfileHeaderSkeleton />
      )}

      {profile?.viewer.blocking ? (
        <BlockedNotice profile={profile} />
      ) : profile?.viewer.blocked_by ? (
        <EmptyState title={`@${profile.username} blocked you`} description="You can't follow them or see their posts." />
      ) : (
        <>
          {profile?.viewer.muting && <MutedNotice profile={profile} />}
          <div className="border-b border-line">
            <HeaderTabs tabs={TABS} active={tab} onChange={setTab} />
          </div>
          <PostFeed
            key={`${username}-${tab}`}
            queryKey={postKeys.timeline(username, tab)}
            fetchPage={(cursor) => api.userPosts(username, tab, cursor)}
            empty={<TimelineEmpty tab={tab} isMe={isMe} username={profile?.username ?? username} />}
          />
        </>
      )}

      {editing && <EditProfileDialog me={me} onClose={() => setEditing(false)} />}
    </>
  );
}

function TimelineEmpty({ tab, isMe, username }: { tab: ProfileTab; isMe: boolean; username: string }) {
  const who = isMe ? "You haven't" : `@${username} hasn't`;
  const copy: Record<ProfileTab, [string, string]> = {
    posts: [`${who} posted yet`, isMe ? "When you post, it shows up here." : "When they post, it shows up here."],
    replies: [`${who} replied to anyone yet`, "Replies to other posts are listed here."],
    media: [`${who} posted photos yet`, "Posts with images are collected here."],
    likes: [isMe ? "You haven't liked anything yet" : `@${username} hasn't liked anything yet`, "Liked posts are listed here, most recent first."],
  };
  const [title, description] = copy[tab];
  return <EmptyState title={title} description={description} />;
}

function ProfileTopBar({ title, subtitle }: { title: string; subtitle?: string }) {
  const navigate = useNavigate();
  return (
    <div className="sticky top-0 z-20 flex h-14 items-center gap-2 border-b border-line bg-bg px-2 sm:px-3">
      <button
        type="button"
        onClick={() => (window.history.length > 1 ? navigate(-1) : navigate("/"))}
        className="icon-btn"
        aria-label="Back"
      >
        <ArrowLeft className="size-5" strokeWidth={1.8} />
      </button>
      <div className="min-w-0 leading-tight">
        <h1 className="truncate text-[17px] font-semibold tracking-[-0.02em]">{title}</h1>
        {subtitle && <p className="font-mono text-[12px] text-muted tnum">{subtitle}</p>}
      </div>
    </div>
  );
}

/** The profile photo; with live stories, framed and tappable to watch them. */
function ProfileAvatar({ profile }: { profile: ProfileView }) {
  const stories = useUserStories(profile.username);
  const [viewing, setViewing] = useState(false);
  const group = stories.data;
  const avatar = <Avatar user={profile} className="aspect-square w-full rounded-lg border-4 border-bg text-7xl" />;
  return (
    <div className="-mt-[11%] w-[23%] max-w-[132px] min-w-[84px]">
      {group ? (
        <button
          type="button"
          onClick={() => setViewing(true)}
          aria-label={`View ${profile.display_name}'s story`}
          className={clsx(
            "block w-full rounded-lg transition-transform duration-150 active:scale-[0.98]",
            group.all_seen ? "outline-1 outline-line-strong" : "outline-[3px] outline-accent",
          )}
        >
          {avatar}
        </button>
      ) : (
        avatar
      )}
      {viewing && group && <StoryViewer groups={[group]} start={0} onClose={() => setViewing(false)} />}
    </div>
  );
}

const joinedFormat = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });

function ProfileHeader({ profile, isMe, action }: { profile: ProfileView; isMe: boolean; action: React.ReactNode }) {
  const websiteLabel = profile.website.replace(/^https?:\/\//, "").replace(/\/$/, "");
  const hidden = profile.viewer.blocking || profile.viewer.blocked_by;
  return (
    <section>
      <div className="aspect-[3/1] bg-surface">
        {profile.banner_url && <img src={profile.banner_url} alt="" className="size-full object-cover" />}
      </div>
      <div className="px-4 sm:px-6">
        <div className="flex items-end justify-between gap-4">
          <ProfileAvatar profile={profile} />
          <div className="pb-1">{action}</div>
        </div>
        <div className="mt-4">
          <h2 className="text-[30px] leading-[1.05] font-semibold tracking-[-0.035em] break-words">{profile.display_name}</h2>
          <p className="mt-1 flex items-center gap-2 text-[15px] text-muted">
            @{profile.username}
            {profile.viewer.followed_by && !isMe && (
              <span className="rounded-sm bg-surface px-1.5 py-0.5 text-[12px] font-medium text-muted">Follows you</span>
            )}
          </p>
        </div>
        {!hidden && profile.bio && <p className="mt-4 max-w-[58ch] whitespace-pre-line break-words">{profile.bio}</p>}
        <ul className="mt-4 flex flex-wrap gap-x-5 gap-y-1.5 text-[14px] text-muted">
          {!hidden && profile.location && (
            <li className="flex items-center gap-1.5">
              <MapPin className="size-[15px]" strokeWidth={1.7} />
              {profile.location}
            </li>
          )}
          {!hidden && profile.website && (
            <li className="flex items-center gap-1.5">
              <Link2 className="size-[15px]" strokeWidth={1.7} />
              <a href={profile.website} target="_blank" rel="noopener noreferrer ugc" className="link">
                {websiteLabel}
              </a>
            </li>
          )}
          <li className="flex items-center gap-1.5">
            <CalendarDays className="size-[15px]" strokeWidth={1.7} />
            Joined {joinedFormat.format(profile.joined_at)}
          </li>
        </ul>
        {!hidden && (
          <div className="mt-4 flex gap-6 pb-5 text-[15px]">
            <Stat to={`/${profile.username}/following`} value={profile.following_count} label="Following" />
            <Stat
              to={`/${profile.username}/followers`}
              value={profile.followers_count}
              label={profile.followers_count === 1 ? "Follower" : "Followers"}
            />
          </div>
        )}
        {hidden && <div className="pb-5" />}
      </div>
    </section>
  );
}

function Stat({ to, value, label }: { to: string; value: number; label: string }) {
  return (
    <Link to={to} className="group">
      <span className="font-mono font-semibold tnum">{compactNumber(value)}</span>{" "}
      <span className="text-muted group-hover:text-fg group-hover:underline underline-offset-4">{label}</span>
    </Link>
  );
}

function useBlock(username: string) {
  const queryClient = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: (block: boolean) => (block ? api.block(username) : api.unblock(username)),
    onSuccess: (profile, block) => {
      applyProfileUpdate(queryClient, profile);
      void queryClient.invalidateQueries({ queryKey: postKeys.all });
      toast(block ? `Blocked @${profile.username}` : `Unblocked @${profile.username}`);
    },
    onError: () => toast("Something went wrong. Try again.", "error"),
  });
}

function ProfileMenu({ profile }: { profile: ProfileView }) {
  const toast = useToast();
  const block = useBlock(profile.username);
  const mute = useMute(profile.username);
  const [confirming, setConfirming] = useState(false);
  const [reporting, setReporting] = useState(false);

  const items: MenuItem[] = [
    {
      label: "Copy link to profile",
      icon: Link2,
      onSelect: async () => {
        try {
          await navigator.clipboard.writeText(`${window.location.origin}/${profile.username}`);
          toast("Link copied");
        } catch {
          toast("Couldn't copy the link", "error");
        }
      },
    },
    profile.viewer.muting
      ? { label: `Unmute @${profile.username}`, icon: Volume2, onSelect: () => mute.mutate(false) }
      : { label: `Mute @${profile.username}`, icon: VolumeX, onSelect: () => mute.mutate(true) },
    profile.viewer.blocking
      ? { label: `Unblock @${profile.username}`, icon: Ban, onSelect: () => block.mutate(false) }
      : { label: `Block @${profile.username}`, icon: Ban, danger: true, onSelect: () => setConfirming(true) },
    { label: `Report @${profile.username}`, icon: Flag, danger: true, onSelect: () => setReporting(true) },
  ];

  return (
    <>
      <div className="rounded-md border border-line-strong">
        <Menu label="More options" items={items} />
      </div>
      {confirming && (
        <ConfirmDialog
          title={`Block @${profile.username}?`}
          description="They won't be able to follow you, reply to you or see your posts, and you won't see theirs. Follows between you are removed."
          confirmLabel="Block"
          danger
          busy={block.isPending}
          onConfirm={() => block.mutate(true, { onSettled: () => setConfirming(false) })}
          onCancel={() => setConfirming(false)}
        />
      )}
      {reporting && <ReportDialog target={{ kind: "user", username: profile.username }} onClose={() => setReporting(false)} />}
    </>
  );
}

/** Shown on a muted account's profile: their posts are here, but nowhere else. */
function MutedNotice({ profile }: { profile: ProfileView }) {
  const mute = useMute(profile.username);
  return (
    <div className="flex items-center justify-between gap-4 border-b border-line bg-surface px-4 py-3 sm:px-6">
      <p className="text-[14px] text-muted">
        You muted @{profile.username}. Their posts don't appear in your feeds or notifications.
      </p>
      <Button size="sm" variant="secondary" loading={mute.isPending} onClick={() => mute.mutate(false)}>
        Unmute
      </Button>
    </div>
  );
}

function BlockedNotice({ profile }: { profile: ProfileView }) {
  const block = useBlock(profile.username);
  return (
    <EmptyState
      title={`You blocked @${profile.username}`}
      description="You won't see their posts, and they can't follow you or see yours."
      action={
        <Button variant="secondary" loading={block.isPending} onClick={() => block.mutate(false)}>
          Unblock
        </Button>
      }
    />
  );
}

function ProfileHeaderSkeleton() {
  return (
    <section aria-label="Loading profile">
      <div className="aspect-[3/1] bg-surface" />
      <div className="px-4 pb-5 sm:px-6">
        <div className="-mt-[11%] aspect-square w-[23%] max-w-[132px] min-w-[84px] rounded-lg border-4 border-bg bg-skeleton" />
        <div className="mt-3 space-y-2">
          <Skeleton className="h-5 w-40" />
          <Skeleton className="h-3.5 w-24" />
          <Skeleton className="mt-3 h-3.5 w-full" />
          <Skeleton className="h-3.5 w-2/3" />
        </div>
      </div>
    </section>
  );
}

/** Opens your conversation with them (starting one if you've never talked). */
function MessageButton({ username }: { username: string }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const toast = useToast();
  const open = useMutation({
    mutationFn: () => api.openConversation({ usernames: [username], title: "" }),
    onSuccess: (conversation) => {
      queryClient.setQueryData(messageKeys.conversation(conversation.id), conversation);
      navigate(`/messages/${conversation.id}`);
    },
    onError: (error) => toast(error instanceof ApiError ? error.message : "Couldn't open messages", "error"),
  });
  return (
    <Button
      variant="secondary"
      aria-label={`Message @${username}`}
      title="Message"
      className="w-11 px-0"
      loading={open.isPending}
      onClick={() => open.mutate()}
    >
      <Mail className="size-[18px]" strokeWidth={1.8} />
    </Button>
  );
}
