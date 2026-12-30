// Solara Plural service worker — feel-instant PWA.
//
// Caching strategy (a la Uber's PWA):
// - /_next/static/* (hashed JS/CSS): cache-first, immutable. Bumping the build
//   bumps the hashes, so a new deploy = new URLs = automatic refresh.
// - /icons/*, /manifest.json, /favicon.ico: stale-while-revalidate.
// - HTML navigations and /api/*: always network. Both can contain authenticated
//   system data and must never be shared through a URL-only service-worker
//   cache. SWR provides the user-scoped instant-data layer inside the app.
// - POST/PUT/DELETE/PATCH are never cached.
//
// Updates: on `install` we skipWaiting(); on `activate` we clients.claim()
// and clear old cache buckets. The client-side runtime listens for
// `controllerchange` and revalidates SWR. Net effect: no F5, no close/open,
// no clearing cache. New deploys land seamlessly.

const VERSION = 'solara-v13';
const STATIC_CACHE = `${VERSION}-static`;

const PRECACHE_URLS = [
  '/manifest.json',
  '/icons/icon-192.png',
  '/icons/icon-512.png',
  '/offline.html',
  '/offline-store.js',
  '/offline-app.js',
];

const CACHE_BUCKETS = [STATIC_CACHE];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(STATIC_CACHE)
      .then((cache) => cache.addAll(PRECACHE_URLS))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(
        keys
          .filter((key) => key.startsWith('solara-') && !CACHE_BUCKETS.includes(key))
          .map((key) => caches.delete(key))
      ))
      .then(() => self.clients.claim())
  );
});

// Listen for explicit SKIP_WAITING messages from the runtime (used when a
// fresh SW is detected while the page is open).
self.addEventListener('message', (event) => {
  if (event.data && event.data.type === 'SKIP_WAITING') {
    self.skipWaiting();
  }
});

self.addEventListener('push', (event) => {
  let payload = {};
  try {
    payload = event.data ? event.data.json() : {};
  } catch (e) {
    console.error('[sw] push payload parse failed', e);
    payload = {};
  }

  const title = payload.title || 'Solara Plural';
  const options = {
    body: payload.body || 'You have a new update.',
    icon: '/icons/icon-192.png',
    badge: '/icons/icon-192.png',
    data: {
      url: payload.url || '/notifications',
      notificationId: payload.notificationId || null,
    },
    // Use `tag` so a burst of pushes for the same notification collapses
    // into a single OS banner instead of spamming the user.
    tag: payload.notificationId ? `solara-${payload.notificationId}` : 'solara-update',
    renotify: true,
    // Vibrate on Android — helps surface the notification even when the
    // device is in silent/silentish profile but vibration is enabled.
    vibrate: [200, 100, 200],
  };

  event.waitUntil((async () => {
    try {
      // Notify any open windows so the in-app toast + SWR cache update fire.
      // We DO NOT skip showNotification anymore even when a window is focused
      // — Chrome on Android sometimes lies about focus state for installed
      // PWAs, which silently dropped every push. Showing both (OS banner +
      // in-app toast) is far better than missing the notification entirely.
      try {
        const clientsList = await self.clients.matchAll({ includeUncontrolled: true, type: 'window' });
        for (const client of clientsList) {
          client.postMessage({ type: 'solara-push', notificationId: options.data.notificationId });
        }
      } catch (e) {
        console.error('[sw] client postMessage failed', e);
      }

      await self.registration.showNotification(title, options);
    } catch (e) {
      console.error('[sw] showNotification failed', e);
      // Last-ditch fallback: simplest possible notification so the user
      // still sees something arrived.
      try {
        await self.registration.showNotification(title, { body: options.body });
      } catch (e2) {
        console.error('[sw] fallback showNotification failed too', e2);
      }
    }
  })());
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const url = event.notification.data?.url || '/notifications';
  event.waitUntil(self.clients.openWindow(url));
});

// ----- fetch strategies -----

function isStaticAsset(url) {
  return url.pathname.startsWith('/_next/static/');
}

function isPrecached(url) {
  return PRECACHE_URLS.includes(url.pathname) || url.pathname.startsWith('/icons/');
}

