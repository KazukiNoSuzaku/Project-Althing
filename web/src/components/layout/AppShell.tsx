import clsx from "clsx";
import { LogOut, MoreHorizontal, PenLine, User } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { NavLink, Outlet, useLocation, useMatch } from "react-router";

import { useLogout, useMe } from "../../features/auth/session";
import { ComposeProvider, useCompose } from "../../features/compose/ComposeProvider";
import { OutboxProvider } from "../../features/compose/OutboxProvider";
import { useInboxCounts } from "../../features/messages/queries";
import { badgeText, useUnreadCount } from "../../features/notifications/queries";
import { RealtimeProvider } from "../../features/realtime/RealtimeProvider";
import { KeyboardShortcuts } from "../../features/shortcuts/KeyboardShortcuts";
import { Avatar } from "../ui/Avatar";
import { Mark, Wordmark } from "../ui/Logo";
import { BOOKMARKS_ITEM, NAV_ITEMS, SETTINGS_ITEM, type NavItem } from "./navigation";
import { RightRail } from "./RightRail";

/**
 * Three columns on one grid, divided by hairlines:
 *
 *  < 640px   : content, bottom tab bar, square compose button
 *  ≥ 640px   : 72px icon rail + content
 *  ≥ 1280px  : 248px labelled nav + 640px content + 336px rail
 *
 * Messages takes the content and rail columns together (inbox beside the
 * open chat), and on phones an open chat gets the whole screen.
 */
export function AppShell() {
  return (
    <RealtimeProvider>
      <OutboxProvider>
        <ComposeProvider>
          <Shell />
        </ComposeProvider>
      </OutboxProvider>
    </RealtimeProvider>
  );
}

function Shell() {
  const messages = useMatch({ path: "/messages", end: false });
  const chat = useMatch("/messages/:conversationId");
  const inChat = Boolean(chat && chat.params.conversationId !== "requests");
  // The floating "New post" button only where there's a feed to add to: on
  // Settings, a post (which has its own reply box) or a list of people it
  // only covers content.
  const { pathname } = useLocation();
  const composeButton = !/^\/(settings|messages)(\/|$)|\/post\/|\/(followers|following)$/.test(pathname);
  return (
    <div className="mx-auto flex min-h-dvh max-w-[1224px] justify-center">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50 focus:rounded-sm focus:bg-fg focus:px-4 focus:py-2.5 focus:text-bg"
      >
        Skip to content
      </a>

      <SideNav />

      <main
        id="main"
        tabIndex={-1}
        className={clsx(
          "min-h-dvh w-full outline-none border-line sm:border-x sm:pb-0",
          messages ? "max-w-[976px] min-w-0 flex-1" : "max-w-[640px] pb-24",
        )}
      >
        <Outlet />
      </main>

      {!messages && <RightRail />}
      {!inChat && <BottomTabBar />}
      {composeButton && <MobileComposeButton />}
      <KeyboardShortcuts />
      <RouteFocus />
    </div>
  );
}

/**
 * After navigating, move focus to the new page's heading, as a full page
 * load would: screen readers announce where you are, and Tab continues
 * from the top of the content instead of the link you clicked.
 */
function RouteFocus() {
  const { pathname } = useLocation();
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    // Messages manages focus itself (the open chat focuses its input).
    if (pathname.startsWith("/messages")) return;
    // After the page has rendered its header.
    const frame = requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>("main h1") ?? document.getElementById("main");
      target?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [pathname]);
  return null;
}

function useNavItems(): NavItem[] {
  const me = useMe();
  return [...NAV_ITEMS, BOOKMARKS_ITEM, { to: `/${me.profile.username}`, label: "Profile", icon: User }, SETTINGS_ITEM];
}

function SideNav() {
  const items = useNavItems();
  const compose = useCompose();
  return (
    <header className="sticky top-0 hidden h-dvh w-[72px] shrink-0 flex-col py-4 sm:flex xl:w-[248px] xl:px-4">
      <NavLink to="/" aria-label="Althing, home" className="mb-6 flex h-10 items-center justify-center xl:justify-start xl:px-3">
        <span className="hidden xl:block">
          <Wordmark />
        </span>
        <Mark className="size-4 xl:hidden" />
      </NavLink>

      <nav aria-label="Primary" className="flex flex-col">
        {items.map(({ to, label, icon: Icon }) => (
          <NavLink
            key={label}
            to={to}
            end
            title={label}
            className={({ isActive }) =>
              clsx(
                "group relative mx-2 flex h-11 items-center justify-center gap-3.5 rounded-sm transition-colors duration-150 xl:mx-0 xl:justify-start xl:px-3",
                "hover:bg-surface",
                isActive ? "font-semibold text-fg" : "font-medium text-muted hover:text-fg",
              )
            }
          >
            {({ isActive }) => (
              <>
                <span
                  aria-hidden
                  className={clsx(
                    "absolute top-2.5 bottom-2.5 -left-2 w-0.5 bg-accent transition-opacity duration-150 xl:-left-4",
                    isActive ? "opacity-100" : "opacity-0",
                  )}
                />
                <span className="relative">
                  <Icon className="size-[21px]" strokeWidth={isActive ? 2.1 : 1.7} />
                  <NavBadge to={to} className="absolute -top-1.5 left-3 xl:hidden" />
                </span>
                <span className="hidden text-[16px] tracking-[-0.01em] xl:inline">{label}</span>
                <NavBadge to={to} className="ml-auto hidden xl:grid" />
              </>
            )}
          </NavLink>
        ))}
      </nav>

      <button
        type="button"
        aria-label="New post"
        onClick={() => compose()}
        className="btn btn-primary mx-auto mt-6 w-11 px-0 xl:mx-0 xl:w-full"
      >
        <PenLine className="size-[18px] xl:hidden" strokeWidth={1.9} />
        <span className="hidden xl:inline">New post</span>
      </button>

      <AccountMenu />
    </header>
  );
}

