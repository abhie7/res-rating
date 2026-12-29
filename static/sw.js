// Generated from static/sw.js. The whole journal is saved for offline reading.
// ponytail: caches every page up front. Past a few hundred visits, cache pages as they are read.
const CACHE = 'food-journal-__VERSION__';
const FILES = ["__FILES__"];
const ASSETS = '__BASE__/assets/';
// Photos never change under the same name, so they outlive new versions of the site.
// ponytail: removed photos stay here. Clear old ones if this ever grows too large.
const PHOTOS = 'photos-food-journal';

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      // Hashed assets may come from the HTTP cache. Pages must be fresh.
      .then((cache) =>
        cache.addAll(FILES.map((url) => (url.startsWith(ASSETS) ? url : new Request(url, { cache: 'reload' })))),
      )
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys.filter((k) => k.startsWith('food-journal-') && k !== CACHE).map((k) => caches.delete(k)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

/** A page the owner has saved that isn't published yet. app.js removes these. */
async function saved(url) {
  if (!(await caches.has('preview-food-journal'))) return undefined;
  const cache = await caches.open('preview-food-journal');
  return cache.match(url.origin + url.pathname);
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== location.origin) return;

  if (url.pathname.startsWith(ASSETS)) {
    // Photos are not in FILES. Keep each one the first time it is seen.
    event.respondWith(
      caches.match(request).then(async (hit) => {
        if (hit) return hit;
        const response = await fetch(request);
        if (response.ok) {
          const copy = response.clone();
          event.waitUntil(
            caches
              .open(url.pathname.endsWith('.jpg') ? PHOTOS : CACHE)
              .then((cache) => cache.put(request, copy)),
          );
        }
        return response;
      }),
    );
  } else if (request.mode === 'navigate') {
    event.respondWith(
      saved(url).then((page) => page ?? fetch(request)).catch(
        async () =>
          (await caches.match(request, { ignoreSearch: true })) ??
          (await caches.match('__BASE__/404.html')) ??
          Response.error(),
      ),
    );
  } else {
    event.respondWith(fetch(request).catch(async () => (await caches.match(request)) ?? Response.error()));
  }
});
