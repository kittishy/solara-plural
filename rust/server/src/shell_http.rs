//! Static app shell + locale-prefix redirects, mirroring the Next.js
//! `middleware.ts` (commit @821035d) and the `public/` shell files.
//!
//! Sources mirrored here (read in the worktree, embed below generated from
//! them — do not hand-edit the embedded copies; regenerate from source):
//! - `middleware.ts` + `lib/i18n.ts` for locale detection/redirects.
//! - `public/manifest.json` -> [`MANIFEST_JSON`], served at `/manifest.json`.
//! - `public/service-worker.js` -> [`SERVICE_WORKER_JS`], served at
//!   `/service-worker.js` (the URL both registration sites use:
//!   `components/providers/ServiceWorkerRuntime.tsx` and
//!   `lib/notifications/browser.ts`, scope `/`).
//! - `public/offline.html` -> [`OFFLINE_HTML`], served at `/offline.html`
//!   (precached by the SW and used as its navigation fallback).
//!
//! Wiring (orchestrator): merge [`routes()`] like the sibling modules, and
//! preferably also apply [`locale_middleware`] globally with
//! `axum::middleware::from_fn(shell_http::locale_middleware)`. The explicit
//! redirect routes in [`routes()`] cover `/`, `/login`, legacy `/chat` and
//! `/{locale}/chat` even without the layer; the layer additionally covers
//! every other unlocalized path (e.g. `/members`, the manifest shortcuts
//! `/front?source=shortcut`) and sets the locale cookie on pass-through
//! localized responses. Applying both is safe: the middleware redirects
//! first, the routes only ever see pass-through decisions.
//!
//! Deliberate deviations from Next.js, all observable-behaviour-preserving:
//! - Redirect `Location` is relative (`/pt-BR/...`) where Next emits an
//!   absolute URL on the request origin; browsers resolve both identically,
//!   and the relative form needs no Host/scheme reconstruction.
//! - The TS rewrite of `/{locale}/...` to the unlocalized pathname is not
//!   applied: Rust page handlers already receive the locale segment
//!   (`preview.rs` routes are `/{locale}/...`), so pass-through keeps the
//!   original URI. [`LocaleDecision::PassThrough`] still carries the TS
//!   rewrite target for callers that need it.
//! - The middleware matcher names (`favicon.ico`, `manifest.json`) are
//!   treated literally; in the TS regex their `.` is a wildcard, but the
//!   trailing `.*\..*` alternative excludes any path containing a literal
//!   dot anyway, so only dotless lookalikes (`/faviconXico`) differ.
//!
//! Skipped (not special-cased by TS middleware/config, or owned elsewhere):
//! - `/.well-known/assetlinks.json`: already served by `assetlinks_http.rs`.
//! - The manifest icons are bundled from `server/assets/icons`, mirrored
//!   from `public/icons` so standalone deployments can precache them.
//! - Security headers from `next.config.mjs` `headers()` (CSP, HSTS, ...):
//!   a global-middleware concern for the orchestrator, not per-file here.
//!   `next.config.mjs`/`vercel.json` set no `Cache-Control` for shell files;
//!   the `public, max-age=0, must-revalidate` below mirrors Next's default
//!   public-file serving. If `main.rs`'s `private_response` layer is applied
//!   outside this router it overwrites that header with `private, no-store`
//!   (it uses `insert`); exempt these routes or accept the change.

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{any, get},
};
use sqlx::PgPool;
use std::cmp::Ordering;

/// TS `LANGUAGE_COOKIE_KEY` (`lib/i18n.ts:2`).
pub const LANGUAGE_COOKIE_KEY: &str = "solara.locale";
/// TS `DEFAULT_LANGUAGE` (`lib/i18n.ts:13`).
pub const DEFAULT_LANGUAGE: &str = "en";
/// Supported languages, TS `LANGUAGES` codes in order (`lib/i18n.ts:4-8`).
pub const LANGUAGES: [&str; 3] = ["en", "pt-BR", "es"];

/// Seconds in TS cookie `maxAge: 60 * 60 * 24 * 365`.
const LOCALE_COOKIE_MAX_AGE: u64 = 60 * 60 * 24 * 365;

