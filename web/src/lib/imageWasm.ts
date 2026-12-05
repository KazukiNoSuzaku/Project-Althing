/**
 * Bridge to the Rust image module compiled to WebAssembly (crates/wasm).
 *
 * The module (~350 KB gzipped) is loaded lazily the first time it's needed,
 * so it never slows down the first page load.
 */

type WasmModule = typeof import("../wasm/pkg/althing_wasm");

let loading: Promise<WasmModule> | null = null;

/** Starts loading the module (call early, e.g. when a photo picker opens). */
export function preloadImageWasm(): Promise<WasmModule> {
  loading ??= import("../wasm/pkg/althing_wasm").then(async (module) => {
    await module.default();
    return module;
  });
  loading.catch(() => {
    loading = null; // allow a retry later
  });
  return loading;
}

/** A crop rectangle in fractions (0–1) of the upright image. */
export interface CropRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Crops, resizes and re-encodes `file` in the browser using Rust.
 * Removes EXIF metadata (including GPS location) as a side effect.
 */
export async function prepareImage(file: Blob, crop: CropRect, width: number, height: number): Promise<Blob> {
  let wasm: WasmModule;
  try {
    wasm = await preloadImageWasm();
  } catch (error) {
    // The module couldn't load (very old browser, blocked download…). The
    // server processes uploads anyway, so fall back to the original file.
    console.warn("Image module unavailable; uploading the original file.", error);
    return file;
  }

  const input = new Uint8Array(await file.arrayBuffer());
  const started = performance.now();
  // Throws a JS Error with a user-friendly message if the image can't be read.
  const prepared = wasm.prepareImage(input, crop.x, crop.y, crop.width, crop.height, width, height);
  try {
    const bytes = prepared.bytes;
    if (import.meta.env.DEV) {
      const ms = Math.round(performance.now() - started);
      console.info(
        `[wasm] ${(file.size / 1024).toFixed(0)} KB → ${(bytes.length / 1024).toFixed(0)} KB ` +
          `(${prepared.width}×${prepared.height} ${prepared.mime}) in ${ms} ms`,
      );
    }
    return new Blob([bytes.slice().buffer], { type: prepared.mime });
  } finally {
    prepared.free();
  }
}
