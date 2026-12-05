import clsx from "clsx";
import { useState } from "react";

import type { MediaView } from "../../api/client";
import { Blurhash } from "./Blurhash";
import { Lightbox } from "./Lightbox";

/**
 * 1 image: its own shape (between 4:5 portrait and 2:1 landscape).
 * 2: side by side. 3: one tall on the left, two stacked right. 4: a 2×2 grid.
 * Each tile paints its blurhash first and fades the photo in over it.
 */
export function MediaGrid({ media, className }: { media: MediaView[]; className?: string }) {
  const [open, setOpen] = useState<number | null>(null);
  if (media.length === 0) return null;

  const single = media.length === 1 ? media[0] : undefined;
  const ratio = single ? Math.min(2, Math.max(0.8, single.width / Math.max(1, single.height))) : 16 / 9;

  return (
    <>
      <div
        className={clsx(
          "grid gap-0.5 overflow-hidden rounded-md border border-line",
          media.length > 1 && "grid-cols-2",
          media.length > 2 && "grid-rows-2",
          className,
        )}
        style={{ aspectRatio: String(ratio), maxHeight: single ? "min(560px, 70vh)" : undefined }}
      >
        {media.map((item, index) => (
          <button
            key={item.id}
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              setOpen(index);
            }}
            aria-label={item.alt ? `Image: ${item.alt}` : `Image ${index + 1} of ${media.length}`}
            className={clsx("relative block min-h-0 overflow-hidden bg-surface", media.length === 3 && index === 0 && "row-span-2")}
          >
            <Tile item={item} />
            {item.alt && (
              <span className="absolute bottom-2 left-2 rounded-sm bg-[#141413]/75 px-1.5 py-0.5 font-mono text-[11px] font-medium text-white">
                ALT
              </span>
            )}
          </button>
        ))}
      </div>
      {open !== null && <Lightbox media={media} start={open} onClose={() => setOpen(null)} />}
    </>
  );
}

function Tile({ item }: { item: MediaView }) {
  const [loaded, setLoaded] = useState(false);
  return (
    <>
      <Blurhash hash={item.blurhash} className="absolute inset-0 size-full" />
      <img
        src={item.feed_url}
        alt={item.alt}
        width={item.width}
        height={item.height}
        loading="lazy"
        decoding="async"
        draggable={false}
        onLoad={() => setLoaded(true)}
        className={clsx(
          "absolute inset-0 size-full object-cover transition-opacity duration-300",
          loaded ? "opacity-100" : "opacity-0",
        )}
      />
    </>
  );
}