// Exact bytes of `public/manifest.json` at @821035d (CRLF preserved via
// explicit `\r\n` escapes; regenerate from source, do not hand-edit).
const MANIFEST_JSON: &str = concat!(
    "{\r\n",
    "  \"id\": \"/?source=pwa\",\r\n",
    "  \"name\": \"Solara Plural\",\r\n",
    "  \"short_name\": \"Solara\",\r\n",
    "  \"description\": \"A warm private space for plural systems to organize members, track fronting, and keep notes.\",\r\n",
    "  \"start_url\": \"/?source=pwa\",\r\n",
    "  \"scope\": \"/\",\r\n",
    "  \"display\": \"standalone\",\r\n",
    "  \"display_override\": [\"window-controls-overlay\", \"standalone\", \"browser\"],\r\n",
    "  \"background_color\": \"#0e0b16\",\r\n",
    "  \"theme_color\": \"#0e0b16\",\r\n",
    "  \"orientation\": \"portrait-primary\",\r\n",
    "  \"lang\": \"pt-BR\",\r\n",
    "  \"dir\": \"ltr\",\r\n",
    "  \"categories\": [\"productivity\", \"health\", \"lifestyle\"],\r\n",
    "  \"prefer_related_applications\": false,\r\n",
    "  \"icons\": [\r\n",
    "    {\r\n",
    "      \"src\": \"/icons/icon-192.png\",\r\n",
    "      \"sizes\": \"192x192\",\r\n",
    "      \"type\": \"image/png\",\r\n",
    "      \"purpose\": \"any\"\r\n",
    "    },\r\n",
    "    {\r\n",
    "      \"src\": \"/icons/icon-512.png\",\r\n",
    "      \"sizes\": \"512x512\",\r\n",
    "      \"type\": \"image/png\",\r\n",
    "      \"purpose\": \"any\"\r\n",
    "    },\r\n",
    "    {\r\n",
    "      \"src\": \"/icons/maskable-512.png\",\r\n",
    "      \"sizes\": \"512x512\",\r\n",
    "      \"type\": \"image/png\",\r\n",
    "      \"purpose\": \"maskable\"\r\n",
    "    },\r\n",
    "    {\r\n",
    "      \"src\": \"/icons/apple-touch-icon.png\",\r\n",
    "      \"sizes\": \"180x180\",\r\n",
    "      \"type\": \"image/png\",\r\n",
    "      \"purpose\": \"any\"\r\n",
    "    }\r\n",
    "  ],\r\n",
    "  \"shortcuts\": [\r\n",
    "    {\r\n",
    "      \"name\": \"Front\",\r\n",
    "      \"short_name\": \"Front\",\r\n",
    "      \"description\": \"Update who's fronting\",\r\n",
    "      \"url\": \"/front?source=shortcut\",\r\n",
    "      \"icons\": [{ \"src\": \"/icons/icon-192.png\", \"sizes\": \"192x192\" }]\r\n",
    "    },\r\n",
    "    {\r\n",
    "      \"name\": \"Notifications\",\r\n",
    "      \"short_name\": \"Notifs\",\r\n",
    "      \"description\": \"View notifications\",\r\n",
    "      \"url\": \"/notifications?source=shortcut\",\r\n",
    "      \"icons\": [{ \"src\": \"/icons/icon-192.png\", \"sizes\": \"192x192\" }]\r\n",
    "    }\r\n",
    "  ]\r\n",
    "}\r\n",
);
// Exact bytes of `public/service-worker.js` at @821035d; same regeneration note.
const SERVICE_WORKER_JS: &str = concat!(
    "// Solara Plural service worker — feel-instant PWA.\r\n",
    "//\r\n",
    "// Caching strategy (a la Uber's PWA):\r\n",
    "// - /_next/static/* (hashed JS/CSS): cache-first, immutable. Bumping the build\r\n",
    "//   bumps the hashes, so a new deploy = new URLs = automatic refresh.\r\n",
    "// - /icons/*, /manifest.json, /favicon.ico: stale-while-revalidate.\r\n",
    "// - HTML navigations and /api/*: always network. Both can contain authenticated\r\n",
    "//   system data and must never be shared through a URL-only service-worker\r\n",
    "//   cache. SWR provides the user-scoped instant-data layer inside the app.\r\n",
    "// - POST/PUT/DELETE/PATCH are never cached.\r\n",
    "//\r\n",
    "// Updates: on `install` we skipWaiting(); on `activate` we clients.claim()\r\n",
    "// and clear old cache buckets. The client-side runtime listens for\r\n",
    "// `controllerchange` and revalidates SWR. Net effect: no F5, no close/open,\r\n",
    "// no clearing cache. New deploys land seamlessly.\r\n",
    "\r\n",
    "const VERSION = 'solara-v12';\r\n",
    "const STATIC_CACHE = `${VERSION}-static`;\r\n",
    "\r\n",
    "const PRECACHE_URLS = [\r\n",
    "  '/manifest.json',\r\n",
    "  '/icons/icon-192.png',\r\n",
    "  '/icons/icon-512.png',\r\n",
    "  '/offline.html',\r\n",
    "];\r\n",
    "\r\n",
    "const CACHE_BUCKETS = [STATIC_CACHE];\r\n",
    "\r\n",
    "self.addEventListener('install', (event) => {\r\n",
    "  event.waitUntil(\r\n",
    "    caches.open(STATIC_CACHE)\r\n",
    "      .then((cache) => cache.addAll(PRECACHE_URLS))\r\n",
    "      .catch(() => undefined)\r\n",
    "      .then(() => self.skipWaiting())\r\n",
    "  );\r\n",
    "});\r\n",
    "\r\n",
    "self.addEventListener('activate', (event) => {\r\n",
    "  event.waitUntil(\r\n",
    "    caches.keys()\r\n",
    "      .then((keys) => Promise.all(\r\n",
    "        keys\r\n",
    "          .filter((key) => !CACHE_BUCKETS.includes(key))\r\n",
    "          .map((key) => caches.delete(key))\r\n",
    "      ))\r\n",
    "      .then(() => self.clients.claim())\r\n",
    "  );\r\n",
    "});\r\n",
    "\r\n",
    "// Listen for explicit SKIP_WAITING messages from the runtime (used when a\r\n",
    "// fresh SW is detected while the page is open).\r\n",
    "self.addEventListener('message', (event) => {\r\n",
    "  if (event.data && event.data.type === 'SKIP_WAITING') {\r\n",
    "    self.skipWaiting();\r\n",
    "  }\r\n",
    "});\r\n",
    "\r\n",
    "self.addEventListener('push', (event) => {\r\n",
    "  let payload = {};\r\n",
    "  try {\r\n",
    "    payload = event.data ? event.data.json() : {};\r\n",
    "  } catch (e) {\r\n",
    "    console.error('[sw] push payload parse failed', e);\r\n",
    "    payload = {};\r\n",
    "  }\r\n",
    "\r\n",
    "  const title = payload.title || 'Solara Plural';\r\n",
    "  const options = {\r\n",
    "    body: payload.body || 'You have a new update.',\r\n",
    "    icon: '/icons/icon-192.png',\r\n",
    "    badge: '/icons/icon-192.png',\r\n",
    "    data: {\r\n",
    "      url: payload.url || '/notifications',\r\n",
    "      notificationId: payload.notificationId || null,\r\n",
    "    },\r\n",
    "    // Use `tag` so a burst of pushes for the same notification collapses\r\n",
    "    // into a single OS banner instead of spamming the user.\r\n",
    "    tag: payload.notificationId ? `solara-${payload.notificationId}` : 'solara-update',\r\n",
    "    renotify: true,\r\n",
    "    // Vibrate on Android — helps surface the notification even when the\r\n",
    "    // device is in silent/silentish profile but vibration is enabled.\r\n",
    "    vibrate: [200, 100, 200],\r\n",
    "  };\r\n",
    "\r\n",
    "  event.waitUntil((async () => {\r\n",
    "    try {\r\n",
    "      // Notify any open windows so the in-app toast + SWR cache update fire.\r\n",
    "      // We DO NOT skip showNotification anymore even when a window is focused\r\n",
    "      // — Chrome on Android sometimes lies about focus state for installed\r\n",
    "      // PWAs, which silently dropped every push. Showing both (OS banner +\r\n",
    "      // in-app toast) is far better than missing the notification entirely.\r\n",
    "      try {\r\n",
    "        const clientsList = await self.clients.matchAll({ includeUncontrolled: true, type: 'window' });\r\n",
    "        for (const client of clientsList) {\r\n",
    "          client.postMessage({ type: 'solara-push', notificationId: options.data.notificationId });\r\n",
    "        }\r\n",
    "      } catch (e) {\r\n",
    "        console.error('[sw] client postMessage failed', e);\r\n",
    "      }\r\n",
    "\r\n",
    "      await self.registration.showNotification(title, options);\r\n",
    "    } catch (e) {\r\n",
    "      console.error('[sw] showNotification failed', e);\r\n",
    "      // Last-ditch fallback: simplest possible notification so the user\r\n",
    "      // still sees something arrived.\r\n",
    "      try {\r\n",
    "        await self.registration.showNotification(title, { body: options.body });\r\n",
    "      } catch (e2) {\r\n",
    "        console.error('[sw] fallback showNotification failed too', e2);\r\n",
    "      }\r\n",
    "    }\r\n",
    "  })());\r\n",
    "});\r\n",
    "\r\n",
    "self.addEventListener('notificationclick', (event) => {\r\n",
    "  event.notification.close();\r\n",
    "  const url = event.notification.data?.url || '/notifications';\r\n",
    "  event.waitUntil(self.clients.openWindow(url));\r\n",
    "});\r\n",
    "\r\n",
    "// ----- fetch strategies -----\r\n",
    "\r\n",
    "function isStaticAsset(url) {\r\n",
    "  return url.pathname.startsWith('/_next/static/');\r\n",
    "}\r\n",
    "\r\n",
    "function isPrecached(url) {\r\n",
    "  return PRECACHE_URLS.includes(url.pathname) || url.pathname.startsWith('/icons/');\r\n",
    "}\r\n",
    "\r\n",
    "function isApiGet(request, url) {\r\n",
    "  return request.method === 'GET' && url.pathname.startsWith('/api/');\r\n",
    "}\r\n",
    "\r\n",
    "function isNavigationRequest(request) {\r\n",
    "  return request.mode === 'navigate'\r\n",
    "    || (request.method === 'GET' && (request.headers.get('accept') || '').includes('text/html'));\r\n",
    "}\r\n",
    "\r\n",
    "function isNextFlightRequest(request, url) {\r\n",
    "  return url.searchParams.has('_rsc')\r\n",
    "    || request.headers.get('rsc') === '1'\r\n",
    "    || request.headers.has('next-router-prefetch')\r\n",
    "    || request.headers.has('next-router-segment-prefetch');\r\n",
    "}\r\n",
    "\r\n",
    "// Don't cache auth/session/push/stream endpoints — they MUST be live.\r\n",
    "const NEVER_CACHE_PATHS = [\r\n",
    "  '/api/auth',\r\n",
    "  '/api/notifications/tokens',\r\n",
    "  '/api/notifications/stream',\r\n",
    "  '/api/register',\r\n",
    "  '/api/password-reset',\r\n",
    "];\r\n",
    "\r\n",
    "function isNeverCache(url) {\r\n",
    "  return NEVER_CACHE_PATHS.some((prefix) => url.pathname.startsWith(prefix));\r\n",
    "}\r\n",
    "\r\n",
    "async function cacheFirst(request, cacheName) {\r\n",
    "  const cache = await caches.open(cacheName);\r\n",
    "  const cached = await cache.match(request);\r\n",
    "  if (cached) return cached;\r\n",
    "  const response = await fetch(request);\r\n",
    "  if (response.ok) cache.put(request, response.clone());\r\n",
    "  return response;\r\n",
    "}\r\n",
    "\r\n",
    "async function staleWhileRevalidate(request, cacheName) {\r\n",
    "  const cache = await caches.open(cacheName);\r\n",
    "  const cached = await cache.match(request);\r\n",
    "  const networkFetch = fetch(request)\r\n",
    "    .then((response) => {\r\n",
    "      if (response && response.ok) cache.put(request, response.clone());\r\n",
    "      return response;\r\n",
    "    })\r\n",
    "    .catch(() => null);\r\n",
    "  return cached || (await networkFetch) || Response.error();\r\n",
    "}\r\n",
    "\r\n",
    "self.addEventListener('fetch', (event) => {\r\n",
    "  const request = event.request;\r\n",
    "  const url = new URL(request.url);\r\n",
    "\r\n",
    "  // Only handle same-origin requests.\r\n",
    "  if (url.origin !== self.location.origin) return;\r\n",
    "\r\n",
    "  // Non-GET: pass through (mutations must always hit network).\r\n",
    "  if (request.method !== 'GET') return;\r\n",
    "\r\n",
    "  // Never-cache endpoints (auth/session): always go to network.\r\n",
    "  if (isNeverCache(url)) return;\r\n",
    "\r\n",
    "  // App Router navigation/prefetch payloads may contain authenticated server\r\n",
    "  // component data even though they are not normal HTML navigations.\r\n",
    "  if (isNextFlightRequest(request, url)) return;\r\n",
    "\r\n",
    "  // Native APK fetches critical API data with `cache: \"no-store\"` so the\r\n",
    "  // WebView can't paint stale records while the user expects app-like live\r\n",
    "  // behavior. Let those requests bypass the service worker cache entirely.\r\n",
    "  const cacheControl = request.headers.get('cache-control') || '';\r\n",
    "  if (request.cache === 'no-store' || cacheControl.includes('no-cache')) return;\r\n",
    "\r\n",
    "  // Hashed Next.js static assets — cache-first, they're immutable.\r\n",
    "  if (isStaticAsset(url)) {\r\n",
    "    event.respondWith(cacheFirst(request, STATIC_CACHE));\r\n",
    "    return;\r\n",
    "  }\r\n",
    "\r\n",
    "  // Icons / manifest — stale-while-revalidate.\r\n",
    "  if (isPrecached(url)) {\r\n",
    "    event.respondWith(staleWhileRevalidate(request, STATIC_CACHE));\r\n",
    "    return;\r\n",
    "  }\r\n",
    "\r\n",
    "  // API GETs can contain authenticated system data. Never cache them in the\r\n",
    "  // service worker: cache keys are URL-only and a shared device can switch\r\n",
    "  // accounts. The user-scoped SWR cache is the safe fast-data layer.\r\n",
    "  if (isApiGet(request, url)) {\r\n",
    "    return;\r\n",
    "  }\r\n",
    "\r\n",
    "  // HTML navigations use the network and fall back only to a public offline\r\n",
    "  // shell. We never cache dashboard HTML with the user's session\r\n",
    "  // data — caching it could leak one user's view to another on a shared\r\n",
    "  // device. Next.js Link prefetch + the API/static caches above already\r\n",
    "  // make navigations feel instant.\r\n",
    "  if (isNavigationRequest(request)) {\r\n",
    "    event.respondWith(\r\n",
    "      fetch(request).catch(async () =>\r\n",
    "        (await caches.match('/offline.html')) || Response.error()\r\n",
    "      )\r\n",
    "    );\r\n",
    "    return;\r\n",
    "  }\r\n",
    "\r\n",
    "  // No generic runtime cache: unclassified Next.js responses may be private.\r\n",
    "  return;\r\n",
    "});\r\n",
);
// Mirrors `public/offline.html` (keep the two in sync). One deliberate
// divergence from the @821035d bytes: the retry is a native GET form
// (`action=""` resubmits to the current URL, i.e. reloads) instead of an
// inline `onclick`, so the page needs no script under the global CSP
// `script-src 'self'` (see `crate::CONTENT_SECURITY_POLICY`).
const OFFLINE_HTML: &str = concat!(
    "<!doctype html>\r\n",
    "<html lang=\"pt-BR\">\r\n",
    "  <head>\r\n",
    "    <meta charset=\"utf-8\" />\r\n",
    "    <meta name=\"viewport\" content=\"width=device-width,initial-scale=1,viewport-fit=cover\" />\r\n",
    "    <meta name=\"theme-color\" content=\"#141020\" />\r\n",
    "    <title>Solara - sem conexão</title>\r\n",
    "    <style>\r\n",
    "      :root { color-scheme: dark; font-family: system-ui, sans-serif; background: #141020; color: #f7f3ff; }\r\n",
    "      body { min-height: 100dvh; margin: 0; display: grid; place-items: center; padding: 24px; box-sizing: border-box; text-align: center; }\r\n",
    "      main { max-width: 360px; }\r\n",
    "      .mark { width: 56px; height: 56px; margin: 0 auto 24px; border-radius: 50%; background: #8b5cf6; box-shadow: 0 0 48px #8b5cf688; }\r\n",
    "      h1 { margin: 0 0 12px; font-size: 1.5rem; }\r\n",
    "      p { margin: 0 0 24px; color: #cfc5df; line-height: 1.55; }\r\n",
    "      button { min-height: 48px; border: 0; border-radius: 999px; padding: 0 24px; background: #8b5cf6; color: white; font: inherit; font-weight: 700; }\r\n",
    "    </style>\r\n",
    "  </head>\r\n",
    "  <body>\r\n",
    "    <main>\r\n",
    "      <div class=\"mark\" aria-hidden=\"true\"></div>\r\n",
    "      <h1>Você está sem conexão</h1>\r\n",
    "      <p>Seus dados privados não ficam salvos nesta tela. Reconecte-se para continuar na Solara.</p>\r\n",
    "      <form method=\"get\" action=\"\">\r\n",
    "        <button type=\"submit\">Tentar novamente</button>\r\n",
    "      </form>\r\n",
    "    </main>\r\n",
    "  </body>\r\n",
    "</html>\r\n",
);

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/manifest.json", get(manifest_json))
        .route("/icons/{filename}", get(manifest_icon))
        .route("/service-worker.js", get(service_worker_js))
        .route("/pwa-register.js", get(register_worker_js))
        .route("/import-upload.js", get(import_upload_js))
        .route("/push-subscribe.js", get(push_subscribe_js))
        .route("/front-history-tz.js", get(front_history_tz_js))
        .route("/front-draft.js", get(front_draft_js))
        .route("/offline.html", get(offline_html))
        // Redirect-only entry points (see module docs): `/` and `/login`
        // localize, `/chat` and `/{locale}/chat` are the legacy shortcut.
        // The generic per-request logic still decides; these handlers are
        // terminal, so a pass-through decision answers 404.
        .route("/", any(locale_redirect_or_404))
        .route("/login", any(locale_redirect_or_404))
        .route("/chat", any(locale_redirect_or_404))
        .route("/{locale}/chat", any(locale_redirect_or_404))
}

