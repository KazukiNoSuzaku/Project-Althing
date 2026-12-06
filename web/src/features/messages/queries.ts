import { useQuery, type InfiniteData, type QueryClient } from "@tanstack/react-query";
import { useMemo, useSyncExternalStore } from "react";

import {
  api,
  type AuthorView,
  type ConversationFolder,
  type ConversationPage,
  type ConversationView,
  type InboxCounts,
  type MemberView,
  type MessagePage,
  type MessageView,
} from "../../api/client";

export const messageKeys = {
  all: ["messages"] as const,
  counts: ["messages", "counts"] as const,
  lists: ["messages", "list"] as const,
  list: (folder: ConversationFolder) => ["messages", "list", folder] as const,
  conversations: ["messages", "conversation"] as const,
  conversation: (id: string) => ["messages", "conversation", id] as const,
  histories: ["messages", "history"] as const,
  history: (id: string) => ["messages", "history", id] as const,
};

const NO_COUNTS: InboxCounts = { unread: 0, requests: 0 };

/** The Messages badge. Kept current by the realtime connection. */
export function useInboxCounts(): InboxCounts {
  const { data } = useQuery({ queryKey: messageKeys.counts, queryFn: api.inboxCounts, staleTime: 60_000 });
  return data ?? NO_COUNTS;
}

// ---------------------------------------------------------------- naming

/** Everyone but the viewer who is still in the conversation. */
export function otherMembers(conversation: ConversationView, meId: string): MemberView[] {
  return conversation.members.filter((m) => m.user.id !== meId && m.state !== "left");
}

/** "Ada Lovelace", or for groups their name or "Ada, Bob and 3 others". */
export function conversationName(conversation: ConversationView, meId: string): string {
  if (conversation.title) return conversation.title;
  const others = otherMembers(conversation, meId).map((m) => m.user.display_name);
  if (others.length === 0) return "Just you";
  if (others.length <= 3) return others.length === 1 ? others[0]! : `${others.slice(0, -1).join(", ")} and ${others.at(-1)}`;
  return `${others.slice(0, 2).join(", ")} and ${others.length - 2} others`;
}

export function memberById(conversation: ConversationView | undefined, id: string): AuthorView | undefined {
  return conversation?.members.find((m) => m.user.id === id)?.user;
}

/** One line for the inbox: "You: on my way", "Ada added Bob", "Message unsent". */
export function previewText(conversation: ConversationView, meId: string): string {
  const message = conversation.last_message;
  if (!message) return "";
  const sender = message.sender_id === meId ? "You" : (memberById(conversation, message.sender_id)?.display_name ?? "Someone");
  if (message.kind === "system") return `${sender} ${message.body}`;
  if (message.deleted) return sender === "You" ? "You unsent a message" : "Message unsent";
  const firstLine = message.body.split("\n")[0] ?? "";
  if (message.sender_id === meId) return `You: ${firstLine}`;
  return conversation.kind === "group" ? `${sender.split(" ")[0]}: ${firstLine}` : firstLine;
}

// ---------------------------------------------------------------- cache updates

/** Adds a message to a loaded conversation history (newest first), once. */
export function insertMessage(queryClient: QueryClient, message: MessageView) {
  queryClient.setQueryData<InfiniteData<MessagePage>>(messageKeys.history(message.conversation_id), (data) => {
    if (!data) return data;
    if (data.pages.some((page) => page.items.some((m) => m.id === message.id))) return data;
    const [first, ...rest] = data.pages;
    if (!first) return data;
    const items = [...first.items, message].sort((a, b) => (a.id < b.id ? 1 : -1));
    return { ...data, pages: [{ ...first, items }, ...rest] };
  });
}

/** Replaces a message (unsent, new reactions) wherever it's loaded. */
export function replaceMessage(queryClient: QueryClient, message: MessageView) {
  queryClient.setQueryData<InfiniteData<MessagePage>>(messageKeys.history(message.conversation_id), (data) =>
    data
      ? {
          ...data,
          pages: data.pages.map((page) => ({
            ...page,
            items: page.items.map((m) => (m.id === message.id ? message : m)),
          })),
        }
      : data,
  );
  patchConversations(queryClient, (c) =>
    c.last_message?.id === message.id ? { ...c, last_message: message } : c,
  );
}

