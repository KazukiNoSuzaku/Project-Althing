import { Mail } from "lucide-react";

import { PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

export function MessagesPage() {
  return (
    <>
      <PageHeader title="Messages" />
      <EmptyState
        icon={Mail}
        title="Welcome to your inbox"
        description="Private conversations with typing indicators and read receipts will live here."
        action={
          <button type="button" className="rounded-pill bg-accent px-6 py-3 font-bold text-accent-fg transition hover:bg-accent-hover active:scale-95">
            Write a message
          </button>
        }
      />
    </>
  );
}
