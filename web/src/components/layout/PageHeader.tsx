import type { ReactNode } from "react";

/** Sticky, translucent header at the top of each page. */
export function PageHeader({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="sticky top-0 z-20 border-b border-border bg-bg/85 backdrop-blur-md">
      <h1 className="px-4 py-3 text-xl font-extrabold tracking-tight">{title}</h1>
      {children}
    </div>
  );
}

/** Underlined tab strip used under page headers (e.g. For You / Following). */
export function HeaderTabs<T extends string>({
  tabs,
  active,
  onChange,
}: {
  tabs: readonly { id: T; label: string }[];
  active: T;
  onChange: (id: T) => void;
}) {
  return (
    <div role="tablist" className="flex">
      {tabs.map((tab) => {
        const selected = tab.id === active;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected}
            onClick={() => onChange(tab.id)}
            className="flex flex-1 justify-center transition-colors hover:bg-surface-hover"
          >
            <span className={`relative py-3.5 ${selected ? "font-bold text-fg" : "text-muted"}`}>
              {tab.label}
              {selected && <span className="absolute inset-x-0 bottom-0 h-1 rounded-pill bg-accent" />}
            </span>
          </button>
        );
      })}
    </div>
  );
}
