import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { ArrowDown, Copy, SmilePlus, Undo2 } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Link } from "react-router";

import type { AuthorView, ConversationView, MessageView } from "../../api/client";
import { RichText } from "../../components/post/RichText";
import { Avatar } from "../../components/ui/Avatar";
import { Menu } from "../../components/ui/Menu";
import { Spinner } from "../../components/ui/Spinner";
import { useToast } from "../../components/ui/Toaster";
import { useMe } from "../auth/session";
import { ConversationAvatar } from "./ConversationList";
import { conversationName, otherMembers, type PendingMessage } from "./queries";
import { clockTime, type Row } from "./rows";

/** The reactions on offer (the server accepts these). */
export const REACTIONS = ["❤️", "😂", "😮", "😢", "🔥", "👍"] as const;

/** Within this many pixels of the end counts as "at the bottom". */
const BOTTOM_SLACK = 120;
/** Older messages load when the reader scrolls this close to the top. */
const TOP_SLACK = 400;

interface MessageListProps {
  conversation: ConversationView;
  rows: Row[];
  hasOlder: boolean;
  loadingOlder: boolean;
  loadOlder: () => void;
  onReact: (message: MessageView, emoji: string | null) => void;
  onUnsend: (message: MessageView) => void;
  onRetry: (pending: PendingMessage) => void;
  /** Whether the newest message is on screen (so it counts as read). */
  onAtBottom: (atBottom: boolean) => void;
}

/**
 * The conversation, virtualized: only the rows near the viewport are in the
 * DOM, so a chat with thousands of messages scrolls like one with ten.
 *
 * It opens at the newest message and stays pinned there while new ones
 * arrive, unless the reader has scrolled up (then a pill offers to jump
 * down). Loading older messages above keeps what's on screen in place.
 */
export function MessageList(props: MessageListProps) {
  const { rows, hasOlder, loadingOlder, loadOlder, onAtBottom } = props;
  const scroller = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);
  const fromBottom = useRef(0);
  const [viewport, setViewport] = useState(0);
  const [unseen, setUnseen] = useState(0);
  const [showJump, setShowJump] = useState(false);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (index) => (rows[index]?.kind === "day" ? 44 : rows[index]?.kind === "intro" ? 220 : 48),
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 12,
    paddingEnd: 12,
  });
  const total = virtualizer.getTotalSize();
  // Few messages sit at the bottom, like in every chat.
  const offset = Math.max(0, viewport - total);

  const scrollToBottom = useCallback((smooth = false) => {
    const element = scroller.current;
    if (!element) return;
    element.scrollTo({ top: element.scrollHeight, behavior: smooth ? "smooth" : "auto" });
    // Rows measured on the next frames can still grow the list.
    if (!smooth) requestAnimationFrame(() => element && (element.scrollTop = element.scrollHeight));
  }, []);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      setViewport(element.clientHeight);
      if (atBottom.current) element.scrollTop = element.scrollHeight;
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // New rows at the end: follow them if at the bottom (or if they're ours).
  const firstKey = rows[0]?.key;
  const lastKey = rows.at(-1)?.key;
  const previous = useRef({ firstKey, lastKey, count: 0 });
  useLayoutEffect(() => {
    const element = scroller.current;
    const before = previous.current;
    previous.current = { firstKey, lastKey, count: rows.length };
    if (!element) return;
    if (before.count === 0 || before.count === 1) {
      scrollToBottom();
      return;
    }
    if (before.lastKey !== lastKey) {
      const last = rows.at(-1);
      const ours = last?.kind === "pending" || (last?.kind === "message" && last.mine);
      if (atBottom.current || ours) scrollToBottom(!ours);
      else if (last?.kind !== "typing") setUnseen((n) => n + 1);
    } else if (before.firstKey !== firstKey) {
      // Older messages arrived above: keep the same distance from the end.
      element.scrollTop = element.scrollHeight - fromBottom.current;
    }
  }, [firstKey, lastKey, rows, scrollToBottom]);

  // Rows that grow at the end (a reaction, a receipt) keep the bottom pinned.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (element && atBottom.current) element.scrollTop = element.scrollHeight;
  }, [total]);

  // A short conversation may not fill the screen: keep loading older ones.
  useEffect(() => {
    if (hasOlder && !loadingOlder && total > 0 && viewport > 0 && total < viewport + TOP_SLACK) loadOlder();
  }, [hasOlder, loadingOlder, loadOlder, total, viewport]);

  const onScroll = () => {
    const element = scroller.current;
    if (!element) return;
    fromBottom.current = element.scrollHeight - element.scrollTop;
    const bottom = element.scrollHeight - element.scrollTop - element.clientHeight < BOTTOM_SLACK;
    if (bottom !== atBottom.current) {
      atBottom.current = bottom;
      onAtBottom(bottom);
      setShowJump(!bottom);
    }
    if (bottom) setUnseen(0);
    if (element.scrollTop < TOP_SLACK && hasOlder && !loadingOlder) loadOlder();
  };

  return (
    <div className="relative min-h-0 flex-1">
      <div
        ref={scroller}
        onScroll={onScroll}
        className="h-full overflow-y-auto overscroll-contain"
        role="log"
        aria-label="Messages"
        aria-live="polite"
        aria-relevant="additions"
      >
        <div style={{ height: Math.max(total, viewport), position: "relative" }}>
          {virtualizer.getVirtualItems().map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            return (
              <div
                key={item.key}
                data-index={item.index}
                ref={virtualizer.measureElement}
                className="absolute inset-x-0 top-0"
                style={{ transform: `translateY(${item.start + offset}px)` }}
              >
                <RowView row={row} {...props} />
              </div>
            );
          })}
        </div>
      </div>
      {showJump && (
        <button
          type="button"
          onClick={() => {
            setUnseen(0);
            scrollToBottom(true);
          }}
          className="enter absolute bottom-4 left-1/2 flex h-9 -translate-x-1/2 items-center gap-2 rounded-md bg-fg pr-3.5 pl-2.5 text-[13px] font-semibold text-bg shadow-[0_6px_24px_-8px_rgb(0_0_0/0.35)]"
        >
          <ArrowDown className="size-4" strokeWidth={2.2} />
          {unseen > 0 ? `${unseen} new ${unseen === 1 ? "message" : "messages"}` : "Latest"}
        </button>
      )}
    </div>
  );
}

