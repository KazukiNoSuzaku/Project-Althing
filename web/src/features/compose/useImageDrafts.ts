import { useCallback, useEffect, useRef, useState } from "react";

import { ApiError, api, type MediaView } from "../../api/client";
import { prepareImage } from "../../lib/imageWasm";
import type { DraftMedia } from "./drafts";

export const MAX_IMAGES = 4;
const ACCEPTED = ["image/jpeg", "image/png", "image/webp", "image/gif"];
const MAX_FILE_BYTES = 10 * 1024 * 1024;
/** The server keeps at most this on the longest edge; sending more is wasted bandwidth. */
const MAX_EDGE = 2048;
/** Small files are sent as they are. */
const SHRINK_ABOVE_BYTES = 2 * 1024 * 1024;

export interface DraftImage {
  key: string;
  /** Local preview (object URL), so the tray shows the photo instantly. */
  preview: string;
  status: "uploading" | "ready" | "failed";
  media?: MediaView;
  /** When the upload finished (ms), so a saved draft knows when it expires. */
  uploadedAt?: number;
  error?: string;
  alt: string;
}

let nextKey = 1;

/** Frees a local preview; restored images use their server URL instead. */
function revoke(preview: string) {
  if (preview.startsWith("blob:")) URL.revokeObjectURL(preview);
}

/**
 * Downscales large photos in the browser with the Rust/WASM module before
 * uploading (a 12 MP phone photo goes from ~4 MB to a few hundred KB). This
 * also strips EXIF data, including location, before it leaves the device.
 */
export async function shrinkForUpload(file: File): Promise<Blob> {
  try {
    const bitmap = await createImageBitmap(file);
    const { width, height } = bitmap;
    bitmap.close();
    const longest = Math.max(width, height);
    if (longest <= MAX_EDGE && file.size <= SHRINK_ABOVE_BYTES) return file;
    if (file.type === "image/gif") return file; // keep it simple: the server takes the first frame
    const scale = Math.min(1, MAX_EDGE / longest);
    return await prepareImage(
      file,
      { x: 0, y: 0, width: 1, height: 1 },
      Math.round(width * scale),
      Math.round(height * scale),
    );
  } catch {
    return file; // let the server judge it
  }
}

/**
 * Images attached to one post of a draft. Uploads start as soon as they're
 * added. `initial` restores already-uploaded images from a saved draft.
 */
export function useImageDrafts(onReject: (message: string) => void, initial?: DraftMedia[]) {
  const [images, setImages] = useState<DraftImage[]>(() =>
    (initial ?? []).map(({ media, alt, uploadedAt }) => ({
      key: `img-${nextKey++}`,
      preview: media.feed_url,
      status: "ready" as const,
      media,
      uploadedAt,
      alt,
    })),
  );
  const imagesRef = useRef(images);
  imagesRef.current = images;

  // Free object URLs when the composer goes away.
  useEffect(() => () => imagesRef.current.forEach((image) => revoke(image.preview)), []);

  const update = (key: string, change: Partial<DraftImage>) =>
    setImages((current) => current.map((image) => (image.key === key ? { ...image, ...change } : image)));

  const upload = useCallback(async (key: string, file: File) => {
    update(key, { status: "uploading", error: undefined });
    try {
      const media = await api.uploadMedia(await shrinkForUpload(file));
      update(key, { status: "ready", media, uploadedAt: Date.now() });
    } catch (error) {
      update(key, {
        status: "failed",
        error: error instanceof ApiError ? error.message : "Upload failed.",
      });
    }
  }, []);

  const files = useRef(new Map<string, File>());

  const add = useCallback(
    (incoming: File[]) => {
      const room = MAX_IMAGES - imagesRef.current.length;
      const accepted: File[] = [];
      for (const file of incoming) {
        if (!ACCEPTED.includes(file.type)) {
          onReject("Only JPEG, PNG, WebP and GIF images can be added.");
        } else if (file.size > MAX_FILE_BYTES) {
          onReject("That photo is larger than 10 MB.");
        } else {
          accepted.push(file);
        }
      }
      if (accepted.length > room) onReject(`A post can have up to ${MAX_IMAGES} images.`);
      const added = accepted.slice(0, Math.max(0, room)).map((file) => {
        const key = `img-${nextKey++}`;
        files.current.set(key, file);
        return { key, preview: URL.createObjectURL(file), status: "uploading" as const, alt: "" };
      });
      if (added.length === 0) return;
      setImages((current) => [...current, ...added]);
      for (const image of added) void upload(image.key, files.current.get(image.key)!);
    },
    [onReject, upload],
  );

  const remove = useCallback((key: string) => {
    setImages((current) => {
      const image = current.find((i) => i.key === key);
      if (image) revoke(image.preview);
      return current.filter((i) => i.key !== key);
    });
    files.current.delete(key);
  }, []);

  const retry = useCallback(
    (key: string) => {
      const file = files.current.get(key);
      if (file) void upload(key, file);
    },
    [upload],
  );

  const setAlt = useCallback((key: string, alt: string) => update(key, { alt }), []);

  const clear = useCallback(() => {
    imagesRef.current.forEach((image) => revoke(image.preview));
    files.current.clear();
    setImages([]);
  }, []);

  return { images, add, remove, retry, setAlt, clear };
}
