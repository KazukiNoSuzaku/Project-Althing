/** Longest link that gets a preview (the server's `MAX_LINK_CHARS`). */
const MAX_LINK_CHARS = 2048;

/**
 * The first `http(s)://` link in `text`, the way the server picks the link
 * to preview (`extract_first_link` in the domain crate): up to whitespace
 * or `<`, without sentence punctuation stuck to its end.
 */
export function extractFirstLink(text: string): string | null {
  const match = /https?:\/\/[^\s<]*/i.exec(text);
  if (!match) return null;
  const link = match[0].replace(/[.,!?;:'")\]>]+$/, "");
  if (link.endsWith("://") || link.length > MAX_LINK_CHARS) return null;
  return link;
}
