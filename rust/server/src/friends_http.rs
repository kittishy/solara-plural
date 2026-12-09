use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, post},
};
use serde_json::{Map, Value, json};
use solara_store::friends::{
    FriendDetailError, RespondAction, RespondError, SendError, SendOutcome, delete_friend,
    get_friend, list_friends, normalize_email, respond_request, send_request,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/friends", get(list).post(send))
        .route("/api/friends/requests/{id}", post(respond))
        .route("/api/friends/{friendSystemId}", get(detail).delete(remove))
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

fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

/// Mirror `mapRequestPayload`: trimmed message sliced to 280 UTF-16 code
/// units, empty becomes `None`.
fn request_message(value: Option<&Value>) -> Option<String> {
    let text = value.and_then(Value::as_str)?;
    let sliced = js_slice(solara_domain::trim_js(text), 280);
    (!sliced.is_empty()).then_some(sliced)
}

/// Durable fixed-window counter mirroring the TS invite limit
/// (`friend-req:{systemId}`, 20 per hour). Returns `Err` with retry seconds
/// when the attempt is over the limit.
async fn consume_invite(pool: &PgPool, system_id: &str) -> Result<(), ApiError> {
    let key = format!("friend-req:{system_id}");
    let (count, retry_after): (i32, i64) = sqlx::query_as(
        "INSERT INTO rate_limits (key, count, reset_at)
         VALUES ($1, 1, now() + interval '1 hour')
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN rate_limits.reset_at <= now() THEN 1 ELSE rate_limits.count + 1 END,
           reset_at = CASE WHEN rate_limits.reset_at <= now() THEN now() + interval '1 hour'
                           ELSE rate_limits.reset_at END
         RETURNING count,
                   GREATEST(1, CEIL(EXTRACT(EPOCH FROM (reset_at - now())))::bigint)",
    )
    .bind(&key)
    .fetch_one(pool)
    .await?;
    if count > 20 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many invites. Try again in {}s.", retry_after.max(1)),
        ));
    }
    Ok(())
}

fn send_error(error: SendError) -> ApiError {
    let status = match &error {
        SendError::ReceiverNotFound => StatusCode::NOT_FOUND,
        SendError::SelfRequest => StatusCode::BAD_REQUEST,
        SendError::YouBlockedReceiver | SendError::ReceiverBlockedYou => StatusCode::FORBIDDEN,
        SendError::AlreadyFriends | SendError::AlreadyPending => StatusCode::CONFLICT,
        SendError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
    };
    let message = match &error {
        SendError::Database(_) => "Service Unavailable".to_owned(),
        other => other.to_string(),
    };
    ApiError(status, message)
}

fn respond_error(error: RespondError) -> ApiError {
    let status = match &error {
        RespondError::NotFound => StatusCode::NOT_FOUND,
        RespondError::AlreadyClosed => StatusCode::CONFLICT,
        RespondError::OnlySenderCanCancel | RespondError::OnlyReceiverCanRespond => {
            StatusCode::FORBIDDEN
        }
        RespondError::Blocked => StatusCode::FORBIDDEN,
        RespondError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
    };
    let message = match &error {
        RespondError::Database(_) => "Service Unavailable".to_owned(),
        other => other.to_string(),
    };
    ApiError(status, message)
}

fn detail_error(error: FriendDetailError) -> ApiError {
    let status = match &error {
        FriendDetailError::SystemNotFound | FriendDetailError::FriendshipNotFound => {
            StatusCode::NOT_FOUND
        }
        FriendDetailError::Blocked => StatusCode::FORBIDDEN,
        FriendDetailError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
    };
    let message = match &error {
        FriendDetailError::Database(_) => "Service Unavailable".to_owned(),
        other => other.to_string(),
    };
    ApiError(status, message)
}

// GET /api/friends
async fn list(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let Some(list) = list_friends(&pool, &owner).await? else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };
    let mut response = success(StatusCode::OK, list);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=0, s-maxage=20, stale-while-revalidate=60"),
    );
    Ok(response)
}

// POST /api/friends — body { email, message? }
async fn send(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    consume_invite(&pool, &owner).await?;
    let payload = parse_record(&body)?;

    let email = payload
        .get("email")
        .and_then(Value::as_str)
        .map(normalize_email)
        .unwrap_or_default();
    if email.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Friend email is required.".into(),
        ));
    }
    let message = request_message(payload.get("message"));

    let outcome = send_request(&pool, &owner, &email, message.as_deref())
        .await
        .map_err(send_error)?;
    Ok(match outcome {
        SendOutcome::AutoAccepted { request_id, friend } => success(
            StatusCode::OK,
            json!({
                "autoAccepted": true,
                "requestId": request_id,
                "friend": friend,
            }),
        ),
        SendOutcome::Created {
            request_id,
            created_at,
            to,
        } => success(
            StatusCode::CREATED,
            json!({
                "requestId": request_id,
                "createdAt": created_at,
                "to": to,
            }),
        ),
    })
}

// POST /api/friends/requests/{id} — body { action: "accept" | "decline" | "cancel" }
async fn respond(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;
    let action = match payload.get("action").and_then(Value::as_str) {
        Some("accept") => RespondAction::Accept,
        Some("decline") => RespondAction::Decline,
        Some("cancel") => RespondAction::Cancel,
        _ => {
            return Err(ApiError(StatusCode::BAD_REQUEST, "Invalid action.".into()));
        }
    };
    let outcome = respond_request(&pool, &owner, &id, action)
        .await
        .map_err(respond_error)?;
    Ok(success(StatusCode::OK, outcome))
}

// GET /api/friends/{friendSystemId}
async fn detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(friend_system_id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    if friend_system_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Friend system ID is required.".into(),
        ));
    }
    if friend_system_id == owner {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Cannot view your own system here.".into(),
        ));
    }
    let detail = get_friend(&pool, &owner, &friend_system_id)
        .await
        .map_err(detail_error)?;
    Ok(success(StatusCode::OK, detail))
}

// DELETE /api/friends/{friendSystemId}
async fn remove(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(friend_system_id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    if friend_system_id.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Friend account is required.".into(),
        ));
    }
    if friend_system_id == owner {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "You cannot unfriend your own account.".into(),
        ));
    }
    if !delete_friend(&pool, &owner, &friend_system_id).await? {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Friendship not found.".into(),
        ));
    }
    Ok(success(
        StatusCode::OK,
        json!({"unfriended": true, "friendSystemId": friend_system_id}),
    ))
}
