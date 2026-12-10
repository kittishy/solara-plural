#[path = "register.rs"]
mod register;
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use solara_auth::{COOKIE_NAME, Identity};
use sqlx::PgPool;
use std::net::{IpAddr, SocketAddr};

#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct LogoutRequest {}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    let mut found = None;
    for line in headers.get_all(header::COOKIE) {
        for item in line.to_str().ok()?.split(';') {
            if let Some((name, value)) = item.trim().split_once('=')
                && name == COOKIE_NAME
            {
                if found.is_some() {
                    return None;
                }
                found = Some(value);
            }
        }
    }
    found
}

/// BK-2 (partial): `SOLARA_TRUSTED_PROXY` enables `X-Forwarded-For` client
/// IP extraction ("1"/"true"). Only set it when a trusted proxy terminates
/// in front of this process and overwrites the header; otherwise any
/// client could spoof its rate-limit identity.
fn proxy_trusted_from(value: Option<&str>) -> bool {
    matches!(
        value
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref(),
        Some("1") | Some("true")
    )
}

fn resolve_client_ip(headers: &HeaderMap, peer: SocketAddr, trust_proxy: bool) -> IpAddr {
    if trust_proxy {
        for value in headers.get_all("x-forwarded-for") {
            let Ok(value) = value.to_str() else {
                continue;
            };
            for entry in value.split(',') {
                if let Ok(ip) = entry.trim().parse::<IpAddr>() {
                    return ip;
                }
            }
        }
    }
    peer.ip()
}

/// Client IP for rate limits: the first parseable `X-Forwarded-For` entry
/// when a trusted proxy is configured, otherwise the TCP peer.
pub(crate) fn client_ip(headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    let trust_proxy = proxy_trusted_from(std::env::var("SOLARA_TRUSTED_PROXY").ok().as_deref());
    resolve_client_ip(headers, peer, trust_proxy)
}

pub async fn identity(pool: &PgPool, headers: &HeaderMap) -> Result<Identity, StatusCode> {
    let token = cookie(headers).ok_or(StatusCode::UNAUTHORIZED)?;
    solara_auth::authenticate(pool, token)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::UNAUTHORIZED)
}

fn cookie_response(value: String) -> Result<Response, StatusCode> {
    let value = HeaderValue::from_str(&value).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(header::SET_COOKIE, value);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn login(
    State(pool): State<PgPool>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Credentials>,
) -> Result<Response, StatusCode> {
    let token = solara_auth::login(
        &pool,
        client_ip(&headers, peer),
        &body.email,
        &body.password,
    )
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .ok_or(StatusCode::UNAUTHORIZED)?;
    cookie_response(token.set_cookie())
}

async fn logout(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Json(_): Json<LogoutRequest>,
) -> Result<Response, StatusCode> {
    if let Some(token) = cookie(&headers) {
        solara_auth::logout(&pool, token)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    }
    cookie_response(solara_auth::expired_cookie())
}

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/register", post(register::register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer() -> SocketAddr {
        "203.0.113.9:51000".parse().unwrap()
    }

    fn xff(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn trusted_proxy_flag_table() {
        assert!(proxy_trusted_from(Some("1")));
        assert!(proxy_trusted_from(Some("true")));
        assert!(proxy_trusted_from(Some(" TRUE ")));
        assert!(!proxy_trusted_from(None));
        assert!(!proxy_trusted_from(Some("")));
        assert!(!proxy_trusted_from(Some("0")));
        assert!(!proxy_trusted_from(Some("yes")));
    }

    #[test]
    fn client_ip_table() {
        let fallback: IpAddr = "203.0.113.9".parse().unwrap();
        // Untrusted: header ignored entirely.
        assert_eq!(
            resolve_client_ip(&xff("198.51.100.7"), peer(), false),
            fallback
        );
        // Trusted: first entry wins.
        assert_eq!(
            resolve_client_ip(&xff("198.51.100.7, 203.0.113.1"), peer(), true),
            "198.51.100.7".parse::<IpAddr>().unwrap()
        );
        // Trusted: unparseable entries are skipped, first parseable wins.
        assert_eq!(
            resolve_client_ip(&xff("unknown, 198.51.100.7"), peer(), true),
            "198.51.100.7".parse::<IpAddr>().unwrap()
        );
        // Trusted: IPv6 entries parse too.
        assert_eq!(
            resolve_client_ip(&xff("2001:db8::1, 198.51.100.7"), peer(), true),
            "2001:db8::1".parse::<IpAddr>().unwrap()
        );
        // Trusted but nothing parseable: peer fallback.
        assert_eq!(resolve_client_ip(&xff("garbage"), peer(), true), fallback);
        assert_eq!(resolve_client_ip(&HeaderMap::new(), peer(), true), fallback);
    }
}
