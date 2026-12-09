import clsx from "clsx";
import { Bookmark, Flag, Hash, Heart, Link2, MessageCircle, PenLine, Repeat2, Share, Sparkles, Trash2, VolumeX } from "lucide-react";
import { useState, type MouseEvent, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";

import { postPath, type FeedReason, type PostView, type RepostedBy } from "../../api/client";
import { useMe } from "../../features/auth/session";
import { useCompose } from "../../features/compose/ComposeProvider";
import { useReaction } from "../../features/posts/engagement";
import { ReportDialog } from "../../features/safety/ReportDialog";
import { useMute } from "../../features/safety/queries";
import { copyPostLink, useDeletePost } from "../../features/posts/queries";
import { compactNumber, fullTimestamp, shortAge } from "../../lib/time";
import { Avatar } from "../ui/Avatar";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { Menu, type MenuItem } from "../ui/Menu";
import { useToast } from "../ui/Toaster";
import { LinkCard } from "./LinkCard";
import { MediaGrid } from "./MediaGrid";
import { QuoteCard, QuoteUnavailable } from "./QuoteCard";
import { RichText } from "./RichText";

interface PostCardProps {
  post: PostView;
  /** Shown above the post when it's in a feed because someone reposted it. */
  repostedBy?: RepostedBy | null;
  /** In For You: why a post from outside your network is shown. */
  reason?: FeedReason | null;
  /** Draw the thread line into this post from the one above. */
  connectTop?: boolean;
  /** Draw the thread line down to the next post (and drop the divider). */
  connectBottom?: boolean;
  /** Hide "Replying to @…" (when the parent is shown right above). */
  hideReplyContext?: boolean;
}

/** A post in a list. The whole card opens the post; links and buttons inside it work on their own. */
export function PostCard({ post, repostedBy, reason, connectTop, connectBottom, hideReplyContext }: PostCardProps) {
  const navigate = useNavigate();
  const react = useReaction();

  if (post.deleted) return <Tombstone connectTop={connectTop} connectBottom={connectBottom} />;

  function open(event: MouseEvent) {
    if ((event.target as HTMLElement).closest("a, button, dialog, [role=link], [role=menu]")) return;
    if (window.getSelection()?.toString()) return; // they were selecting text
    openPost(event.currentTarget as HTMLElement);
  }

  /** Opens the post page; the card morphs into the focal post where supported. */
  function openPost(card: HTMLElement) {
    if ("startViewTransition" in document) {
      // Names must be unique: take it from the post page's current focal post.
      document.querySelectorAll<HTMLElement>("[data-post]").forEach((el) => (el.style.viewTransitionName = ""));
      card.style.viewTransitionName = "focal-post";
    }
    navigate(postPath(post), { viewTransition: true });
  }

  return (
    <article
      onClick={open}
      data-post={post.id}
      tabIndex={-1}
      aria-label={`Post by ${post.author.display_name}`}
      onKeyDown={(event) => {
        if (event.key === "Enter" && event.target === event.currentTarget) openPost(event.currentTarget);
      }}
      className={clsx(
        "relative cursor-pointer px-4 pt-3 transition-colors duration-150 outline-none hover:bg-surface/60 focus-visible:bg-surface/60 focus-visible:shadow-[inset_2px_0_0_var(--accent)] sm:px-6",
        !connectBottom && "border-b border-line",
      )}
    >
      {repostedBy && (
        <Link
          to={`/${repostedBy.username}`}
          className="mb-1 ml-[26px] flex w-fit items-center gap-2 text-[13px] font-medium text-muted hover:underline underline-offset-4"
        >
          <Repeat2 className="size-4" strokeWidth={2} />
          {repostedBy.display_name} reposted
        </Link>
      )}
      {!repostedBy && reason && <ReasonLine reason={reason} />}
      <div className="flex gap-3">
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
              <Link to={`/${post.reply_to_username}`} className="link">
                @{post.reply_to_username}
              </Link>
            </p>
          )}
          {post.body && <RichText text={post.body} className="mt-0.5 text-[15.5px] leading-[1.5] whitespace-pre-wrap break-words" />}
          {post.media.length > 0 && (
            <MediaGrid
              media={post.media}
              className="mt-3"
              onDoubleTap={() => !post.viewer.liked && react.mutate({ post, reaction: "like", on: true })}
            />
          )}
          <LinkPreview post={post} className="mt-3" />
          <Quote post={post} className="mt-3" />
          <PostActions post={post} />
        </div>
      </div>
    </article>
  );
}

