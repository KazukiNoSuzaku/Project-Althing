import type { ReactNode } from "react";

/**
 * Typographic empty state: a plain heading, one sentence, an optional action.
 * Left-aligned on the column's grid line. No illustration, no icon badge.
 */
export function EmptyState({ title, description, action }: { title: string; description: string; action?: ReactNode }) {
  return (
    <div className="px-6 pt-14 pb-16">
      <h2 className="text-[28px] leading-[1.1] font-semibold tracking-[-0.03em]">{title}</h2>
      <p className="mt-3 max-w-[42ch] text-muted">{description}</p>
      {action && <div className="mt-7">{action}</div>}
    </div>
  );
}
