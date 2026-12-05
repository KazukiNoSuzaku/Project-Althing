import clsx from "clsx";

/** A shimmering placeholder block. Use while content is loading, never a bare spinner. */
export function Skeleton({ className }: { className?: string }) {
  return <div aria-hidden className={clsx("animate-shimmer rounded-md bg-skeleton", className)} />;
}

/** Placeholder with the same dimensions as a post card, so nothing shifts when posts load. */
export function PostSkeleton({ withMedia = false }: { withMedia?: boolean }) {
  return (
    <div className="flex gap-3 border-b border-border px-4 py-3">
      <Skeleton className="size-10 shrink-0 rounded-full" />
      <div className="flex-1 space-y-2 py-1">
        <div className="flex gap-2">
          <Skeleton className="h-3.5 w-28" />
          <Skeleton className="h-3.5 w-16" />
        </div>
        <Skeleton className="h-3.5 w-full" />
        <Skeleton className="h-3.5 w-4/5" />
        {withMedia && <Skeleton className="mt-2 aspect-video w-full rounded-card" />}
        <div className="flex justify-between pt-2 pr-8">
          {Array.from({ length: 4 }, (_, i) => (
            <Skeleton key={i} className="h-4 w-8" />
          ))}
        </div>
      </div>
    </div>
  );
}

export function FeedSkeleton({ count = 5 }: { count?: number }) {
  return (
    <div role="status" aria-label="Loading posts">
      {Array.from({ length: count }, (_, i) => (
        <PostSkeleton key={i} withMedia={i % 3 === 1} />
      ))}
    </div>
  );
}
