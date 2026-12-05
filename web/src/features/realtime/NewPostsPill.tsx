import { useQueryClient, type InfiniteData, type QueryKey } from "@tanstack/react-query";
import { ArrowUp } from "lucide-react";

import type { PostPage } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { useRealtime } from "./RealtimeProvider";

/**
 * Floats under the header when people you follow have posted since the feed
 * loaded. Clicking it scrolls to the top and shows them. The feed never
 * changes under the reader's eyes on its own.
 */
export function NewPostsPill({ feedKey }: { feedKey: QueryKey }) {
  const { newPosts, clearNewPosts } = useRealtime();
  const queryClient = useQueryClient();
  if (newPosts.length === 0) return null;

  // Up to three different faces, most recent first.
  const authors = [...new Map(newPosts.map((post) => [post.author.id, post.author])).values()].slice(0, 3);
  const label = `${newPosts.length} new ${newPosts.length === 1 ? "post" : "posts"}`;

  const show = () => {
    clearNewPosts();
    window.scrollTo({ top: 0, behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
    // Keep only the first page, then refetch it: fresh at the top, no skeleton.
    queryClient.setQueryData<InfiniteData<PostPage>>(feedKey, (data) =>
      data ? { pages: data.pages.slice(0, 1), pageParams: data.pageParams.slice(0, 1) } : data,
    );
    void queryClient.invalidateQueries({ queryKey: feedKey });
  };

  return (
    <div className="pointer-events-none sticky top-[116px] z-10 flex h-0 justify-center">
      <button
        type="button"
        onClick={show}
        aria-label={`Show ${label}`}
        className="enter pointer-events-auto flex h-10 items-center gap-2.5 rounded-md bg-fg pr-4 pl-2 text-[14px] font-semibold text-bg shadow-[0_6px_24px_-8px_rgb(0_0_0/0.35)] transition-transform duration-150 hover:-translate-y-px"
      >
        <ArrowUp className="size-4" strokeWidth={2.4} />
        <span className="flex -space-x-1.5">
          {authors.map((author) => (
            <Avatar key={author.id} user={author} className="size-6 rounded-sm ring-2 ring-fg" />
          ))}
        </span>
        {label}
      </button>
    </div>
  );
}
