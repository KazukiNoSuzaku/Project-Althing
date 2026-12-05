import clsx from "clsx";

/** The mark: a square of International Orange. */
export function Mark({ className }: { className?: string }) {
  return <span aria-hidden className={clsx("inline-block shrink-0 bg-accent", className ?? "size-3.5")} />;
}

/** Mark plus the name, set in the display face. */
export function Wordmark({ className, compact = false }: { className?: string; compact?: boolean }) {
  return (
    <span className={clsx("inline-flex items-center gap-2.5", className)}>
      <Mark />
      {!compact && <span className="text-[19px] leading-none font-semibold tracking-[-0.03em]">Althing</span>}
    </span>
  );
}
