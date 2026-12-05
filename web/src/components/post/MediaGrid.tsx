import clsx from "clsx";
import { Heart } from "lucide-react";
import { useRef, useState } from "react";

import type { MediaView } from "../../api/client";
import { Blurhash } from "./Blurhash";
import { Lightbox } from "./Lightbox";

/**
 * 1 image: its own shape (between 4:5 portrait and 2:1 landscape).
 * 2: side by side. 3: one tall on the left, two stacked right. 4: a 2×2 grid.
 * Each tile paints its blurhash first and fades the photo in over it.
 */
/** How long to wait for a second tap before treating a tap as "open". */
const DOUBLE_TAP_MS = 260;

export function MediaGrid({
  media,
  className,
  onDoubleTap,
}: {
  media: MediaView[];
  className?: string;
  /** Double-tap (or double-click) an image to like the post. */
  onDoubleTap?: () => void;
}) {
  const [open, setOpen] = useState<number | null>(null);
  const [burst, setBurst] = useState(0);
  const pending = useRef<number | null>(null);
  if (media.length === 0) return null;

  function tap(index: number) {
    if (!onDoubleTap) return setOpen(index);
    if (pending.current !== null) {
      window.clearTimeout(pending.current);
      pending.current = null;
      onDoubleTap();
      setBurst((n) => n + 1); // restart the animation even on repeated double taps
      return;
    }
    pending.current = window.setTimeout(() => {
      pending.current = null;
      setOpen(index);
    }, DOUBLE_TAP_MS);
  }

  const single = media.length === 1 ? media[0] : undefined;
  const ratio = single ? Math.min(2, Math.max(0.8, single.width / Math.max(1, single.height))) : 16 / 9;

  return (
    <>
      <div
        className={clsx(
          "relative grid gap-0.5 overflow-hidden rounded-md border border-line",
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
              tap(index);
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
        {burst > 0 && (
          <span key={burst} aria-hidden className="heart-burst pointer-events-none absolute inset-0 grid place-items-center">
            <Heart className="size-20 fill-white text-white drop-shadow-[0_2px_12px_rgb(0_0_0/.35)]" strokeWidth={1.5} />
          </span>
        )}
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
