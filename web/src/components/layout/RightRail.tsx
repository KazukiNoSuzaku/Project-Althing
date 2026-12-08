import clsx from "clsx";
import { Link, useLocation } from "react-router";

import { SearchBox } from "../../features/discovery/SearchBox";
import { Trends } from "../../features/discovery/Trends";
import { WhoToFollowCompact } from "../../features/discovery/WhoToFollow";

/**
 * Wide-screen column: search with suggestions, what's trending, and who to
 * follow. Explore has all three in its main column, so the rail shows only
 * who to follow there.
 */
export function RightRail() {
  const onExplore = useLocation().pathname === "/explore";
  return (
    <aside aria-label="Discover" className="sticky top-0 hidden h-dvh w-[336px] shrink-0 flex-col overflow-y-auto px-6 pt-2 xl:flex">
      {!onExplore && (
        <div className="flex h-14 shrink-0 items-center">
          <SearchBox />
        </div>
      )}

      {!onExplore && (
        <section aria-labelledby="rail-trends" className="mt-4 border-t border-line pt-5">
          <div className="flex items-baseline justify-between">
            <h2 id="rail-trends" className="label text-muted">
              Trending
            </h2>
            <Link to="/explore" className="text-[13px] text-muted hover:text-fg">
              Show more
            </Link>
          </div>
          <Trends limit={5} compact />
        </section>
      )}

      <section aria-labelledby="rail-follow" className={clsx(onExplore ? "pt-[22px]" : "mt-6 border-t border-line pt-5")}>
        <h2 id="rail-follow" className="label text-muted">
          {/* Explore has its own "Who to follow"; landmarks need distinct names. */}
          {onExplore ? "More to follow" : "Who to follow"}
        </h2>
        <WhoToFollowCompact limit={3} />
      </section>

      <footer className="mt-auto flex flex-wrap gap-x-4 gap-y-1 border-t border-line py-5 text-[13px] text-faint">
        <span>Althing</span>
        <span>Built with Rust and WebAssembly</span>
      </footer>
    </aside>
  );
}
