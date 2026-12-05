import clsx from "clsx";
import { Feather } from "lucide-react";
import { NavLink, Outlet } from "react-router";

import { NAV_ITEMS } from "./navigation";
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

function SideNav() {
  return (
    <header className="sticky top-0 hidden h-dvh shrink-0 flex-col items-end px-2 py-3 sm:flex xl:w-64 xl:items-stretch">
      <NavLink to="/" className="mb-2 flex items-center gap-3 rounded-pill p-3 hover:bg-surface-hover" aria-label="Althing home">
        <span className="grid size-8 place-items-center rounded-lg bg-accent text-lg font-black text-accent-fg">A</span>
        <span className="hidden text-xl font-extrabold tracking-tight xl:inline">Althing</span>
      </NavLink>

      <nav aria-label="Primary" className="flex flex-col gap-1">
        {NAV_ITEMS.map(({ to, label, icon: Icon }) => (
          <NavLink
            key={to}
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
    </header>
  );
}

function BottomTabBar() {
  return (
    <nav
      aria-label="Primary"
      className="fixed inset-x-0 bottom-0 z-30 flex justify-around border-t border-border bg-bg/85 pb-[env(safe-area-inset-bottom)] backdrop-blur-md sm:hidden"
    >
      {NAV_ITEMS.filter((item) => item.mobile).map(({ to, label, icon: Icon }) => (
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
