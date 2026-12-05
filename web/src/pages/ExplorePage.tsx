import { Compass } from "lucide-react";

import { PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

export function ExplorePage() {
  return (
    <>
      <PageHeader title="Explore" />
      <EmptyState
        icon={Compass}
        title="Discover what's happening"
        description="Trending topics, search and suggested accounts will show up here."
      />
    </>
  );
}
