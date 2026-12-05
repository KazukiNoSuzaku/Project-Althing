import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { FeedSkeleton } from "../components/ui/Skeleton";
import { api } from "../api/client";

const FEED_TABS = [
  { id: "for-you", label: "For You" },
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
      <PageHeader title="Home">
        <HeaderTabs tabs={FEED_TABS} active={tab} onChange={changeTab} />
      </PageHeader>
      {import.meta.env.DEV && <ServerStatus />}
      {/* Real posts arrive in Phase 3; the skeleton shows the final layout. */}
      <FeedSkeleton count={6} />
    </>
  );
}

/** Shows whether the frontend can reach the Rust server. */
function ServerStatus() {
  const health = useQuery({ queryKey: ["health"], queryFn: api.health, refetchInterval: 15_000 });

  const [dot, text] = health.isPending
    ? ["bg-muted animate-shimmer", "Connecting to the server…"]
    : health.isError
      ? ["bg-danger", health.error.message]
      : ["bg-repost", `Connected to Althing server v${health.data.version}`];

  return (
    <div role="status" className="flex items-center gap-2 border-b border-border px-4 py-2 text-sm text-muted">
      <span className={`size-2 rounded-full ${dot}`} />
      {text}
    </div>
  );
}
