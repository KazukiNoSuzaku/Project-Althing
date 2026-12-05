import { decode } from "blurhash";
import { useEffect, useRef } from "react";

/**
 * Paints a blurhash into a tiny 32×32 canvas, stretched by CSS. It's what
 * you see while the real image loads: the right colors in the right places.
 */
export function Blurhash({ hash, className }: { hash: string; className?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (!context || !hash) return;
    try {
      const pixels = decode(hash, 32, 32);
      const image = context.createImageData(32, 32);
      image.data.set(pixels);
      context.putImageData(image, 0, 0);
    } catch {
      // An invalid hash just leaves the neutral background.
    }
  }, [hash]);

  return <canvas ref={canvas} width={32} height={32} aria-hidden className={className} />;
}
