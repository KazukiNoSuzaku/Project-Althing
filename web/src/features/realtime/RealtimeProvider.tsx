import { useQueryClient, type InfiniteData, type QueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";

import { realtimeUrl, type NewPostView, type PostPage, type ServerEvent } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { notificationKeys, useUnreadCount, verb } from "../notifications/queries";
import { postKeys } from "../posts/queries";

type Status = "connecting" | "open" | "reconnecting";

interface Realtime {
  status: Status;
  /** Posts from people you follow that arrived since the feed was loaded. */
  newPosts: NewPostView[];
  clearNewPosts: () => void;
}

const RealtimeContext = createContext<Realtime | null>(null);

/** Retry delays grow from 1 s to 30 s, with jitter so tabs don't reconnect in lockstep. */
function backoff(attempt: number): number {
  const base = Math.min(30_000, 1000 * 2 ** attempt);
  return base / 2 + Math.random() * (base / 2);
}

/**
 * Keeps one WebSocket open while logged in and applies what it pushes:
 * the unread badge, notification toasts, and the "New posts" pill.
 *
 * Reconnects by itself (with backoff, at once when the network or the tab
 * comes back) and sends its last cursor, so posts that arrived while it was
 * disconnected are reported in the first message.
 */
export function RealtimeProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const toast = useToast();
  const navigate = useNavigate();
  const location = useLocation();
  const [status, setStatus] = useState<Status>("connecting");
  const [newPosts, setNewPosts] = useState<NewPostView[]>([]);

  const addNewPosts = useCallback(
    (posts: NewPostView[]) => {
      const loaded = loadedFeedPostIds(queryClient);
      const fresh = posts.filter((post) => !loaded.has(post.id));
      if (fresh.length === 0) return;
      setNewPosts((current) => {
        const known = new Set(current.map((p) => p.id));
        return [...fresh.filter((p) => !known.has(p.id)), ...current].slice(0, 50);
      });
    },
    [queryClient],
  );

  // The latest handler, so the socket never reconnects because of a render.
  const onEvent = useRef<(event: ServerEvent, reconnected: boolean) => void>(() => {});
  onEvent.current = (event, reconnected) => {
    switch (event.type) {
      case "hello":
        queryClient.setQueryData(notificationKeys.unread, event.unread_notifications);
        addNewPosts(event.new_posts);
        // Anything else on screen may have changed while we were away.
        if (reconnected) void queryClient.invalidateQueries({ queryKey: notificationKeys.lists });
        break;
      case "notification":
        queryClient.setQueryData(notificationKeys.unread, event.unread_notifications);
        void queryClient.invalidateQueries({ queryKey: notificationKeys.lists });
        if (event.preview && !location.pathname.startsWith("/notifications")) {
          toast(`${event.preview.actor.display_name} ${verb(event.preview.kind)}`, "info", {
            label: "View",
            onClick: () => navigate("/notifications"),
          });
        }
        break;
      case "new_post":
        addNewPosts([event.post]);
        break;
      case "resync":
        void queryClient.invalidateQueries({ queryKey: notificationKeys.all });
        break;
    }
  };

  useEffect(() => {
    let socket: WebSocket | null = null;
    let cursor: string | null = null;
    let attempt = 0;
    let connectedBefore = false;
    let retry: number | undefined;
    let stopped = false;

    const connect = () => {
      window.clearTimeout(retry);
      if (stopped || socket) return;
      const ws = new WebSocket(realtimeUrl(cursor));
      socket = ws;
      ws.onmessage = (message) => {
        let event: ServerEvent;
        try {
          event = JSON.parse(String(message.data)) as ServerEvent;
        } catch {
          return;
        }
        // ULIDs sort by time: keep the newest cursor seen.
        if ("cursor" in event && (!cursor || event.cursor > cursor)) cursor = event.cursor;
        if (event.type === "hello") {
          attempt = 0;
          setStatus("open");
        }
        onEvent.current(event, event.type === "hello" && connectedBefore);
        if (event.type === "hello") connectedBefore = true;
      };
      // An error is always followed by close.
      ws.onclose = () => {
        if (socket === ws) socket = null;
        if (stopped) return;
        setStatus("reconnecting");
        retry = window.setTimeout(connect, backoff(attempt++));
      };
    };

    // Don't wait out the backoff when the reason for failing is gone.
    const reconnectNow = () => {
      if (socket || stopped) return;
      attempt = 0;
      connect();
    };
    const onVisible = () => document.visibilityState === "visible" && reconnectNow();
    window.addEventListener("online", reconnectNow);
    document.addEventListener("visibilitychange", onVisible);
    connect();

    return () => {
      stopped = true;
      window.clearTimeout(retry);
      window.removeEventListener("online", reconnectNow);
      document.removeEventListener("visibilitychange", onVisible);
      socket?.close();
    };
  }, []);

  useDocumentTitleBadge();

  const value = useMemo<Realtime>(
    () => ({ status, newPosts, clearNewPosts: () => setNewPosts([]) }),
    [status, newPosts],
  );
  return <RealtimeContext.Provider value={value}>{children}</RealtimeContext.Provider>;
}

export function useRealtime(): Realtime {
  const value = useContext(RealtimeContext);
  if (!value) throw new Error("useRealtime must be used inside <RealtimeProvider>");
  return value;
}

/** "(3) Althing" in the tab title while there are unread notifications. */
function useDocumentTitleBadge() {
  const unread = useUnreadCount();
  useEffect(() => {
    const base = document.title.replace(/^\(\S+\) /, "");
    document.title = unread > 0 ? `(${unread > 99 ? "99+" : unread}) ${base}` : base;
  }, [unread]);
}

/** IDs of posts already in a loaded home feed (no need to announce those). */
function loadedFeedPostIds(queryClient: QueryClient): Set<string> {
  const ids = new Set<string>();
  for (const kind of ["following", "latest"] as const) {
    const data = queryClient.getQueryData<InfiniteData<PostPage>>(postKeys.feed(kind));
    data?.pages.forEach((page) => page.items.forEach((item) => ids.add(item.post.id)));
  }
  return ids;
}
