import { useParams } from "react-router";

import { PageHeader } from "../components/layout/PageHeader";
import { FeedSkeleton, Skeleton } from "../components/ui/Skeleton";

export function ProfilePage() {
  const { username = "" } = useParams();

  return (
    <>
      <PageHeader title={`@${username}`} />
      <div className="aspect-[3/1] w-full bg-surface" />
      <div className="px-4">
        <div className="-mt-12 flex items-end justify-between">
          <div className="size-24 rounded-full border-4 border-bg bg-skeleton" />
          <Skeleton className="mb-2 h-9 w-28 rounded-pill" />
        </div>
        <div className="mt-3 space-y-2 pb-4">
          <Skeleton className="h-5 w-40" />
          <Skeleton className="h-3.5 w-24" />
          <Skeleton className="mt-3 h-3.5 w-full" />
          <Skeleton className="h-3.5 w-2/3" />
        </div>
      </div>
      <FeedSkeleton count={3} />
    </>
  );
}