/// Outcome of [`decide_locale`] for one request, mirroring `middleware.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocaleDecision {
    /// The TS matcher (`middleware.ts:74-78`) excludes this path, so the
    /// middleware never runs: static assets, files with a dot, etc.
    Excluded,
    /// 307 redirect to `location`, setting the locale cookie to `language`.
    /// Legacy `/chat` redirects drop the query string (TS behavior).
    Redirect {
        location: String,
        language: &'static str,
    },
    /// Next handler runs. `language` is the path locale when present (TS
    /// sets the locale cookie on the response in that case);
    /// `pathname_without_language` is the TS rewrite target (`/` when the
    /// path was just `/{locale}`).
    PassThrough {
        language: Option<&'static str>,
        pathname_without_language: String,
    },
}

/// TS `isLanguage` (`lib/i18n.ts:15-17`): exact, case-sensitive match.
pub fn is_language(value: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .copied()
        .find(|language| *language == value)
}

/// TS `getLanguageFromPathname` (`lib/i18n.ts:56-75`).
pub fn language_from_pathname(pathname: &str) -> (Option<&'static str>, String) {
    let mut segments = pathname.split('/').filter(|segment| !segment.is_empty());
    let Some(maybe_language) = segments.next() else {
        return (
            None,
            if pathname.is_empty() {
                "/".to_owned()
            } else {
                pathname.to_owned()
            },
        );
    };
    let Some(language) = is_language(maybe_language) else {
        return (
            None,
            if pathname.is_empty() {
                "/".to_owned()
            } else {
                pathname.to_owned()
            },
        );
    };
    let rest = segments.collect::<Vec<_>>().join("/");
    let without = if rest.is_empty() {
        "/".to_owned()
    } else {
        format!("/{rest}")
    };
    (Some(language), without)
}

