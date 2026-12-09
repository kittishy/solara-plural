#[path = "pk_front_sync.rs"]
pub(crate) mod pk_front_sync;

use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::get,
};
use serde_json::{Value, json};
use solara_store::front::{FrontEntry, FrontStore, StartOutcome, StoreError};
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/front", get(current).post(start).delete(end))
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        let status = match error {
            StoreError::NotFound => StatusCode::NOT_FOUND,
            StoreError::InvalidMember => StatusCode::BAD_REQUEST,
            StoreError::Conflict | StoreError::EndConflict => StatusCode::CONFLICT,
            StoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
            StoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
}

fn generated_request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("front_{nanos:x}")
}

/// TS `getRequestId`: inbound `x-request-id`/`x-correlation-id` trimmed and
/// capped at 120 chars, otherwise a generated `front_...` id.
fn request_id(headers: &HeaderMap) -> String {
    for name in ["x-request-id", "x-correlation-id"] {
        if let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) {
            let trimmed = solara_domain::trim_js(value);
            if !trimmed.is_empty() {
                return trimmed.chars().take(120).collect();
            }
        }
    }
    generated_request_id()
}

fn sync_meta(
    request_id: &str,
    status: &str,
    provider_status: &str,
    reason_code: &str,
    details: Value,
) -> Value {
    json!({
        "requestId": request_id,
        "status": status,
        "providerStatus": provider_status,
        "reasonCode": reason_code,
        "httpStatus": null,
        "mappedCount": 0,
        "unmappedIds": [],
        "details": details,
    })
}

/// The deferred PluralKit meta is returned (as in TS) while the actual
/// provider sync runs fire-and-forget via [`pk_front_sync`]; the local
/// write never depends on it. `queued_at` reuses the entry timestamp
/// written by the same transaction.
fn deferred_meta(request_id: &str, reason_code: &str, queued_at: &str) -> Value {
    sync_meta(
        request_id,
        "deferred",
        "unknown",
        reason_code,
        json!({"queuedAt": queued_at, "retryPolicy": "one_retry_on_timeout"}),
    )
}

fn entry_with_sync(entry: &FrontEntry, meta: Value) -> Value {
    let mut value = serde_json::to_value(entry).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.insert("pluralKitSync".to_owned(), meta);
    }
    value
}

// GET /api/front — get current active front entry
async fn current(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let entry = FrontStore::new(pool).current(&owner).await?;
    let mut response = success(StatusCode::OK, entry);
    // TS CACHE_FRESH_SHORT.
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=5, stale-while-revalidate=30"),
    );
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(response)
}

// POST /api/front — start a new front entry (ends any current one first)
async fn start(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let request_id = request_id(&headers);
    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    let fields = solara_domain::front::normalize(&value)
        .map_err(|error| ApiError(StatusCode::BAD_REQUEST, error))?;

    // Clone for the deferred PluralKit sync before the store takes the pool.
    let sync_pool = pool.clone();
    match FrontStore::new(pool).start(&owner, &fields).await? {
        StartOutcome::Created(entry) => {
            let queued_at = entry.created_at.clone();
            let meta = deferred_meta(
                &request_id,
                "scheduled_after_local_front_update",
                &queued_at,
            );
            // TS schedules only this 201 path; the 200 shortcuts below
            // return `skipped` inline and never touch PluralKit.
            pk_front_sync::schedule_deferred_front_sync(
                sync_pool,
                owner.clone(),
                entry.member_ids.clone(),
                request_id.clone(),
            );
            Ok(success(StatusCode::CREATED, entry_with_sync(&entry, meta)))
        }
        StartOutcome::Updated(entry) => Ok(success(
            StatusCode::OK,
            entry_with_sync(
                &entry,
                sync_meta(
                    &request_id,
                    "skipped",
                    "skipped",
                    "session_details_updated",
                    Value::Null,
                ),
            ),
        )),
        StartOutcome::Unchanged(entry) => Ok(success(
            StatusCode::OK,
            entry_with_sync(
                &entry,
                sync_meta(
                    &request_id,
                    "skipped",
                    "skipped",
                    "already_in_sync",
                    Value::Null,
                ),
            ),
        )),
    }
}

// DELETE /api/front — end the current front entry
async fn end(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    // TS DELETE always generates its own front request id.
    let request_id = generated_request_id();
    let expected_signature = headers
        .get("x-front-expected-signature")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty());
    // Clone for the deferred PluralKit sync before the store takes the pool.
    let sync_pool = pool.clone();
    let entry = FrontStore::new(pool)
        .end(&owner, expected_signature)
        .await?;

    // TS returns the updated row unparsed: memberIds/memberTiers stay as
    // the stored JSON text (memberTiers null when unset).
    let mut raw_entry = serde_json::to_value(&entry).unwrap_or(Value::Null);
    if let Some(object) = raw_entry.as_object_mut() {
        object.insert(
            "memberIds".to_owned(),
            Value::String(entry.raw_member_ids().to_owned()),
        );
        object.insert(
            "memberTiers".to_owned(),
            entry
                .raw_member_tiers()
                .map(|raw| Value::String(raw.to_owned()))
                .unwrap_or(Value::Null),
        );
    }
    let queued_at = entry.ended_at.clone().unwrap_or_default();
    // TS defers the switch-out (empty member list) after a successful end.
    pk_front_sync::schedule_deferred_front_sync(
        sync_pool,
        owner.clone(),
        Vec::new(),
        request_id.clone(),
    );
    Ok(success(
        StatusCode::OK,
        json!({
            "ended": true,
            "entry": raw_entry,
            "pluralKitSync": deferred_meta(
                &request_id,
                "scheduled_after_local_front_end",
                &queued_at,
            ),
        }),
    ))
}