/** Applies `update` to every cached copy of every conversation. */
export function patchConversations(queryClient: QueryClient, update: (c: ConversationView) => ConversationView) {
  queryClient.setQueriesData<ConversationView>({ queryKey: messageKeys.conversations }, (c) => (c ? update(c) : c));
  queryClient.setQueriesData<InfiniteData<ConversationPage>>({ queryKey: messageKeys.lists }, (data) =>
    data
      ? { ...data, pages: data.pages.map((page) => ({ ...page, items: page.items.map(update) })) }
      : data,
  );
}

/** Moves a member's read position forward (read receipts). */
export function setLastRead(queryClient: QueryClient, conversationId: string, userId: string, messageId: string) {
  patchConversations(queryClient, (c) =>
    c.id !== conversationId
      ? c
      : {
          ...c,
          members: c.members.map((m) =>
            m.user.id === userId && (!m.last_read_id || m.last_read_id < messageId) ? { ...m, last_read_id: messageId } : m,
          ),
        },
  );
}

/** A conversation from any cache (the open one, or a loaded list). */
export function cachedConversation(queryClient: QueryClient, id: string): ConversationView | undefined {
  const direct = queryClient.getQueryData<ConversationView>(messageKeys.conversation(id));
  if (direct) return direct;
  for (const [, data] of queryClient.getQueriesData<InfiniteData<ConversationPage>>({ queryKey: messageKeys.lists })) {
    for (const page of data?.pages ?? []) {
      const found = page.items.find((c) => c.id === id);
      if (found) return found;
    }
  }
  return undefined;
}

// ---------------------------------------------------------------- small stores

/** A tiny observable value, for state shared outside React Query. */
function store<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(next: T) {
      value = next;
      listeners.forEach((listener) => listener());
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** A message on its way to the server, shown at once. */
export interface PendingMessage {
  clientId: string;
  conversationId: string;
  body: string;
  createdAt: number;
  failed: boolean;
}

export const pendingMessages = store<PendingMessage[]>([]);

export function addPending(message: PendingMessage) {
  pendingMessages.set([...pendingMessages.get().filter((p) => p.clientId !== message.clientId), message]);
}

/** The server has it: the real message takes its place. */
export function resolvePending(clientId: string | null | undefined) {
  if (!clientId) return;
  const current = pendingMessages.get();
  if (current.some((p) => p.clientId === clientId)) pendingMessages.set(current.filter((p) => p.clientId !== clientId));
}

export function usePendingMessages(conversationId: string): PendingMessage[] {
  const all = useSyncExternalStore(pendingMessages.subscribe, pendingMessages.get);
  return useMemo(() => all.filter((p) => p.conversationId === conversationId), [all, conversationId]);
}

export function failPending(clientId: string) {
  pendingMessages.set(pendingMessages.get().map((p) => (p.clientId === clientId ? { ...p, failed: true } : p)));
}

/** Who is typing where: conversation → user → when it stops showing. */
export const typing = store<Record<string, Record<string, number>>>({});

/** How long "typing…" shows after the last signal. */
const TYPING_SHOWS_MS = 6000;

export function setTyping(conversationId: string, userId: string, on: boolean) {
  const all = { ...typing.get() };
  const users = { ...all[conversationId] };
  if (on) users[userId] = Date.now() + TYPING_SHOWS_MS;
  else delete users[userId];
  all[conversationId] = users;
  typing.set(all);
  if (on) {
    window.setTimeout(() => {
      const expires = typing.get()[conversationId]?.[userId];
      if (expires !== undefined && expires <= Date.now()) setTyping(conversationId, userId, false);
    }, TYPING_SHOWS_MS + 50);
  }
}

/** IDs of the people typing in a conversation. */
export function useTypingUsers(conversationId: string): string[] {
  const all = useSyncExternalStore(typing.subscribe, typing.get);
  return useMemo(() => Object.keys(all[conversationId] ?? {}), [all, conversationId]);
}

/** Unsent text per conversation, kept while the app is open. */
export const drafts = new Map<string, string>();
