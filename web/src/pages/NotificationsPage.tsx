import { Bell } from "lucide-react";
import { useState } from "react";

import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

const TABS = [
  { id: "all", label: "All" },
  { id: "mentions", label: "Mentions" },
  { id: "follows", label: "Follows" },
] as const;

export function NotificationsPage() {
  const [tab, setTab] = useState<(typeof TABS)[number]["id"]>("all");
  return (
    <>
      <PageHeader title="Notifications">
        <HeaderTabs tabs={TABS} active={tab} onChange={setTab} />
      </PageHeader>
      <EmptyState
        icon={Bell}
        title="Nothing to see here — yet"
        description="Likes, replies, mentions and new followers will appear here in real time."
      />
    </>
  );
}
