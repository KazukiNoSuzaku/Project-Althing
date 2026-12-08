import type { MediaView, ReplyPolicyView } from "../../api/client";

/** What the composer keeps between visits: text, uploaded images, reply setting. */
export interface Draft {
  segments: { text: string; images: { media: MediaView; alt: string }[] }[];
  replyPolicy: ReplyPolicyView;
}

/**
 * Which draft a composer edits: one for new posts, and one per post being
 * replied to or quoted.
 */
export function draftKey(options: { replyTo?: { id: string } | null; quote?: { id: string } | null }): string {
  if (options.replyTo) return `reply:${options.replyTo.id}`;
  if (options.quote) return `quote:${options.quote.id}`;
  return "new";
}

const storageKey = (userId: string, key: string) => `althing:draft:${userId}:${key}`;

export function loadDraft(userId: string, key: string): Draft | null {
  try {
    const raw = localStorage.getItem(storageKey(userId, key));
    if (!raw) return null;
    const draft = JSON.parse(raw) as Draft;
    return Array.isArray(draft.segments) && draft.segments.length > 0 ? draft : null;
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
