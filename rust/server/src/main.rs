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
    response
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
        .layer(middleware::from_fn(private_response));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 39180)).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
