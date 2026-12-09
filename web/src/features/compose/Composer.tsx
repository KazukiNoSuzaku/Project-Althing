import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { AtSign, Globe, ImagePlus, Plus, RotateCw, UserCheck, X, type LucideIcon } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { api, type PostView, type ReplyPolicyView } from "../../api/client";
import { LinkCard } from "../../components/post/LinkCard";
import { QuoteCard } from "../../components/post/QuoteCard";
import { Avatar } from "../../components/ui/Avatar";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import { Spinner } from "../../components/ui/Spinner";
import { charCount } from "../../components/ui/TextField";
import { useToast } from "../../components/ui/Toaster";
import { extractFirstLink } from "../../lib/links";
import { useDebouncedValue } from "../../lib/useDebouncedValue";
import { useMe } from "../auth/session";
import { AltTextDialog } from "./AltTextDialog";
import { draftKey, loadDraft, saveDraft, type Draft } from "./drafts";
import { newClientId, useOutbox } from "./OutboxProvider";
import { MAX_IMAGES, useImageDrafts, type DraftImage } from "./useImageDrafts";
import { useMentionAutocomplete } from "./useMentionAutocomplete";

export const MAX_CHARS = 300;
const MAX_POSTS = 25;
const ACCEPT = "image/jpeg,image/png,image/webp,image/gif";

interface Snapshot {
  text: string;
  images: DraftImage[];
}

/** What a segment starts with when a saved draft is restored. */
type Seed = Draft["segments"][number];

const EMPTY: Snapshot = { text: "", images: [] };

let nextSegment = 1;
const newSegment = () => `seg-${nextSegment++}`;

const REPLY_POLICIES: { id: ReplyPolicyView; label: string; short: string; icon: LucideIcon }[] = [
  { id: "everyone", label: "Everyone", short: "Everyone can reply", icon: Globe },
  { id: "following", label: "Accounts you follow", short: "Accounts you follow can reply", icon: UserCheck },
  { id: "mentioned", label: "Only accounts you mention", short: "Only mentioned accounts can reply", icon: AtSign },
];

export interface ComposerProps {
  /** The post being replied to. */
  replyTo?: PostView | null;
  /** The post being quoted (embedded below the first post). */
  quote?: PostView | null;
  /** `page`: inline on a page (no thread builder until you start typing). `dialog`: inside the compose dialog. */
  variant?: "page" | "dialog";
  placeholder?: string;
  autoFocus?: boolean;
  /** Called once the post is handed to the outbox (it sends after the undo window). */
  onPosted?: () => void;
  /** Reports whether there's anything that would be lost on close. */
  onDirtyChange?: (dirty: boolean) => void;
}

/**
 * Writes a post, a reply, or a thread. Each segment of a thread is its own
 * post (300 characters, up to 4 images); they're published together, in
 * order, in one request. What's written is saved as a draft as you type,
 * and "Post" hands it to the outbox, which allows a few seconds to undo
 * and holds it while offline.
 */
