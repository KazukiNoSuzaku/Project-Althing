import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { ArrowLeft, ArrowUp, LogOut, Pencil, User, UserPlus } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Link, useNavigate } from "react-router";

import { ApiError, api, type ConversationView, type MessageView } from "../../api/client";
import { Button } from "../../components/ui/Button";
import { ConfirmDialog } from "../../components/ui/ConfirmDialog";
import { Menu, type MenuItem } from "../../components/ui/Menu";
import { Spinner } from "../../components/ui/Spinner";
import { useToast } from "../../components/ui/Toaster";
import { useMe } from "../auth/session";
import { useRealtime } from "../realtime/RealtimeProvider";
import { ConversationAvatar } from "./ConversationList";
import { MessageList } from "./MessageList";
import { NewMessageDialog } from "./NewMessageDialog";
import {
  addPending,
  conversationName,
  drafts,
  failPending,
  insertMessage,
  messageKeys,
  otherMembers,
  patchConversations,
  replaceMessage,
  resolvePending,
  setLastRead,
  usePendingMessages,
  useTypingUsers,
  type PendingMessage,
} from "./queries";
import { buildRows } from "./rows";
import { openModal } from "../../lib/dialog";

const MAX_CHARS = 2000;

/** A random ID for a message being sent (also where `crypto.randomUUID` isn't available). */
function newClientId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
}

export function ChatView({ id }: { id: string }) {
  const me = useMe();
  const conversation = useQuery({
    queryKey: messageKeys.conversation(id),
    queryFn: () => api.conversation(id),
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 2,
  });

  if (conversation.isPending) {
    return (
      <div className="grid flex-1 place-items-center">
        <Spinner className="size-6 text-muted" />
      </div>
    );
  }
  if (conversation.isError) {
    const gone = conversation.error instanceof ApiError && conversation.error.status === 404;
    return (
      <div className="flex-1 px-6 pt-14">
        <h2 className="text-[24px] leading-[1.1] font-semibold tracking-[-0.03em]">
          {gone ? "This conversation isn't available" : "Couldn't load this conversation"}
        </h2>
        <p className="mt-3 text-muted">
          {gone ? "You may have left it, or the link is wrong." : "Check your connection and try again."}
        </p>
        <Link to="/messages" className="btn btn-secondary mt-6">
          Back to messages
        </Link>
      </div>
    );
  }
  return <Chat conversation={conversation.data} meId={me.profile.id} />;
}

