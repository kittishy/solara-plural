//! Dual-mode entry: module ownership and app construction for both the
//! local binary (`src/main.rs`, `cargo run -p solara-server`) and the
//! hosted Vercel Rust Function entry (`../api/index.rs`).
//!
//! Local behaviour is unchanged: `/health` always exists, DB routes only
//! appear when `SOLARA_RUST_DATABASE_URL` is set, and the pool is connected
//! eagerly at boot in the binary (see [`eager_pool`]). The serverless path
//! uses [`lazy_pool_with`]/[`lazy_pool`]: `connect_lazy_with` opens no
//! connection at import/instance boot — the first query pays the connect.
//!
//! Serverless pool sizing: [`SERVERLESS_MAX_CONNECTIONS`] = 1 connection
//! per Function instance. Per docs/rust/HOSTING_SPIKE.md §3.5/§5.3(10),
//! Supabase Nano's shared pooler defaults to 15 backend connections, so
//! the local pool size of 3 saturates it after 5 warm instances while 1
//! allows ~15; the instance count is not controllable from the app.

mod account_deletion;
mod account_profile;
mod account_type;
mod admin_content_http;
mod admin_pages_http;
mod admin_users_http;
mod api;
mod assetlinks_http;
mod auth_http;
mod cron_http;
mod custom_fields_http;
mod export_http;
mod friends_http;
mod front_history_http;
mod front_http;
mod import_http;
mod member_sync_http;
mod members_http;
mod notes_http;
mod notifications_http;
mod notifications_stream_http;
mod pages_friend_http;
mod pages_front_http;
mod pages_home_http;
mod pages_members_http;
mod pages_social_http;
mod password_reset;
mod preview;
mod push_tokens_http;
mod sharing_http;
mod shell_http;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

/// BK-1 (docs/rust/SECURITY_REVIEW.md): page security headers, ported from
/// the TS `next.config.mjs` set and tightened to what the Leptos SSR shell
/// actually emits.
///
/// `'unsafe-inline'` in `script-src` is required by exactly one inline
/// handler: the offline fallback page's retry button
/// (`rust/server/src/shell_http.rs`, `onclick="location.reload()"`). No SSR
/// page emits a `<script>` element (verified by grep over `rust/ui/src` and
/// `rust/server/src` — hits are test fixtures asserting escaping only), so
/// this is the only concession; remove it together with that `onclick`.
/// `style-src 'unsafe-inline'` is required by the inline `<style>` block in
/// `rust/ui/src/lib.rs` (every SSR page) and `style=` attributes in the
/// friend/home/social views.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
const STRICT_TRANSPORT_SECURITY: &str = "max-age=31536000; includeSubDomains";
const X_FRAME_OPTIONS: &str = "DENY";
const REFERRER_POLICY: &str = "same-origin";
const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=()";
const CROSS_ORIGIN_OPENER_POLICY: &str = "same-origin";

static PERMISSIONS_POLICY_NAME: HeaderName = HeaderName::from_static("permissions-policy");
static CROSS_ORIGIN_OPENER_POLICY_NAME: HeaderName =
    HeaderName::from_static("cross-origin-opener-policy");

