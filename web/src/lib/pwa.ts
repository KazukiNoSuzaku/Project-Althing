/**
 * Installable app and offline support: registers the hand-written service
 * worker in public/sw.js (production builds only: in development Vite
 * serves modules the worker shouldn't cache).
 */
export function registerServiceWorker() {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").catch(() => {
      // Without it the app still works online.
    });
  });
}

/** Cached API reads belong to the account: drop them on log out. */
export function forgetOfflineData() {
  navigator.serviceWorker?.controller?.postMessage("clear-account");
}
