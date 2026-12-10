//! Local binary entry (`cargo run -p solara-server`).
//!
//! Behaviour identical to before the lib split: `/health` always;
//! DB routes (and an eagerly connected pool, max 3 connections) only
//! when `SOLARA_RUST_DATABASE_URL` is set; bind from `SOLARA_BIND_HOST`
//! (default `127.0.0.1`) and `PORT` (default 39180); global layers live
//! in `solara_server::app`/`health_app`. App construction and module
//! ownership moved to `src/lib.rs` so the Vercel Function entry
//! (`../api/index.rs`) can reuse the same router with a lazy pool.

use solara_server::{app, bind_host_from, bind_port_from, eager_pool, health_app};
use std::net::SocketAddr;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let router = if let Ok(url) = std::env::var("SOLARA_RUST_DATABASE_URL") {
        app(eager_pool(&url).await?)
    } else {
        health_app()
    };
    let bind_host = bind_host_from(std::env::var("SOLARA_BIND_HOST").ok().as_deref());
    let bind_port = bind_port_from(std::env::var("PORT").ok().as_deref());
    let listener = tokio::net::TcpListener::bind((bind_host.as_str(), bind_port)).await?;
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
