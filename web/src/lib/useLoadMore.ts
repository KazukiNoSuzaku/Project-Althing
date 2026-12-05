import { useEffect, useRef } from "react";

/**
 * Calls `loadMore` when the returned element comes within 800px of the
 * viewport, so scrolling never reaches the end of what's loaded.
 */
export function useLoadMore({
  hasMore,
  loading,
  loadMore,
}: {
  hasMore: boolean;
  loading: boolean;
  loadMore: () => unknown;
}) {
  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = sentinel.current;
    if (!element || !hasMore) return;
    const observer = new IntersectionObserver(([entry]) => entry?.isIntersecting && !loading && void loadMore(), {
      rootMargin: "800px 0px",
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [hasMore, loading, loadMore]);
  return sentinel;
}
