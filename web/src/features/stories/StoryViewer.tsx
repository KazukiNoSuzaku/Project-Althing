import { useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { ChevronLeft, ChevronRight, Eye, Pause, Play, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router";

import { api, type StoryGroup, type StoryView } from "../../api/client";
import { Blurhash } from "../../components/post/Blurhash";
import { Avatar } from "../../components/ui/Avatar";
import { ConfirmDialog } from "../../components/ui/ConfirmDialog";
import { Spinner } from "../../components/ui/Spinner";
import { compactNumber, shortAge } from "../../lib/time";
import { useMe } from "../auth/session";
import { storyKeys, useDeleteStory, useMarkSeen } from "./queries";

/** How long a story stays up before moving on. */
const STORY_MS = 5_000;
/** A press shorter than this is a tap (go back or forward); longer holds pause. */
const TAP_MS = 220;

/** Where to start in a group: the first story not yet seen. */
function firstUnseen(group: StoryGroup | undefined): number {
  const index = group?.stories.findIndex((story) => !story.seen) ?? -1;
  return index < 0 ? 0 : index;
}

/**
 * Full-screen stories, one after another: tap the right of the frame (or →)
 * for the next, the left (or ←) for the previous, hold (or Space) to pause.
 * Plays through every group it was opened with, then closes.
 */
export function StoryViewer({ groups, start, onClose }: { groups: StoryGroup[]; start: number; onClose: () => void }) {
  const me = useMe();
  const queryClient = useQueryClient();
  const dialog = useRef<HTMLDialogElement>(null);
  // A snapshot: the tray refetching mustn't reorder what's playing.
  const [items, setItems] = useState(groups);
  const [position, setPosition] = useState(() => ({ group: start, story: firstUnseen(groups[start]) }));
  const [held, setHeld] = useState(false);
  const [manualPause, setManualPause] = useState(false);
  const [hidden, setHidden] = useState(document.hidden);
  const [viewersOpen, setViewersOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [loadedId, setLoadedId] = useState<string | null>(null);

  const group = items[position.group];
  const story = group?.stories[position.story];
  const own = group?.author.id === me.profile.id;
  const paused = held || manualPause || hidden || viewersOpen || confirmDelete;
  const loaded = loadedId === story?.id;

  const close = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: storyKeys.all });
    onClose();
  }, [onClose, queryClient]);

  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    const onVisibility = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  // Playback position within the current story, in ms.
  const elapsed = useRef(0);

  const next = () => {
    const current = items[position.group];
    if (current && position.story < current.stories.length - 1) {
      setPosition({ group: position.group, story: position.story + 1 });
    } else if (position.group < items.length - 1) {
      setPosition({ group: position.group + 1, story: firstUnseen(items[position.group + 1]) });
    } else {
      close();
    }
  };

  const previous = () => {
    elapsed.current = 0; // on the very first story: start it over
    if (position.story > 0) setPosition({ group: position.group, story: position.story - 1 });
    else if (position.group > 0) setPosition({ group: position.group - 1, story: 0 });
  };

  const jumpGroup = (delta: number) => {
    const target = position.group + delta;
    if (target < 0) return;
    if (target >= items.length) return close();
    setPosition({ group: target, story: firstUnseen(items[target]) });
  };

  // Playback: the active bar fills over STORY_MS of unpaused, loaded time.
  const fill = useRef<HTMLSpanElement>(null);
  const nextRef = useRef(next);
  nextRef.current = next;
  useEffect(() => {
    elapsed.current = 0;
    fill.current?.style.setProperty("transform", "scaleX(0)");
  }, [story?.id]);
  useEffect(() => {
    if (paused || !loaded) return;
    let last = performance.now();
    let frame = 0;
    const tick = (now: number) => {
      elapsed.current += now - last;
      last = now;
      const progress = Math.min(1, elapsed.current / STORY_MS);
      fill.current?.style.setProperty("transform", `scaleX(${progress})`);
      if (progress >= 1) nextRef.current();
      else frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [paused, loaded, story?.id]);

  // Seen as soon as it's on screen.
  const markSeen = useMarkSeen();
  const markSeenMutate = markSeen.mutate;
  useEffect(() => {
    if (story && !own && !story.seen && loaded) markSeenMutate(story.id);
  }, [story, own, loaded, markSeenMutate]);

  // Fetch the next image while this one plays.
  const upcoming = group?.stories[position.story + 1] ?? items[position.group + 1]?.stories[0];
  useEffect(() => {
    if (upcoming) new Image().src = upcoming.image_url;
  }, [upcoming]);

  const remove = useDeleteStory((id) => {
    setConfirmDelete(false);
    const remaining = items
      .map((g) => ({ ...g, stories: g.stories.filter((s) => s.id !== id) }))
      .filter((g) => g.stories.length > 0);
    if (remaining.length === 0) return close();
    const groupIndex = Math.min(position.group, remaining.length - 1);
    const sameGroup = remaining[groupIndex]?.author.id === group?.author.id;
    setItems(remaining);
    setPosition({
      group: groupIndex,
      story: sameGroup ? Math.min(position.story, (remaining[groupIndex]?.stories.length ?? 1) - 1) : 0,
    });
  });

  // Tap left third: back. Tap elsewhere: forward. Hold: pause.
  const press = useRef<{ at: number; x: number } | null>(null);
  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if ((event.target as HTMLElement).closest("button, a, [data-sheet]")) return;
    press.current = { at: performance.now(), x: event.clientX };
    setHeld(true);
  };
  const onPointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    const started = press.current;
    press.current = null;
    setHeld(false);
    if (!started || performance.now() - started.at > TAP_MS) return;
    const frame = event.currentTarget.getBoundingClientRect();
    if (started.x - frame.left < frame.width / 3) previous();
    else next();
  };
  const cancelPress = () => {
    press.current = null;
    setHeld(false);
  };

  if (!group || !story) return null;

  return (
    <dialog
      ref={dialog}
      aria-label={`Stories by ${group.author.display_name}`}
      onCancel={(event) => {
        event.preventDefault();
        if (viewersOpen) setViewersOpen(false);
        else close();
      }}
      onClick={(event) => event.stopPropagation()}
      onKeyDown={(event) => {
        if (confirmDelete || (event.target as HTMLElement).closest("[data-sheet]")) return;
        if (event.key === "ArrowRight") next();
        else if (event.key === "ArrowLeft") previous();
        else if (event.key === " ") {
          event.preventDefault();
          setManualPause((p) => !p);
        }
      }}
      className="m-0 h-dvh max-h-none w-full max-w-none overflow-hidden bg-[#0f0f0e] text-white backdrop:bg-transparent"
    >
      <div className="relative flex h-full items-center justify-center sm:py-4">
        <button
          type="button"
          onClick={close}
          aria-label="Close stories"
          className="icon-btn absolute top-3 right-3 z-10 hidden text-white hover:bg-white/10 sm:inline-grid"
        >
          <X className="size-6" strokeWidth={1.6} />
        </button>

        {position.group > 0 && (
          <SideButton side="left" label="Previous person's stories" onClick={() => jumpGroup(-1)} />
        )}

        <div
          className="relative h-full w-full touch-none overflow-hidden bg-[#1a1a19] select-none sm:aspect-[9/16] sm:w-auto sm:rounded-lg"
          onPointerDown={onPointerDown}
          onPointerUp={onPointerUp}
          onPointerCancel={cancelPress}
          onPointerLeave={cancelPress}
          onContextMenu={(event) => event.preventDefault()}
        >
          <StoryImage story={story} onLoad={() => setLoadedId(story.id)} loaded={loaded} />

          {/* Top: progress, author, controls. */}
          <div className="absolute inset-x-0 top-0 bg-gradient-to-b from-black/55 to-transparent px-3 pt-3 pb-10">
            <div className="flex gap-1" aria-hidden>
              {group.stories.map((s, i) => (
                <span key={s.id} className="h-[2px] flex-1 overflow-hidden bg-white/30">
                  <span
                    ref={i === position.story ? fill : undefined}
                    className="block h-full origin-left bg-white"
                    style={{ transform: `scaleX(${i < position.story ? 1 : 0})` }}
                  />
                </span>
              ))}
            </div>
            <div className="mt-3 flex items-center gap-2.5">
              <Link to={`/${group.author.username}`} onClick={close} className="flex min-w-0 items-center gap-2.5">
                <Avatar user={group.author} className="size-8 text-[13px]" />
                <span className="truncate text-[14px] font-semibold">{group.author.display_name}</span>
              </Link>
              <time
                dateTime={new Date(story.created_at).toISOString()}
                className="shrink-0 font-mono text-[12px] text-white/65 tnum"
              >
                {shortAge(story.created_at)}
              </time>
              <span className="ml-auto flex items-center">
                {!loaded && <Spinner className="mr-2 size-4 text-white/70" />}
                <button
                  type="button"
                  onClick={() => setManualPause((p) => !p)}
                  aria-label={manualPause ? "Play" : "Pause"}
                  className="icon-btn size-9 text-white hover:bg-white/10"
                >
                  {manualPause ? <Play className="size-[18px]" strokeWidth={1.8} /> : <Pause className="size-[18px]" strokeWidth={1.8} />}
                </button>
                <button
                  type="button"
                  onClick={close}
                  aria-label="Close stories"
                  className="icon-btn size-9 text-white hover:bg-white/10 sm:hidden"
                >
                  <X className="size-5" strokeWidth={1.8} />
                </button>
              </span>
            </div>
          </div>

          {/* Bottom: caption, and for your own story, who saw it. */}
          {(story.caption || own) && (
            <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/65 to-transparent px-4 pt-14 pb-5">
              {story.caption && <p className="text-[15px] leading-snug break-words [text-wrap:pretty]">{story.caption}</p>}
              {own && (
                <div className={clsx("flex items-center justify-between", story.caption && "mt-4")}>
                  <button
                    type="button"
                    onClick={() => setViewersOpen(true)}
                    className="-ml-2 flex h-9 items-center gap-2 rounded-sm px-2 text-[14px] font-medium hover:bg-white/10"
                  >
                    <Eye className="size-[18px]" strokeWidth={1.8} />
                    Seen by <span className="tnum">{compactNumber(story.view_count ?? 0)}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmDelete(true)}
                    aria-label="Delete story"
                    className="icon-btn size-9 text-white hover:bg-white/10"
                  >
                    <Trash2 className="size-[18px]" strokeWidth={1.8} />
                  </button>
                </div>
              )}
            </div>
          )}

          {viewersOpen && <ViewersSheet story={story} onClose={() => setViewersOpen(false)} onLeave={close} />}
        </div>

        {position.group < items.length - 1 && (
          <SideButton side="right" label="Next person's stories" onClick={() => jumpGroup(1)} />
        )}
      </div>

      {confirmDelete && (
        <ConfirmDialog
          title="Delete story?"
          description="It disappears for everyone right away, along with who viewed it."
          confirmLabel="Delete"
          danger
          busy={remove.isPending}
          onConfirm={() => remove.mutate(story.id)}
          onCancel={() => setConfirmDelete(false)}
        />
      )}
    </dialog>
  );
}

