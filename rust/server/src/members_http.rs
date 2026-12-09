use crate::auth_http::identity;
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;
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
) -> Response {
    let owner = match identity(&pool, &headers).await {
        Ok(owner) => owner,
        Err(status) => {
            return (
                status,
                Json(json!({"success":false,"error":status.canonical_reason()})),
            )
                .into_response();
        }
    };
    let (limit, offset) =
        solara_domain::members::pagination(query.limit.as_deref(), query.offset.as_deref());
    match solara_store::members::list(&pool, &owner.system_id, limit, offset).await {
        Ok(page) => Json(json!({"success":true,"data":page})).into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"success":false,"error":"Could not load members"})),
        )
            .into_response(),
    }
}
