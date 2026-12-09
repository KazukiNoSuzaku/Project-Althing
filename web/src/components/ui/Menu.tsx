import clsx from "clsx";
import { Check, MoreHorizontal, type LucideIcon } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

export interface MenuItem {
  label: string;
  icon: LucideIcon;
  onSelect: () => void;
  danger?: boolean;
  /** Makes the item one of a set of choices (`menuitemradio`); `true` marks the current one. */
  checked?: boolean;
}

/**
 * A "more" button with a small menu. Closes on outside click, Escape, or
 * selection. Arrow keys move between items.
 */
export function Menu({
  label,
  items,
  className,
  trigger,
  triggerClassName = "icon-btn size-9 text-muted hover:text-fg",
  align = "end",
  side = "bottom",
}: {
  label: string;
  items: MenuItem[];
  className?: string;
  /** Button content; a "more" icon by default. */
  trigger?: ReactNode;
  triggerClassName?: string;
  align?: "start" | "end";
  /** Open upward, e.g. from a toolbar at the bottom of a scrolling dialog. */
  side?: "top" | "bottom";
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menuId = useId();

  useEffect(() => {
    if (!open) return;
    const onPointer = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", onPointer);
    // Focus the first item so keyboard users can act straight away.
    const items = root.current?.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]');
    const checked = root.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]');
    (checked ?? items?.[0])?.focus();
    return () => document.removeEventListener("pointerdown", onPointer);
  }, [open]);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === "Escape" && open) {
      // Close only the menu: preventDefault keeps a surrounding <dialog>
      // from treating the same Escape as its own close request.
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      button.current?.focus();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const options = [...(root.current?.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]') ?? [])];
    const index = options.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === "ArrowDown" ? index + 1 : index - 1;
    options[(next + options.length) % options.length]?.focus();
  }

  return (
    <div ref={root} className={clsx("relative", className)} onKeyDown={onKeyDown} onClick={(e) => e.stopPropagation()}>
      <button
        ref={button}
        type="button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => setOpen((v) => !v)}
        className={triggerClassName}
      >
        {trigger ?? <MoreHorizontal className="size-[18px]" />}
      </button>
      {open && (
        <div
          id={menuId}
          role="menu"
          className={clsx(
            "enter absolute z-30 w-60 rounded-lg border border-line bg-elevated p-1",
            side === "top" ? "bottom-full mb-1" : "top-full mt-1",
            align === "end" ? "right-0" : "left-0",
          )}
        >
          {items.map(({ label: itemLabel, icon: Icon, onSelect, danger, checked }) => (
            <button
              key={itemLabel}
              type="button"
              role={checked === undefined ? "menuitem" : "menuitemradio"}
              aria-checked={checked}
              onClick={() => {
                setOpen(false);
                onSelect();
              }}
              className={clsx(
                "flex h-11 w-full items-center gap-3 rounded-sm px-3 text-left text-[15px] font-medium outline-none hover:bg-surface focus-visible:bg-surface",
                danger && "text-danger",
              )}
            >
              <Icon className="size-[18px]" strokeWidth={1.8} />
              {itemLabel}
              {checked && <Check aria-hidden className="ml-auto size-4 text-accent-ink" strokeWidth={2.2} />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
