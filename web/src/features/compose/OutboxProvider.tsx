import { useQueryClient } from "@tanstack/react-query";
import { CloudOff } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";

import { ApiError, api, postPath, type CreatePostsRequest, type PostView } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { useOnline } from "../../lib/useOnline";
import { useMe } from "../auth/session";
import { refreshAfterPostChange } from "../posts/queries";
import { returnDraft, type Draft } from "./drafts";

/** How long "Undo" is offered before a post is sent. */
export const UNDO_MS = 5000;
const MAX_BACKOFF_MS = 60_000;

/** A publish waiting to be sent: during the undo window, or while offline. */
interface OutboxEntry {
  /** Also the request's `client_id`: resending after an unclear failure can't post twice. */
  id: string;
  request: CreatePostsRequest;
  /** To give the text back on undo or a refusal (in the compose dialog). */
  draft: Draft;
  replyTo: PostView | null;
  quote: PostView | null;
  sendAt: number;
  attempts: number;
}

export type Reopen = (options: { replyTo?: PostView; quote?: PostView }) => void;

interface Outbox {
  send: (entry: Omit<OutboxEntry, "id" | "sendAt" | "attempts">) => void;
  /** Lets the compose dialog be reopened with a draft that came back. */
  setReopen: (reopen: Reopen) => void;
}

const OutboxContext = createContext<Outbox | null>(null);

const storageKey = (userId: string) => `althing:outbox:${userId}`;

function load(userId: string): OutboxEntry[] {
  try {
    const entries = JSON.parse(localStorage.getItem(storageKey(userId)) ?? "[]") as OutboxEntry[];
    return Array.isArray(entries) ? entries : [];
  } catch {
    return [];
  }
}

