/**
 * Guitar Tuner service worker — offline support.
 *
 * A tuner is close to the ideal offline app: every byte of computation happens
 * on the device, there is no API to call, and the whole thing is under 100 KB.
 * Cached once, it works in a rehearsal room with no signal, on a plane, or in a
 * basement.
 *
 * ── Cache invalidation ──────────────────────────────────────────────────────
 * `__BUILD_ID__` is replaced by deploy.sh with a hash of the deployed assets,
 * so every content change produces a new cache name and the old cache is
 * dropped on activation. That is what makes the aggressive cache-first strategy
 * below safe: a stale cache cannot outlive a deploy.
 *
 * Left unsubstituted (during `wrangler pages dev`) the literal string is a
 * perfectly good cache name, so local development still works.
 */

const CACHE = 'guitar-tuner-__BUILD_ID__';

/**
 * Everything needed to run with no network.
 *
 * pitch-worklet.js matters as much as the rest: `addModule()` fetches it like
 * any other resource, so leaving it out would give an app that loads offline
 * and then fails the moment you tap Start.
 */
const SHELL = [
  // './' only, never './index.html'. Pages 308-redirects /index.html to /, and
  // a redirected response cached against the wrong key makes offline
  // navigation fail in exactly the situation this exists to serve.
  './',
  './style.css',
  './tuner.js',
  './notes.js',
  './utils.js',
  './pitch-worklet.js',
  './manifest.webmanifest',
  './apple-touch-icon.png',
  './icon-192.png',
  './icon-512.png',
  './icon-512-maskable.png',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      // Individual puts rather than addAll: addAll rejects wholesale if any one
      // request fails, which would leave the app with no offline support at all
      // because a single icon 404'd.
      .then((cache) =>
        Promise.allSettled(SHELL.map((path) => cache.add(path)))
      )
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((key) => key !== CACHE).map((key) => caches.delete(key)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const request = event.request;

  // Only GETs are cacheable, and cross-origin requests are none of our business
  // — the CSP forbids them anyway.
  if (request.method !== 'GET') return;
  if (new URL(request.url).origin !== self.location.origin) return;

  // Navigations always resolve to the app shell. There is one page and no
  // client-side routing, so this is what makes a cold offline launch work.
  if (request.mode === 'navigate') {
    event.respondWith(
      caches.match('./').then((cached) => cached || fetch(request))
    );
    return;
  }

  event.respondWith(
    caches.match(request).then((cached) => {
      if (cached) return cached;

      return fetch(request).then((response) => {
        // Cache what we successfully fetched, so anything missed at install
        // time is available next run. Opaque and error responses are skipped:
        // caching a 404 would make it permanent for this build.
        if (response && response.ok && response.type === 'basic') {
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put(request, copy));
        }
        return response;
      });
    })
  );
});
