use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde::Deserialize;
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/members", get(list))
}

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<String>,
    offset: Option<String>,
}

async fn list(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?;
    let (limit, offset) =
        solara_domain::members::pagination(query.limit.as_deref(), query.offset.as_deref());
    let page = solara_store::members::list(&pool, &owner.system_id, limit, offset)
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Could not load members".into(),
            )
        })?;
    Ok(success(StatusCode::OK, page))
}
