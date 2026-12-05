import { api } from "../api/client";
import { PageHeader } from "../components/layout/PageHeader";
import { PostFeed } from "../components/post/PostFeed";
import { EmptyState } from "../components/ui/EmptyState";
import { postKeys } from "../features/posts/queries";

/** Saved posts. Only you can see them. */
export function BookmarksPage() {
  return (
    <>
      <PageHeader title="Bookmarks" trailing={<span className="text-[13px] text-muted">Only you can see these</span>} />
      <PostFeed
        queryKey={postKeys.bookmarks}
        fetchPage={api.bookmarks}
        empty={
          <EmptyState
            title="Save posts for later"
            description="Bookmark a post and it's kept here, most recently saved first. Nobody else can see your bookmarks."
          />
        }
      />
    </>
  );
}
