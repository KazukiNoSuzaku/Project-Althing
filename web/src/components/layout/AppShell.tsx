import clsx from "clsx";
import { Feather, LogOut, MoreHorizontal, User } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { NavLink, Outlet } from "react-router";

import { useLogout, useMe } from "../../features/auth/session";
import { Avatar } from "../ui/Avatar";
import { Logo } from "../ui/Logo";
import { NAV_ITEMS, SETTINGS_ITEM, type NavItem } from "./navigation";
import { RightRail } from "./RightRail";

/**
 * Responsive three-column shell.
 *
 *  < 640px   : content + bottom tab bar + floating compose button
 *  ≥ 640px   : icon-only side nav + content
 *  ≥ 1280px  : labelled side nav + content + right rail (trends, suggestions)
 */
export function AppShell() {
  return (
    <div className="mx-auto flex min-h-dvh max-w-7xl justify-center">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:rounded-pill focus:bg-accent focus:px-4 focus:py-2 focus:text-accent-fg"
      >
        Skip to content
      </a>

      <SideNav />

      <main id="main" className="min-h-dvh w-full max-w-[600px] border-border pb-20 sm:border-x sm:pb-0">
        <Outlet />
      </main>

      <RightRail />
      <BottomTabBar />
      <MobileComposeButton />
    </div>
  );
}

function useNavItems(): NavItem[] {
  const me = useMe();
  return [...NAV_ITEMS, { to: `/${me.profile.username}`, label: "Profile", icon: User }, SETTINGS_ITEM];
}

function SideNav() {
  const items = useNavItems();
  return (
    <header className="sticky top-0 hidden h-dvh shrink-0 flex-col items-end px-2 py-3 sm:flex xl:w-64 xl:items-stretch">
      <NavLink to="/" className="mb-2 flex items-center gap-3 rounded-pill p-3 hover:bg-surface-hover" aria-label="Althing home">
        <Logo className="size-8" />
        <span className="hidden text-xl font-extrabold tracking-tight xl:inline">Althing</span>
      </NavLink>

      <nav aria-label="Primary" className="flex flex-col gap-1">
        {items.map(({ to, label, icon: Icon }) => (
          <NavLink
            key={label}
            to={to}
            end={to === "/"}
            className={({ isActive }) =>
              clsx(
                "group flex items-center gap-4 rounded-pill p-3 text-lg transition-colors hover:bg-surface-hover xl:pr-6",
                isActive ? "font-bold" : "text-fg/90",
              )
            }
          >
            {({ isActive }) => (
              <>
                <Icon className="size-6 transition-transform group-active:scale-90" strokeWidth={isActive ? 2.6 : 2} />
                <span className="hidden xl:inline">{label}</span>
              </>
            )}
          </NavLink>
        ))}
      </nav>

      <button
        type="button"
        className="mt-4 grid size-12 place-items-center rounded-pill bg-accent font-bold text-accent-fg shadow-sm transition hover:bg-accent-hover active:scale-95 xl:h-12 xl:w-full"
        aria-label="New post"
      >
        <Feather className="size-5 xl:hidden" />
        <span className="hidden xl:inline">Post</span>
      </button>

      <AccountMenu />
    </header>
  );
}

/** Avatar button at the bottom of the side nav, with a menu to log out. */
function AccountMenu() {
  const me = useMe();
  const logout = useLogout();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  // Close on outside click or Escape.
  useEffect(() => {
    if (!open) return;
    const onPointer = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && setOpen(false);
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div ref={ref} className="relative mt-auto">
      {open && (
        <div role="menu" className="absolute bottom-full left-0 mb-2 w-64 overflow-hidden rounded-card border border-border bg-elevated py-2 shadow-xl">
          <button
            type="button"
            role="menuitem"
            onClick={() => logout.mutate()}
            className="flex w-full items-center gap-3 px-4 py-3 text-left font-bold hover:bg-surface-hover"
          >
            <LogOut className="size-5" />
            Log out @{me.profile.username}
          </button>
        </div>
      )}
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label="Account menu"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-3 rounded-pill p-2 text-left transition-colors hover:bg-surface-hover"
      >
        <Avatar user={me.profile} className="size-10 text-xl" />
        <span className="hidden min-w-0 flex-1 xl:block">
          <span className="block truncate font-bold">{me.profile.display_name}</span>
          <span className="block truncate text-sm text-muted">@{me.profile.username}</span>
        </span>
        <MoreHorizontal className="hidden size-5 xl:block" />
      </button>
    </div>
  );
}

function BottomTabBar() {
  const me = useMe();
  return (
    <nav
      aria-label="Primary"
      className="fixed inset-x-0 bottom-0 z-30 flex justify-around border-t border-border bg-bg/85 pb-[env(safe-area-inset-bottom)] backdrop-blur-md sm:hidden"
    >
      {NAV_ITEMS.map(({ to, label, icon: Icon }) => (
        <NavLink
          key={to}
          to={to}
          end={to === "/"}
          aria-label={label}
          className={({ isActive }) => clsx("grid flex-1 place-items-center py-3", isActive ? "text-fg" : "text-muted")}
        >
          {({ isActive }) => <Icon className="size-6 transition-transform active:scale-90" strokeWidth={isActive ? 2.6 : 2} />}
        </NavLink>
      ))}
      <NavLink to={`/${me.profile.username}`} aria-label="Profile" className="grid flex-1 place-items-center py-3">
        {({ isActive }) => (
          <Avatar user={me.profile} className={clsx("size-7 text-sm", isActive && "ring-2 ring-fg ring-offset-2 ring-offset-bg")} />
        )}
      </NavLink>
    </nav>
  );
}

function MobileComposeButton() {
  return (
    <button
      type="button"
      aria-label="New post"
      className="fixed right-4 bottom-20 z-30 grid size-14 place-items-center rounded-pill bg-accent text-accent-fg shadow-lg transition active:scale-95 sm:hidden"
    >
      <Feather className="size-6" />
    </button>
  );
}
