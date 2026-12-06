import type { AuthorView, ConversationView, MessageView } from "../../api/client";
import { memberById, type PendingMessage } from "./queries";

/** Messages closer together than this, from the same person, form one cluster. */
const CLUSTER_GAP_MS = 5 * 60 * 1000;

export type Row =
  | { kind: "intro"; key: string }
  | { kind: "loading"; key: string }
  | { kind: "day"; key: string; label: string }
  | { kind: "system"; key: string; message: MessageView; sender?: AuthorView }
  | {
      kind: "message";
      key: string;
      message: MessageView;
      sender?: AuthorView;
      mine: boolean;
      /** First and last of a run from the same person (corners, name, avatar, time). */
      first: boolean;
      last: boolean;
      /** Group members whose newest read message is this one. */
      readers: AuthorView[];
      /** One-to-one: the other person has read this, your newest message. */
      status?: "seen" | "sent";
    }
  | { kind: "pending"; key: string; pending: PendingMessage; first: boolean }
  | { kind: "typing"; key: string; users: AuthorView[] };

export function dayLabel(timestamp: number, now = Date.now()): string {
  const day = new Date(timestamp);
  const today = new Date(now);
  const startOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((startOf(today) - startOf(day)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return day.toLocaleDateString(undefined, { weekday: "long" });
  return day.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: day.getFullYear() === today.getFullYear() ? undefined : "numeric",
  });
}

export function clockTime(timestamp: number): string {
  return new Date(timestamp).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function sameDay(a: number, b: number): boolean {
  return new Date(a).toDateString() === new Date(b).toDateString();
}

/**
 * Turns messages (oldest first) into the rows the chat shows: day
 * separators, clusters, read receipts, messages being sent, and who's typing.
 */
export function buildRows({
  conversation,
  messages,
  pending,
  typingUserIds,
  meId,
  hasOlder,
}: {
  conversation: ConversationView;
  messages: MessageView[];
  pending: PendingMessage[];
  typingUserIds: string[];
  meId: string;
  hasOlder: boolean;
}): Row[] {
  const rows: Row[] = [hasOlder ? { kind: "loading", key: "loading" } : { kind: "intro", key: "intro" }];

  // Where each other member's read position lands: their newest read message.
  const readersAt = new Map<string, AuthorView[]>();
  const others = conversation.members.filter((m) => m.user.id !== meId && m.state === "joined");
  if (conversation.kind === "group") {
    for (const member of others) {
      if (!member.last_read_id) continue;
      let at: string | undefined;
      for (const message of messages) {
        if (message.id <= member.last_read_id) at = message.id;
        else break;
      }
      // Don't mark people on their own messages.
      if (at && messages.find((m) => m.id === at)?.sender_id !== member.user.id) {
        readersAt.set(at, [...(readersAt.get(at) ?? []), member.user]);
      }
    }
  }
  const newest = messages.at(-1);
  const otherRead = conversation.kind === "direct" ? others[0]?.last_read_id : undefined;

  let previous: MessageView | undefined;
  messages.forEach((message, index) => {
    if (!previous || !sameDay(previous.created_at, message.created_at)) {
      rows.push({ kind: "day", key: `day-${message.id}`, label: dayLabel(message.created_at) });
    }
    const sender = memberById(conversation, message.sender_id);
    if (message.kind === "system") {
      rows.push({ kind: "system", key: message.id, message, sender });
      previous = message;
      return;
    }
    const next = messages[index + 1];
    const joins = (a: MessageView | undefined, b: MessageView | undefined) =>
      Boolean(
        a &&
          b &&
          a.kind === "text" &&
          b.kind === "text" &&
          a.sender_id === b.sender_id &&
          b.created_at - a.created_at < CLUSTER_GAP_MS &&
          sameDay(a.created_at, b.created_at),
      );
    const mine = message.sender_id === meId;
    const isNewestMine = mine && message === newest && pending.length === 0;
    rows.push({
      kind: "message",
      key: message.id,
      message,
      sender,
      mine,
      first: !joins(previous, message),
      last: !joins(message, next),
      readers: readersAt.get(message.id) ?? [],
      status:
        isNewestMine && conversation.kind === "direct"
          ? otherRead && otherRead >= message.id
            ? "seen"
            : "sent"
          : undefined,
    });
    previous = message;
  });

  pending.forEach((p, index) => {
    const after = index === 0 ? previous : undefined;
    rows.push({
      kind: "pending",
      key: `pending-${p.clientId}`,
      pending: p,
      first: index === 0 && !(after && after.sender_id === meId && after.kind === "text"),
    });
  });

  const typingUsers = typingUserIds
    .filter((id) => id !== meId)
    .map((id) => memberById(conversation, id))
    .filter((user): user is AuthorView => Boolean(user));
  if (typingUsers.length > 0) rows.push({ kind: "typing", key: "typing", users: typingUsers });
  return rows;
}