/// TS `localizePathname` (`lib/i18n.ts:77-81`): strips any existing locale
/// prefix, then prepends `language`; root localizes to `/{language}`.
pub fn localize_pathname(pathname: &str, language: &str) -> String {
    let (_, without) = language_from_pathname(pathname);
    if without == "/" {
        format!("/{language}")
    } else {
        format!("/{language}{without}")
    }
}

/// TS `normalizePreferredLanguage` (`lib/i18n.ts:19-29`): trimmed/lowercased
/// prefix match (`pt*` -> `pt-BR`, `es*` -> `es`, `en*` -> `en`).
pub fn normalize_preferred_language(value: &str) -> Option<&'static str> {
    if value.is_empty() {
        return None;
    }
    let normalized = value.trim().to_lowercase();
    if normalized.is_empty() {
        return None;
    }
    if normalized.starts_with("pt") {
        Some("pt-BR")
    } else if normalized.starts_with("es") {
        Some("es")
    } else if normalized.starts_with("en") {
        Some("en")
    } else {
        // Unreachable for the supported codes (all match a prefix above),
        // kept to mirror TS exactly: exact-match check on the raw value.
        is_language(value)
    }
}

/// TS `detectLanguageFromAcceptLanguage` (`lib/i18n.ts:31-54`): highest
/// q-weight matching candidate wins (stable for ties), else the default.
/// Non-finite q values (`q=abc`, `q=1e999`) count as weight 1, like TS.
pub fn detect_language_from_accept_language(header_value: Option<&str>) -> &'static str {
    let Some(header_value) = header_value.filter(|value| !value.is_empty()) else {
        return DEFAULT_LANGUAGE;
    };
    let mut candidates: Vec<(String, f64)> = header_value
        .split(',')
        .map(|entry| {
            let mut parts = entry.trim().split(';');
            let tag = parts.next().unwrap_or_default().to_owned();
            let parsed = parts
                .next()
                .map(str::trim)
                .filter(|q_value| q_value.starts_with("q="))
                .map(|q_value| parse_js_float(&q_value[2..]));
            let weight = match parsed {
                Some(weight) if weight.is_finite() => weight,
                _ => 1.0,
            };
            (tag, weight)
        })
        .collect();
    candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
    for (tag, _) in &candidates {
        if let Some(language) = normalize_preferred_language(tag) {
            return language;
        }
    }
    DEFAULT_LANGUAGE
}

