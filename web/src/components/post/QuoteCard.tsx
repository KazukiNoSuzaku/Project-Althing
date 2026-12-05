import clsx from "clsx";
import { useNavigate } from "react-router";

import { postPath, type PostView } from "../../api/client";
import { fullTimestamp, shortAge } from "../../lib/time";
import { Avatar } from "../ui/Avatar";
import { MediaGrid } from "./MediaGrid";

/** A post embedded inside another (a quote). Opens the quoted post on click. */
export function QuoteCard({ post, className, interactive = true }: { post: PostView; className?: string; interactive?: boolean }) {
  const navigate = useNavigate();
  return (
    <div
      role={interactive ? "link" : undefined}
      tabIndex={interactive ? 0 : undefined}
      onClick={(e) => {
        if (!interactive || (e.target as HTMLElement).closest("button, a")) return;
        e.stopPropagation();
        navigate(postPath(post));
      }}
      onKeyDown={(e) => interactive && e.key === "Enter" && navigate(postPath(post))}
      className={clsx(
        "block overflow-hidden rounded-md border border-line text-left",
        interactive && "cursor-pointer transition-colors duration-150 hover:bg-surface/70",
        className,
      )}
    >
      <div className="px-3 pt-2.5 pb-3">
        <div className="flex items-center gap-1.5 text-[14px]">
          <Avatar user={post.author} className="size-5" />
          <span className="truncate font-semibold">{post.author.display_name}</span>
          <span className="truncate text-muted">@{post.author.username}</span>
          <span aria-hidden className="text-faint">
            ·
          </span>
          <time className="shrink-0 text-muted" title={fullTimestamp(post.created_at)}>
            {shortAge(post.created_at)}
          </time>
        </div>
        {post.body && <p className="mt-1 line-clamp-6 text-[15px] leading-[1.45] whitespace-pre-wrap break-words">{post.body}</p>}
      </div>
      {post.media.length > 0 && <MediaGrid media={post.media} className="rounded-none border-0 border-t" />}
    </div>
  );
}

/** Shown when the quoted post was deleted or can't be seen. */
export function QuoteUnavailable({ className }: { className?: string }) {
  return (
    <p className={clsx("rounded-md border border-line bg-surface px-3 py-2.5 text-[14px] text-muted", className)}>
      This post is unavailable.
    </p>
  );
}
