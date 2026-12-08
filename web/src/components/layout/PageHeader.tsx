import { useEffect } from "react";
import clsx from "clsx";
import type { ReactNode } from "react";

/** Sticky page header: opaque, 56px, one hairline under it. Never translucent. */
export function PageHeader({ title, leading, trailing, children }: {
  title: ReactNode;
  leading?: ReactNode;
  trailing?: ReactNode;
  children?: ReactNode;
}) {
  useDocumentTitle(typeof title === "string" ? title : null);
  return (
    <div className="sticky top-0 z-20 border-b border-line bg-bg">
      <div className="flex h-14 items-center gap-3 px-4 sm:px-6">
        {leading}
        <h1 tabIndex={-1} className="min-w-0 flex-1 truncate text-[19px] font-semibold tracking-[-0.025em] outline-none">
          {title}
        </h1>
        {trailing}
      </div>
      {children}
    </div>
  );
}

/** Text tabs. The current one is ink with a 2px accent bar under its label. */
export function HeaderTabs<T extends string>({
  tabs,
  active,
  onChange,
  className,
}: {
  tabs: readonly { id: T; label: string }[];
  active: T;
  onChange: (id: T) => void;
  className?: string;
}) {
  return (
    <div role="tablist" className={clsx("flex gap-7 px-4 sm:px-6", className)}>
      {tabs.map((tab) => {
        const selected = tab.id === active;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected}
            onClick={() => onChange(tab.id)}
            className={clsx(
              "relative h-11 text-[15px] transition-colors duration-150",
              selected ? "font-semibold text-fg" : "font-medium text-muted hover:text-fg",
            )}
          >
            {tab.label}
            <span
              aria-hidden
              className={clsx(
                "absolute inset-x-0 -bottom-px h-0.5 bg-accent transition-opacity duration-150",
                selected ? "opacity-100" : "opacity-0",
              )}
            />
          </button>
        );
      })}
    </div>
  );
}

/** "Page / Althing" in the tab, keeping the unread "(3) " prefix the realtime layer adds. */
function useDocumentTitle(title: string | null) {
  useEffect(() => {
    if (!title) return;
    const prefix = /^\(\S+\) /.exec(document.title)?.[0] ?? "";
    document.title = `${prefix}${title} / Althing`;
  }, [title]);
}
