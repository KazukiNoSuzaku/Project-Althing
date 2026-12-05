import { Search } from "lucide-react";

import { Skeleton } from "../ui/Skeleton";

/** Wide-screen sidebar: search, trends and suggested accounts (real data arrives in Phase 6). */
export function RightRail() {
  return (
    <aside aria-label="Discover" className="sticky top-0 hidden h-dvh w-80 shrink-0 flex-col gap-4 px-6 py-3 xl:flex">
      <label className="flex items-center gap-3 rounded-pill bg-surface px-4 py-2.5 text-muted focus-within:bg-bg focus-within:ring-2 focus-within:ring-accent">
        <Search className="size-4" />
        <input type="search" placeholder="Search Althing" className="w-full bg-transparent text-fg outline-none placeholder:text-muted" />
      </label>

      <section className="rounded-card border border-border p-4">
        <h2 className="mb-3 text-lg font-extrabold">Trending</h2>
        <ul className="space-y-4">
          {Array.from({ length: 4 }, (_, i) => (
            <li key={i} className="space-y-1.5">
              <Skeleton className="h-3 w-20" />
              <Skeleton className="h-4 w-36" />
            </li>
          ))}
        </ul>
      </section>

      <section className="rounded-card border border-border p-4">
        <h2 className="mb-3 text-lg font-extrabold">Who to follow</h2>
        <ul className="space-y-4">
          {Array.from({ length: 3 }, (_, i) => (
            <li key={i} className="flex items-center gap-3">
              <Skeleton className="size-10 rounded-full" />
              <div className="flex-1 space-y-1.5">
                <Skeleton className="h-3.5 w-24" />
                <Skeleton className="h-3 w-16" />
              </div>
              <Skeleton className="h-8 w-20 rounded-pill" />
            </li>
          ))}
        </ul>
      </section>
    </aside>
  );
}