/**
 * The photo, over its blurhash while it loads. Close to 9:16 it fills the
 * frame; anything else is shown whole on its own blurred colors.
 */
function StoryImage({ story, onLoad, loaded }: { story: StoryView; onLoad: () => void; loaded: boolean }) {
  const ratio = story.width / story.height;
  const fills = Math.abs(ratio - 9 / 16) < 0.12;
  return (
    <>
      <Blurhash hash={story.blurhash} className="absolute inset-0 size-full" />
      <img
        key={story.id}
        src={story.image_url}
        alt={story.caption || "Story"}
        draggable={false}
        onLoad={onLoad}
        className={clsx(
          "absolute inset-0 size-full transition-opacity duration-150",
          fills ? "object-cover" : "object-contain",
          loaded ? "opacity-100" : "opacity-0",
        )}
      />
    </>
  );
}

function SideButton({ side, label, onClick }: { side: "left" | "right"; label: string; onClick: () => void }) {
  const Icon = side === "left" ? ChevronLeft : ChevronRight;
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      className={clsx(
        "mx-4 hidden size-11 shrink-0 place-items-center rounded-full bg-white/10 text-white transition-colors hover:bg-white/20 sm:grid",
        side === "left" ? "order-first" : "order-last",
      )}
    >
      <Icon className="size-5" strokeWidth={1.8} />
    </button>
  );
}

