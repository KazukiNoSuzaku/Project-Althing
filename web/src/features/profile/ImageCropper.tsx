import clsx from "clsx";
import { ArrowLeft, ZoomIn, ZoomOut } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

import { Button } from "../../components/ui/Button";
import type { CropRect } from "../../lib/imageWasm";

interface ImageCropperProps {
  /** Object URL of the picked file. */
  src: string;
  /** Width ÷ height of the crop area (1 for avatars, 3 for banners). */
  aspect: number;
  round?: boolean;
  title: string;
  applying?: boolean;
  onCancel: () => void;
  onApply: (crop: CropRect) => void;
}

const MAX_ZOOM = 4;

/**
 * Drag to position, slider / mouse wheel / +− keys to zoom, arrow keys to nudge.
 *
 * State is stored as the image point (in 0–1 fractions) at the center of the
 * frame, plus a zoom factor, so it stays correct when the frame resizes.
 */
export function ImageCropper({ src, aspect, round = false, title, applying, onCancel, onApply }: ImageCropperProps) {
  const frameRef = useRef<HTMLDivElement>(null);
  const [frame, setFrame] = useState({ width: 0, height: 0 });
  const [natural, setNatural] = useState<{ width: number; height: number } | null>(null);
  const [zoom, setZoom] = useState(1);
  const [center, setCenter] = useState({ x: 0.5, y: 0.5 });
  const drag = useRef<{ pointerX: number; pointerY: number; center: { x: number; y: number } } | null>(null);

  // Track the frame's rendered size.
  useLayoutEffect(() => {
    const element = frameRef.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setFrame({ width: entry.contentRect.width, height: entry.contentRect.height });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Displayed image size: "cover" the frame at zoom 1.
  const scale = natural ? Math.max(frame.width / natural.width, frame.height / natural.height) * zoom : 0;
  const shown = natural ? { width: natural.width * scale, height: natural.height * scale } : { width: 0, height: 0 };

  const clampCenter = useCallback(
    (c: { x: number; y: number }) => {
      if (!shown.width || !shown.height) return c;
      const halfX = frame.width / 2 / shown.width;
      const halfY = frame.height / 2 / shown.height;
      return {
        x: Math.min(1 - halfX, Math.max(halfX, c.x)),
        y: Math.min(1 - halfY, Math.max(halfY, c.y)),
      };
    },
    [frame.width, frame.height, shown.width, shown.height],
  );

  // Keep the image covering the frame after zooming out or resizing.
  useEffect(() => setCenter((c) => clampCenter(c)), [clampCenter]);

  const offsetX = frame.width / 2 - center.x * shown.width;
  const offsetY = frame.height / 2 - center.y * shown.height;

  const changeZoom = useCallback((next: number) => setZoom(Math.min(MAX_ZOOM, Math.max(1, next))), []);

  // Wheel zoom needs a non-passive listener to stop the page from scrolling.
  useEffect(() => {
    const element = frameRef.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      setZoom((z) => Math.min(MAX_ZOOM, Math.max(1, z * (event.deltaY < 0 ? 1.08 : 1 / 1.08))));
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, []);

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointerX: event.clientX, pointerY: event.clientY, center };
  }

  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    if (!drag.current || !shown.width) return;
    const dx = event.clientX - drag.current.pointerX;
    const dy = event.clientY - drag.current.pointerY;
    setCenter(
      clampCenter({
        x: drag.current.center.x - dx / shown.width,
        y: drag.current.center.y - dy / shown.height,
      }),
    );
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const step = 10;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    };
    const move = moves[event.key];
    if (move && shown.width) {
      event.preventDefault();
      setCenter((c) => clampCenter({ x: c.x + move[0] / shown.width, y: c.y + move[1] / shown.height }));
    } else if (event.key === "+" || event.key === "=") {
      changeZoom(zoom * 1.15);
    } else if (event.key === "-") {
      changeZoom(zoom / 1.15);
    }
  }

  function apply() {
    if (!shown.width) return;
    onApply({
      x: -offsetX / shown.width,
      y: -offsetY / shown.height,
      width: frame.width / shown.width,
      height: frame.height / shown.height,
    });
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-14 items-center gap-2 border-b border-line px-2 pr-4">
        <button type="button" onClick={onCancel} className="icon-btn" aria-label="Back">
          <ArrowLeft className="size-5" strokeWidth={1.8} />
        </button>
        <h2 className="flex-1 text-[19px] font-semibold tracking-[-0.025em]">{title}</h2>
        <Button size="sm" onClick={apply} loading={applying} disabled={!natural}>
          Apply
        </Button>
      </div>

      <div className="flex flex-1 items-center justify-center bg-[#0f0f0e] p-6">
        <div
          ref={frameRef}
          role="application"
          aria-label="Drag to reposition. Use arrow keys to move and plus or minus to zoom."
          tabIndex={0}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={() => (drag.current = null)}
          onPointerCancel={() => (drag.current = null)}
          onKeyDown={onKeyDown}
          className={clsx(
            "relative w-full cursor-grab touch-none overflow-hidden select-none active:cursor-grabbing",
            aspect === 1 ? "max-w-80" : "max-w-xl",
          )}
          style={{ aspectRatio: String(aspect) }}
        >
          <img
            src={src}
            alt=""
            draggable={false}
            onLoad={(e) => setNatural({ width: e.currentTarget.naturalWidth, height: e.currentTarget.naturalHeight })}
            className="pointer-events-none absolute max-w-none origin-top-left"
            style={{ width: shown.width, height: shown.height, left: offsetX, top: offsetY }}
          />
          {/* Grid lines and mask to show what will be kept. */}
          <div
            aria-hidden
            className={clsx("pointer-events-none absolute inset-0 border border-white/80", round && "rounded-lg")}
            style={{
              backgroundImage:
                "linear-gradient(rgb(255 255 255 / .22) 1px, transparent 1px), linear-gradient(90deg, rgb(255 255 255 / .22) 1px, transparent 1px)",
              backgroundSize: "33.333% 33.333%",
              backgroundPosition: "-1px -1px",
            }}
          />
        </div>
      </div>

      <div className="flex items-center gap-3 border-t border-line px-4 py-3">
        <button type="button" onClick={() => changeZoom(zoom / 1.2)} aria-label="Zoom out" className="icon-btn text-muted">
          <ZoomOut className="size-[18px]" strokeWidth={1.8} />
        </button>
        <input
          type="range"
          min={1}
          max={MAX_ZOOM}
          step={0.01}
          value={zoom}
          onChange={(e) => changeZoom(Number(e.target.value))}
          aria-label="Zoom"
          className="flex-1 accent-[var(--accent)]"
        />
        <button type="button" onClick={() => changeZoom(zoom * 1.2)} aria-label="Zoom in" className="icon-btn text-muted">
          <ZoomIn className="size-[18px]" strokeWidth={1.8} />
        </button>
      </div>
    </div>
  );
}