/// JS `Number.parseFloat`: leading numeric prefix, `NaN` when none.
fn parse_js_float(raw: &str) -> f64 {
    let text = raw.trim_start();
    let bytes = text.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    let mut digits = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    // Exponent is consumed only when digits follow the optional sign.
    let mut end = index;
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut exponent_end = index + 1;
        if exponent_end < bytes.len()
            && (bytes[exponent_end] == b'+' || bytes[exponent_end] == b'-')
        {
            exponent_end += 1;
        }
        let digits_start = exponent_end;
        while exponent_end < bytes.len() && bytes[exponent_end].is_ascii_digit() {
            exponent_end += 1;
        }
        if exponent_end > digits_start {
            end = exponent_end;
        }
    }
    text[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// TS matcher (`middleware.ts:74-78`):
/// `'/((?!_next/static|_next/image|favicon.ico|manifest.json|.*\\..*).*)'`.
pub fn middleware_excludes(pathname: &str) -> bool {
    let path = pathname.strip_prefix('/').unwrap_or(pathname);
    path.starts_with("_next/static")
        || path.starts_with("_next/image")
        || path.starts_with("favicon.ico")
        || path.starts_with("manifest.json")
        || path.contains('.')
}

/// The full `middleware.ts:12-45` decision for one request, without I/O.
/// `cookie_locale` is the raw `solara.locale` cookie value, if any.
pub fn decide_locale(
    pathname: &str,
    query: Option<&str>,
    cookie_locale: Option<&str>,
    accept_language: Option<&str>,
) -> LocaleDecision {
    if middleware_excludes(pathname) {
        return LocaleDecision::Excluded;
    }
    let (path_language, pathname_without_language) = language_from_pathname(pathname);
    // TS: `pathname.startsWith('/api') || pathnameWithoutLanguage.startsWith('/api')`
    // (prefix, so `/apix` counts as an API path too — preserved as-is).
    let is_api_path = pathname.starts_with("/api") || pathname_without_language.starts_with("/api");
    let is_legacy_chat = pathname_without_language == "/chat";

    if is_legacy_chat || (path_language.is_none() && !is_api_path) {
        // TS: `pathLanguage ?? cookie ?? detect(...)`, then `|| DEFAULT`.
        // detect already falls back to the default, so `unwrap_or_else`
        // below never actually triggers; it mirrors the TS shape.
        let redirect_language = path_language
            .or_else(|| cookie_locale.and_then(is_language))
            .unwrap_or_else(|| detect_language_from_accept_language(accept_language));
        let mut location = localize_pathname(
            if is_legacy_chat { "/" } else { pathname },
            redirect_language,
        );
        if !is_legacy_chat && let Some(query) = query.filter(|query| !query.is_empty()) {
            location.push('?');
            location.push_str(query);
        }
        return LocaleDecision::Redirect {
            location,
            language: redirect_language,
        };
    }

    LocaleDecision::PassThrough {
        language: path_language,
        pathname_without_language,
    }
}

/// `Set-Cookie` value TS sets on redirect and localized pass-through
/// (`middleware.ts:32-37,48-53`); `Secure` only in production.
pub fn locale_cookie_header(language: &str, secure: bool) -> String {
    let mut cookie = format!(
        "{LANGUAGE_COOKIE_KEY}={language}; Path=/; Max-Age={LOCALE_COOKIE_MAX_AGE}; SameSite=Lax"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn cookie_secure_from_env() -> bool {
    std::env::var("NODE_ENV").is_ok_and(|value| value == "production")
}

fn locale_cookie_from_headers(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(value) = value.to_str() else {
            continue;
        };
        for pair in value.split(';') {
            if let Some((name, cookie_value)) = pair.trim().split_once('=')
                && name.trim() == LANGUAGE_COOKIE_KEY
            {
                return Some(cookie_value.trim().to_owned());
            }
        }
    }
    None
}

fn accept_language_from_headers(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

fn decide_for_request(pathname: &str, query: Option<&str>, headers: &HeaderMap) -> LocaleDecision {
    decide_locale(
        pathname,
        query,
        locale_cookie_from_headers(headers).as_deref(),
        accept_language_from_headers(headers).as_deref(),
    )
}

fn redirect_response(location: &str, language: &str, secure: bool) -> Response {
    let mut response = StatusCode::TEMPORARY_REDIRECT.into_response();
    if let Ok(location) = HeaderValue::from_str(location) {
        response.headers_mut().insert(header::LOCATION, location);
    }
    if let Ok(cookie) = HeaderValue::from_str(&locale_cookie_header(language, secure)) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

fn shell_response(body: &'static str, content_type: &'static str) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=0, must-revalidate"),
    );
    (StatusCode::OK, headers, body).into_response()
}

async fn manifest_icon(axum::extract::Path(filename): axum::extract::Path<String>) -> Response {
    let bytes: &'static [u8] = match filename.as_str() {
        "icon-192.png" => include_bytes!("../assets/icons/icon-192.png"),
        "icon-512.png" => include_bytes!("../assets/icons/icon-512.png"),
        "maskable-512.png" => include_bytes!("../assets/icons/maskable-512.png"),
        "apple-touch-icon.png" => include_bytes!("../assets/icons/apple-touch-icon.png"),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, "image/png")], bytes).into_response()
}

