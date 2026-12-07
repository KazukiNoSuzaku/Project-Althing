import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { Search, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";

import { api, type SearchKind } from "../api/client";
import { HeaderTabs, PageHeader } from "../components/layout/PageHeader";
import { FeedSkeleton, PostFeed } from "../components/post/PostFeed";
import { PostCard } from "../components/post/PostCard";
import { ProfileRow } from "../components/profile/ProfileRow";
import { EmptyState } from "../components/ui/EmptyState";
import { Spinner } from "../components/ui/Spinner";
import { useMe } from "../features/auth/session";
import { discoveryKeys, hashtagOf, postCount } from "../features/discovery/queries";
import { Trends } from "../features/discovery/Trends";
import { WhoToFollowList } from "../features/discovery/WhoToFollow";
import { useDebouncedValue } from "../lib/useDebouncedValue";
import { useLoadMore } from "../lib/useLoadMore";

const TABS: readonly { id: SearchKind; label: string }[] = [
  { id: "top", label: "Top" },
  { id: "latest", label: "Latest" },
  { id: "people", label: "People" },
];

/**
 * Search as you type. The query lives in the URL (`?q=…&f=latest`), so
 * results can be linked, and Back returns to them. Without a query: what's
 * trending and who to follow.
 */
export function ExplorePage() {
  const [params, setParams] = useSearchParams();
  const q = params.get("q") ?? "";
  const kind = (TABS.find((t) => t.id === params.get("f"))?.id ?? "top") as SearchKind;

  // The field updates at once; the URL (and the search) once typing pauses.
  const [text, setText] = useState(q);
  const debounced = useDebouncedValue(text, 250);
  const written = useRef(q);
  useEffect(() => {
    const next = debounced.trim();
    if (next === written.current.trim()) return;
    written.current = next;
    setParams(
      (current) => {
        const updated = new URLSearchParams(current);
        if (next) updated.set("q", next);
        else updated.delete("q");
        return updated;
      },
      { replace: true },
    );
  }, [debounced, setParams]);
  // A link (a hashtag, a trend) changed the URL: show its query in the field.
  useEffect(() => {
    if (q.trim() !== written.current.trim()) {
      written.current = q;
      setText(q);
    }
  }, [q]);

  const setKind = (next: SearchKind) =>
    setParams(
      (current) => {
        const updated = new URLSearchParams(current);
        if (next === "top") updated.delete("f");
        else updated.set("f", next);
        return updated;
      },
      { replace: true },
    );

  const tag = hashtagOf(q);

  return (
    <>
      <PageHeader title="Explore">
        <div className="px-4 pb-3 sm:px-6">
          <label className="relative block">
            <span className="sr-only">Search people and posts</span>
            <Search className="pointer-events-none absolute top-1/2 left-3.5 size-[18px] -translate-y-1/2 text-muted" strokeWidth={1.8} />
            <input
              type="search"
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setText("");
              }}
              autoFocus={!q}
              enterKeyHint="search"
              placeholder="Search people, posts and #hashtags"
              className="h-12 w-full rounded-sm border border-line-strong bg-elevated pr-11 pl-11 text-[16px] outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-faint focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)] focus-visible:outline-none [&::-webkit-search-cancel-button]:hidden"
            />
            {text && (
              <button
                type="button"
                onClick={() => setText("")}
                aria-label="Clear search"
                className="icon-btn absolute top-1/2 right-1.5 size-9 -translate-y-1/2 text-muted"
              >
                <X className="size-4" strokeWidth={2} />
              </button>
            )}
          </label>
        </div>
        {q && <HeaderTabs tabs={TABS} active={kind} onChange={setKind} />}
      </PageHeader>

      {!q ? (
        <Discover />
      ) : (
        <>
          {tag && <HashtagHeader tag={tag} />}
          {tag && kind === "latest" ? (
            <PostFeed
              key={tag}
              queryKey={discoveryKeys.hashtagPosts(tag)}
              fetchPage={(cursor) => api.hashtagPosts(tag, cursor)}
              empty={<NoResults q={q} />}
            />
          ) : (
            <Results q={q} kind={kind} />
          )}
        </>
      )}
    </>
  );
}

function Discover() {
  const me = useMe();
  return (
    <>
      <section aria-labelledby="explore-trends">
        <h2 id="explore-trends" className="px-4 pt-6 pb-2 text-[22px] font-semibold tracking-[-0.03em] sm:px-6">
          Trending today
        </h2>
        <Trends limit={15} />
      </section>
      <section aria-labelledby="explore-follow" className="pb-10">
        <h2 id="explore-follow" className="px-4 pt-8 pb-2 text-[22px] font-semibold tracking-[-0.03em] sm:px-6">
          Who to follow
        </h2>
        <WhoToFollowList limit={5} meId={me.profile.id} />
      </section>
    </>
  );
}

function HashtagHeader({ tag }: { tag: string }) {
  const info = useQuery({ queryKey: discoveryKeys.hashtag(tag), queryFn: () => api.hashtag(tag) });
  return (
    <div className="border-b border-line px-4 py-5 sm:px-6">
      <p className="font-mono text-[12px] text-faint">Hashtag</p>
      <h2 className="mt-1 text-[28px] leading-[1.1] font-semibold tracking-[-0.03em] break-words">#{tag}</h2>
      <p className="mt-1.5 h-5 text-[14px] text-muted">{info.data ? postCount(Number(info.data.post_count)) : ""}</p>
    </div>
  );
}

function Results({ q, kind }: { q: string; kind: SearchKind }) {
  const me = useMe();
  const query = useInfiniteQuery({
    queryKey: discoveryKeys.search(q, kind),
    queryFn: ({ pageParam }) => api.search(q, kind, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
    // Keep showing the last results while the next query loads.
    placeholderData: keepPreviousData,
  });
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  const sentinel = useLoadMore({ hasMore: hasNextPage, loading: isFetchingNextPage, loadMore: fetchNextPage });

  if (query.isPending) return kind === "people" ? <Centered /> : <FeedSkeleton />;
  if (query.isError) {
    return <EmptyState title="Search isn't working" description="Something went wrong on our side. Try again in a moment." />;
  }

  const posts = query.data.pages.flatMap((page) => page.posts);
  const people = query.data.pages.flatMap((page) => page.people);
  const stale = query.isPlaceholderData;
  const empty = kind === "people" ? people.length === 0 : posts.length === 0;
  if (empty && !stale) return <NoResults q={q} people={kind === "people"} />;

  return (
    <div className={clsx("transition-opacity duration-150", stale && "opacity-60")} aria-busy={stale}>
      {kind === "people" ? (
        <ul>
          {people.map((item) => (
            <ProfileRow key={item.profile.id} item={item} isMe={item.profile.id === me.profile.id} />
          ))}
        </ul>
      ) : (
        posts.map((post) => <PostCard key={post.id} post={post} />)
      )}
      <div ref={sentinel} className="grid h-20 place-items-center">
        {isFetchingNextPage && <Spinner className="size-5 text-muted" />}
      </div>
    </div>
  );
}

function Centered() {
  return (
    <div className="grid h-40 place-items-center" role="status" aria-label="Searching">
      <Spinner className="size-5 text-muted" />
    </div>
  );
}

function NoResults({ q, people = false }: { q: string; people?: boolean }) {
  return (
    <EmptyState
      title={`No results for “${q.length > 40 ? `${q.slice(0, 39)}…` : q}”`}
      description={
        people
          ? "Try a name or a username, or check the spelling."
          : "Try different words, or search for a #hashtag or a person instead."
      }
    />
  );
}