function RowView({ row, ...props }: { row: Row } & MessageListProps) {
  switch (row.kind) {
    case "intro":
      return <Intro conversation={props.conversation} />;
    case "loading":
      return (
        <div className="grid h-12 place-items-center">
          <Spinner className="size-5 text-muted" />
        </div>
      );
    case "day":
      return (
        <div className="flex items-center gap-3 px-4 pt-5 pb-2 sm:px-6">
          <span className="h-px flex-1 bg-line" />
          <span className="text-[12px] font-medium text-muted">{row.label}</span>
          <span className="h-px flex-1 bg-line" />
        </div>
      );
    case "system":
      return (
        <p className="px-6 py-2 text-center text-[13px] text-muted">
          <span className="font-medium text-fg">{row.sender?.display_name ?? "Someone"}</span> {row.message.body}
          <span className="text-faint"> · {clockTime(row.message.created_at)}</span>
        </p>
      );
    case "message":
      return <MessageRow row={row} {...props} />;
    case "pending":
      return <PendingRow pending={row.pending} first={row.first} onRetry={props.onRetry} />;
    case "typing":
      return <TypingRow users={row.users} group={props.conversation.kind === "group"} />;
  }
}

/** The top of the conversation: who it's with. */
function Intro({ conversation }: { conversation: ConversationView }) {
  const me = useMe();
  const others = otherMembers(conversation, me.profile.id);
  const other = others[0];
  return (
    <div className="flex flex-col items-center px-6 pt-10 pb-6 text-center">
      <ConversationAvatar conversation={conversation} />
      <h2 className="mt-3 text-[19px] font-semibold tracking-[-0.025em]">{conversationName(conversation, me.profile.id)}</h2>
      {conversation.kind === "direct" && other ? (
        <Link to={`/${other.user.username}`} className="text-[14px] text-muted hover:underline underline-offset-4">
          @{other.user.username}
        </Link>
      ) : (
        <p className="text-[14px] text-muted">{others.length + 1} people</p>
      )}
      <p className="mt-3 max-w-[34ch] text-[13px] text-faint">
        This is the start of your conversation. Only the people in it can read it.
      </p>
    </div>
  );
}

function bubbleCorners(mine: boolean, first: boolean, last: boolean): string {
  // Square-ish corners: 6px, and 2px where a bubble meets the next one.
  return clsx(
    "rounded-lg",
    mine ? [!first && "rounded-tr-xs", !last && "rounded-br-xs"] : [!first && "rounded-tl-xs", !last && "rounded-bl-xs"],
  );
}