const reasonLineClass =
  "mb-1 ml-[26px] flex w-fit items-center gap-2 text-[13px] font-medium text-muted hover:underline underline-offset-4";

/** Why For You shows a post from outside your network. */
function ReasonLine({ reason }: { reason: FeedReason }) {
  if (reason.kind === "liked_by" && reason.username) {
    return (
      <Link to={`/${reason.username}`} className={reasonLineClass}>
        <Heart className="size-4" strokeWidth={2} />
        Liked by @{reason.username}
      </Link>
    );
  }
  if (reason.kind === "topic" && reason.tag) {
    return (
      <Link to={`/explore?q=${encodeURIComponent(`#${reason.tag}`)}`} className={reasonLineClass}>
        <Hash className="size-4" strokeWidth={2} />
        Popular in #{reason.tag}
      </Link>
    );
  }
  return (
    <p className={clsx(reasonLineClass, "hover:no-underline")}>
      <Sparkles className="size-4" strokeWidth={2} />
      Popular on Althing
    </p>
  );
}

/** The first link's card, unless the post has its own images or a quote. */
export function LinkPreview({ post, className }: { post: PostView; className?: string }) {
  if (!post.link_preview || post.media.length > 0 || post.quote_of_id) return null;
  return <LinkCard preview={post.link_preview} className={className} />;
}

/** The quoted post, or a notice when it's gone. */
export function Quote({ post, className }: { post: PostView; className?: string }) {
  if (post.quote) return <QuoteCard post={post.quote} className={className} />;
  if (post.quote_of_id) return <QuoteUnavailable className={className} />;
  return null;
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

/**
 * Reply · Repost (or quote) · Like · Bookmark · Share. Every toggle updates
 * at once and settles when the server answers.
 */
export function PostActions({ post, large }: { post: PostView; large?: boolean }) {
  const compose = useCompose();
  const react = useReaction();
  const toast = useToast();
  const [popKey, setPopKey] = useState(0);
  const icon = large ? "size-[21px]" : "size-[18px]";
  const { liked, reposted, bookmarked } = post.viewer;

  const toggle = (reaction: "like" | "repost" | "bookmark", on: boolean) => react.mutate({ post, reaction, on });

  async function share() {
    const url = new URL(postPath(post), window.location.origin).toString();
    if (navigator.share) {
      try {
        await navigator.share({ title: `${post.author.display_name} on Althing`, text: post.body.slice(0, 120), url });
        return;
      } catch (error) {
        if (error instanceof DOMException && error.name === "AbortError") return; // closed the sheet
      }
    }
    toast((await copyPostLink(postPath(post))) ? "Link copied" : "Couldn't copy the link");
  }

  const shareItems: MenuItem[] = [
    { label: "Copy link", icon: Link2, onSelect: async () => toast((await copyPostLink(postPath(post))) ? "Link copied" : "Couldn't copy the link") },
  ];
  if (typeof navigator !== "undefined" && "share" in navigator) {
    shareItems.push({ label: "Share via…", icon: Share, onSelect: share });
  }

  return (
    <div className={clsx("-ml-2 flex max-w-[460px] items-center justify-between text-muted", large ? "py-1.5" : "mt-1")}>
      <Action
        label={post.can_reply ? "Reply" : "Replies limited"}
        title={post.can_reply ? undefined : replyLimitText(post)}
        count={large ? 0 : post.reply_count}
        disabled={!post.can_reply}
        action="reply"
        onClick={() => compose({ replyTo: post })}
        tone="accent"
      >
        <MessageCircle className={icon} strokeWidth={1.8} />
      </Action>

      <Menu
        label={withCount(reposted ? "Undo repost or quote" : "Repost or quote", large ? 0 : post.repost_count)}
        align="start"
        triggerClassName={clsx(
          "group flex h-9 items-center gap-1 pr-2 text-[13px] hover:text-repost",
          reposted && "text-repost",
        )}
        trigger={
          <>
            <span className="grid size-9 place-items-center rounded-sm group-hover:bg-repost/10">
              <Repeat2 className={icon} strokeWidth={reposted ? 2.3 : 1.8} />
            </span>
            {!large && post.repost_count > 0 && <span className="font-mono tnum">{compactNumber(post.repost_count)}</span>}
          </>
        }
        items={[
          reposted
            ? { label: "Undo repost", icon: Repeat2, onSelect: () => toggle("repost", false) }
            : { label: "Repost", icon: Repeat2, onSelect: () => toggle("repost", true) },
          { label: "Quote", icon: PenLine, onSelect: () => compose({ quote: post }) },
        ]}
      />

      <Action
        label={liked ? "Unlike" : "Like"}
        pressed={liked}
        count={large ? 0 : post.like_count}
        action="like"
        onClick={() => {
          if (!liked) setPopKey((k) => k + 1);
          toggle("like", !liked);
        }}
        tone="like"
      >
        <Heart key={popKey} className={clsx(icon, liked && "like-pop fill-current")} strokeWidth={liked ? 2 : 1.8} />
      </Action>

      <Action
        label={bookmarked ? "Remove bookmark" : "Bookmark"}
        pressed={bookmarked}
        action="bookmark"
        onClick={() => toggle("bookmark", !bookmarked)}
        tone="accent"
      >
        <Bookmark className={clsx(icon, bookmarked && "fill-current")} strokeWidth={bookmarked ? 2 : 1.8} />
      </Action>

      <Menu
        label="Share"
        align="end"
        triggerClassName="group grid size-9 place-items-center rounded-sm hover:bg-accent-soft hover:text-accent-ink"
        trigger={<Share className={icon} strokeWidth={1.8} />}
        items={shareItems}
      />
    </div>
  );
}

/** Why the viewer can't reply. */
export function replyLimitText(post: PostView): string {
  return post.reply_policy === "following"
    ? `Only people @${post.author.username} follows can reply.`
    : `Only people @${post.author.username} mentioned can reply.`;
}

/** "Like, 1.2K": the name includes the count shown, as spoken input expects. */
function withCount(label: string, count: number): string {
  return count > 0 ? `${label}, ${compactNumber(count)}` : label;
}

function Action({
  label,
  title,
  count = 0,
  pressed,
  disabled,
  action,
  tone,
  onClick,
  children,
}: {
  label: string;
  title?: string;
  count?: number;
  pressed?: boolean;
  disabled?: boolean;
  /** For keyboard shortcuts (l, r, b on the focused post). */
  action?: string;
  tone: "accent" | "like";
  onClick: () => void;
  children: ReactNode;
}) {
  const color = tone === "like" ? "text-like" : "text-accent-ink";
  return (
    <button
      type="button"
      aria-label={withCount(label, count)}
      aria-pressed={pressed}
      title={title}
      disabled={disabled}
      data-action={action}
      onClick={onClick}
      className={clsx(
        "group flex h-9 items-center gap-1 pr-2 text-[13px] transition-colors duration-150 disabled:cursor-not-allowed disabled:text-faint",
        !disabled && (tone === "like" ? "hover:text-like" : "hover:text-accent-ink"),
        pressed && color,
      )}
    >
      <span className="grid size-9 place-items-center rounded-sm group-enabled:group-hover:bg-accent-soft">{children}</span>
      {count > 0 && <span className="font-mono tnum">{compactNumber(count)}</span>}
    </button>
  );
}

export function PostMenu({ post, className, onDeleted }: { post: PostView; className?: string; onDeleted?: () => void }) {
  const me = useMe();
  const toast = useToast();
  const [confirming, setConfirming] = useState(false);
  const [reporting, setReporting] = useState(false);
  const mute = useMute(post.author.username);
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
  } else {
    items.push(
      { label: `Mute @${post.author.username}`, icon: VolumeX, onSelect: () => mute.mutate(true) },
      { label: "Report post", icon: Flag, danger: true, onSelect: () => setReporting(true) },
    );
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
      {reporting && (
        <ReportDialog
          target={{ kind: "post", id: post.id, username: post.author.username }}
          onClose={() => setReporting(false)}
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
