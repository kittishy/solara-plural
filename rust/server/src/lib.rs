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
/// No `'unsafe-inline'` in `script-src`: no SSR page emits inline script
/// (the only `<script>` elements are external `'self'` files,
/// `/pwa-register.js`, `/import-upload.js`, `/front-history-tz.js`,
/// `/front-draft.js` and `/push-subscribe.js`), and the offline fallback's
/// retry is a native GET form with no `onclick`
/// (`rust/server/src/shell_http.rs`). Any new inline handler must ship as
/// an external file or a nonce — do not re-add the concession.
/// `style-src 'unsafe-inline'` is required by the inline `<style>` block in
/// `rust/ui/src/lib.rs` (every SSR page) and `style=` attributes in the
/// friend/home/social views.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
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
/// `/api/*` request carries a body without a JSON `Content-Type` (missing
/// or non-JSON). Every bodyful API handler parses JSON, and every shipped
/// client sends `application/json`; a simple-request CSRF form can only
/// send `text/plain`/`application/x-www-form-urlencoded`, never JSON
/// without a CORS preflight. Bodyless mutations are not decided here —
/// [`is_cross_origin_mutation`] covers them.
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
    content_type.is_none_or(|value| !is_json_content_type(value))
}

/// Authority part of a serialized `Origin` (`scheme://authority`), or
/// `None` for values without one (`null`, empty, scheme-less) — all of
/// which fail the same-origin check rather than parsing leniently.
fn origin_authority(origin: &str) -> Option<&str> {
    let authority = origin.trim().split("://").nth(1)?;
    let authority = authority.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then_some(authority)
}

/// Strip an explicit default port (`:443` for https, `:80` for http) from
/// an authority. Browsers omit the default port when serializing `Origin`
/// (RFC 6454 §7), but a `Host` header may carry it (clients that echo the
/// URL port, proxies that append `$server_port`) and a non-browser may
/// send it in `Origin` — both spellings name the same authority, so the
/// same-origin comparison must not care which form arrived.
fn strip_default_port<'a>(authority: &'a str, scheme: &str) -> &'a str {
    let suffix = if scheme.eq_ignore_ascii_case("https") {
        ":443"
    } else if scheme.eq_ignore_ascii_case("http") {
        ":80"
    } else {
        return authority;
    };
    if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal: a port can only follow the closing bracket, so an
        // address ending in `:443` (`[::443]`, no port) is never truncated.
        return match rest.find(']') {
            Some(end) if &rest[end + 1..] == suffix => &authority[..authority.len() - suffix.len()],
            _ => authority,
        };
    }
    if authority.matches(':').count() != 1 {
        return authority;
    }
    authority.strip_suffix(suffix).unwrap_or(authority)
}

/// CSRF guard for mutating `/api/*` requests whose body check cannot help:
/// bodyless mutations (admin password reset, read-all, DELETEs, logout)
/// and JSON-bodied ones from a same-site subdomain. Browsers always send
/// `Origin` on fetch/form POSTs and it is a forbidden header, so a present
/// `Origin` whose authority differs from `Host` (an explicit default port
/// on either side is the same authority — see [`strip_default_port`]; or an
/// unparseable one, or no `Host` to compare against) is rejected; a
/// present `Sec-Fetch-Site`
/// other than `same-origin` is rejected on its own. Absent both headers
/// the request cannot be a browser-driven CSRF (a non-browser caller can
/// forge `Origin` anyway, but holds no victim cookie to ride), so it
/// passes — this keeps script/curl clients working.
fn is_cross_origin_mutation(
    method: &Method,
    path: &str,
    host: Option<&str>,
    origin: Option<&str>,
    sec_fetch_site: Option<&str>,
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
    if let Some(site) = sec_fetch_site
        .map(str::trim)
        .filter(|value| !value.is_empty())
        && !site.eq_ignore_ascii_case("same-origin")
    {
        return true;
    }
    let Some(origin) = origin.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };
    match (
        host.map(str::trim).filter(|value| !value.is_empty()),
        origin_authority(origin),
    ) {
        (Some(host), Some(authority)) => {
            let scheme = origin.split("://").next().unwrap_or_default();
            !strip_default_port(authority, scheme)
                .eq_ignore_ascii_case(strip_default_port(host, scheme))
        }
        _ => true,
    }
}

