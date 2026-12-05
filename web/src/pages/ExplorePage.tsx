import { Search } from "lucide-react";

import { PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

export function ExplorePage() {
  return (
    <>
      <PageHeader title="Explore" />
      <div className="border-b border-line px-4 py-4 sm:px-6">
        <label className="relative block">
          <span className="sr-only">Search people and posts</span>
          <Search className="pointer-events-none absolute top-1/2 left-3.5 size-[18px] -translate-y-1/2 text-muted" strokeWidth={1.8} />
          <input
            type="search"
            placeholder="Search people and posts"
            className="h-12 w-full rounded-sm border border-line-strong bg-elevated pr-4 pl-11 text-[16px] outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-faint focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)] focus-visible:outline-none"
          />
        </label>
      </div>
      <EmptyState
        title="Nothing trending yet"
        description="The most talked-about topics and posts show up here as people post."
      />
    </>
  );
}