function Chat({ conversation, meId }: { conversation: ConversationView; meId: string }) {
  const queryClient = useQueryClient();
  const toast = useToast();
  const id = conversation.id;
  const history = useInfiniteQuery({
    queryKey: messageKeys.history(id),
    queryFn: ({ pageParam }) => api.messages(id, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
  });
  const pending = usePendingMessages(id);
  const typingUserIds = useTypingUsers(id);

  const messages = useMemo(
    () => (history.data?.pages.flatMap((page) => page.items) ?? []).slice().reverse(),
    [history.data],
  );
  const rows = useMemo(
    () =>
      buildRows({
        conversation,
        messages,
        pending,
        typingUserIds,
        meId,
        hasOlder: Boolean(history.hasNextPage),
      }),
    [conversation, messages, pending, typingUserIds, meId, history.hasNextPage],
  );

  // ---- sending

  const send = useCallback(
    (body: string, clientId = newClientId()) => {
      addPending({ clientId, conversationId: id, body, createdAt: Date.now(), failed: false });
      api
        .sendMessage(id, body, clientId)
        .then((message) => {
          insertMessage(queryClient, message);
          resolvePending(clientId);
          void queryClient.invalidateQueries({ queryKey: messageKeys.lists });
          // Replying to a request accepts it.
          if (conversation.status !== "accepted") void queryClient.invalidateQueries({ queryKey: messageKeys.conversation(id) });
        })
        .catch((error: unknown) => {
          failPending(clientId);
          if (error instanceof ApiError && error.status !== 0) toast(error.message, "error");
        });
    },
    [conversation.status, id, queryClient, toast],
  );
  // Same client ID: if the first attempt did arrive, the server returns it instead of a copy.
  const retry = useCallback((p: PendingMessage) => send(p.body, p.clientId), [send]);

  const react = useCallback(
    (message: MessageView, emoji: string | null) => {
      const before = message;
      const reactions = message.reactions.filter((r) => r.user_id !== meId);
      replaceMessage(queryClient, { ...message, reactions: emoji ? [...reactions, { user_id: meId, emoji }] : reactions });
      api
        .reactToMessage(message.id, emoji)
        .then((updated) => replaceMessage(queryClient, updated))
        .catch(() => {
          replaceMessage(queryClient, before);
          toast("Couldn't react to that message", "error");
        });
    },
    [meId, queryClient, toast],
  );

  const [unsending, setUnsending] = useState<MessageView | null>(null);
  const unsend = useMutation({
    mutationFn: (message: MessageView) => api.unsendMessage(message.id),
    onSuccess: (message) => {
      replaceMessage(queryClient, message);
      setUnsending(null);
    },
    onError: () => toast("Couldn't unsend that message", "error"),
  });

  // ---- reading

  const [atBottom, setAtBottom] = useState(true);
  const newestFromOthers = [...messages].reverse().find((m) => m.sender_id !== meId)?.id;
  const myLastRead = conversation.members.find((m) => m.user.id === meId)?.last_read_id ?? null;
  const reading = useRef<string | null>(null);
  useEffect(() => {
    if (conversation.status !== "accepted" || !newestFromOthers || !atBottom) return;
    if (myLastRead && myLastRead >= newestFromOthers) return;
    const markRead = () => {
      if (document.visibilityState !== "visible" || reading.current === newestFromOthers) return;
      reading.current = newestFromOthers;
      api
        .markConversationRead(id, newestFromOthers)
        .then((counts) => {
          queryClient.setQueryData(messageKeys.counts, counts);
          setLastRead(queryClient, id, meId, newestFromOthers);
          patchConversations(queryClient, (c) => (c.id === id ? { ...c, unread_count: 0 } : c));
        })
        .catch(() => (reading.current = null));
    };
    markRead();
    document.addEventListener("visibilitychange", markRead);
    return () => document.removeEventListener("visibilitychange", markRead);
  }, [atBottom, conversation.status, id, meId, myLastRead, newestFromOthers, queryClient]);

  const { hasNextPage, isFetchingNextPage, fetchNextPage } = history;
  const loadOlder = useCallback(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  }, [fetchNextPage, hasNextPage, isFetchingNextPage]);

  return (
    <>
      <ChatHeader conversation={conversation} meId={meId} />
      {history.isPending ? (
        <div className="grid flex-1 place-items-center">
          <Spinner className="size-6 text-muted" />
        </div>
      ) : history.isError ? (
        <div className="flex-1 px-6 py-10">
          <p className="text-muted">Couldn't load messages.</p>
          <Button variant="secondary" size="sm" className="mt-4" onClick={() => void history.refetch()}>
            Try again
          </Button>
        </div>
      ) : (
        <MessageList
          conversation={conversation}
          rows={rows}
          hasOlder={Boolean(hasNextPage)}
          loadingOlder={isFetchingNextPage}
          loadOlder={loadOlder}
          onReact={react}
          onUnsend={setUnsending}
          onRetry={retry}
          onAtBottom={setAtBottom}
        />
      )}
      {conversation.status !== "accepted" ? (
        <RequestBar conversation={conversation} meId={meId} />
      ) : !conversation.can_send ? (
        <p className="border-t border-line px-6 py-5 text-center text-[14px] text-muted">
          You can't reply to this conversation.
        </p>
      ) : (
        <Composer key={id} conversationId={id} onSend={send} />
      )}
      {unsending && (
        <ConfirmDialog
          title="Unsend message?"
          description="It will be removed for everyone in the conversation. They may have seen it already."
          confirmLabel="Unsend"
          danger
          busy={unsend.isPending}
          onConfirm={() => unsend.mutate(unsending)}
          onCancel={() => setUnsending(null)}
        />
      )}
    </>
  );
}

