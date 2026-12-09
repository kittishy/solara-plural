mod auth_http;
mod notes_http;
mod preview;

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderValue, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use sqlx::postgres::PgPoolOptions;
use std::net::SocketAddr;

async fn private_response(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    response.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/{locale}/notes", get(preview::notes).post(preview::search))
        .route("/{locale}/notes/{id}", get(preview::detail));
    if let Ok(url) = std::env::var("SOLARA_RUST_DATABASE_URL") {
        let pool = PgPoolOptions::new().max_connections(3).connect(&url).await?;
        app = app.merge(auth_http::routes().merge(notes_http::routes()).with_state(pool));
    }
    let app = app.layer(DefaultBodyLimit::max(128 * 1024)).layer(middleware::from_fn(private_response));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 39180)).await?;
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}
