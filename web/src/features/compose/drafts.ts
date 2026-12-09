import type { MediaView, ReplyPolicyView } from "../../api/client";

/** An image already uploaded for a draft. */
export interface DraftMedia {
  media: MediaView;
  alt: string;
  /** When it was uploaded (ms): the server deletes uploads no post uses after a day. */
  uploadedAt: number;
}

/** What the composer keeps between visits: text, uploaded images, reply setting. */
export interface Draft {
  segments: { text: string; images: DraftMedia[] }[];
  replyPolicy: ReplyPolicyView;
}

/**
 * How long a draft keeps its images. The server removes unused uploads
 * after 24 hours; stopping short of that means a restored draft never
 * points at an image that's gone (which would fail every time it's sent).
 */
export const DRAFT_MEDIA_TTL_MS = 20 * 60 * 60 * 1000;

/**
 * Which draft a composer edits: one for new posts, and one per post being
 * replied to or quoted. The compose dialog and a composer inline on a page
 * can be open at once, so each keeps its own (`inline`), or they'd
 * overwrite each other and the same words could be posted twice.
 */
export function draftKey(options: {
  replyTo?: { id: string } | null;
  quote?: { id: string } | null;
  inline?: boolean;
}): string {
  const base = options.replyTo ? `reply:${options.replyTo.id}` : options.quote ? `quote:${options.quote.id}` : "new";
  return options.inline ? `inline:${base}` : base;
}

const storageKey = (userId: string, key: string) => `althing:draft:${userId}:${key}`;

export function loadDraft(userId: string, key: string): Draft | null {
  try {
    const raw = localStorage.getItem(storageKey(userId, key));
    if (!raw) return null;
    const draft = JSON.parse(raw) as Draft;
    if (!Array.isArray(draft.segments) || draft.segments.length === 0) return null;
    // Leave out images the server may already have deleted; the words stay.
    const fresh = (image: DraftMedia) => typeof image.uploadedAt === "number" && Date.now() - image.uploadedAt < DRAFT_MEDIA_TTL_MS;
    const segments = draft.segments.map((s) => ({ ...s, images: (s.images ?? []).filter(fresh) }));
    const kept = segments.filter((s) => s.text.trim() !== "" || s.images.length > 0);
    return kept.length > 0 ? { ...draft, segments: kept } : null;
  } catch {
    return null;
  }
}

/** Saves `draft`, or forgets the key when there's nothing worth keeping. */
export function saveDraft(userId: string, key: string, draft: Draft | null) {
  try {
    const empty = !draft || draft.segments.every((s) => s.text.trim() === "" && s.images.length === 0);
    if (empty) localStorage.removeItem(storageKey(userId, key));
    else localStorage.setItem(storageKey(userId, key), JSON.stringify(draft));
  } catch {
    // Storage full or disabled: drafts are a convenience.
  }
}

/**
 * Puts a post that came back (undone, or refused by the server) into the
 * compose dialog's draft. If the dialog already holds other words, both
 * are kept: the returned posts first, as a thread the writer can trim.
 */
export function returnDraft(
  userId: string,
  draft: Draft,
  target: { replyTo?: { id: string } | null; quote?: { id: string } | null },
) {
  const key = draftKey(target);
  const existing = loadDraft(userId, key);
  const alreadyThere = existing && draft.segments.every((s) => existing.segments.some((e) => e.text === s.text));
  if (alreadyThere) return;
  const segments = existing ? [...draft.segments, ...existing.segments].slice(0, 25) : draft.segments;
  saveDraft(userId, key, { ...draft, segments });
}
