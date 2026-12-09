use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get, post},
};
use serde_json::{Map, Value, json};
use solara_store::sharing::{
    SharingError, block_account, default_field_visibility, ensure_active_friendship, get_sharing,
    parse_field_visibility, parse_visibility, set_all_visibility, set_member_sharing,
    unblock_account,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/friends/sharing/{friendSystemId}",
            get(sharing_detail).patch(sharing_patch).put(sharing_put),
        )
        .route("/api/friends/blocks", post(create_block))
        .route(
            "/api/friends/blocks/{blockedSystemId}",
            delete(remove_block),
        )
}

impl From<SharingError> for ApiError {
    fn from(error: SharingError) -> Self {
        let status = match error {
            SharingError::FriendAccountNotFound
            | SharingError::ActiveFriendshipRequired
            | SharingError::MemberNotFound
            | SharingError::AccountNotFound
            | SharingError::BlockNotFound => StatusCode::NOT_FOUND,
            SharingError::Blocked => StatusCode::FORBIDDEN,
            SharingError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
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

fn sharing_target(owner: &str, friend_system_id: &str) -> Result<(), ApiError> {
    if friend_system_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Friend account is required.".into(),
        ));
    }
    if friend_system_id == owner {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Self sharing is not supported.".into(),
        ));
    }
    Ok(())
}

// GET /api/friends/sharing/{friendSystemId}
async fn sharing_detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(friend_system_id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    sharing_target(&owner, &friend_system_id)?;
    let view = get_sharing(&pool, &owner, &friend_system_id).await?;
    Ok(success(StatusCode::OK, view))
}

// PATCH /api/friends/sharing/{friendSystemId}
async fn sharing_patch(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(friend_system_id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    sharing_target(&owner, &friend_system_id)?;
    ensure_active_friendship(&pool, &owner, &friend_system_id).await?;

    let payload = parse_record(&body)?;
    let Some(visibility) = parse_visibility(payload.get("visibility").and_then(Value::as_str))
    else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid visibility. Use \"hidden\", \"profile\", or \"full\".".into(),
        ));
    };

    let result = set_all_visibility(&pool, &owner, &friend_system_id, visibility).await?;
    Ok(success(StatusCode::OK, result))
}

// PUT /api/friends/sharing/{friendSystemId}
async fn sharing_put(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(friend_system_id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    sharing_target(&owner, &friend_system_id)?;
    ensure_active_friendship(&pool, &owner, &friend_system_id).await?;

    let payload = parse_record(&body)?;
    let member_id = payload
        .get("memberId")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if member_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "memberId is required.".into(),
        ));
    }

    let Some(visibility) = parse_visibility(payload.get("visibility").and_then(Value::as_str))
    else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid visibility. Use \"hidden\", \"profile\", or \"full\".".into(),
        ));
    };
    let effective_field_visibility = parse_field_visibility(payload.get("fieldVisibility"))
        .unwrap_or_else(|| default_field_visibility(visibility));

    let result = set_member_sharing(
        &pool,
        &owner,
        &friend_system_id,
        member_id,
        visibility,
        &effective_field_visibility,
    )
    .await?;
    Ok(success(StatusCode::OK, result))
}

// POST /api/friends/blocks
async fn create_block(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;

    let blocked_system_id = payload
        .get("blockedSystemId")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if blocked_system_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Blocked account is required.".into(),
        ));
    }
    if blocked_system_id == owner {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "You cannot block your own account.".into(),
        ));
    }

    let result = block_account(&pool, &owner, blocked_system_id).await?;
    let status = if result.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(success(
        status,
        json!({
            "blocked": true,
            "alreadyBlocked": !result.created,
            "blockId": result.block_id,
            "createdAt": result.created_at,
            "account": result.account,
        }),
    ))
}

// DELETE /api/friends/blocks/{blockedSystemId}
async fn remove_block(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(blocked_system_id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    if blocked_system_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Blocked account is required.".into(),
        ));
    }
    unblock_account(&pool, &owner, &blocked_system_id).await?;
    Ok(success(
        StatusCode::OK,
        json!({"unblocked": true, "blockedSystemId": blocked_system_id}),
    ))
}