/// GET /manifest.json — exact `public/manifest.json` bytes.
async fn manifest_json() -> Response {
    shell_response(MANIFEST_JSON, "application/json")
}

/// GET /service-worker.js — exact `public/service-worker.js` bytes.
async fn service_worker_js() -> Response {
    shell_response(SERVICE_WORKER_JS, "text/javascript; charset=utf-8")
}

async fn register_worker_js() -> Response {
    shell_response(
        "if ('serviceWorker' in navigator) { navigator.serviceWorker.register('/service-worker.js').catch(() => {}); }",
        "text/javascript; charset=utf-8",
    )
}

async fn import_upload_js() -> Response {
    shell_response(
        include_str!("import-upload.js"),
        "text/javascript; charset=utf-8",
    )
}

/// GET /push-subscribe.js — Web Push opt-in for the notification settings
/// page (see the file header); external 'self' script like import-upload.js.
async fn push_subscribe_js() -> Response {
    shell_response(
        include_str!("push-subscribe.js"),
        "text/javascript; charset=utf-8",
    )
}

/// GET /front-history-tz.js — local-timezone conversion for the retroactive
/// front-history datetime-local inputs (see the file header). External
/// 'self' script like import-upload.js; no inline handler anywhere.
async fn front_history_tz_js() -> Response {
    shell_response(
        include_str!("front-history-tz.js"),
        "text/javascript; charset=utf-8",
    )
}

/// GET /front-draft.js — sessionStorage recovery of the SSR front-editor
/// draft after a failed (e.g. offline) submit (see the file header).
async fn front_draft_js() -> Response {
    shell_response(
        include_str!("front-draft.js"),
        "text/javascript; charset=utf-8",
    )
}

/// GET /offline.html — mirrors `public/offline.html` (SW fallback); the
/// retry is a native GET form, no inline script (see [`OFFLINE_HTML`]).
async fn offline_html() -> Response {
    shell_response(OFFLINE_HTML, "text/html; charset=utf-8")
}

