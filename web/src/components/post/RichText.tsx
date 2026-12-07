import { Fragment, type ReactNode } from "react";
import { Link } from "react-router";

/**
 * Post text with links, @mentions and #hashtags made clickable. Everything
 * else is rendered as plain text (never as HTML). Hashtags follow the
 * server's rules: not right after a letter, '#' or '&', and not all digits
 * ("#1" isn't a tag).
 */
const TOKEN = /(https?:\/\/[^\s<]+)|(?<![\w@.])@([A-Za-z0-9_]{3,20})(?![\w@])|(?<![\w#&])#(?!\p{N}+(?![\p{L}\p{N}_]))([\p{L}\p{N}_]{1,64})/gu;
/** Punctuation that ends a sentence is rarely part of the URL. */
const TRAILING = /[.,!?;:'")\]]+$/;

export function RichText({ text, className }: { text: string; className?: string }) {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(TOKEN)) {
    const [whole, url, mention, tag] = match;
    let start = match.index;
    let token = whole;
    let after = "";
    if (url) {
      after = url.match(TRAILING)?.[0] ?? "";
      token = url.slice(0, url.length - after.length);
    }
    if (start > last) parts.push(text.slice(last, start));
    if (url) {
      const label = token.replace(/^https?:\/\/(www\.)?/, "");
      parts.push(
        <a
          key={start}
          href={token}
          target="_blank"
          rel="noopener noreferrer ugc"
          onClick={(e) => e.stopPropagation()}
          className="text-accent-ink underline-offset-4 hover:underline"
        >
          {label.length > 40 ? `${label.slice(0, 39)}…` : label}
        </a>,
      );
    } else if (mention) {
      parts.push(
        <Link key={start} to={`/${mention}`} onClick={(e) => e.stopPropagation()} className="text-accent-ink hover:underline underline-offset-4">
          @{mention}
        </Link>,
      );
    } else if (tag) {
      parts.push(
        <Link
          key={start}
          to={`/explore?q=${encodeURIComponent(`#${tag}`)}`}
          onClick={(e) => e.stopPropagation()}
          className="text-accent-ink hover:underline underline-offset-4"
        >
          #{tag}
        </Link>,
      );
    }
    if (after) parts.push(<Fragment key={`${start}-after`}>{after}</Fragment>);
    start += whole.length;
    last = start;
  }
  if (last < text.length) parts.push(text.slice(last));

  return <div className={className ?? "whitespace-pre-wrap break-words"}>{parts}</div>;
}