/** A `client_id`: letters, digits and dashes. */
export function newClientId(): string {
  // randomUUID needs a secure context; plain-HTTP LAN testing doesn't have one.
  if (window.isSecureContext) return crypto.randomUUID();
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Worth trying again later: no connection, a server hiccup, or a rate limit. */
function retryable(error: unknown): boolean {
  return !(error instanceof ApiError) || error.status === 0 || error.status === 429 || error.status >= 500;
}

/**
 * Sends posts. Each publish waits {@link UNDO_MS} so it can be taken back;
 * one written offline waits for the connection, across reloads. Every
 * request carries a `client_id`, so a retry after a lost response returns
 * the first attempt's posts rather than posting twice.
 */
export function OutboxProvider({ children }: { children: ReactNode }) {
  const me = useMe();
  const userId = me.profile.id;
  const toast = useToast();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const online = useOnline();
  const [entries, setEntries] = useState<OutboxEntry[]>(() => load(userId));
  const entriesRef = useRef(entries);
  entriesRef.current = entries;
  const [tick, setTick] = useState(0);
  const sending = useRef(new Set<string>());
  const reopen = useRef<Reopen>(() => {});

  useEffect(() => {
    try {
      if (entries.length) localStorage.setItem(storageKey(userId), JSON.stringify(entries));
      else localStorage.removeItem(storageKey(userId));
    } catch {
      // Without storage the queue still works until the tab closes.
    }
  }, [entries, userId]);

  const remove = useCallback((id: string) => setEntries((current) => current.filter((e) => e.id !== id)), []);

  const giveBack = useCallback(
    (entry: OutboxEntry) => {
      returnDraft(userId, entry.draft, entry);
      reopen.current({ replyTo: entry.replyTo ?? undefined, quote: entry.quote ?? undefined });
    },
    [userId],
  );

  const deliver = useCallback(
    async (entry: OutboxEntry) => {
      sending.current.add(entry.id);
      try {
        const { posts } = await api.createPosts(entry.request);
        remove(entry.id);
        refreshAfterPostChange(queryClient, me.profile.username);
        const first = posts[0];
        const message = entry.replyTo ? "Reply sent" : entry.quote ? "Quote posted" : posts.length > 1 ? "Thread posted" : "Posted";
        toast(message, "success", first && !entry.replyTo ? { label: "View", onClick: () => navigate(postPath(first)) } : undefined);
      } catch (error) {
        if (retryable(error)) {
          const backoff = Math.min(MAX_BACKOFF_MS, 2000 * 2 ** entry.attempts);
          if (error instanceof ApiError && error.status === 429 && entry.attempts === 0) {
            toast(`${error.message} Your post will send by itself.`, "error", undefined, 6000);
          }
          setEntries((current) =>
            current.map((e) => (e.id === entry.id ? { ...e, attempts: e.attempts + 1, sendAt: Date.now() + backoff } : e)),
          );
        } else {
          // Refused (deleted parent, replies limited, a bad image…): keep the words.
          remove(entry.id);
          returnDraft(userId, entry.draft, entry);
          const reason = error instanceof ApiError ? error.message : "Couldn't post.";
          toast(`${reason} Your post was saved as a draft.`, "error", { label: "Edit", onClick: () => giveBack(entry) }, 8000);
        }
      } finally {
        sending.current.delete(entry.id);
      }
    },
    [giveBack, me.profile.username, navigate, queryClient, remove, toast, userId],
  );

  // Send whatever is due; otherwise wake when the next one is.
  useEffect(() => {
    if (!online || entries.length === 0) return;
    const now = Date.now();
    const waiting = entries.filter((e) => !sending.current.has(e.id));
    for (const entry of waiting) if (entry.sendAt <= now) void deliver(entry);
    const later = waiting.filter((e) => e.sendAt > now).map((e) => e.sendAt);
    if (later.length === 0) return;
    const timer = window.setTimeout(() => setTick((t) => t + 1), Math.min(...later) - now);
    return () => window.clearTimeout(timer);
  }, [entries, online, tick, deliver]);

  const send = useCallback<Outbox["send"]>(
    (input) => {
      const entry: OutboxEntry = { ...input, id: input.request.client_id ?? newClientId(), sendAt: Date.now() + UNDO_MS, attempts: 0 };
      entry.request = { ...entry.request, client_id: entry.id };
      setEntries((current) => [...current, entry]);
      const undo = {
        label: "Undo",
        onClick: () => {
          // Too late once it's on its way (or already sent).
          if (sending.current.has(entry.id) || !entriesRef.current.some((e) => e.id === entry.id)) return;
          remove(entry.id);
          giveBack(entry);
        },
      };
      const what = entry.replyTo ? "reply" : "post";
      toast(navigator.onLine ? `Sending your ${what}…` : `You're offline. Your ${what} will send when you reconnect.`, "info", undo, UNDO_MS);
    },
    [giveBack, remove, toast],
  );

  const setReopen = useCallback((fn: Reopen) => {
    reopen.current = fn;
  }, []);

  const waiting = entries.length;

  // Lets the toasts make room for the banner on a phone.
  useEffect(() => {
    document.documentElement.toggleAttribute("data-offline", !online);
    return () => document.documentElement.removeAttribute("data-offline");
  }, [online]);

  return (
    <OutboxContext.Provider value={{ send, setReopen }}>
      {children}
      {!online && (
        <div
          role="status"
          // On a phone: bottom left, above the tab bar and beside the compose
          // button (clear of page titles; toasts move up). Top centre otherwise.
          className="fixed bottom-[calc(4.75rem+env(safe-area-inset-bottom))] left-4 z-50 flex items-center gap-2 rounded-sm bg-fg px-3.5 py-2 text-[13px] font-medium text-bg sm:top-3 sm:bottom-auto sm:left-1/2 sm:-translate-x-1/2"
        >
          <CloudOff className="size-4" strokeWidth={2} />
          Offline
          {waiting > 0 && (
            <span className="text-bg/70">
              · {waiting} {waiting === 1 ? "post" : "posts"} waiting to send
            </span>
          )}
        </div>
      )}
    </OutboxContext.Provider>
  );
}

export function useOutbox(): Outbox {
  const outbox = useContext(OutboxContext);
  if (!outbox) throw new Error("useOutbox must be used inside <OutboxProvider>");
  return outbox;
}