async fn private_response(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    // Handlers that set an explicit Cache-Control (shell statics, TS cache
    // tiers on GETs) win; everything else defaults to private.
    if !response.headers().contains_key(header::CACHE_CONTROL) {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // BK-1: security headers on every response (pages, APIs, shell statics,
    // and the BK-3 415s, since this middleware wraps the gate below).
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (header::STRICT_TRANSPORT_SECURITY, STRICT_TRANSPORT_SECURITY),
        (header::X_FRAME_OPTIONS, X_FRAME_OPTIONS),
        (header::REFERRER_POLICY, REFERRER_POLICY),
        (PERMISSIONS_POLICY_NAME.clone(), PERMISSIONS_POLICY),
        (
            CROSS_ORIGIN_OPENER_POLICY_NAME.clone(),
            CROSS_ORIGIN_OPENER_POLICY,
        ),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

/// `application/json` media type, allowing parameters (`;charset=utf-8`).
fn is_json_content_type(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
}

/// BK-3: pure decision for the content-type gate — reject iff a mutating
/// `/api/*` request carries a body whose declared `Content-Type` is present
/// and not JSON. Bodyless mutations (admin password reset, read-all, cancel
/// deletion) and requests without a `Content-Type` pass through untouched;
/// the handlers remain responsible for parsing what they accept.
fn should_reject_non_json_body(
    method: &Method,
    path: &str,
    content_type: Option<&str>,
    has_body: bool,
) -> bool {
    if !matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return false;
    }
    if path != "/api" && !path.starts_with("/api/") {
        return false;
    }
    if !has_body {
        return false;
    }
    content_type.is_some_and(|value| !is_json_content_type(value))
}

async fn json_content_type_gate(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let headers = request.headers();
    let has_body = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .is_some_and(|length| length > 0)
        || headers.contains_key(header::TRANSFER_ENCODING);
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    if should_reject_non_json_body(&method, &path, content_type.as_deref(), has_body) {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Json(serde_json::json!({"success":false,"error":"Unsupported Media Type"})),
        )
            .into_response();
    }
    next.run(request).await
}

/// BK-2 (partial): bind host from `SOLARA_BIND_HOST`, defaulting to loopback.
pub fn bind_host_from(value: Option<&str>) -> String {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_owned(),
        None => "127.0.0.1".to_owned(),
    }
}

/// BK-2 (partial): bind port from `PORT`, defaulting to the dev port.
pub fn bind_port_from(value: Option<&str>) -> u16 {
    value
        .and_then(|value| value.trim().parse::<u16>().ok())
        .unwrap_or(39180)
}

/// Pure decision for `SOLARA_PG_STATEMENT_CACHE`: only the exact value
/// `off` (trimmed, case-insensitive) disables sqlx's per-connection
/// statement cache. Everything else (including unset) keeps the default
/// capacity of 100, i.e. today's local/direct behaviour. The env exists
/// for Supabase Supavisor transaction mode (port 6543), which does not
/// support prepared statements across transactions — see
/// docs/rust/HOSTING_SPIKE.md §3.5.
pub fn statement_cache_off_from(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim().eq_ignore_ascii_case("off"))
}

fn statement_cache_off_from_env() -> bool {
    statement_cache_off_from(std::env::var("SOLARA_PG_STATEMENT_CACHE").ok().as_deref())
}

/// Parse `url` into connect options, applying `statement_cache_capacity(0)`
/// when `statement_cache_off` (capacity 0 disables the cache: sqlx checks
/// `StatementCache::is_enabled()` before inserting). An explicit
/// `statement-cache-capacity` in the URL is respected unless off is set.
pub fn pg_connect_options(
    url: &str,
    statement_cache_off: bool,
) -> Result<PgConnectOptions, sqlx::Error> {
    let options: PgConnectOptions = url.parse()?;
    if statement_cache_off {
        Ok(options.statement_cache_capacity(0))
    } else {
        Ok(options)
    }
}

fn pg_connect_options_from_env(url: &str) -> Result<PgConnectOptions, sqlx::Error> {
    pg_connect_options(url, statement_cache_off_from_env())
}

/// Local binary pool: eager connect, max 3 connections, as before the
/// lib split. Only called by `main.rs` when the URL env is set.
pub async fn eager_pool(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(3)
        .connect_with(pg_connect_options_from_env(url)?)
        .await
}

/// Serverless pool size (see module docs): 1 connection per instance.
pub const SERVERLESS_MAX_CONNECTIONS: u32 = 1;

/// Lazy pool from an explicit statement-cache decision (tests, explicit
/// wiring): parses the URL but opens no connection.
pub fn lazy_pool_with(url: &str, statement_cache_off: bool) -> Result<PgPool, sqlx::Error> {
    Ok(PgPoolOptions::new()
        .max_connections(SERVERLESS_MAX_CONNECTIONS)
        .connect_lazy_with(pg_connect_options(url, statement_cache_off)?))
}

/// Lazy pool honouring `SOLARA_PG_STATEMENT_CACHE` from the environment.
pub fn lazy_pool(url: &str) -> Result<PgPool, sqlx::Error> {
    lazy_pool_with(url, statement_cache_off_from_env())
}

