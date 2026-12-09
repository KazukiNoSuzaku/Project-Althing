import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useEffect, useRef } from "react";
import { Link, useNavigate, useParams } from "react-router";

import { ApiError, api, type PostView } from "../api/client";
import { PageHeader } from "../components/layout/PageHeader";
import { MediaGrid } from "../components/post/MediaGrid";
import { LinkPreview, PostActions, PostCard, PostMenu, Quote, replyLimitText } from "../components/post/PostCard";
import { FeedSkeleton } from "../components/post/PostFeed";
import { RichText } from "../components/post/RichText";
import { Avatar } from "../components/ui/Avatar";
import { EmptyState } from "../components/ui/EmptyState";
import { Composer } from "../features/compose/Composer";
import { postKeys } from "../features/posts/queries";
import { compactNumber, fullTimestamp, postTimestamp } from "../lib/time";

/**
 * One post with its conversation: what it replies to above (joined by a
 * line), the post itself large, the rest of the author's thread, a reply
 * box, then replies.
 */
export function PostPage() {
  const { postId = "" } = useParams();
  const navigate = useNavigate();
  const thread = useQuery({
    queryKey: postKeys.thread(postId),
    queryFn: () => api.thread(postId),
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 2,
  });

  const header = (
    <PageHeader
      title="Post"
      leading={
        <button
          type="button"
          onClick={() => (window.history.length > 1 ? navigate(-1) : navigate("/"))}
          className="icon-btn -ml-2"
          aria-label="Back"
        >
          <ArrowLeft className="size-5" strokeWidth={1.8} />
        </button>
      }
    />
  );

  if (thread.isPending) return (<>{header}<FeedSkeleton count={3} /></>);
  if (thread.isError) {
    const missing = thread.error instanceof ApiError && thread.error.status === 404;
    return (
      <>
        {header}
        <EmptyState
          title={missing ? "This post doesn't exist" : "Couldn't load this post"}
          description={missing ? "It may have been deleted, or you may not be able to see it." : "Check your connection and try again."}
          action={
            <Link to="/" className="btn btn-secondary btn-sm">
              Go home
            </Link>
          }
        />
      </>
    );
  }

  const { ancestors, post, continuation, replies } = thread.data;
  return (
    <>
      {header}
      {ancestors.map((ancestor, index) => (
        <PostCard key={ancestor.id} post={ancestor} connectTop={index > 0} connectBottom hideReplyContext={index > 0} />
      ))}
      <FocalPost post={post} connectTop={ancestors.length > 0} hasContinuation={continuation.length > 0} />
      {continuation.map((item, index) => (
        <PostCard key={item.id} post={item} connectTop={index > 0} connectBottom={index < continuation.length - 1} hideReplyContext />
      ))}
      {!post.deleted &&
        (post.can_reply ? (
          <Composer replyTo={post} placeholder="Post your reply" />
        ) : (
          <p className="border-b border-line px-4 py-4 text-[14px] text-muted sm:px-6">{replyLimitText(post)}</p>
        ))}
      {replies.map((reply) => (
        <PostCard key={reply.id} post={reply} hideReplyContext={reply.reply_to_id === post.id} />
      ))}
      {replies.length === 0 && !post.deleted && (
        <p className="px-6 py-10 text-[15px] text-muted">No replies yet.</p>
      )}
    </>
  );
}

function FocalPost({ post, connectTop, hasContinuation }: { post: PostView; connectTop: boolean; hasContinuation: boolean }) {
  const navigate = useNavigate();
  const ref = useRef<HTMLElement>(null);

  // Land on the post itself, with its context above, not at the top of the conversation.
  useEffect(() => {
    if (connectTop) ref.current?.scrollIntoView({ block: "start" });
  }, [post.id, connectTop]);

  if (post.deleted) return <PostCard post={post} connectTop={connectTop} connectBottom={hasContinuation} />;

  return (
    <article
      ref={ref}
      data-post={post.id}
      tabIndex={-1}
      className="scroll-mt-14 border-b border-line px-4 pt-3 outline-none focus-visible:shadow-[inset_2px_0_0_var(--accent)] sm:px-6"
      style={{ viewTransitionName: "focal-post" }}
      aria-label={`Post by ${post.author.display_name}`}
    >
      <div className="relative flex items-center gap-3">
        {connectTop && <span aria-hidden className="absolute -top-3 left-[19px] h-2 w-0.5 bg-line-strong" />}
        <Link to={`/${post.author.username}`} aria-label={`${post.author.display_name}'s profile`}>
          <Avatar user={post.author} className="size-10" />
        </Link>
        <Link to={`/${post.author.username}`} className="min-w-0 leading-tight">
          <span className="block truncate text-[15px] font-semibold hover:underline underline-offset-4">{post.author.display_name}</span>
          <span className="block truncate text-[14px] text-muted">@{post.author.username}</span>
        </Link>
        <PostMenu post={post} className="-mr-2 ml-auto" onDeleted={() => navigate(-1)} />
      </div>

      {post.reply_to_username && !connectTop && (
        <p className="mt-3 text-[14px] text-muted">
          Replying to{" "}
          <Link to={`/${post.reply_to_username}`} className="link">
            @{post.reply_to_username}
          </Link>
        </p>
      )}
      {post.body && <RichText text={post.body} className="mt-3 text-[19px] leading-[1.45] tracking-[-0.005em] whitespace-pre-wrap break-words" />}
      {post.media.length > 0 && <MediaGrid media={post.media} className="mt-3" />}
      <LinkPreview post={post} className="mt-3" />
      <Quote post={post} className="mt-3" />

      {/* Timestamp, counts and actions sit between even hairlines, with or without counts. */}
      <p className="mt-4 pb-3 text-[14px] text-muted">
        <time dateTime={new Date(post.created_at).toISOString()} title={fullTimestamp(post.created_at)}>
          {postTimestamp(post.created_at)}
        </time>
      </p>
      <PostStats post={post} />
      <div className="border-t border-line">
        <PostActions post={post} large />
      </div>
    </article>
  );
}

/** "12 Replies  3 Reposts  1 Quote  48 Likes", only the ones that aren't zero. */
function PostStats({ post }: { post: PostView }) {
  const stats = [
    [post.reply_count, "Reply", "Replies"],
    [post.repost_count, "Repost", "Reposts"],
    [post.quote_count, "Quote", "Quotes"],
    [post.like_count, "Like", "Likes"],
  ] as const;
  const shown = stats.filter(([count]) => count > 0);
  if (shown.length === 0) return null;
  return (
    <p className="flex flex-wrap gap-x-5 gap-y-1 border-t border-line py-3 text-[14px] text-muted">
      {shown.map(([count, one, many]) => (
        <span key={one}>
          <span className="font-mono font-semibold text-fg tnum">{compactNumber(count)}</span> {count === 1 ? one : many}
        </span>
      ))}
    </p>
  );
}