function MessageRow({
  row,
  conversation,
  onReact,
  onUnsend,
}: { row: Extract<Row, { kind: "message" }> } & MessageListProps) {
  const me = useMe();
  const toast = useToast();
  const [picking, setPicking] = useState(false);
  const { message, mine, first, last, sender } = row;
  const group = conversation.kind === "group";
  const myReaction = message.reactions.find((r) => r.user_id === me.profile.id)?.emoji ?? null;
  const canAct = !message.deleted && conversation.status === "accepted";

  const toggle = (emoji: string) => onReact(message, myReaction === emoji ? null : emoji);

  return (
    <div className={clsx("group/message flex gap-2 px-4 sm:px-6", first ? "pt-2" : "pt-0.5", mine ? "justify-end" : "justify-start")}>
      {!mine && group && (
        <div className="w-8 shrink-0 self-end">
          {last && sender && (
            <Link to={`/${sender.username}`} aria-label={`${sender.display_name}'s profile`}>
              <Avatar user={sender} className="size-8" />
            </Link>
          )}
        </div>
      )}
      <div className={clsx("flex max-w-[78%] min-w-0 flex-col sm:max-w-[68%]", mine ? "items-end" : "items-start")}>
        {!mine && group && first && sender && (
          <span className="mb-1 px-1 text-[12px] font-medium text-muted">{sender.display_name}</span>
        )}
        <div className={clsx("relative flex items-center gap-1", mine ? "flex-row-reverse" : "flex-row")}>
          <div
            onDoubleClick={() => canAct && toggle("❤️")}
            className={clsx(
              "min-w-0 px-3.5 py-2 text-[15px] leading-snug break-words whitespace-pre-wrap",
              bubbleCorners(mine, first, last),
              message.deleted
                ? "border border-dashed border-line-strong text-muted italic"
                : mine
                  ? "bg-fg text-bg [&_a]:text-bg [&_a]:underline"
                  : "bg-surface text-fg",
            )}
            title={new Date(message.created_at).toLocaleString()}
          >
            {message.deleted ? (mine ? "You unsent a message" : "Message unsent") : <RichText text={message.body} />}
          </div>
          {canAct && (
            <div
              className={clsx(
                "flex shrink-0 items-center opacity-0 transition-opacity duration-150 group-hover/message:opacity-100 focus-within:opacity-100",
                picking && "opacity-100",
              )}
            >
              <div className="relative">
                <button
                  type="button"
                  aria-label="React"
                  aria-expanded={picking}
                  onClick={() => setPicking((v) => !v)}
                  className="icon-btn size-8 text-muted hover:text-fg"
                >
                  <SmilePlus className="size-[17px]" strokeWidth={1.8} />
                </button>
                {picking && (
                  <ReactionPicker
                    align={mine ? "end" : "start"}
                    current={myReaction}
                    onPick={(emoji) => {
                      setPicking(false);
                      toggle(emoji);
                    }}
                    onClose={() => setPicking(false)}
                  />
                )}
              </div>
              <Menu
                label="More"
                align={mine ? "end" : "start"}
                triggerClassName="icon-btn size-8 text-muted hover:text-fg"
                items={[
                  {
                    label: "Copy text",
                    icon: Copy,
                    onSelect: () =>
                      void navigator.clipboard
                        ?.writeText(message.body)
                        .then(() => toast("Copied", "success"))
                        .catch(() => toast("Couldn't copy that", "error")),
                  },
                  ...(mine ? [{ label: "Unsend", icon: Undo2, onSelect: () => onUnsend(message), danger: true }] : []),
                ]}
              />
            </div>
          )}
        </div>
        {message.reactions.length > 0 && (
          <Reactions message={message} meId={me.profile.id} conversation={conversation} onToggle={canAct ? toggle : undefined} />
        )}
        <Footnote row={row} />
      </div>
    </div>
  );
}

/** "Seen", "Sent", the time at the end of a run, or who has read up to here. */
function Footnote({ row }: { row: Extract<Row, { kind: "message" }> }) {
  const parts: ReactNode[] = [];
  if (row.last) parts.push(<time key="time" dateTime={new Date(row.message.created_at).toISOString()}>{clockTime(row.message.created_at)}</time>);
  if (row.status) parts.push(<span key="status" className={row.status === "seen" ? "text-fg" : undefined}>{row.status === "seen" ? "Seen" : "Sent"}</span>);
  if (parts.length === 0 && row.readers.length === 0) return null;
  return (
    <div className={clsx("mt-1 flex items-center gap-1.5 px-1 text-[11.5px] text-muted", row.mine ? "flex-row-reverse" : "flex-row")}>
      {parts.flatMap((part, i) => (i === 0 ? [part] : [<span key={`dot-${i}`}>·</span>, part]))}
      {row.readers.length > 0 && <Readers users={row.readers} />}
    </div>
  );
}

function Readers({ users }: { users: AuthorView[] }) {
  const shown = users.slice(0, 5);
  const names = users.map((u) => u.display_name).join(", ");
  return (
    <span className="flex -space-x-1" title={`Seen by ${names}`}>
      <span className="sr-only">Seen by {names}</span>
      {shown.map((user) => (
        <Avatar key={user.id} user={user} className="size-4 rounded-xs ring-1 ring-bg" />
      ))}
      {users.length > shown.length && <span className="pl-1.5 text-[11px]">+{users.length - shown.length}</span>}
    </span>
  );
}

