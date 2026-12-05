import clsx from "clsx";
import { Link2, MessageCircle, Trash2 } from "lucide-react";
import { useState, type MouseEvent } from "react";
import { Link, useNavigate } from "react-router";

import { postPath, type PostView } from "../../api/client";
import { useMe } from "../../features/auth/session";
import { useCompose } from "../../features/compose/ComposeProvider";
import { copyPostLink, useDeletePost } from "../../features/posts/queries";
import { compactNumber, fullTimestamp, shortAge } from "../../lib/time";
import { Avatar } from "../ui/Avatar";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { Menu, type MenuItem } from "../ui/Menu";
import { useToast } from "../ui/Toaster";
import { MediaGrid } from "./MediaGrid";
import { RichText } from "./RichText";

interface PostCardProps {
  post: PostView;
  /** Draw the thread line into this post from the one above. */
  connectTop?: boolean;
  /** Draw the thread line down to the next post (and drop the divider). */
  connectBottom?: boolean;
  /** Hide "Replying to @…" (when the parent is shown right above). */
  hideReplyContext?: boolean;
}

/** A post in a list. The whole card opens the post; links and buttons inside it work on their own. */
export function PostCard({ post, connectTop, connectBottom, hideReplyContext }: PostCardProps) {
  const navigate = useNavigate();

  if (post.deleted) return <Tombstone connectTop={connectTop} connectBottom={connectBottom} />;

  function open(event: MouseEvent) {
    if ((event.target as HTMLElement).closest("a, button, dialog")) return;
    if (window.getSelection()?.toString()) return; // they were selecting text
    navigate(postPath(post));
  }

  return (
    <article
      onClick={open}
      className={clsx(
        "relative flex cursor-pointer gap-3 px-4 pt-3 transition-colors duration-150 hover:bg-surface/60 sm:px-6",
        !connectBottom && "border-b border-line",
      )}
    >
      <div className="relative flex flex-col items-center">
        {connectTop && <span aria-hidden className="absolute -top-3 h-2 w-0.5 bg-line-strong" />}
        <Link to={`/${post.author.username}`} aria-label={`${post.author.display_name}'s profile`}>
          <Avatar user={post.author} className="size-10" />
        </Link>
        {connectBottom && <span aria-hidden className="mt-1 w-0.5 flex-1 bg-line-strong" />}
      </div>

      <div className="min-w-0 flex-1 pb-1">
        <PostHeader post={post} />
        {post.reply_to_username && !hideReplyContext && (
          <p className="text-[14px] text-muted">
            Replying to{" "}
            <Link to={`/${post.reply_to_username}`} className="text-accent-ink hover:underline underline-offset-4">
              @{post.reply_to_username}
            </Link>
          </p>
        )}
        {post.body && <RichText text={post.body} className="mt-0.5 text-[15.5px] leading-[1.5] whitespace-pre-wrap break-words" />}
        {post.media.length > 0 && <MediaGrid media={post.media} className="mt-3" />}
        <PostActions post={post} />
      </div>
    </article>
  );
}

function PostHeader({ post }: { post: PostView }) {
  return (
    <header className="flex items-center gap-1.5 text-[15px]">
      <Link to={`/${post.author.username}`} className="flex min-w-0 items-baseline gap-1.5">
        <span className="truncate font-semibold hover:underline underline-offset-4">{post.author.display_name}</span>
        <span className="truncate text-muted">@{post.author.username}</span>
      </Link>
      <span aria-hidden className="text-faint">
        ·
      </span>
      <Link to={postPath(post)} className="shrink-0 text-muted hover:underline underline-offset-4">
        <time dateTime={new Date(post.created_at).toISOString()} title={fullTimestamp(post.created_at)}>
          {shortAge(post.created_at)}
        </time>
      </Link>
      <PostMenu post={post} className="-my-2 -mr-2 ml-auto" />
    </header>
  );
}

/** Reply and share. Likes and reposts arrive in Phase 3. */
export function PostActions({ post, large }: { post: PostView; large?: boolean }) {
  const compose = useCompose();
  const toast = useToast();
  const size = large ? "size-[20px]" : "size-[18px]";
  return (
    <div className={clsx("-ml-2 flex items-center gap-6 text-muted", large ? "py-1" : "mt-1")}>
      <button
        type="button"
        onClick={() => compose({ replyTo: post })}
        aria-label={`Reply${post.reply_count ? `, ${post.reply_count} replies` : ""}`}
        className="group flex h-9 items-center gap-1.5 pr-2 text-[13px] hover:text-accent-ink"
      >
        <span className="grid size-9 place-items-center rounded-sm group-hover:bg-accent-soft">
          <MessageCircle className={size} strokeWidth={1.8} />
        </span>
        {post.reply_count > 0 && !large && <span className="font-mono tnum">{compactNumber(post.reply_count)}</span>}
      </button>
      <button
        type="button"
        onClick={async () =>
          toast((await copyPostLink(postPath(post))) ? "Link copied" : "Couldn't copy the link", "info")
        }
        aria-label="Copy link to post"
        className="group grid size-9 place-items-center rounded-sm hover:bg-accent-soft hover:text-accent-ink"
      >
        <Link2 className={size} strokeWidth={1.8} />
      </button>
    </div>
  );
}

export function PostMenu({ post, className, onDeleted }: { post: PostView; className?: string; onDeleted?: () => void }) {
  const me = useMe();
  const toast = useToast();
  const [confirming, setConfirming] = useState(false);
  const remove = useDeletePost(me.profile.username, () => {
    setConfirming(false);
    onDeleted?.();
  });

  const items: MenuItem[] = [
    {
      label: "Copy link",
      icon: Link2,
      onSelect: async () => toast((await copyPostLink(postPath(post))) ? "Link copied" : "Couldn't copy the link"),
    },
  ];
  if (post.author.id === me.profile.id) {
    items.push({ label: "Delete post", icon: Trash2, danger: true, onSelect: () => setConfirming(true) });
  }

  return (
    <>
      <Menu label="More options" items={items} className={className} />
      {confirming && (
        <ConfirmDialog
          title="Delete post?"
          description="It will be removed from your profile and from feeds. Replies to it stay up."
          confirmLabel="Delete"
          danger
          busy={remove.isPending}
          onConfirm={() => remove.mutate(post.id)}
          onCancel={() => setConfirming(false)}
        />
      )}
    </>
  );
}

function Tombstone({ connectTop, connectBottom }: { connectTop?: boolean; connectBottom?: boolean }) {
  return (
    <div className={clsx("relative flex gap-3 px-4 pt-3 sm:px-6", !connectBottom && "border-b border-line pb-3")}>
      <div className="relative flex w-10 flex-col items-center">
        {connectTop && <span aria-hidden className="absolute -top-3 h-2 w-0.5 bg-line-strong" />}
        <span className="size-10 rounded-md border border-dashed border-line-strong" />
        {connectBottom && <span aria-hidden className="mt-1 min-h-3 w-0.5 flex-1 bg-line-strong" />}
      </div>
      <p className="flex-1 self-start rounded-md border border-line bg-surface px-4 py-2.5 text-[15px] text-muted">
        This post was deleted.
      </p>
    </div>
  );
}
