import { PageHeader } from "../components/layout/PageHeader";
import { Button } from "../components/ui/Button";
import { EmptyState } from "../components/ui/EmptyState";

export function MessagesPage() {
  return (
    <>
      <PageHeader title="Messages" />
      <EmptyState
        title="No messages yet"
        description="Private conversations, one-to-one or in groups. Only the people in a conversation can read it."
        action={<Button>New message</Button>}
      />
    </>
  );
}