/** The account row at the foot of the nav, with a menu to log out. */
function AccountMenu() {
  const me = useMe();
  const logout = useLogout();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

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
    <div ref={ref} className="relative mt-auto px-2 xl:px-0">
      {open && (
        <div
          role="menu"
          className="enter absolute bottom-full left-2 mb-2 w-60 rounded-lg border border-line bg-elevated p-1 xl:left-0"
        >
          <button
            type="button"
            role="menuitem"
            onClick={() => logout.mutate()}
            className="flex h-11 w-full items-center gap-3 rounded-sm px-3 text-left text-[15px] font-medium hover:bg-surface"
          >
            <LogOut className="size-[18px]" strokeWidth={1.8} />
            Log out @{me.profile.username}
          </button>
        </div>
      )}
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${me.profile.display_name} @${me.profile.username}, account menu`}
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center justify-center gap-3 rounded-sm p-1.5 text-left transition-colors duration-150 hover:bg-surface xl:justify-start xl:px-2"
      >
        <Avatar user={me.profile} className="size-9" />
        <span className="hidden min-w-0 flex-1 xl:block">
          <span className="block truncate text-[15px] leading-tight font-semibold">{me.profile.display_name}</span>
          <span className="block truncate text-[13px] text-muted">@{me.profile.username}</span>
        </span>
        <MoreHorizontal className="hidden size-[18px] text-muted xl:block" />
      </button>
    </div>
  );
}

function BottomTabBar() {
  const me = useMe();
  return (
    <nav
      aria-label="Primary"
      className="fixed inset-x-0 bottom-0 z-30 flex border-t border-line bg-bg pb-[env(safe-area-inset-bottom)] sm:hidden"
    >
      {NAV_ITEMS.map(({ to, label, icon: Icon }) => (
        <NavLink
          key={to}
          to={to}
          end={to === "/"}
          aria-label={label}
          className={({ isActive }) => clsx("relative grid h-14 flex-1 place-items-center", isActive ? "text-fg" : "text-muted")}
        >
          {({ isActive }) => (
            <>
              {isActive && <span aria-hidden className="absolute inset-x-5 top-0 h-0.5 bg-accent" />}
              <span className="relative">
                <Icon className="size-[22px]" strokeWidth={isActive ? 2.1 : 1.7} />
                <NavBadge to={to} className="absolute -top-1.5 left-3" />
              </span>
            </>
          )}
        </NavLink>
      ))}
      <NavLink to={`/${me.profile.username}`} aria-label="Profile" className="relative grid h-14 flex-1 place-items-center">
        {({ isActive }) => (
          <>
            {isActive && <span aria-hidden className="absolute inset-x-5 top-0 h-0.5 bg-accent" />}
            <Avatar user={me.profile} className="size-7" />
          </>
        )}
      </NavLink>
    </nav>
  );
}

/** Unread counts on Notifications and Messages: on the icon, or after the label in the wide nav. */
function NavBadge({ to, className }: { to: string; className?: string }) {
  if (to === "/notifications") return <NotificationsBadge className={className} />;
  if (to === "/messages") return <MessagesBadge className={className} />;
  return null;
}

function NotificationsBadge({ className }: { className?: string }) {
  return <CountBadge count={useUnreadCount()} className={className} />;
}

function MessagesBadge({ className }: { className?: string }) {
  return <CountBadge count={useInboxCounts().unread} className={className} />;
}

function CountBadge({ count: unread, className }: { count: number; className?: string }) {
  if (unread === 0) return null;
  return (
    <span
      className={clsx(
        "grid h-[17px] min-w-[17px] place-items-center rounded-sm bg-accent px-1 font-mono text-[10.5px] leading-none font-semibold text-accent-fg tnum",
        className,
      )}
    >
      <span className="sr-only">, </span>
      {badgeText(unread)}
      <span className="sr-only"> unread</span>
    </span>
  );
}

function MobileComposeButton() {
  const compose = useCompose();
  return (
    <button
      type="button"
      aria-label="New post"
      onClick={() => compose()}
      className="btn btn-primary fixed right-4 bottom-[calc(4.5rem+env(safe-area-inset-bottom))] z-30 size-14 px-0 sm:hidden"
    >
      <PenLine className="size-5" strokeWidth={1.9} />
    </button>
  );
}