/// `/health` only — the always-on route, identical with and without a DB.
pub fn health_router() -> Router {
    Router::new().route("/health", get(|| async { "ok" }))
}

/// Full DB-backed merge chain (state bound, locale middleware scoped to
/// these routes only, so `/health` stays unlocalized) — exactly the chain
/// `main.rs` built inline before the split.
pub fn routes(pool: PgPool) -> Router {
    auth_http::routes()
        .merge(account_type::routes())
        .merge(members_http::routes())
        .merge(notes_http::routes())
        .merge(
            account_profile::routes()
                .layer(DefaultBodyLimit::max(account_profile::REQUIRED_BODY_LIMIT)),
        )
        .merge(password_reset::routes())
        .merge(account_deletion::routes())
        .merge(custom_fields_http::routes())
        .merge(front_http::routes())
        .merge(pages_home_http::routes())
        .merge(pages_members_http::routes())
        .merge(pages_friend_http::routes())
        .merge(pages_front_http::routes())
        .merge(export_http::routes())
        .merge(notifications_http::routes())
        .merge(sharing_http::routes())
        .merge(friends_http::routes())
        .merge(admin_users_http::routes())
        .merge(admin_content_http::routes())
        .merge(admin_pages_http::routes())
        .merge(member_sync_http::routes())
        .merge(pages_social_http::routes())
        .merge(import_http::routes())
        .merge(front_history_http::routes())
        .merge(cron_http::routes())
        .merge(assetlinks_http::routes())
        .merge(push_tokens_http::routes())
        .merge(notifications_stream_http::routes())
        .merge(shell_http::routes())
        .merge(preview::routes())
        .with_state(pool)
        .layer(axum::middleware::from_fn(shell_http::locale_middleware))
}

/// Global layers, in the exact order the local binary applied them:
/// body limit first, then the BK-3 gate inside `private_response` so its
/// 415s also carry the BK-1 headers and nosniff.
fn with_global_layers(router: Router) -> Router {
    router
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::from_fn(json_content_type_gate))
        .layer(middleware::from_fn(private_response))
}

/// Full app for the local binary with a DB: health + DB routes + layers.
pub fn app(pool: PgPool) -> Router {
    with_global_layers(health_router().merge(routes(pool)))
}

/// Full app without a DB (local degraded mode): health only + layers.
pub fn health_app() -> Router {
    with_global_layers(health_router())
}

