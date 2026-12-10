//! Vercel Rust Function entry (catch-all, see `../vercel.json`).
//!
//! Same integration shape as the proven hosting-spike harness
//! (`vercel_runtime` 2.4 + `VercelLayer` under `vercel_runtime::run`):
//! the full `solara-server` router is served as one Function, with a
//! lazy sqlx pool (max 1 connection per instance, opened on first query)
//! instead of the local binary's eager pool. `/health` answers without
//! any DB env, exactly like the local binary.
//!
//! Hosted-mode caveats (docs/rust/HOSTING_SPIKE.md §5.3): the pool size
//! is 1 per warm instance against Supabase's pooler; set
//! `SOLARA_PG_STATEMENT_CACHE=off` when the URL uses Supavisor
//! transaction mode (6543), which rejects prepared statements; the
//! 16 MiB import route still exceeds the 4.5 MB Function request limit.

use solara_server::serverless_app_from_env;
use tower::ServiceBuilder;
use vercel_runtime::{Error, axum::VercelLayer};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let router = function_router(serverless_app_from_env());
    let app = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(router);
    vercel_runtime::run(app).await
}

fn function_router(router: axum::Router) -> axum::Router {
    use axum::{extract::Request, middleware};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    router.layer(middleware::from_fn(
        |mut request: Request, next: middleware::Next| async move {
            // This entry only receives Vercel requests. Without its canonical
            // client IP, share a rate-limit bucket rather than trusting another header.
            let ip = request
                .headers()
                .get("x-vercel-forwarded-for")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<IpAddr>().ok())
                .unwrap_or(Ipv4Addr::UNSPECIFIED.into());
            request
                .extensions_mut()
                .insert(axum::extract::ConnectInfo(SocketAddr::new(ip, 0)));
            next.run(request).await
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, extract::ConnectInfo, http::Request, routing::get};
    use std::net::SocketAddr;
    use tower::ServiceExt;

    #[tokio::test]
    async fn function_supplies_peer_to_socket_based_handlers() {
        let router = Router::new().route(
            "/",
            get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.ip().to_string() }),
        );
        let request = Request::builder()
            .uri("/")
            .header("x-vercel-forwarded-for", "2001:db8::2")
            .body(Body::empty())
            .unwrap();
        let response = function_router(router).oneshot(request).await.unwrap();
        assert_eq!(response.status(), 200);
        let body = axum::body::to_bytes(response.into_body(), 64)
            .await
            .unwrap();
        assert_eq!(&body[..], b"2001:db8::2");
    }
}
