use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use solara_store::admin_users::{
    AdminUsersError, delete_user as store_delete, detail_user as store_detail,
    issue_password_reset as store_reset, list_users as store_list, parse_limit_param,
    parse_offset_param, patch_user as store_patch, resolve_admin,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/admin/users", get(list_users))
        .route(
            "/api/admin/users/{id}",
            get(user_detail).patch(patch_user).delete(delete_user),
        )
        .route("/api/admin/users/{id}/reset-password", post(reset_password))
}

impl From<AdminUsersError> for ApiError {
    fn from(error: AdminUsersError) -> Self {
        let status = match error {
            AdminUsersError::Forbidden => StatusCode::FORBIDDEN,
            AdminUsersError::AccountNotFound => StatusCode::NOT_FOUND,
            AdminUsersError::CannotSuspendOwnAccount
            | AdminUsersError::NoSupportedFields
            | AdminUsersError::CannotDeleteOwnAccount
            | AdminUsersError::AllowlistedCannotDelete => StatusCode::BAD_REQUEST,
            AdminUsersError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    filter: Option<String>,
    limit: Option<String>,
    offset: Option<String>,
}

fn parse_record(body: &Bytes) -> Result<Map<String, Value>, ApiError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    value.as_object().cloned().ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        )
    })
}

// GET /api/admin/users
async fn list_users(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let actor = identity(&pool, &headers).await?.system_id;
    let q = query.q.as_deref().map(solara_domain::trim_js);
    let q = q.filter(|q| !q.is_empty());
    let limit = parse_limit_param(query.limit.as_deref());
    let offset = parse_offset_param(query.offset.as_deref());
    let page = store_list(&pool, &actor, q, query.filter.as_deref(), limit, offset).await?;
    Ok(success(StatusCode::OK, page))
}

// GET /api/admin/users/{id}
async fn user_detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let actor = identity(&pool, &headers).await?.system_id;
    let detail = store_detail(&pool, &actor, &id).await?;
    Ok(success(StatusCode::OK, detail))
}

// PATCH /api/admin/users/{id}
async fn patch_user(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let actor = identity(&pool, &headers).await?.system_id;
    // TS order: the admin gate runs before the body is parsed, so a
    // non-admin with a malformed payload still gets 403, not 400. The
    // store re-resolves the admin before applying the update.
    resolve_admin(&pool, &actor).await?;
    let object = parse_record(&body)?;
    let suspended = object.get("suspended").and_then(Value::as_bool);
    let reason = object.get("reason").and_then(Value::as_str);
    let outcome = store_patch(&pool, &actor, &id, suspended, reason).await?;
    Ok(success(StatusCode::OK, outcome))
}

// DELETE /api/admin/users/{id}
async fn delete_user(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let actor = identity(&pool, &headers).await?.system_id;
    store_delete(&pool, &actor, &id).await?;
    Ok(success(StatusCode::OK, json!({"id": id, "deleted": true})))
}

// POST /api/admin/users/{id}/reset-password
// The TS handler ignores the request body entirely, so it is not parsed.
async fn reset_password(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let actor = identity(&pool, &headers).await?.system_id;
    let issued = store_reset(&pool, &actor, &id).await?;
    Ok(success(StatusCode::OK, issued))
}