/// Serverless app: lazy pool (max [`SERVERLESS_MAX_CONNECTIONS`], no
/// connection at boot) when `SOLARA_RUST_DATABASE_URL` is set, otherwise
/// health-only — mirroring the local binary's no-env behaviour so
/// `/health` works before any DB is configured. A malformed URL also
/// degrades to health-only instead of failing instance boot.
pub fn serverless_app_from_env() -> Router {
    match std::env::var("SOLARA_RUST_DATABASE_URL") {
        Ok(url) => match lazy_pool(&url) {
            Ok(pool) => app(pool),
            Err(_) => health_app(),
        },
        Err(_) => health_app(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn content_type_gate_table() {
        let cases: &[(&str, &str, Option<&str>, bool, bool)] = &[
            // (method, path, content-type, has_body, reject?)
            (
                "POST",
                "/api/members",
                Some("application/json"),
                true,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("application/json; charset=utf-8"),
                true,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("Application/JSON"),
                true,
                false,
            ),
            ("POST", "/api/members", Some("text/plain"), true, true),
            (
                "POST",
                "/api/members",
                Some("application/x-www-form-urlencoded"),
                true,
                true,
            ),
            ("PUT", "/api/members/1", Some("text/plain"), true, true),
            ("PATCH", "/api/members/1", Some("text/plain"), true, true),
            ("DELETE", "/api/members/1", Some("text/plain"), true, true),
            // Bodyless mutations keep working (admin reset, read-all, ...).
            (
                "POST",
                "/api/admin/users/1/reset-password",
                None,
                false,
                false,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("text/plain"),
                false,
                false,
            ),
            // No declared content type: handlers own the parse failure.
            ("POST", "/api/members", None, true, false),
            // Safe methods and non-API paths are untouched.
            ("GET", "/api/members", Some("text/plain"), true, false),
            ("HEAD", "/api/members", Some("text/plain"), true, false),
            ("POST", "/en/login", Some("text/plain"), true, false),
            ("POST", "/api", Some("text/plain"), true, true),
            ("POST", "/apix", Some("text/plain"), true, false),
        ];
        for (method, path, content_type, has_body, reject) in cases {
            let method = method.parse::<Method>().unwrap();
            assert_eq!(
                should_reject_non_json_body(&method, path, *content_type, *has_body),
                *reject,
                "{method} {path} ct={content_type:?} has_body={has_body}"
            );
        }
    }

    #[test]
    fn csp_constant_sanity() {
        assert!(CONTENT_SECURITY_POLICY.contains("default-src 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("frame-ancestors 'none'"));
        assert!(CONTENT_SECURITY_POLICY.contains("base-uri 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("form-action 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("connect-src 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("worker-src 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("manifest-src 'self'"));
        assert!(CONTENT_SECURITY_POLICY.contains("img-src 'self' data: https:"));
        assert!(CONTENT_SECURITY_POLICY.contains("font-src 'self' data:"));
        // Styles: inline <style> (rust/ui/src/lib.rs) + style= attributes.
        assert!(CONTENT_SECURITY_POLICY.contains("style-src 'self' 'unsafe-inline'"));
        // Scripts: 'unsafe-inline' only for the offline page's onclick
        // (rust/server/src/shell_http.rs); no SSR <script> elements exist.
        assert!(CONTENT_SECURITY_POLICY.contains("script-src 'self' 'unsafe-inline'"));
        assert!(STRICT_TRANSPORT_SECURITY.contains("max-age=31536000"));
        assert!(STRICT_TRANSPORT_SECURITY.contains("includeSubDomains"));
        assert_eq!(X_FRAME_OPTIONS, "DENY");
        assert_eq!(REFERRER_POLICY, "same-origin");
        assert_eq!(
            PERMISSIONS_POLICY,
            "camera=(), microphone=(), geolocation=()"
        );
        assert_eq!(CROSS_ORIGIN_OPENER_POLICY, "same-origin");
    }

    #[test]
    fn bind_defaults_and_overrides() {
        assert_eq!(bind_host_from(None), "127.0.0.1");
        assert_eq!(bind_host_from(Some("")), "127.0.0.1");
        assert_eq!(bind_host_from(Some("   ")), "127.0.0.1");
        assert_eq!(bind_host_from(Some("0.0.0.0")), "0.0.0.0");
        assert_eq!(bind_port_from(None), 39180);
        assert_eq!(bind_port_from(Some("")), 39180);
        assert_eq!(bind_port_from(Some("not-a-port")), 39180);
        assert_eq!(bind_port_from(Some("8080")), 8080);
    }

    #[test]
    fn statement_cache_off_table() {
        assert!(!statement_cache_off_from(None));
        assert!(!statement_cache_off_from(Some("")));
        assert!(!statement_cache_off_from(Some("on")));
        assert!(!statement_cache_off_from(Some("offf")));
        assert!(statement_cache_off_from(Some("off")));
        assert!(statement_cache_off_from(Some(" OFF ")));
    }

    #[tokio::test]
    async fn lazy_pool_parses_without_connecting() {
        // Port 1 is unreachable, but a lazy pool must not dial at all:
        // construction succeeding proves instance boot never blocks on DB.
        let url = "postgres://solara:solara@127.0.0.1:1/solara";
        assert!(lazy_pool_with(url, false).is_ok());
        assert!(lazy_pool_with(url, true).is_ok());
        assert!(pg_connect_options(url, true).is_ok());
        assert!(lazy_pool_with("not a postgres url", false).is_err());
    }

    #[tokio::test]
    async fn lazy_pool_app_health_without_db() {
        // DB routes are wired against a pool that has never connected;
        // /health must still answer (it never acquires a connection).
        let pool = lazy_pool_with("postgres://solara:solara@127.0.0.1:1/solara", false)
            .expect("lazy pool construction must not connect");
        let response = app(pool)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"ok");
    }
}
