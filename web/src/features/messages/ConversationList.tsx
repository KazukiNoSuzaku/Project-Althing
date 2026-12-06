import { useInfiniteQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { ArrowLeft, ChevronRight, MailPlus } from "lucide-react";
import { useState } from "react";
import { Link, NavLink } from "react-router";

import { api, type ConversationFolder, type ConversationView } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { Button } from "../../components/ui/Button";
import { Skeleton } from "../../components/ui/Skeleton";
import { Spinner } from "../../components/ui/Spinner";
import { useLoadMore } from "../../lib/useLoadMore";
import { shortAge } from "../../lib/time";
import { useMe } from "../auth/session";
import { NewMessageDialog } from "./NewMessageDialog";
import {
  conversationName,
  messageKeys,
  otherMembers,
  previewText,
  useInboxCounts,
  useTypingUsers,
} from "./queries";

/** The inbox (or the requests list): conversations, most recently active first. */
export function ConversationList({ folder, activeId }: { folder: ConversationFolder; activeId?: string }) {
  const [composing, setComposing] = useState(false);
  const counts = useInboxCounts();
  const query = useInfiniteQuery({
    queryKey: messageKeys.list(folder),
    queryFn: ({ pageParam }) => api.conversations(folder, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
  });
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  const sentinel = useLoadMore({ hasMore: hasNextPage, loading: isFetchingNextPage, loadMore: fetchNextPage });
  const items = query.data?.pages.flatMap((page) => page.items) ?? [];
  const requests = folder === "requests";

  return (
    <>
      <div className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-4 sm:px-5">
        {requests && (
          <Link to="/messages" aria-label="Back to messages" className="icon-btn -ml-2 size-9">
            <ArrowLeft className="size-5" strokeWidth={1.9} />
          </Link>
        )}
        <h1 className="min-w-0 flex-1 truncate text-[19px] font-semibold tracking-[-0.025em]">
          {requests ? "Message requests" : "Messages"}
        </h1>
        {!requests && (
          <button
            type="button"
            aria-label="New message"
            title="New message"
            onClick={() => setComposing(true)}
            className="icon-btn -mr-2 size-9"
          >
            <MailPlus className="size-[20px]" strokeWidth={1.8} />
          </button>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        {requests ? (
          <p className="border-b border-line px-4 py-3 text-[14px] text-muted sm:px-5">
            From people you don't follow. They won't see that you've read their messages until you accept.
          </p>
        ) : (
          counts.requests > 0 && (
            <Link
              to="/messages/requests"
              className="flex h-14 items-center gap-3 border-b border-line px-4 transition-colors duration-150 hover:bg-surface/60 sm:px-5"
            >
              <span className="flex-1 text-[15px] font-semibold">Message requests</span>
              <span className="grid h-[19px] min-w-[19px] place-items-center rounded-sm bg-surface px-1.5 font-mono text-[11px] font-semibold tnum">
                {counts.requests > 99 ? "99+" : counts.requests}
              </span>
              <ChevronRight className="size-4 text-muted" />
            </Link>
          )
        )}

        {query.isPending ? (
          <ListSkeleton />
        ) : query.isError ? (
          <div className="px-5 py-8">
            <p className="text-muted">Couldn't load your messages.</p>
            <Button variant="secondary" size="sm" className="mt-4" onClick={() => void query.refetch()}>
              Try again
            </Button>
          </div>
        ) : items.length === 0 ? (
          <div className="px-5 pt-10 pb-12">
            <h2 className="text-[24px] leading-[1.1] font-semibold tracking-[-0.03em]">
              {requests ? "No requests" : "No messages yet"}
            </h2>
            <p className="mt-3 max-w-[36ch] text-[15px] text-muted">
              {requests
                ? "Messages from people you don't follow wait here until you accept them."
                : "Private conversations, one-to-one or in groups. Only the people in them can read them."}
            </p>
            {!requests && (
              <Button className="mt-6" onClick={() => setComposing(true)}>
                New message
              </Button>
            )}
          </div>
        ) : (
          <ul>
            {items.map((conversation) => (
              <li key={conversation.id}>
                <ConversationRow conversation={conversation} active={conversation.id === activeId} />
              </li>
            ))}
          </ul>
        )}
        <div ref={sentinel} className="grid h-14 place-items-center">
          {isFetchingNextPage && <Spinner className="size-5 text-muted" />}
        </div>
      </div>

      {composing && <NewMessageDialog onClose={() => setComposing(false)} />}
    </>
  );
}

function ConversationRow({ conversation, active }: { conversation: ConversationView; active: boolean }) {
  const me = useMe();
  const typingUsers = useTypingUsers(conversation.id).filter((id) => id !== me.profile.id);
  const unread = conversation.unread_count > 0 && conversation.status === "accepted";
  const name = conversationName(conversation, me.profile.id);
  const [other] = otherMembers(conversation, me.profile.id);
  const last = conversation.last_message;

  return (
    <NavLink
      to={`/messages/${conversation.id}`}
      className={clsx(
        "relative flex items-center gap-3 px-4 py-3 transition-colors duration-150 sm:px-5",
        active ? "bg-surface" : "hover:bg-surface/60",
      )}
    >
      {active && <span aria-hidden className="absolute top-0 bottom-0 left-0 w-0.5 bg-accent" />}
      <ConversationAvatar conversation={conversation} />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-1.5">
          <span className={clsx("truncate text-[15px]", unread ? "font-semibold" : "font-medium")}>{name}</span>
          {conversation.kind === "direct" && other && (
            <span className="min-w-0 truncate text-[14px] text-muted">@{other.user.username}</span>
          )}
          {last && (
            <time className="ml-auto shrink-0 pl-1 text-[13px] text-muted tnum" dateTime={new Date(last.created_at).toISOString()}>
              {shortAge(last.created_at)}
            </time>
          )}
        </div>
        <p
          className={clsx(
            "mt-0.5 truncate text-[14px]",
            typingUsers.length > 0 ? "text-accent-ink" : unread ? "font-semibold text-fg" : "text-muted",
          )}
        >
          {typingUsers.length > 0 ? "typing…" : previewText(conversation, me.profile.id)}
        </p>
      </div>
      {unread && (
        <span className="grid h-[19px] min-w-[19px] place-items-center rounded-sm bg-accent px-1 font-mono text-[11px] font-semibold text-accent-fg tnum">
          <span className="sr-only">, </span>
          {conversation.unread_count > 99 ? "99+" : conversation.unread_count}
          <span className="sr-only"> unread</span>
        </span>
      )}
    </NavLink>
  );
}

/** The other person (with a dot when they're online), or two faces for a group. */
export function ConversationAvatar({ conversation, size = "md" }: { conversation: ConversationView; size?: "sm" | "md" }) {
  const me = useMe();
  const others = otherMembers(conversation, me.profile.id);
  const box = size === "md" ? "size-12" : "size-10";
  if (conversation.kind === "direct" || others.length < 2) {
    const other = others[0];
    return (
      <span className={clsx("relative shrink-0", box)}>
        {other ? <Avatar user={other.user} className="size-full" /> : <Avatar user={me.profile} className="size-full" />}
        {other?.online && (
          <span className="absolute -right-0.5 -bottom-0.5 size-3 rounded-full bg-online ring-2 ring-bg">
            <span className="sr-only">Online</span>
          </span>
        )}
      </span>
    );
  }
  return (
    <span aria-hidden className={clsx("relative shrink-0", box)}>
      <Avatar user={others[0]!.user} className="absolute top-0 left-0 size-[68%]" />
      <Avatar user={others[1]!.user} className="absolute right-0 bottom-0 size-[68%] ring-2 ring-bg" />
    </span>
  );
}

function ListSkeleton() {
  return (
    <div aria-hidden>
      {Array.from({ length: 6 }, (_, i) => (
        <div key={i} className="flex items-center gap-3 px-4 py-3 sm:px-5">
          <Skeleton className="size-12 rounded-md" />
          <div className="flex-1">
            <Skeleton className="h-3.5 w-1/2" />
            <Skeleton className="mt-2 h-3 w-3/4" />
          </div>
        </div>
      ))}
    </div>
  );
}