function isApiGet(request, url) {
  return request.method === 'GET' && url.pathname.startsWith('/api/');
}

function isNavigationRequest(request) {
  return request.mode === 'navigate'
    || (request.method === 'GET' && (request.headers.get('accept') || '').includes('text/html'));
}

function isNextFlightRequest(request, url) {
  return url.searchParams.has('_rsc')
    || request.headers.get('rsc') === '1'
    || request.headers.has('next-router-prefetch')
    || request.headers.has('next-router-segment-prefetch');
}

// Don't cache auth/session/push/stream endpoints — they MUST be live.
const NEVER_CACHE_PATHS = [
  '/api/auth',
  '/api/notifications/tokens',
  '/api/notifications/stream',
  '/api/register',
  '/api/password-reset',
];

function isNeverCache(url) {
  return NEVER_CACHE_PATHS.some((prefix) => url.pathname.startsWith(prefix));
}

async function cacheFirst(request, cacheName) {
  const cache = await caches.open(cacheName);
  const cached = await cache.match(request);
  if (cached) return cached;
  const response = await fetch(request);
  if (response.ok) {
    const copy = response.clone();
    void cache.put(request, copy).then(async () => {
      const keys = await cache.keys();
      if (keys.length <= 165) return;
      const chunks = keys.filter(key => new URL(key.url).pathname.startsWith('/_next/static/'));
      await Promise.all(chunks.slice(0, Math.max(0, chunks.length - 150)).map(key => cache.delete(key)));
    }).catch(() => {});
  }
  return response;
}

async function staleWhileRevalidate(request, cacheName) {
  const cache = await caches.open(cacheName);
  const cached = await cache.match(request);
  const networkFetch = fetch(request)
    .then((response) => {
      if (response && response.ok) cache.put(request, response.clone());
      return response;
    })
    .catch(() => null);
  return cached || (await networkFetch) || Response.error();
}

self.addEventListener('fetch', (event) => {
  const request = event.request;
  const url = new URL(request.url);

  // Only handle same-origin requests.
  if (url.origin !== self.location.origin) return;

  // Non-GET: pass through (mutations must always hit network).
  if (request.method !== 'GET') return;

  // Never-cache endpoints (auth/session): always go to network.
  if (isNeverCache(url)) return;

  // App Router navigation/prefetch payloads may contain authenticated server
  // component data even though they are not normal HTML navigations.
  if (isNextFlightRequest(request, url)) return;

  // Public offline assets must also work on a hard reload.
  if (['/offline.html', '/offline-app.js', '/offline-store.js'].includes(url.pathname)) {
    event.respondWith(cacheFirst(url.pathname, STATIC_CACHE));
    return;
  }

  // Native APK fetches critical API data with `cache: "no-store"` so the
  // WebView can't paint stale records while the user expects app-like live
  // behavior. Let those requests bypass the service worker cache entirely.
  const cacheControl = request.headers.get('cache-control') || '';
  if (!isNavigationRequest(request) && (request.cache === 'no-store' || cacheControl.includes('no-cache'))) return;

  // Hashed Next.js static assets — cache-first, they're immutable.
  if (isStaticAsset(url)) {
    event.respondWith(cacheFirst(request, STATIC_CACHE));
    return;
  }

  // Icons / manifest — stale-while-revalidate.
  if (isPrecached(url)) {
    event.respondWith(staleWhileRevalidate(request, STATIC_CACHE));
    return;
  }

  // API GETs can contain authenticated system data. Never cache them in the
  // service worker: cache keys are URL-only and a shared device can switch
  // accounts. The user-scoped SWR cache is the safe fast-data layer.
  if (isApiGet(request, url)) {
    return;
  }

  // HTML navigations use the network and fall back only to a public offline
  // shell. We never cache dashboard HTML with the user's session
  // data — caching it could leak one user's view to another on a shared
  // device. Next.js Link prefetch + the API/static caches above already
  // make navigations feel instant.
  if (isNavigationRequest(request)) {
    event.respondWith(
      fetch(request).catch(async () =>
        (await caches.match('/offline.html')) || Response.error()
      )
    );
    return;
  }

  // No generic runtime cache: unclassified Next.js responses may be private.
  return;
});
