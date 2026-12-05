import clsx from "clsx";

/** A quiet placeholder block, shown only while something is actually loading. */
export function Skeleton({ className }: { className?: string }) {
  return <div aria-hidden className={clsx("animate-pulse-soft rounded-sm bg-skeleton", className)} />;
}