/// Terminal handler for the explicit redirect-only routes: redirects when
/// the decision says so, otherwise 404 (setting the locale cookie TS would
/// set on a localized pass-through). With [`locale_middleware`] applied
/// these paths never reach here unlocalized.
async fn locale_redirect_or_404(uri: Uri, headers: HeaderMap) -> Response {
    match decide_for_request(uri.path(), uri.query(), &headers) {
        LocaleDecision::Redirect { location, language } => {
            redirect_response(&location, language, cookie_secure_from_env())
        }
        LocaleDecision::PassThrough {
            language: Some(language),
            ..
        } => {
            let mut response = StatusCode::NOT_FOUND.into_response();
            if let Ok(cookie) =
                HeaderValue::from_str(&locale_cookie_header(language, cookie_secure_from_env()))
            {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            response
        }
        LocaleDecision::PassThrough { language: None, .. } | LocaleDecision::Excluded => {
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

/// Axum middleware mirroring `middleware.ts` end to end: matcher-excluded
/// and API paths pass through untouched, unlocalized paths and legacy
/// `/chat` (localized or not) get the 307 + locale cookie, localized paths
/// pass through with the locale cookie appended (append, never insert, so
/// a downstream `Set-Cookie` such as the session cookie is preserved).
/// The URI is intentionally not rewritten (see module docs).
#[allow(dead_code)] // wiring point for the orchestrator (see module docs)
pub async fn locale_middleware(request: Request, next: Next) -> Response {
    let pathname = request.uri().path().to_owned();
    let query = request.uri().query().map(ToOwned::to_owned);
    match decide_for_request(&pathname, query.as_deref(), request.headers()) {
        LocaleDecision::Redirect { location, language } => {
            redirect_response(&location, language, cookie_secure_from_env())
        }
        LocaleDecision::PassThrough {
            language: Some(language),
            ..
        } => {
            let mut response = next.run(request).await;
            if let Ok(cookie) =
                HeaderValue::from_str(&locale_cookie_header(language, cookie_secure_from_env()))
            {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            response
        }
        LocaleDecision::PassThrough { language: None, .. } | LocaleDecision::Excluded => {
            next.run(request).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redirect(
        pathname: &str,
        query: Option<&str>,
        cookie: Option<&str>,
        accept: Option<&str>,
    ) -> (String, &'static str) {
        match decide_locale(pathname, query, cookie, accept) {
            LocaleDecision::Redirect { location, language } => (location, language),
            other => panic!("expected redirect for {pathname}, got {other:?}"),
        }
    }

    // --- legacy /chat shortcut (lib/__tests__/legacy-chat-shortcut.test.ts) ---

    #[test]
    fn legacy_chat_opens_home_in_accept_language_and_drops_query() {
        assert_eq!(
            redirect("/chat", Some("source=shortcut"), None, Some("pt-BR")),
            ("/pt-BR".to_owned(), "pt-BR")
        );
    }

    #[test]
    fn localized_legacy_chat_keeps_explicit_language_and_drops_query() {
        assert_eq!(
            redirect("/es/chat", Some("source=shortcut"), None, None),
            ("/es".to_owned(), "es")
        );
        // Path locale beats cookie (TS `pathLanguage ?? cookie ?? detect`).
        assert_eq!(
            redirect("/en/chat", None, Some("pt-BR"), Some("es")),
            ("/en".to_owned(), "en")
        );
    }

    #[test]
    fn legacy_chat_trailing_slash_asymmetry_matches_ts() {
        // Unlocalized `/chat/` is not `/chat` (no legacy), so it localizes
        // in place; localized `/es/chat/` strips to `/chat` and is legacy.
        assert_eq!(
            redirect("/chat/", None, None, Some("es")),
            ("/es/chat/".to_owned(), "es")
        );
        assert_eq!(
            redirect("/es/chat/", None, None, None),
            ("/es".to_owned(), "es")
        );
    }

    #[test]
    fn notification_shortcut_keeps_query() {
        assert_eq!(
            redirect(
                "/notifications",
                Some("source=shortcut"),
                None,
                Some("pt-BR")
            ),
            ("/pt-BR/notifications?source=shortcut".to_owned(), "pt-BR")
        );
    }

    // --- locale detection order: path > cookie > Accept-Language > default ---

    #[test]
    fn detection_order_cookie_then_header_then_default() {
        assert_eq!(redirect("/", None, Some("es"), Some("pt-BR")).1, "es");
        assert_eq!(redirect("/", None, Some("fr"), Some("pt-BR")).1, "pt-BR");
        assert_eq!(redirect("/login", None, None, None).1, "en");
        assert_eq!(redirect("/login", None, Some("pt-BR"), None).1, "pt-BR");
    }

    #[test]
    fn unlocalized_paths_localize_preserving_query() {
        assert_eq!(redirect("/", None, None, None).0, "/en");
        assert_eq!(
            redirect("/login", Some("next=/en/notes"), None, Some("es")).0,
            "/es/login?next=/en/notes"
        );
        assert_eq!(
            redirect("/members", None, None, Some("pt")).0,
            "/pt-BR/members"
        );
        // Unsupported first segment is just a path segment to TS.
        assert_eq!(redirect("/fr/login", None, None, None).0, "/en/fr/login");
    }

    #[test]
    fn accept_language_weight_and_normalization_match_ts() {
        // First *supported* candidate by weight; unsupported tags skipped.
        assert_eq!(
            detect_language_from_accept_language(Some("fr-FR, es;q=0.9, en;q=0.8")),
            "es"
        );
        // Higher q beats document order.
        assert_eq!(
            detect_language_from_accept_language(Some("en;q=0.5, pt;q=0.9")),
            "pt-BR"
        );
        // Equal weights keep document order (stable sort).
        assert_eq!(
            detect_language_from_accept_language(Some("es;q=0.9, pt;q=0.9")),
            "es"
        );
        // TS: absent q is 1; unparsable/overflowing q is also 1 (isFinite guard).
        assert_eq!(
            detect_language_from_accept_language(Some("pt;q=0.9, es;q=abc")),
            "es"
        );
        assert_eq!(
            detect_language_from_accept_language(Some("pt;q=0.9, es;q=1e999")),
            "es"
        );
        assert_eq!(
            detect_language_from_accept_language(Some("es;q=0.9x, pt;q=0.95")),
            "pt-BR"
        );
        // Normalization is trim+lowercase prefix based.
        assert_eq!(detect_language_from_accept_language(Some("PT-BR")), "pt-BR");
        assert_eq!(detect_language_from_accept_language(Some("es-MX")), "es");
        assert_eq!(detect_language_from_accept_language(Some("de-DE")), "en");
        assert_eq!(detect_language_from_accept_language(None), "en");
        assert_eq!(detect_language_from_accept_language(Some("")), "en");
        assert_eq!(normalize_preferred_language(" pt-PT "), Some("pt-BR"));
        assert_eq!(normalize_preferred_language("fr"), None);
        assert_eq!(normalize_preferred_language(""), None);
    }

    // --- pass-through and exclusions ---

    #[test]
    fn localized_and_api_paths_pass_through() {
        assert_eq!(
            decide_locale("/en/login", None, Some("es"), None),
            LocaleDecision::PassThrough {
                language: Some("en"),
                pathname_without_language: "/login".to_owned(),
            }
        );
        assert_eq!(
            decide_locale("/pt-BR", None, None, None),
            LocaleDecision::PassThrough {
                language: Some("pt-BR"),
                pathname_without_language: "/".to_owned(),
            }
        );
        for api_path in ["/api/notes", "/api/auth/login", "/apix"] {
            assert_eq!(
                decide_locale(api_path, None, None, Some("pt-BR")),
                LocaleDecision::PassThrough {
                    language: None,
                    pathname_without_language: api_path.to_owned(),
                },
                "{api_path}"
            );
        }
        // Localized API path: TS pass-through (rewrite strips the locale).
        assert_eq!(
            decide_locale("/es/api/notes", None, None, None),
            LocaleDecision::PassThrough {
                language: Some("es"),
                pathname_without_language: "/api/notes".to_owned(),
            }
        );
    }

    #[test]
    fn matcher_excludes_assets_and_dotted_paths() {
        for path in [
            "/manifest.json",
            "/service-worker.js",
            "/offline.html",
            "/favicon.ico",
            "/icons/icon-192.png",
            "/_next/static/chunks/main.js",
            "/_next/image/abc",
            "/en/foo.bar",
            "/.well-known/assetlinks.json",
        ] {
            assert!(middleware_excludes(path), "{path}");
            assert_eq!(
                decide_locale(path, None, None, None),
                LocaleDecision::Excluded,
                "{path}"
            );
        }
        for path in [
            "/",
            "/login",
            "/chat",
            "/en/login",
            "/api/notes",
            "/pt-BR/members",
        ] {
            assert!(!middleware_excludes(path), "{path}");
        }
    }

    // --- pathname helpers (lib/i18n.ts; also localized-navigation cases) ---

    #[test]
    fn pathname_helpers_match_ts() {
        assert_eq!(
            language_from_pathname("/en/front/history"),
            (Some("en"), "/front/history".to_owned())
        );
        assert_eq!(
            language_from_pathname("/pt-BR"),
            (Some("pt-BR"), "/".to_owned())
        );
        assert_eq!(
            language_from_pathname("/members"),
            (None, "/members".to_owned())
        );
        assert_eq!(language_from_pathname(""), (None, "/".to_owned()));
        assert_eq!(
            language_from_pathname("/EN/login"),
            (None, "/EN/login".to_owned())
        );
        assert_eq!(localize_pathname("/members", "pt-BR"), "/pt-BR/members");
        assert_eq!(
            localize_pathname("/en/front/history", "es"),
            "/es/front/history"
        );
        assert_eq!(localize_pathname("/", "en"), "/en");
        assert_eq!(localize_pathname("/es", "pt-BR"), "/pt-BR");
    }

    #[test]
    fn locale_cookie_matches_ts_attributes() {
        assert_eq!(
            locale_cookie_header("pt-BR", false),
            "solara.locale=pt-BR; Path=/; Max-Age=31536000; SameSite=Lax"
        );
        assert_eq!(
            locale_cookie_header("es", true),
            "solara.locale=es; Path=/; Max-Age=31536000; SameSite=Lax; Secure"
        );
    }

    #[test]
    fn embedded_shell_files_carry_ts_contract_markers() {
        // Mirrors public/__tests__/service-worker.test.ts assertions.
        assert!(MANIFEST_JSON.contains("\"name\": \"Solara Plural\""));
        assert!(MANIFEST_JSON.contains("\"start_url\": \"/?source=pwa\""));
        assert!(SERVICE_WORKER_JS.contains("const VERSION = 'solara-v12';"));
        assert!(SERVICE_WORKER_JS.contains("caches.match('/offline.html')"));
        assert!(SERVICE_WORKER_JS.contains("url.searchParams.has('_rsc')"));
        assert!(!SERVICE_WORKER_JS.contains("RUNTIME_CACHE"));
        assert!(OFFLINE_HTML.contains("Seus dados privados não ficam salvos nesta tela."));
        // Offline retry without inline script (CSP `script-src 'self'`):
        // a native GET form to the current URL reloads the page.
        assert!(!OFFLINE_HTML.contains("onclick"));
        assert!(OFFLINE_HTML.contains("<form method=\"get\" action=\"\">"));
        assert!(OFFLINE_HTML.contains("Tentar novamente"));
        // Web Push opt-in script (served at /push-subscribe.js): same
        // subscribe + token/test shapes as lib/notifications/browser.ts.
        let push_js = include_str!("push-subscribe.js");
        assert!(push_js.contains("pushManager.subscribe"));
        assert!(push_js.contains("userVisibleOnly: true"));
        assert!(push_js.contains("/api/notifications/tokens"));
        assert!(push_js.contains("/api/notifications/test"));
        assert!(push_js.contains("web_push_not_configured"));
    }

    #[tokio::test]
    async fn manifest_icons_are_pngs_on_the_full_router() {
        use tower::ServiceExt;

        let app = crate::app(crate::lazy_pool("postgres://localhost:1/test").unwrap());
        let manifest: serde_json::Value = serde_json::from_str(MANIFEST_JSON).unwrap();
        for icon in manifest["icons"].as_array().unwrap() {
            let uri = icon["src"].as_str().unwrap();
            let request = Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
            let bytes = axum::body::to_bytes(response.into_body(), 65536)
                .await
                .unwrap();
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    #[tokio::test]
    async fn shell_handlers_serve_types_and_cache_policy() {
        let manifest = manifest_json().await;
        assert_eq!(manifest.status(), StatusCode::OK);
        assert_eq!(manifest.headers()["content-type"], "application/json");
        assert_eq!(
            manifest.headers()["cache-control"],
            "public, max-age=0, must-revalidate"
        );

        let worker = service_worker_js().await;
        assert_eq!(worker.status(), StatusCode::OK);
        assert_eq!(
            worker.headers()["content-type"],
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            worker.headers()["cache-control"],
            "public, max-age=0, must-revalidate"
        );

        let offline = offline_html().await;
        assert_eq!(
            offline.headers()["content-type"],
            "text/html; charset=utf-8"
        );

        let push_script = push_subscribe_js().await;
        assert_eq!(push_script.status(), StatusCode::OK);
        assert_eq!(
            push_script.headers()["content-type"],
            "text/javascript; charset=utf-8"
        );
    }

    #[tokio::test]
    async fn legacy_chat_handler_redirects_307_with_cookie_and_no_query() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_LANGUAGE, HeaderValue::from_static("pt-BR"));
        let uri: Uri = "/chat?source=shortcut".parse().unwrap();
        let response = locale_redirect_or_404(uri, headers).await;
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers()["location"], "/pt-BR");
        assert!(
            response.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .contains("solara.locale=pt-BR")
        );
    }

    #[test]
    fn routes_construct_without_panic() {
        let _router = routes();
    }
}
