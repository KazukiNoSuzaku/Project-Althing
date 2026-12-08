import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { useMe } from "../auth/session";
import { useCompose } from "../compose/ComposeProvider";
import { openModal } from "../../lib/dialog";

/** Shown in the help dialog, grouped; also the source of truth for what's bound. */
const GROUPS: { title: string; keys: [string[], string][] }[] = [
  {
    title: "Posts",
    keys: [
      [["j"], "Next post"],
      [["k"], "Previous post"],
      [["Enter"], "Open post"],
      [["l"], "Like"],
      [["r"], "Reply"],
      [["b"], "Bookmark"],
    ],
  },
  {
    title: "Actions",
    keys: [
      [["n"], "New post"],
      [["/"], "Search"],
      [["⌘", "Enter"], "Send post"],
      [["?"], "Show shortcuts"],
    ],
  },
  {
    title: "Go to",
    keys: [
      [["g", "h"], "Home"],
      [["g", "e"], "Explore"],
      [["g", "n"], "Notifications"],
      [["g", "m"], "Messages"],
      [["g", "b"], "Bookmarks"],
      [["g", "p"], "Profile"],
      [["g", "s"], "Settings"],
    ],
  },
];

const GO_TO: Record<string, string> = {
  h: "/",
  e: "/explore",
  n: "/notifications",
  m: "/messages",
  b: "/bookmarks",
  s: "/settings",
};

/** Typing somewhere: shortcuts stay out of the way. */
function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName);
}

function posts(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>("main article[data-post]")];
}

/** The post with focus, or holding it. */
function currentPost(): HTMLElement | null {
  return (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("article[data-post]") ?? null;
}

function move(step: 1 | -1) {
  const list = posts();
  if (list.length === 0) return;
  const current = currentPost();
  let index = current ? list.indexOf(current) + step : 0;
  if (!current && step === 1) {
    // Start from the first post that's on screen, not the top of the list.
    const visible = list.findIndex((post) => post.getBoundingClientRect().bottom > 64);
    index = Math.max(0, visible);
  }
  const next = list[Math.max(0, Math.min(list.length - 1, index))];
  next?.focus({ preventScroll: true });
  next?.scrollIntoView({ block: "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
}

function press(action: string) {
  currentPost()?.querySelector<HTMLElement>(`[data-action="${action}"]`)?.click();
}

/**
 * Keyboard shortcuts for the signed-in app, in the style people know from
 * other social apps: j/k through posts, l to like, g then a letter to go
 * somewhere. Off while typing or while a dialog is open.
 */
export function KeyboardShortcuts() {
  const navigate = useNavigate();
  const compose = useCompose();
  const me = useMe();
  const [helpOpen, setHelpOpen] = useState(false);
  const pendingG = useRef(0);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
      if (typing(event.target) || document.querySelector("dialog[open]")) return;

      if (Date.now() - pendingG.current < 1200) {
        pendingG.current = 0;
        const to = event.key === "p" ? `/${me.profile.username}` : GO_TO[event.key];
        if (to) {
          event.preventDefault();
          navigate(to);
        }
        return;
      }

      switch (event.key) {
        case "g":
          pendingG.current = Date.now();
          return;
        case "j":
          move(1);
          break;
        case "k":
          move(-1);
          break;
        case "l":
          press("like");
          break;
        case "r":
          press("reply");
          break;
        case "b":
          press("bookmark");
          break;
        case "n":
          compose();
          break;
        case "/": {
          const search = document.querySelector<HTMLInputElement>('input[type="search"]');
          if (search && search.offsetParent !== null) search.focus();
          else {
            navigate("/explore");
            window.setTimeout(() => document.querySelector<HTMLInputElement>('input[type="search"]')?.focus(), 80);
          }
          break;
        }
        case "?":
          setHelpOpen(true);
          break;
        default:
          return;
      }
      event.preventDefault();
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [compose, me.profile.username, navigate]);

  return helpOpen ? <ShortcutsDialog onClose={() => setHelpOpen(false)} /> : null;
}

function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => openModal(ref.current), []);
  return (
    <dialog
      ref={ref}
      aria-labelledby="shortcuts-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => e.target === ref.current && onClose()}
      className="m-auto w-[calc(100%-2rem)] max-w-[560px] rounded-lg border border-line bg-bg p-0 text-fg"
    >
      <div className="flex h-14 items-center justify-between border-b border-line px-5">
        <h2 id="shortcuts-title" className="text-[19px] font-semibold tracking-[-0.025em]">
          Keyboard shortcuts
        </h2>
        <button type="button" onClick={onClose} className="btn btn-secondary h-9 px-3 text-[14px]" data-autofocus>
          Done
        </button>
      </div>
      <div className="grid gap-x-8 gap-y-6 p-5 sm:grid-cols-2">
        {GROUPS.map((group) => (
          <section key={group.title}>
            <h3 className="mb-2 font-mono text-[11px] font-medium tracking-[0.08em] text-muted uppercase">{group.title}</h3>
            <dl>
              {group.keys.map(([keys, label]) => (
                <div key={label} className="flex items-center justify-between gap-4 border-b border-line py-2 text-[14px]">
                  <dt>{label}</dt>
                  <dd className="flex gap-1">
                    {keys.map((key, i) => (
                      <kbd
                        key={i}
                        className="grid h-6 min-w-6 place-items-center rounded-[3px] border border-line-strong bg-surface px-1.5 font-mono text-[12px]"
                      >
                        {key}
                      </kbd>
                    ))}
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </dialog>
  );
}
