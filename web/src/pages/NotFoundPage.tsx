import { Link } from "react-router";

import { PageHeader } from "../components/layout/PageHeader";
import { EmptyState } from "../components/ui/EmptyState";

export function NotFoundPage() {
  return (
    <>
      <PageHeader title="Not found" />
      <EmptyState
        title="This page doesn't exist"
        description="The link may be broken, or the page may have been removed."
        action={
          <Link to="/" className="btn btn-primary">
            Go to Home
          </Link>
        }
      />
    </>
  );
}