function ChatHeader({ conversation, meId }: { conversation: ConversationView; meId: string }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const toast = useToast();
  const [dialog, setDialog] = useState<"rename" | "add" | "leave" | null>(null);
  const others = otherMembers(conversation, meId);
  const other = others[0];
  const direct = conversation.kind === "direct";
  const name = conversationName(conversation, meId);

  const leave = useMutation({
    mutationFn: () => api.leaveConversation(conversation.id),
    onSuccess: () => {
      queryClient.removeQueries({ queryKey: messageKeys.conversation(conversation.id) });
      void queryClient.invalidateQueries({ queryKey: messageKeys.lists });
      navigate("/messages", { replace: true });
      toast("You left the group", "success");
    },
    onError: () => toast("Couldn't leave the group", "error"),
  });

  const items: MenuItem[] = direct
    ? other
      ? [{ label: "View profile", icon: User, onSelect: () => navigate(`/${other.user.username}`) }]
      : []
    : conversation.status === "accepted"
      ? [
          { label: "Rename group", icon: Pencil, onSelect: () => setDialog("rename") },
          { label: "Add people", icon: UserPlus, onSelect: () => setDialog("add") },
          { label: "Leave group", icon: LogOut, onSelect: () => setDialog("leave"), danger: true },
        ]
      : [];

  const subtitle = direct
    ? other?.online
      ? "Active now"
      : other
        ? `@${other.user.username}`
        : ""
    : `${others.length + 1} people`;

  return (
    <div className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-3 sm:px-4">
      <Link to="/messages" aria-label="Back to messages" className="icon-btn size-9 lg:hidden">
        <ArrowLeft className="size-5" strokeWidth={1.9} />
      </Link>
      <ConversationAvatar conversation={conversation} size="sm" />
      <div className="min-w-0 flex-1 leading-tight">
        <h1 className="truncate text-[16px] font-semibold tracking-[-0.02em]">
          {direct && other ? (
            <Link to={`/${other.user.username}`} className="hover:underline underline-offset-4">
              {name}
            </Link>
          ) : (
            name
          )}
        </h1>
        <p className={clsx("truncate text-[13px]", other?.online && direct ? "text-online" : "text-muted")}>{subtitle}</p>
      </div>
      {items.length > 0 && <Menu label="Conversation options" items={items} />}

      {dialog === "rename" && <RenameDialog conversation={conversation} onClose={() => setDialog(null)} />}
      {dialog === "add" && <NewMessageDialog addTo={conversation} onClose={() => setDialog(null)} />}
      {dialog === "leave" && (
        <ConfirmDialog
          title="Leave this group?"
          description="You won't get its messages any more. Someone in it can add you back."
          confirmLabel="Leave"
          danger
          busy={leave.isPending}
          onConfirm={() => leave.mutate()}
          onCancel={() => setDialog(null)}
        />
      )}
    </div>
  );
}

function RenameDialog({ conversation, onClose }: { conversation: ConversationView; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const queryClient = useQueryClient();
  const [title, setTitle] = useState(conversation.title);
  useEffect(() => openModal(ref.current), []);
  const rename = useMutation({
    mutationFn: () => api.renameConversation(conversation.id, title),
    onSuccess: (updated) => {
      queryClient.setQueryData(messageKeys.conversation(updated.id), updated);
      void queryClient.invalidateQueries({ queryKey: messageKeys.lists });
      onClose();
    },
  });
  return (
    <dialog
      ref={ref}
      aria-labelledby="rename-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => event.target === ref.current && onClose()}
      className="m-auto w-[calc(100%-2rem)] max-w-[380px] rounded-lg border border-line bg-elevated p-6 text-fg backdrop:bg-overlay"
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          rename.mutate();
        }}
      >
        <h2 id="rename-title" className="text-[22px] leading-tight font-semibold tracking-[-0.03em]">
          Rename group
        </h2>
        <p className="mt-2 text-[15px] text-muted">Everyone in the group will see the new name.</p>
        <input
          data-autofocus
          value={title}
          maxLength={50}
          onChange={(event) => setTitle(event.target.value)}
          placeholder="Group name"
          aria-label="Group name"
          className="mt-5 h-12 w-full rounded-sm border border-line-strong bg-bg px-3.5 text-[16px] outline-none focus:border-fg"
        />
        {rename.error && <p className="mt-2 text-[14px] text-danger">{rename.error.message}</p>}
        <Button type="submit" className="mt-6 w-full" loading={rename.isPending}>
          Save
        </Button>
        <Button variant="secondary" className="mt-2 w-full" onClick={onClose}>
          Cancel
        </Button>
      </form>
    </dialog>
  );
}