async fn mutation_gate(request: Request, next: Next) -> Response {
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
    // Duplicate `Origin` headers are malformed for a browser request;
    // refuse rather than guess which value the handler would trust.
    let origin_count = headers.get_all(header::ORIGIN).iter().count();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
        .or_else(|| request.uri().authority().map(|a| a.as_str().to_owned()));
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let sec_fetch_site = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let is_mutating_api = matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) && (path == "/api" || path.starts_with("/api/"));
    if (is_mutating_api && origin_count > 1)
        || is_cross_origin_mutation(
            &method,
            &path,
            host.as_deref(),
            origin.as_deref(),
            sec_fetch_site.as_deref(),
        )
    {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"success":false,"error":"Forbidden"})),
        )
            .into_response();
    }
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
/// body limit first, then the mutation gate (BK-3 content-type plus the
/// bodyless/same-site Origin guard) inside `private_response` so its
/// 403/415s also carry the BK-1 headers and nosniff.
fn with_global_layers(router: Router) -> Router {
    router
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::from_fn(mutation_gate))
        .layer(middleware::from_fn(private_response))
}

/// Full app for the local binary with a DB: health + DB routes + layers.
pub fn app(pool: PgPool) -> Router {
    let checks = Router::new()
        .route("/ready", get(readiness))
        .with_state(pool.clone());
    with_global_layers(health_router().merge(checks).merge(routes(pool)))
}

/// Keep the offline shell and Android association available during an outage.
pub fn health_app() -> Router {
    let router = health_router()
        .merge(assetlinks_http::routes())
        .merge(shell_http::routes())
        .fallback(|| async { StatusCode::SERVICE_UNAVAILABLE });
    with_global_layers(router)
}

