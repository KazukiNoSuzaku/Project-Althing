import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, CalendarDays, Link2, MapPin, UserX } from "lucide-react";
import { useState } from "react";
import { useNavigate, useParams } from "react-router";

import { ApiError, api, type PublicProfile } from "../api/client";
import { HeaderTabs } from "../components/layout/PageHeader";
import { Avatar } from "../components/ui/Avatar";
import { Button } from "../components/ui/Button";
import { EmptyState } from "../components/ui/EmptyState";
import { Skeleton } from "../components/ui/Skeleton";
import { profileQueryKey, useMe } from "../features/auth/session";
import { EditProfileDialog } from "../features/profile/EditProfileDialog";

const TABS = [
  { id: "posts", label: "Posts" },
  { id: "replies", label: "Replies" },
  { id: "media", label: "Media" },
  { id: "likes", label: "Likes" },
] as const;
type Tab = (typeof TABS)[number]["id"];

export function ProfilePage() {
  const { username = "" } = useParams();
  const me = useMe();
  const isMe = me.profile.username.toLowerCase() === username.toLowerCase();

  const query = useQuery({
    queryKey: profileQueryKey(username),
    queryFn: () => api.profile(username),
    // Our own profile is already known: show it instantly.
    initialData: isMe ? me.profile : undefined,
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 2,
  });

  const [tab, setTab] = useState<Tab>("posts");
  const [editing, setEditing] = useState(false);

  if (query.error instanceof ApiError && query.error.status === 404) {
    return (
      <>
        <ProfileTopBar title="Profile" />
        <div className="aspect-[3/1] bg-surface" />
        <EmptyState icon={UserX} title="This account doesn't exist" description={`Try searching for another. @${username}`} />
      </>
    );
  }

  const profile = query.data;

  return (
    <>
      <ProfileTopBar title={profile?.display_name ?? `@${username}`} />
      {profile ? (
        <ProfileHeader
          profile={profile}
          action={
            isMe ? (
              <Button variant="secondary" onClick={() => setEditing(true)}>
                Edit profile
              </Button>
            ) : null
          }
        />
      ) : (
        <ProfileHeaderSkeleton />
      )}

      <div className="border-b border-border">
        <HeaderTabs tabs={TABS} active={tab} onChange={setTab} />
      </div>
      <EmptyState
        icon={CalendarDays}
        title={isMe ? "You haven't posted yet" : `@${profile?.username ?? username} hasn't posted yet`}
        description="When posts are published, they'll show up here."
      />

      {editing && <EditProfileDialog me={me} onClose={() => setEditing(false)} />}
    </>
  );
}

function ProfileTopBar({ title }: { title: string }) {
  const navigate = useNavigate();
  return (
    <div className="sticky top-0 z-20 flex items-center gap-6 bg-bg/85 px-2 py-1.5 backdrop-blur-md">
      <button
        type="button"
        onClick={() => (window.history.length > 1 ? navigate(-1) : navigate("/"))}
        className="rounded-full p-2 hover:bg-surface-hover"
        aria-label="Back"
      >
        <ArrowLeft className="size-5" />
      </button>
      <h1 className="truncate text-xl font-extrabold tracking-tight">{title}</h1>
    </div>
  );
}

const joinedFormat = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });

function ProfileHeader({ profile, action }: { profile: PublicProfile; action: React.ReactNode }) {
  const websiteLabel = profile.website.replace(/^https?:\/\//, "").replace(/\/$/, "");
  return (
    <section>
      <div className="aspect-[3/1] bg-surface">
        {profile.banner_url && <img src={profile.banner_url} alt="" className="size-full object-cover" />}
      </div>
      <div className="px-4">
        <div className="flex items-start justify-between">
          <Avatar user={profile} className="-mt-[12%] aspect-square w-[25%] max-w-36 min-w-20 border-4 border-bg text-7xl" />
          <div className="pt-3">{action}</div>
        </div>
        <div className="mt-2">
          <h2 className="text-xl leading-tight font-extrabold break-words">{profile.display_name}</h2>
          <p className="text-muted">@{profile.username}</p>
        </div>
        {profile.bio && <p className="mt-3 whitespace-pre-line break-words">{profile.bio}</p>}
        <ul className="mt-3 flex flex-wrap gap-x-4 gap-y-1 pb-4 text-muted">
          {profile.location && (
            <li className="flex items-center gap-1">
              <MapPin className="size-4" />
              {profile.location}
            </li>
          )}
          {profile.website && (
            <li className="flex items-center gap-1">
              <Link2 className="size-4" />
              <a href={profile.website} target="_blank" rel="noopener noreferrer ugc" className="text-accent hover:underline">
                {websiteLabel}
              </a>
            </li>
          )}
          <li className="flex items-center gap-1">
            <CalendarDays className="size-4" />
            Joined {joinedFormat.format(profile.joined_at)}
          </li>
        </ul>
      </div>
    </section>
  );
}

function ProfileHeaderSkeleton() {
  return (
    <section aria-label="Loading profile">
      <div className="aspect-[3/1] bg-surface" />
      <div className="px-4 pb-4">
        <div className="-mt-[12%] aspect-square w-[25%] max-w-36 min-w-20 rounded-full border-4 border-bg bg-skeleton" />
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
