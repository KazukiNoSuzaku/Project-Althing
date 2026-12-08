import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../api/client";
import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { PostFeed } from "../components/post/PostFeed";
import { EmptyState } from "../components/ui/EmptyState";
import { Composer } from "../features/compose/Composer";
import { postKeys } from "../features/posts/queries";
import { NewPostsPill } from "../features/realtime/NewPostsPill";
import { StoryTray } from "../features/stories/StoryTray";

const FEED_TABS = [
  { id: "for-you", label: "For you" },
  { id: "following", label: "Following" },
] as const;
type FeedTab = (typeof FEED_TABS)[number]["id"];

const TAB_STORAGE_KEY = "althing.feedTab";

export function HomePage() {
  // Remember which feed the user was last on.
  const [tab, setTab] = useState<FeedTab>(() =>
    localStorage.getItem(TAB_STORAGE_KEY) === "following" ? "following" : "for-you",
  );
  const changeTab = (next: FeedTab) => {
    localStorage.setItem(TAB_STORAGE_KEY, next);
    setTab(next);
  };

  return (
    <>
      <PageHeader title="Home" trailing={import.meta.env.DEV ? <ServerStatus /> : undefined}>
        <HeaderTabs tabs={FEED_TABS} active={tab} onChange={changeTab} />
      </PageHeader>
      {tab === "following" && <NewPostsPill feedKey={postKeys.feed("following")} />}
      <StoryTray />
      <div className="hidden sm:block">
        <Composer />
      </div>
      {tab === "following" ? (
        <PostFeed
          key="following"
          queryKey={postKeys.feed("following")}
          fetchPage={api.followingFeed}
          empty={
            <EmptyState
              title="No posts from people you follow"
              description="Follow people and their posts appear here, newest first."
            />
          }
        />
      ) : (
        <PostFeed
          key="for-you"
          queryKey={postKeys.feed("for-you")}
          fetchPage={api.forYouFeed}
          empty={
            <EmptyState
              title="Nothing to recommend yet"
              description="Follow a few people and like what you enjoy: For You learns from both."
            />
          }
        />
      )}
    </>
  );
}

/** Development aid: whether the frontend can reach the Rust server. */
function ServerStatus() {
  const health = useQuery({ queryKey: ["health"], queryFn: api.health, refetchInterval: 15_000 });
  const state = health.isPending ? "connecting" : health.isError ? "offline" : `v${health.data.version}`;
  return (
    <span role="status" className="flex items-center gap-2 font-mono text-[12px] text-muted" title="API server status">
      <span className={`size-1.5 ${health.isError ? "bg-danger" : health.isPending ? "bg-faint" : "bg-repost"}`} />
      api {state}
    </span>
  );
}
