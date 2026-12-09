/*
 * Althing's service worker, written by hand (no build plugin).
 *
 * - Pages: network first; offline, the cached app shell (the app routes
 *   on the client).
 * - /assets/* (content-hashed) and /media/* (unique names): cache first.
 * - A short list of API reads (the current account, the first page of
 *   feeds, profiles, posts, notifications): network first, cached copy
 *   when offline. So the last-seen feed opens without a connection.
 * - Never cached: writes, the WebSocket, search, and anything else.
 *
 * Posts written offline are queued by the app itself (the outbox), not
 * here: it needs the session and shows its own state.
 */

const VERSION = "v2";
const SHELL = `shell-${VERSION}`;
const ASSETS = `assets-${VERSION}`;
const MEDIA = `media-${VERSION}`;
const API = `api-${VERSION}`;
const KEEP = [SHELL, ASSETS, MEDIA, API];

const LIMITS = { [ASSETS]: 80, [MEDIA]: 400, [API]: 120 };

/** API reads worth having offline; only the first page (no cursor). */
const API_READS = [
  /^\/api\/v1\/auth\/me$/,
  /^\/api\/v1\/feed\/(following|latest|for-you)$/,
  /^\/api\/v1\/stories$/,
  /^\/api\/v1\/bookmarks$/,
  /^\/api\/v1\/notifications$/,
  /^\/api\/v1\/notifications\/unread-count$/,
  /^\/api\/v1\/messages\/unread-count$/,
  /^\/api\/v1\/conversations$/,
  /^\/api\/v1\/posts\/[0-9A-Z]{26}$/,
  /^\/api\/v1\/users\/[A-Za-z0-9_]{1,20}$/,
  /^\/api\/v1\/users\/[A-Za-z0-9_]{1,20}\/posts$/,
  /^\/api\/v1\/trends$/,
];

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(SHELL)
      .then((cache) => cache.addAll(["/", "/manifest.webmanifest", "/favicon.svg", "/icon-192.png"]))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) => Promise.all(names.filter((name) => !KEEP.includes(name)).map((name) => caches.delete(name))))
      .then(() => self.clients.claim()),
  );
});

// The app asks for this on log out: cached reads belong to the account.
self.addEventListener("message", (event) => {
  if (event.data === "clear-account") event.waitUntil(caches.delete(API));
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  if (request.mode === "navigate") {
    event.respondWith(page(request));
  } else if (url.pathname.startsWith("/assets/")) {
    event.respondWith(cacheFirst(request, ASSETS));
  } else if (url.pathname.startsWith("/media/")) {
    event.respondWith(cacheFirst(request, MEDIA));
  } else if (url.pathname.startsWith("/api/") && cacheableRead(url)) {
    event.respondWith(networkFirst(request, API));
  }
});

function cacheableRead(url) {
  const params = [...url.searchParams.keys()];
  // Tabs and filters are fine; a cursor means a later page.
  if (params.includes("cursor")) return false;
  return API_READS.some((pattern) => pattern.test(url.pathname));
}

async function page(request) {
  try {
    const response = await fetch(request);
    // Only the app's own page is the shell: an image or JSON opened in a
    // tab is a navigation too, and must not replace it.
    const html = (response.headers.get("Content-Type") ?? "").startsWith("text/html");
    if (response.ok && html && !response.redirected) {
      const cache = await caches.open(SHELL);
      await cache.put("/", response.clone());
    }
    return response;
  } catch {
    return (await caches.match("/", { cacheName: SHELL })) ?? Response.error();
  }
}

async function cacheFirst(request, name) {
  const cached = await caches.match(request, { cacheName: name });
  if (cached) return cached;
  const response = await fetch(request);
  if (response.ok) await put(name, request, response.clone());
  return response;
}

async function networkFirst(request, name) {
  try {
    const response = await fetch(request);
    if (response.ok) await put(name, request, response.clone());
    else if (response.status === 401) await caches.delete(name); // signed out elsewhere
    return response;
  } catch {
    const cached = await caches.match(request, { cacheName: name });
    if (!cached) return Response.error();
    // Let the app know it's looking at a saved copy.
    const headers = new Headers(cached.headers);
    headers.set("X-Althing-Offline", "1");
    return new Response(cached.body, { status: cached.status, statusText: cached.statusText, headers });
  }
}

async function put(name, request, response) {
  const cache = await caches.open(name);
  await cache.put(request, response);
  const limit = LIMITS[name];
  if (!limit) return;
  const keys = await cache.keys();
  // Oldest first (insertion order); drop the excess.
  await Promise.all(keys.slice(0, Math.max(0, keys.length - limit)).map((key) => cache.delete(key)));
}
