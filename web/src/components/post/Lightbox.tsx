import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { MediaView } from "../../api/client";

/** Full-screen image viewer: arrow keys or buttons to move, Escape to close. */
export function Lightbox({ media, start, onClose }: { media: MediaView[]; start: number; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [index, setIndex] = useState(start);
  const item = media[index];
  const many = media.length > 1;

  useEffect(() => ref.current?.showModal(), []);

  const go = (delta: number) => setIndex((i) => (i + delta + media.length) % media.length);

  if (!item) return null;
  return (
    <dialog
      ref={ref}
      aria-label="Image viewer"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (!many) return;
        if (e.key === "ArrowRight") go(1);
        if (e.key === "ArrowLeft") go(-1);
      }}
      className="m-0 h-dvh max-h-none w-full max-w-none bg-[#0f0f0e]/95 text-white backdrop:bg-transparent"
    >
      <div className="flex h-full flex-col">
        <div className="flex h-14 shrink-0 items-center justify-between px-3">
          <button type="button" onClick={onClose} aria-label="Close" className="icon-btn text-white hover:bg-white/10">
            <X className="size-5" strokeWidth={1.8} />
          </button>
          {many && (
            <span className="font-mono text-[13px] text-white/70 tnum">
              {index + 1} / {media.length}
            </span>
          )}
        </div>

        <div className="relative flex min-h-0 flex-1 items-center justify-center px-4" onClick={onClose}>
          <img
            key={item.id}
            src={item.url}
            alt={item.alt}
            onClick={(e) => e.stopPropagation()}
            className="max-h-full max-w-full object-contain"
          />
          {many && (
            <>
              <NavButton side="left" onClick={() => go(-1)} />
              <NavButton side="right" onClick={() => go(1)} />
            </>
          )}
        </div>

        <p className="mx-auto min-h-14 w-full max-w-2xl px-6 py-4 text-[15px] text-white/80">{item.alt}</p>
      </div>
    </dialog>
  );
}

function NavButton({ side, onClick }: { side: "left" | "right"; onClick: () => void }) {
  const Icon = side === "left" ? ChevronLeft : ChevronRight;
  return (
    <button
      type="button"
      aria-label={side === "left" ? "Previous image" : "Next image"}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className={`icon-btn absolute top-1/2 -translate-y-1/2 bg-white/10 text-white hover:bg-white/20 ${side === "left" ? "left-4" : "right-4"}`}
    >
      <Icon className="size-5" strokeWidth={1.8} />
    </button>
  );
}