/** Who saw your story, most recent first. */
function ViewersSheet({ story, onClose, onLeave }: { story: StoryView; onClose: () => void; onLeave: () => void }) {
  const viewers = useQuery({ queryKey: storyKeys.viewers(story.id), queryFn: () => api.storyViewers(story.id) });
  const items = viewers.data?.items ?? [];
  return (
    <div data-sheet className="absolute inset-0 flex flex-col justify-end bg-black/40" onClick={onClose}>
      <section
        aria-label="Story viewers"
        onClick={(event) => event.stopPropagation()}
        className="flex max-h-[62%] flex-col rounded-t-lg bg-elevated text-fg"
      >
        <header className="flex h-12 shrink-0 items-center justify-between border-b border-line pr-2 pl-4">
          <h2 className="text-[15px] font-semibold tracking-[-0.01em]">
            Viewers <span className="font-mono text-[13px] font-normal text-muted tnum">{viewers.data ? items.length : ""}</span>
          </h2>
          <button type="button" onClick={onClose} aria-label="Close viewers" className="icon-btn size-9">
            <X className="size-[18px]" strokeWidth={1.8} />
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {viewers.isPending ? (
            <div className="grid h-24 place-items-center">
              <Spinner className="size-5 text-muted" />
            </div>
          ) : items.length === 0 ? (
            <p className="px-4 py-8 text-center text-[14px] text-muted">No one has seen this yet.</p>
          ) : (
            <ul>
              {items.map(({ user, viewed_at }) => (
                <li key={user.id}>
                  <Link
                    to={`/${user.username}`}
                    onClick={onLeave}
                    className="flex items-center gap-3 px-4 py-2.5 transition-colors hover:bg-surface"
                  >
                    <Avatar user={user} className="size-9 text-[13px]" />
                    <span className="min-w-0 flex-1 leading-tight">
                      <span className="block truncate text-[14px] font-semibold">{user.display_name}</span>
                      <span className="block truncate text-[13px] text-muted">@{user.username}</span>
                    </span>
                    <span className="font-mono text-[12px] text-faint tnum">{shortAge(viewed_at)}</span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>
    </div>
  );
}
