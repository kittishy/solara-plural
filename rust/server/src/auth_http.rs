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
use std::net::SocketAddr;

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
            if let Some((name, value)) = item.trim().split_once('=') {
                if name == COOKIE_NAME {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(value);
                }
            }
        }
    }
    found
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
    Json(body): Json<Credentials>,
) -> Result<Response, StatusCode> {
    let token = solara_auth::login(&pool, peer.ip(), &body.email, &body.password)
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