export function Composer({ replyTo, quote, variant = "page", placeholder, autoFocus, onPosted, onDirtyChange }: ComposerProps) {
  const me = useMe();
  const toast = useToast();
  const outbox = useOutbox();
  const key = draftKey({ replyTo, quote, inline: variant === "page" });

  // Restore a saved draft once, when the composer opens.
  const [restored] = useState(() => {
    const draft = loadDraft(me.profile.id, key);
    const keys = (draft?.segments ?? [null]).map(() => newSegment());
    return { draft, keys, seeds: new Map(keys.map((k, i) => [k, draft?.segments[i]])) };
  });
  const [segments, setSegments] = useState<string[]>(restored.keys);
  const [snapshots, setSnapshots] = useState<Record<string, Snapshot>>({});
  const [replyPolicy, setReplyPolicy] = useState<ReplyPolicyView>(restored.draft?.replyPolicy ?? "everyone");
  const [active, setActive] = useState(0);
  const [focused, setFocused] = useState(false);
  const focusRequest = useRef<string | null>(null);

  const drafts = segments.map((k) => snapshots[k] ?? EMPTY);
  const dirty = drafts.some((d) => d.text.trim() !== "" || d.images.length > 0);
  const uploading = drafts.some((d) => d.images.some((i) => i.status === "uploading"));
  const failed = drafts.some((d) => d.images.some((i) => i.status === "failed"));
  const invalid = drafts.some((d) => {
    const length = charCount(d.text.trim());
    return length > MAX_CHARS || (length === 0 && d.images.length === 0);
  });

  useEffect(() => onDirtyChange?.(dirty), [dirty, onDirtyChange]);

  const report = useCallback((segment: string, snapshot: Snapshot) => {
    setSnapshots((current) => ({ ...current, [segment]: snapshot }));
  }, []);

  const toDraft = (): Draft => ({
    segments: drafts.map((d) => ({
      text: d.text,
      images: d.images.flatMap((i) =>
        i.media && i.status === "ready" ? [{ media: i.media, alt: i.alt, uploadedAt: i.uploadedAt ?? Date.now() }] : [],
      ),
    })),
    replyPolicy,
  });

  // Save as you type (small, synchronous, and nothing is lost on close).
  const ready = segments.every((k) => snapshots[k]);
  useEffect(() => {
    if (ready) saveDraft(me.profile.id, key, toDraft());
    // toDraft reads exactly these.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [snapshots, segments, replyPolicy, ready, key, me.profile.id]);

  const canPost = dirty && !invalid && !uploading && !failed;

  function submit() {
    if (!canPost) return;
    const draft = toDraft();
    outbox.send({
      request: {
        reply_to: replyTo?.id ?? null,
        quote_of: quote?.id ?? null,
        reply_policy: replyTo ? "everyone" : replyPolicy,
        client_id: newClientId(),
        posts: draft.segments.map((d) => ({
          body: d.text,
          media: d.images.map((i) => ({ id: i.media.id, alt: i.alt })),
        })),
      },
      draft,
      replyTo: replyTo ?? null,
      quote: quote ?? null,
    });
    // Forget the saved draft now: in the dialog, onPosted unmounts this
    // composer before an autosave of the cleared state could run. Undo and
    // a refused post give the words back.
    saveDraft(me.profile.id, key, null);
    // Remount every segment: clears text and images.
    setSegments([newSegment()]);
    setSnapshots({});
    setActive(0);
    setReplyPolicy("everyone");
    onPosted?.();
  }

  function addSegment() {
    if (segments.length >= MAX_POSTS) return;
    const segment = newSegment();
    focusRequest.current = segment;
    setSegments((current) => [...current.slice(0, active + 1), segment, ...current.slice(active + 1)]);
    setActive(active + 1);
  }

  function removeSegment(index: number) {
    const segment = segments[index];
    setSegments((current) => current.filter((_, i) => i !== index));
    setSnapshots((current) => {
      const next = { ...current };
      if (segment) delete next[segment];
      return next;
    });
    setActive(Math.max(0, index - 1));
    focusRequest.current = segments[Math.max(0, index - 1)] ?? null;
  }

  const thread = segments.length > 1;
  const activeDraft = drafts[active] ?? EMPTY;
  const showToolbar = variant === "dialog" || focused || dirty;
  const remaining = MAX_CHARS - charCount(activeDraft.text.trim());
  const canAddSegment = activeDraft.text.trim() !== "" || activeDraft.images.length > 0;

  return (
    <div
      className={clsx(variant === "page" ? "border-b border-line" : "flex min-h-0 flex-1 flex-col")}
      onFocus={() => setFocused(true)}
      onKeyDown={(e: KeyboardEvent) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          submit();
        }
      }}
    >
      {replyTo && variant === "dialog" && <ReplyContext post={replyTo} />}

      <div className={clsx("px-4 pt-4 sm:px-6", variant === "dialog" && "flex-1")}>
        {segments.map((segment, index) => (
          <Segment
            key={segment}
            segmentKey={segment}
            seed={restored.seeds.get(segment)}
            index={index}
            last={index === segments.length - 1}
            thread={thread}
            active={index === active}
            placeholder={
              index > 0
                ? "Add another post"
                : (placeholder ?? (replyTo ? "Post your reply" : quote ? "Add a comment" : "What's happening?"))
            }
            autoFocus={(autoFocus && index === 0) || focusRequest.current === segment}
            onActivate={() => setActive(index)}
            onChange={report}
            onRemove={index > 0 ? () => removeSegment(index) : undefined}
            onReject={(message) => toast(message, "error")}
            me={me.profile}
            quoting={index === 0 && Boolean(quote)}
            footer={index === 0 && quote ? <QuoteCard post={quote} interactive={false} className="mb-2" /> : undefined}
          />
        ))}
      </div>

      {showToolbar && (
        <div
          className={clsx(
            "flex items-center gap-1 px-3 pt-1 pb-3 pl-[68px] sm:pl-[76px]",
            // In the dialog the tools stay in reach: pinned to the bottom of
            // the screen on a phone, and above any suggestions list.
            variant === "dialog" &&
              "sticky bottom-0 z-40 mt-auto bg-bg pb-[calc(0.75rem+env(safe-area-inset-bottom))] max-sm:border-t max-sm:border-line max-sm:pt-3 max-sm:pl-3",
          )}
        >
          <ImagePicker segmentKey={segments[active] ?? ""} disabled={activeDraft.images.length >= MAX_IMAGES} />
          <button
            type="button"
            onClick={addSegment}
            disabled={!canAddSegment || segments.length >= MAX_POSTS}
            title="Add another post to make a thread"
            aria-label="Add another post"
            className="icon-btn text-accent-ink disabled:text-faint"
          >
            <Plus className="size-5" strokeWidth={1.9} />
          </button>
          {!replyTo && <ReplyPolicyPicker value={replyPolicy} onChange={setReplyPolicy} />}

          <div className="ml-auto flex items-center gap-4">
            {activeDraft.text.trim() !== "" && (
              <span
                aria-live="polite"
                aria-label={`${remaining} characters left`}
                className={clsx(
                  "font-mono text-[13px] tnum",
                  remaining < 0 ? "text-danger" : remaining <= 20 ? "text-accent-ink" : "text-faint",
                )}
              >
                {remaining}
              </span>
            )}
            <Button size="sm" onClick={submit} disabled={!canPost}>
              {replyTo ? "Reply" : thread ? "Post all" : "Post"}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

/** Who can reply to the conversation this post starts. */
function ReplyPolicyPicker({ value, onChange }: { value: ReplyPolicyView; onChange: (value: ReplyPolicyView) => void }) {
  const current = REPLY_POLICIES.find((p) => p.id === value) ?? REPLY_POLICIES[0]!;
  const Icon = current.icon;
  return (
    <Menu
      // Starts with the visible text ("Everyone can reply"), for voice control.
      label={`${current.short}: change who can reply`}
      align="start"
      side="top"
      triggerClassName="flex h-9 items-center gap-1.5 rounded-sm px-2 text-[13px] font-medium text-accent-ink hover:bg-accent-soft"
      trigger={
        <>
          <Icon className="size-4" strokeWidth={2} />
          <span className="hidden sm:inline">{current.short}</span>
        </>
      }
      items={REPLY_POLICIES.map((policy) => ({
        label: policy.label,
        checked: policy.id === value,
        icon: policy.icon,
        onSelect: () => onChange(policy.id),
      }))}
    />
  );
}

/** The parent post, compact, above a reply being written in the dialog. */
function ReplyContext({ post }: { post: PostView }) {
  return (
    <div className="flex gap-3 px-4 pt-4 sm:px-6">
      <div className="flex flex-col items-center">
        <Avatar user={post.author} className="size-10" />
        <span aria-hidden className="mt-1 w-0.5 flex-1 bg-line-strong" />
      </div>
      <div className="min-w-0 pb-4">
        <p className="truncate text-[15px]">
          <span className="font-semibold">{post.author.display_name}</span>{" "}
          <span className="text-muted">@{post.author.username}</span>
        </p>
        <p className="mt-0.5 line-clamp-4 whitespace-pre-wrap break-words text-[15px]">{post.body || "Photo"}</p>
        <p className="mt-2 text-[13px] text-muted">
          Replying to <span className="text-accent-ink">@{post.author.username}</span>
        </p>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- one post of the draft

/** The file input lives outside the segment, so the toolbar can target the active one. */
const pickers = new Map<string, (files: File[]) => void>();

function ImagePicker({ segmentKey, disabled }: { segmentKey: string; disabled: boolean }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <button
        type="button"
        onClick={() => input.current?.click()}
        disabled={disabled}
        aria-label="Add images"
        title="Add images"
        className="icon-btn text-accent-ink disabled:text-faint"
      >
        <ImagePlus className="size-5" strokeWidth={1.8} />
      </button>
      <input
        ref={input}
        type="file"
        accept={ACCEPT}
        multiple
        hidden
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          e.target.value = "";
          pickers.get(segmentKey)?.(files);
        }}
      />
    </>
  );
}

interface SegmentProps {
  segmentKey: string;
  /** Text and images from a restored draft. */
  seed?: Seed;
  index: number;
  last: boolean;
  thread: boolean;
  active: boolean;
  placeholder: string;
  autoFocus: boolean;
  /** Quotes a post (shown in `footer`), so no link card. */
  quoting: boolean;
  me: { username: string; display_name: string; avatar_url: string | null };
  onActivate: () => void;
  onChange: (key: string, snapshot: Snapshot) => void;
  onRemove?: () => void;
  onReject: (message: string) => void;
  /** Shown under the text and images (the quoted post). */
  footer?: ReactNode;
}

function Segment({
  segmentKey,
  seed,
  index,
  last,
  thread,
  active,
  placeholder,
  autoFocus,
  quoting,
  me,
  onActivate,
  onChange,
  onRemove,
  onReject,
  footer,
}: SegmentProps) {
  const [text, setText] = useState(seed?.text ?? "");
  const { images, add, remove, retry, setAlt } = useImageDrafts(onReject, seed?.images);
  const [editingAlt, setEditingAlt] = useState<DraftImage | null>(null);
  const [dragging, setDragging] = useState(false);
  const textarea = useRef<HTMLTextAreaElement>(null);
  const autocomplete = useMentionAutocomplete({ text, setText, textarea });

  useEffect(() => onChange(segmentKey, { text, images }), [segmentKey, text, images, onChange]);

  useEffect(() => {
    pickers.set(segmentKey, add);
    return () => {
      pickers.delete(segmentKey);
    };
  }, [segmentKey, add]);

  useEffect(() => {
    if (autoFocus) textarea.current?.focus();
  }, [autoFocus]);

  // Grow with the text instead of scrolling inside a box.
  useLayoutEffect(() => {
    const element = textarea.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${element.scrollHeight}px`;
  }, [text]);

  const over = charCount(text.trim()) > MAX_CHARS;

  // A card for the first link, as the post will show it (not with images or a quote).
  const link = useDebouncedValue(extractFirstLink(text), 600);
  const wantsCard = Boolean(link) && images.length === 0 && !quoting;
  const card = useQuery({
    queryKey: ["link-preview", link],
    queryFn: () => api.linkPreview(link!),
    enabled: wantsCard,
    staleTime: Infinity,
    retry: false,
  });

  function onPaste(event: ClipboardEvent) {
    const files = [...event.clipboardData.files].filter((f) => f.type.startsWith("image/"));
    if (files.length > 0) {
      event.preventDefault();
      add(files);
    }
  }

  function onDrop(event: DragEvent) {
    event.preventDefault();
    setDragging(false);
    add([...event.dataTransfer.files]);
  }

  return (
    <div
      className={clsx("relative flex gap-3", !active && thread && "opacity-60 transition-opacity hover:opacity-100")}
      onDragOver={(e) => {
        if ([...e.dataTransfer.types].includes("Files")) {
          e.preventDefault();
          setDragging(true);
        }
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={onDrop}
    >
      <div className="flex flex-col items-center">
        <Avatar user={me} className="size-10" />
        {thread && !last && <span aria-hidden className="mt-1 w-0.5 flex-1 bg-line-strong" />}
      </div>

      <div className={clsx("min-w-0 flex-1", !last && "pb-4")}>
        <div className="flex items-start gap-2">
          <div className="relative min-w-0 flex-1">
            <textarea
              ref={textarea}
              value={text}
              rows={1}
              onFocus={onActivate}
              onChange={(e) => {
                setText(e.target.value);
                autocomplete.syncCaret();
              }}
              onPaste={onPaste}
              placeholder={placeholder}
              aria-label={index === 0 ? "Post text" : `Post ${index + 1} text`}
              aria-invalid={over || undefined}
              {...autocomplete.inputProps}
              className={clsx(
                "block min-h-10 w-full resize-none bg-transparent py-2 text-[18px] leading-[1.45] outline-none placeholder:text-faint focus-visible:outline-none",
                over && "text-danger",
              )}
            />
            {autocomplete.popover}
          </div>
          {onRemove && (
            <button type="button" onClick={onRemove} aria-label="Remove this post" className="icon-btn mt-0.5 size-8 shrink-0 text-muted">
              <X className="size-4" strokeWidth={1.9} />
            </button>
          )}
        </div>

        {images.length > 0 && (
          <ul className={clsx("mt-2 mb-2 grid gap-2", images.length === 1 ? "grid-cols-1" : "grid-cols-2")}>
            {images.map((image) => (
              <li key={image.key} className="relative overflow-hidden rounded-md border border-line bg-surface">
                <img
                  src={image.preview}
                  alt={image.alt}
                  className={clsx("w-full object-cover", images.length === 1 ? "max-h-80" : "aspect-square")}
                />
                {image.status === "uploading" && (
                  <span className="absolute inset-0 grid place-items-center bg-[#141413]/35">
                    <Spinner className="size-5 text-white" />
                  </span>
                )}
                {image.status === "failed" && (
                  <button
                    type="button"
                    onClick={() => retry(image.key)}
                    className="absolute inset-0 flex flex-col items-center justify-center gap-1 bg-[#141413]/70 px-4 text-center text-[13px] font-medium text-white"
                  >
                    <RotateCw className="size-4" strokeWidth={2} />
                    {image.error} Tap to retry.
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => remove(image.key)}
                  aria-label="Remove image"
                  className="absolute top-2 right-2 grid size-8 place-items-center rounded-sm bg-[#141413]/75 text-white hover:bg-[#141413]"
                >
                  <X className="size-4" strokeWidth={2} />
                </button>
                {image.status !== "failed" && (
                  <button
                    type="button"
                    onClick={() => setEditingAlt(image)}
                    className={clsx(
                      "absolute bottom-2 left-2 rounded-sm px-2 py-1 font-mono text-[11px] font-medium",
                      image.alt ? "bg-accent text-accent-fg" : "bg-[#141413]/75 text-white hover:bg-[#141413]",
                    )}
                  >
                    {image.alt ? "ALT ✓" : "+ ALT"}
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}

        {wantsCard && card.data && <LinkCard preview={card.data} interactive={false} className="mt-1 mb-2" />}
        {footer}
        {dragging && (
          <div aria-hidden className="pointer-events-none absolute inset-0 rounded-md border-2 border-dashed border-accent bg-accent-soft" />
        )}
      </div>

      {editingAlt && (
        <AltTextDialog
          preview={editingAlt.preview}
          initial={editingAlt.alt}
          onSave={(alt) => {
            setAlt(editingAlt.key, alt);
            setEditingAlt(null);
          }}
          onClose={() => setEditingAlt(null)}
        />
      )}
    </div>
  );
}
