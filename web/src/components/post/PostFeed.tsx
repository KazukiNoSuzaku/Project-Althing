import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import { useEffect, useRef, type ReactNode } from "react";

import type { PostPage } from "../../api/client";
import { Button } from "../ui/Button";
import { Skeleton } from "../ui/Skeleton";
import { Spinner } from "../ui/Spinner";
import { PostCard } from "./PostCard";

/** An endless, newest-first list of posts that loads the next page as you near the end. */
export function PostFeed({
  queryKey,
  fetchPage,
  empty,
  enabled = true,
}: {
  queryKey: QueryKey;
  fetchPage: (cursor: string | null) => Promise<PostPage>;
  empty: ReactNode;
  enabled?: boolean;
}) {
  const query = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam }) => fetchPage(pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
    enabled,
  });

  const sentinel = useRef<HTMLDivElement>(null);
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  useEffect(() => {
    const element = sentinel.current;
    if (!element || !hasNextPage) return;
    const observer = new IntersectionObserver(
      ([entry]) => entry?.isIntersecting && !isFetchingNextPage && void fetchNextPage(),
      { rootMargin: "800px 0px" }, // start early so scrolling never hits the end
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);

  if (query.isPending) return <FeedSkeleton />;
  if (query.isError) {
    return (
      <div className="px-6 py-10">
        <p className="text-muted">Couldn't load posts.</p>
        <Button variant="secondary" size="sm" className="mt-4" onClick={() => void query.refetch()}>
          Try again
        </Button>
      </div>
    );
  }

  const items = query.data.pages.flatMap((page) => page.items);
  if (items.length === 0) return <>{empty}</>;

  return (
    <div>
      {items.map(({ post, reposted_by }) => (
        <PostCard key={`${reposted_by?.username ?? ""}:${post.id}`} post={post} repostedBy={reposted_by} />
      ))}
      <div ref={sentinel} className="grid h-20 place-items-center">
        {isFetchingNextPage && <Spinner className="size-5 text-muted" />}
        {!hasNextPage && items.length > 8 && <span className="text-[13px] text-faint">You're all caught up</span>}
      </div>
    </div>
  );
}

export function FeedSkeleton({ count = 4 }: { count?: number }) {
  return (
    <div aria-label="Loading posts" role="status">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="flex gap-3 border-b border-line px-4 py-4 sm:px-6">
          <Skeleton className="size-10 rounded-md" />
          <div className="flex-1 space-y-2.5 pt-1">
            <Skeleton className="h-3.5 w-40" />
            <Skeleton className="h-3.5 w-full" />
            <Skeleton className={i % 2 ? "h-3.5 w-1/2" : "h-3.5 w-3/4"} />
          </div>
        </div>
      ))}
    </div>
  );
}
