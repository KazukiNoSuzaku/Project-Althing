import clsx from "clsx";
import { TrendingUp } from "lucide-react";
import { Link } from "react-router";

import type { TrendView } from "../../api/client";
import { Skeleton } from "../../components/ui/Skeleton";
import { postCount, useTrends } from "./queries";

function trendMeta(trend: TrendView): string {
  if (trend.rising) return `${trend.posts_today.toLocaleString()} posts today`;
  return postCount(trend.post_count);
}

/**
 * Hashtags that are up today, numbered. `compact` is the right rail's
 * version; the full one is Explore's.
 */
export function Trends({ limit, compact = false }: { limit: number; compact?: boolean }) {
  const trends = useTrends(limit);

  if (trends.isPending) {
    return (
      <div role="status" aria-label="Loading trends" className={clsx(compact ? "mt-3 space-y-4" : "space-y-5 px-4 py-4 sm:px-6")}>
        {Array.from({ length: compact ? 4 : 6 }, (_, i) => (
          <div key={i} className="space-y-2">
            <Skeleton className="h-3.5 w-32" />
            <Skeleton className="h-3 w-20" />
          </div>
        ))}
      </div>
    );
  }

  const items = trends.data?.items ?? [];
  if (items.length === 0) {
    return (
      <p className={clsx("text-[15px] leading-relaxed text-muted", compact ? "mt-3" : "px-4 py-6 sm:px-6")}>
        Nothing is trending yet. Hashtags people post about show up here.
      </p>
    );
  }

  return (
    <ol className={clsx(compact ? "-mx-3 mt-2" : "")}>
      {items.map((trend, index) => (
        <li key={trend.tag}>
          <Link
            to={`/explore?q=${encodeURIComponent(`#${trend.tag}`)}`}
            className={clsx(
              "group flex items-baseline gap-3 transition-colors hover:bg-surface/60",
              compact ? "rounded-md px-3 py-2.5" : "border-b border-line px-4 py-3.5 sm:px-6",
            )}
          >
            <span className="w-5 shrink-0 text-right font-mono text-[12px] text-faint tabular-nums">{index + 1}</span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[15px] font-semibold group-hover:underline underline-offset-4">#{trend.tag}</span>
              <span className="mt-0.5 flex items-center gap-1.5 text-[13px] text-muted">
                {trend.rising && <TrendingUp aria-label="Rising" className="size-3.5 text-accent-ink" strokeWidth={2.2} />}
                {trendMeta(trend)}
              </span>
            </span>
          </Link>
        </li>
      ))}
    </ol>
  );
}