function Reactions({
  message,
  meId,
  conversation,
  onToggle,
}: {
  message: MessageView;
  meId: string;
  conversation: ConversationView;
  onToggle?: (emoji: string) => void;
}) {
  const counts = new Map<string, string[]>();
  for (const reaction of message.reactions) counts.set(reaction.emoji, [...(counts.get(reaction.emoji) ?? []), reaction.user_id]);
  const nameOf = (id: string) =>
    id === meId ? "You" : (conversation.members.find((m) => m.user.id === id)?.user.display_name ?? "Someone");
  return (
    <div className="-mt-1 flex flex-wrap gap-1 px-1">
      {[...counts].map(([emoji, users]) => {
        const mine = users.includes(meId);
        return (
          <button
            key={emoji}
            type="button"
            disabled={!onToggle}
            onClick={() => onToggle?.(emoji)}
            title={users.map(nameOf).join(", ")}
            aria-label={`${emoji} ${users.length}${mine ? ", including you" : ""}`}
            aria-pressed={mine}
            className={clsx(
              "flex h-6 items-center gap-1 rounded-sm border bg-bg px-1.5 text-[13px] leading-none transition-colors duration-150",
              mine ? "border-accent" : "border-line-strong hover:border-fg/40",
            )}
          >
            <span>{emoji}</span>
            {users.length > 1 && <span className="font-mono text-[11px] text-muted tnum">{users.length}</span>}
          </button>
        );
      })}
    </div>
  );
}

function ReactionPicker({
  align,
  current,
  onPick,
  onClose,
}: {
  align: "start" | "end";
  current: string | null;
  onPick: (emoji: string) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onPointer = (event: PointerEvent) => !ref.current?.parentElement?.contains(event.target as Node) && onClose();
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onClose();
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    ref.current?.querySelector("button")?.focus();
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [onClose]);
  return (
    <div
      ref={ref}
      role="menu"
      aria-label="Reactions"
      className={clsx(
        "enter absolute bottom-full z-30 mb-1 flex gap-0.5 rounded-lg border border-line bg-elevated p-1 shadow-[0_8px_28px_-12px_rgb(0_0_0/0.3)]",
        align === "end" ? "right-0" : "left-0",
      )}
    >
      {REACTIONS.map((emoji) => (
        <button
          key={emoji}
          type="button"
          role="menuitemradio"
          aria-checked={current === emoji}
          onClick={() => onPick(emoji)}
          className={clsx(
            "grid size-9 place-items-center rounded-sm text-[20px] transition-transform duration-150 hover:scale-110 hover:bg-surface",
            current === emoji && "bg-accent-soft",
          )}
        >
          {emoji}
        </button>
      ))}
    </div>
  );
}

function PendingRow({ pending, first, onRetry }: { pending: PendingMessage; first: boolean; onRetry: (p: PendingMessage) => void }) {
  return (
    <div className={clsx("flex justify-end px-4 sm:px-6", first ? "pt-2" : "pt-0.5")}>
      <div className="flex max-w-[78%] flex-col items-end sm:max-w-[68%]">
        <div
          className={clsx(
            "rounded-lg px-3.5 py-2 text-[15px] leading-snug break-words whitespace-pre-wrap",
            pending.failed ? "border border-danger/50 bg-bg text-fg" : "bg-fg text-bg opacity-60",
          )}
        >
          {pending.body}
        </div>
        <div className="mt-1 px-1 text-[11.5px] text-muted">
          {pending.failed ? (
            <span className="text-danger">
              Not sent ·{" "}
              <button type="button" onClick={() => onRetry(pending)} className="font-semibold underline underline-offset-2">
                Try again
              </button>
            </span>
          ) : (
            "Sending…"
          )}
        </div>
      </div>
    </div>
  );
}

function TypingRow({ users, group }: { users: AuthorView[]; group: boolean }) {
  const [first] = users;
  const label =
    users.length === 1 ? `${first?.display_name} is typing` : `${users.length} people are typing`;
  return (
    <div className="flex items-end gap-2 px-4 pt-2 sm:px-6" aria-label={label}>
      {group && first && <Avatar user={first} className="size-8" />}
      <div className="flex h-9 items-center gap-1 rounded-lg bg-surface px-3.5" aria-hidden>
        {[0, 1, 2].map((i) => (
          <span
            key={i}
            className="size-1.5 animate-pulse-soft rounded-full bg-muted"
            style={{ animationDelay: `${i * 180}ms` }}
          />
        ))}
      </div>
      <span className="sr-only">{label}</span>
    </div>
  );
}
