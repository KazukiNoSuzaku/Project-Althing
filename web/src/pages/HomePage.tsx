import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../api/client";
import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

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
      <EmptyState
        title={tab === "following" ? "No posts from people you follow" : "Nothing in your feed yet"}
        description={
          tab === "following"
            ? "Follow people and their posts appear here, newest first."
            : "Posts picked for you appear here once people start posting."
        }
      />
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
