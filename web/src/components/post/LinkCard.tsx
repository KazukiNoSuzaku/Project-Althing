import clsx from "clsx";

import type { LinkPreviewView } from "../../api/client";

/**
 * A preview card for the first link in a post. The image is our own copy
 * (fetched and re-encoded by the server), so opening a feed never contacts
 * the linked site. Wide images sit on top; small or square ones beside the
 * text.
 */
export function LinkCard({
  preview,
  className,
  interactive = true,
}: {
  preview: LinkPreviewView;
  className?: string;
  /** In the composer the card is a preview, not a link. */
  interactive?: boolean;
}) {
  const wide = preview.image_url && preview.image_width && preview.image_height && preview.image_width / preview.image_height >= 1.5;
  const body = (
    <>
      {preview.image_url && (
        <img
          src={preview.image_url}
          alt=""
          loading="lazy"
          decoding="async"
          width={preview.image_width ?? undefined}
          height={preview.image_height ?? undefined}
          className={clsx(
            "bg-surface object-cover",
            wide ? "aspect-[1.91/1] w-full border-b border-line" : "size-[104px] shrink-0 border-r border-line",
          )}
        />
      )}
      <span className="flex min-w-0 flex-col justify-center gap-0.5 px-3.5 py-3">
        <span className="truncate font-mono text-[12px] text-muted">{preview.site_name ?? preview.domain}</span>
        {preview.title && <span className="line-clamp-2 text-[15px] leading-snug font-medium">{preview.title}</span>}
        {preview.description && <span className="line-clamp-2 text-[14px] leading-snug text-muted">{preview.description}</span>}
      </span>
    </>
  );
  const frame = clsx(
    "flex overflow-hidden rounded-md border border-line transition-colors duration-150",
    wide ? "flex-col" : "flex-row",
    interactive && "hover:bg-surface/70",
    className,
  );
  if (!interactive) return <div className={frame}>{body}</div>;
  return (
    <a
      href={preview.url}
      target="_blank"
      rel="noopener noreferrer nofollow ugc"
      className={frame}
      aria-label={`${preview.title ?? preview.domain}, link to ${preview.domain}`}
    >
      {body}
    </a>
  );
}
