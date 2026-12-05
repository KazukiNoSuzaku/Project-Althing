import { SearchX } from "lucide-react";
import { Link } from "react-router";

import { PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

export function NotFoundPage() {
  return (
    <>
      <PageHeader title="Not found" />
      <EmptyState
        icon={SearchX}
        title="This page doesn't exist"
        description="The link may be broken, or the page may have been removed."
        action={
          <Link to="/" className="rounded-pill bg-accent px-6 py-3 font-bold text-accent-fg transition hover:bg-accent-hover">
            Back to home
          </Link>
        }
      />
    </>
  );
}