/// Check the actual runtime role, without reading accounts or returning database errors.
async fn readiness(axum::extract::State(pool): axum::extract::State<PgPool>) -> StatusCode {
    let sql = include_str!("../../scripts/check-private-schema.sql");
    let probe = sqlx::query(sql).execute(&pool);
    match tokio::time::timeout(std::time::Duration::from_secs(5), probe).await {
        Ok(Ok(_)) => StatusCode::OK,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

// Never inherit a shared project database in a preview or local environment.
// An explicit Rust connection takes precedence, even when malformed (fail closed).
fn serverless_database(
    explicit: Option<String>,
    environment: Option<&str>,
    shared: Option<String>,
) -> Option<PgConnectOptions> {
    if let Some(url) = explicit {
        return pg_connect_options_from_env(&url).ok();
    }
    if environment != Some("production") {
        return None;
    }
    // SQLx uses named statements. Use Supavisor session mode, preserving
    // credentials, database name, TLS and all other connection options.
    let options = pg_connect_options_from_env(&shared?).ok()?;
    match options.get_port() {
        5432 => Some(options),
        6543 if options.get_host().ends_with(".pooler.supabase.com") => Some(options.port(5432)),
        _ => None,
    }
}

pub fn serverless_app_from_env() -> Router {
    let config = serverless_database(
        std::env::var("SOLARA_RUST_DATABASE_URL").ok(),
        std::env::var("VERCEL_ENV").ok().as_deref(),
        std::env::var("SUPABASE_DATABASE_URL").ok(),
    );
    config.map_or_else(health_app, |options| {
        let pool = PgPoolOptions::new()
            .max_connections(SERVERLESS_MAX_CONNECTIONS)
            .connect_lazy_with(options);
        app(pool)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn shared_supabase_is_production_only() {
        let shared = || Some("postgres://db.pooler.supabase.com:6543/postgres".to_owned());
        for env in [None, Some("preview"), Some("development")] {
            assert!(serverless_database(None, env, shared()).is_none());
        }
        let prod = Some("production");
        let options = serverless_database(None, prod, shared()).unwrap();
        assert_eq!(options.get_host(), "db.pooler.supabase.com");
        assert_eq!(options.get_port(), 5432);
        let other = Some("postgres://localhost:6543/test".to_owned());
        assert!(serverless_database(None, prod, other).is_none());
        assert!(serverless_database(Some(String::new()), prod, shared()).is_none());
    }

    #[tokio::test]
    async fn missing_database_is_not_ready() {
        for path in ["/manifest.json", "/service-worker.js", "/offline.html"] {
            let request = axum::http::Request::get(path).body(Body::empty()).unwrap();
            let response = health_app().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        let request = axum::http::Request::get("/ready")
            .body(Body::empty())
            .unwrap();
        let response = health_app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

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
            // Body present but no declared content type: rejected — a
            // bodyful mutation must declare JSON (all shipped clients do).
            ("POST", "/api/members", None, true, true),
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
    fn cross_origin_mutation_table() {
        // (method, path, host, origin, sec-fetch-site, reject?)
        type OriginCase = (
            &'static str,
            &'static str,
            Option<&'static str>,
            Option<&'static str>,
            Option<&'static str>,
            bool,
        );
        let cases: &[OriginCase] = &[
            // Bodyless same-site CSRF residual: a subdomain form POST
            // carries the session cookie (SameSite=Lax allows same-site).
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://evil.example"),
                None,
                true,
            ),
            (
                "POST",
                "/api/admin/users/1/reset-password",
                Some("app.example"),
                Some("https://sub.app.example"),
                None,
                true,
            ),
            (
                "DELETE",
                "/api/members/1",
                Some("app.example"),
                Some("https://app.example:8443"),
                None,
                true,
            ),
            // Explicit default port is the same authority as the omitted
            // form browsers serialize in Origin (either side may carry
            // it: URL-echoing clients, proxies appending the port).
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example:443"),
                Some("https://app.example"),
                None,
                false,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://app.example:443"),
                None,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("app.example"),
                Some("http://app.example:80"),
                None,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("app.example:80"),
                Some("http://app.example"),
                None,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("[::1]:39180"),
                Some("http://[::1]:39180"),
                None,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("[::1]"),
                Some("https://[::1]:443"),
                None,
                false,
            ),
            // A port that is only default for the *other* scheme is a
            // different authority and stays rejected.
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://app.example:80"),
                None,
                true,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example:80"),
                Some("https://app.example"),
                None,
                true,
            ),
            // `:443` mid-authority is not a port suffix — never truncated.
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://app.example:443.evil.example"),
                None,
                true,
            ),
            // Same-origin browser fetch/form: authority matches Host.
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://app.example"),
                Some("same-origin"),
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("localhost:39180"),
                Some("http://localhost:39180"),
                None,
                false,
            ),
            (
                "POST",
                "/api/members",
                Some("app.example"),
                Some("HTTPS://APP.EXAMPLE"),
                None,
                false,
            ),
            // No Origin and no Sec-Fetch-Site: non-browser client, cannot
            // be a browser CSRF — passes (scripts/curl keep working).
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                None,
                None,
                false,
            ),
            (
                "DELETE",
                "/api/front",
                Some("app.example"),
                None,
                None,
                false,
            ),
            // Sec-Fetch-Site alone condemns cross/same-site initiators.
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                None,
                Some("cross-site"),
                true,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                None,
                Some("same-site"),
                true,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://app.example"),
                Some("same-site"),
                true,
            ),
            // Unverifiable origins fail closed.
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("null"),
                None,
                true,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                None,
                Some("https://app.example"),
                None,
                true,
            ),
            (
                "POST",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("app.example"),
                None,
                true,
            ),
            // Safe methods and non-API paths are untouched (SSR form
            // routes keep their own check_origin).
            (
                "GET",
                "/api/notifications/read-all",
                Some("app.example"),
                Some("https://evil.example"),
                Some("cross-site"),
                false,
            ),
            (
                "POST",
                "/en/login",
                Some("app.example"),
                Some("https://evil.example"),
                None,
                false,
            ),
        ];
        for (method, path, host, origin, sec_fetch_site, reject) in cases {
            let method = method.parse::<Method>().unwrap();
            assert_eq!(
                is_cross_origin_mutation(&method, path, *host, *origin, *sec_fetch_site),
                *reject,
                "{method} {path} host={host:?} origin={origin:?} sec-fetch-site={sec_fetch_site:?}"
            );
        }
    }

    #[tokio::test]
    async fn mutation_gate_enforces_origin_and_json_content_type() {
        use axum::routing::{delete, post, put};

        let app = Router::new()
            .route(
                "/api/notifications/read-all",
                post(|| async { "ok" }).get(|| async { "ok" }),
            )
            .route("/api/members", post(|| async { "ok" }))
            .route("/api/members/{id}", delete(|| async { "ok" }))
            .route("/api/import/uploads/{id}/{index}", put(|| async { "ok" }))
            .layer(middleware::from_fn(mutation_gate));

        // (method, uri, extra headers, body, expected status)
        type GateCase = (
            &'static str,
            &'static str,
            &'static [(&'static str, &'static str)],
            Option<&'static str>,
            StatusCode,
        );
        let cases: &[GateCase] = &[
            // Bodyless cross-origin POST: 403 before the handler.
            (
                "POST",
                "/api/notifications/read-all",
                &[("host", "app.example"), ("origin", "https://evil.example")],
                None,
                StatusCode::FORBIDDEN,
            ),
            // Bodyless same-origin POST: passes.
            (
                "POST",
                "/api/notifications/read-all",
                &[("host", "app.example"), ("origin", "https://app.example")],
                None,
                StatusCode::OK,
            ),
            // Explicit default port on Host (proxy/client configs that
            // append :443) is the same authority Origin serializes.
            (
                "POST",
                "/api/notifications/read-all",
                &[
                    ("host", "app.example:443"),
                    ("origin", "https://app.example"),
                ],
                None,
                StatusCode::OK,
            ),
            // Bodyless with no Origin (non-browser client): passes.
            (
                "POST",
                "/api/notifications/read-all",
                &[("host", "app.example")],
                None,
                StatusCode::OK,
            ),
            // Sec-Fetch-Site: cross-site alone condemns.
            (
                "POST",
                "/api/notifications/read-all",
                &[("host", "app.example"), ("sec-fetch-site", "cross-site")],
                None,
                StatusCode::FORBIDDEN,
            ),
            // Bodyless DELETE from another origin: 403.
            (
                "DELETE",
                "/api/members/1",
                &[("host", "app.example"), ("origin", "https://evil.example")],
                None,
                StatusCode::FORBIDDEN,
            ),
            // JSON body, same origin: passes.
            (
                "POST",
                "/api/members",
                &[
                    ("host", "app.example"),
                    ("origin", "https://app.example"),
                    ("content-type", "application/json"),
                ],
                Some("{}"),
                StatusCode::OK,
            ),
            // Moldable text/plain body (simple-request CSRF): 415.
            (
                "POST",
                "/api/members",
                &[
                    ("host", "app.example"),
                    ("origin", "https://app.example"),
                    ("content-type", "text/plain"),
                ],
                Some("{}"),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
            // Body without any Content-Type: 415.
            (
                "POST",
                "/api/members",
                &[("host", "app.example"), ("origin", "https://app.example")],
                Some("{}"),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
            // JSON body from a cross origin: 403 wins over the handler.
            (
                "PUT",
                "/api/import/uploads/abc/0",
                &[
                    ("host", "app.example"),
                    ("origin", "https://evil.example"),
                    ("content-type", "application/json"),
                ],
                Some("{}"),
                StatusCode::FORBIDDEN,
            ),
            // Safe method is untouched even cross-origin.
            (
                "GET",
                "/api/notifications/read-all",
                &[("host", "app.example"), ("origin", "https://evil.example")],
                None,
                StatusCode::OK,
            ),
        ];
        for (method, uri, extra, body, expected) in cases {
            let mut builder = axum::http::Request::builder().method(*method).uri(*uri);
            for (name, value) in *extra {
                builder = builder.header(*name, *value);
            }
            if let Some(body) = body {
                builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
            }
            let request = builder.body(Body::from(body.unwrap_or_default())).unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), *expected, "{method} {uri}");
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
        // Scripts: no inline concession — external 'self' files only; the
        // offline retry is a native GET form (shell_http.rs, no onclick).
        assert!(CONTENT_SECURITY_POLICY.contains("script-src 'self';"));
        assert!(!CONTENT_SECURITY_POLICY.contains("script-src 'self' 'unsafe-inline'"));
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
