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
use sqlx::postgres::PgPoolOptions;
use std::net::SocketAddr;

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
fn bind_host_from(value: Option<&str>) -> String {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_owned(),
        None => "127.0.0.1".to_owned(),
    }
}

/// BK-2 (partial): bind port from `PORT`, defaulting to the dev port.
fn bind_port_from(value: Option<&str>) -> u16 {
    value
        .and_then(|value| value.trim().parse::<u16>().ok())
        .unwrap_or(39180)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = Router::new().route("/health", get(|| async { "ok" }));
    if let Ok(url) = std::env::var("SOLARA_RUST_DATABASE_URL") {
        let pool = PgPoolOptions::new()
            .max_connections(3)
            .connect(&url)
            .await?;
        let db_routes = auth_http::routes()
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
            .with_state(pool);
        // Locale redirects/middleware scoped to the DB-backed routes only,
        // so /health stays unlocalized.
        app = app.merge(db_routes.layer(axum::middleware::from_fn(shell_http::locale_middleware)));
    }
    let app = app
        .layer(DefaultBodyLimit::max(128 * 1024))
        // BK-3 gate inside private_response so its 415s also carry the
        // BK-1 headers and nosniff.
        .layer(middleware::from_fn(json_content_type_gate))
        .layer(middleware::from_fn(private_response));
    let bind_host = bind_host_from(std::env::var("SOLARA_BIND_HOST").ok().as_deref());
    let bind_port = bind_port_from(std::env::var("PORT").ok().as_deref());
    let listener = tokio::net::TcpListener::bind((bind_host.as_str(), bind_port)).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
