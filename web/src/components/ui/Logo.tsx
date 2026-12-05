import clsx from "clsx";

/** The Althing mark: a stylized "A". */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" aria-hidden className={clsx("text-accent", className)}>
      <rect width="32" height="32" rx="8" fill="currentColor" />
      <path
        d="M9 23 16 8l7 15M11.5 18h9"
        fill="none"
        stroke="var(--accent-fg)"
        strokeWidth="2.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
