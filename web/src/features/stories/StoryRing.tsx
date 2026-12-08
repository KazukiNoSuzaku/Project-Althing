import clsx from "clsx";
import type { ReactNode } from "react";

/**
 * The frame around an avatar with live stories: International Orange while
 * any is unseen, a hairline once you've seen them all.
 */
export function StoryRing({
  state,
  children,
  className,
}: {
  state: "unseen" | "seen" | "none";
  children: ReactNode;
  className?: string;
}) {
  return (
    <span
      className={clsx(
        "inline-grid rounded-[10px] p-[3px] transition-[outline-color] duration-150",
        state === "unseen" && "outline-2 outline-accent",
        state === "seen" && "outline-1 outline-line-strong",
        className,
      )}
    >
      {children}
    </span>
  );
}