/** Shown instead of the composer until a request is accepted. */
function RequestBar({ conversation, meId }: { conversation: ConversationView; meId: string }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const toast = useToast();
  const direct = conversation.kind === "direct";
  const [other] = otherMembers(conversation, meId);
  const done = () => {
    void queryClient.invalidateQueries({ queryKey: messageKeys.lists });
    void queryClient.invalidateQueries({ queryKey: messageKeys.counts });
  };
  const accept = useMutation({
    mutationFn: () => api.acceptConversation(conversation.id),
    onSuccess: (updated) => {
      queryClient.setQueryData(messageKeys.conversation(updated.id), updated);
      done();
    },
    onError: () => toast("Couldn't accept the request", "error"),
  });
  const decline = useMutation({
    mutationFn: () => api.declineConversation(conversation.id),
    onSuccess: () => {
      done();
      queryClient.removeQueries({ queryKey: messageKeys.conversation(conversation.id) });
      navigate("/messages/requests", { replace: true });
      toast("Request deleted", "success");
    },
    onError: () => toast("Couldn't delete the request", "error"),
  });

  return (
    <div className="border-t border-line px-4 py-4 sm:px-6">
      <p className="text-[15px] font-semibold">
        {direct && other
          ? `${other.user.display_name} wants to send you a message`
          : "You were added to this group by someone you don't follow"}
      </p>
      <p className="mt-1 text-[14px] text-muted">
        They won't know you've seen it until you accept. Deleting it won't tell them.
      </p>
      <div className="mt-3 flex gap-2">
        <Button size="sm" loading={accept.isPending} onClick={() => accept.mutate()}>
          Accept
        </Button>
        <Button size="sm" variant="secondary" loading={decline.isPending} onClick={() => decline.mutate()}>
          Delete
        </Button>
      </div>
    </div>
  );
}

/** Enter sends, Shift+Enter adds a line. Grows up to six lines. */
function Composer({ conversationId, onSend }: { conversationId: string; onSend: (body: string) => void }) {
  const { sendTyping } = useRealtime();
  const [text, setText] = useState(() => drafts.get(conversationId) ?? "");
  const area = useRef<HTMLTextAreaElement>(null);
  const length = [...text].length;
  const canSend = text.trim().length > 0 && length <= MAX_CHARS;

  useEffect(() => {
    const element = area.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, 152)}px`;
  }, [text]);

  // On wide screens the cursor is ready in the box; phones wait for a tap.
  useEffect(() => {
    if (window.matchMedia("(min-width: 1024px)").matches) area.current?.focus();
  }, []);

  const submit = () => {
    if (!canSend) return;
    onSend(text.trim());
    setText("");
    drafts.delete(conversationId);
    area.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      submit();
    }
  };

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      className="flex shrink-0 items-end gap-2 border-t border-line px-3 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:px-4"
    >
      <div className="relative min-w-0 flex-1">
        <textarea
          ref={area}
          rows={1}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            drafts.set(conversationId, event.target.value);
            if (event.target.value.trim()) sendTyping(conversationId);
          }}
          onKeyDown={onKeyDown}
          placeholder="Write a message"
          aria-label="Message"
          className="block max-h-[152px] w-full resize-none rounded-md border border-line-strong bg-bg px-3.5 py-[9px] text-[15px] leading-[22px] outline-none placeholder:text-faint focus:border-fg"
        />
        {length > MAX_CHARS - 200 && (
          <span
            className={clsx(
              "absolute right-2 bottom-1 font-mono text-[11px] tnum",
              length > MAX_CHARS ? "text-danger" : "text-muted",
            )}
          >
            {MAX_CHARS - length}
          </span>
        )}
      </div>
      <button
        type="submit"
        disabled={!canSend}
        aria-label="Send"
        className="grid size-[42px] shrink-0 place-items-center rounded-md bg-accent text-accent-fg transition-[opacity,transform] duration-150 enabled:hover:-translate-y-px disabled:opacity-35"
      >
        <ArrowUp className="size-5" strokeWidth={2.3} />
      </button>
    </form>
  );
}
