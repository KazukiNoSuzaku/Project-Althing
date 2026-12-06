import clsx from "clsx";
import { useState } from "react";
import { useMatch, useParams } from "react-router";

import { Button } from "../components/ui/Button";
import { ChatView } from "../features/messages/ChatView";
import { ConversationList } from "../features/messages/ConversationList";
import { NewMessageDialog } from "../features/messages/NewMessageDialog";

/**
 * The inbox beside the open conversation on wide screens; one or the other
 * on phones and tablets.
 */
export function MessagesPage() {
  const { conversationId } = useParams();
  const requests = Boolean(useMatch("/messages/requests"));
  const open = requests ? undefined : conversationId;

  return (
    <div
      className={clsx(
        "flex",
        // The phone tab bar stays visible over the inbox, but not in a chat.
        open ? "h-dvh" : "h-[calc(100dvh-3.5rem-env(safe-area-inset-bottom))] sm:h-dvh",
      )}
    >
      <section
        aria-label={requests ? "Message requests" : "Conversations"}
        className={clsx(
          "min-w-0 flex-col border-line lg:flex lg:w-[340px] lg:shrink-0 lg:border-r",
          open ? "hidden" : "flex w-full",
        )}
      >
        <ConversationList folder={requests ? "requests" : "inbox"} activeId={open} />
      </section>
      <section aria-label="Conversation" className={clsx("min-w-0 flex-1 flex-col", open ? "flex" : "hidden lg:flex")}>
        {open ? <ChatView key={open} id={open} /> : <NothingOpen />}
      </section>
    </div>
  );
}

function NothingOpen() {
  const [composing, setComposing] = useState(false);
  return (
    <div className="px-10 pt-24">
      <h2 className="text-[28px] leading-[1.1] font-semibold tracking-[-0.03em]">Pick a conversation</h2>
      <p className="mt-3 max-w-[40ch] text-muted">
        Choose one from the list, or start a new one with someone you follow, or with a few people at once.
      </p>
      <Button className="mt-7" onClick={() => setComposing(true)}>
        New message
      </Button>
      {composing && <NewMessageDialog onClose={() => setComposing(false)} />}
    </div>
  );
}
