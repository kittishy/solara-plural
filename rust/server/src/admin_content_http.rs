use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde_json::{Map, Value, json};
use solara_store::admin_content::{
    Admin, AdminContentError, NewAnnouncement, SettingsUpdate, admin_allowlist,
    create_announcement, delete_announcement as store_delete_announcement, get_metrics,
    list_announcements, maintenance_state, metrics_now, require_admin, set_announcement_active,
    update_settings,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/admin/announcements",
            get(list_announcements_handler).post(create_announcement_handler),
        )
        .route(
            "/api/admin/announcements/{id}",
            axum::routing::patch(set_announcement_active_handler)
                .delete(delete_announcement_handler),
        )
        .route(
            "/api/admin/settings",
            get(get_settings).put(update_settings_handler),
        )
        .route("/api/admin/metrics", get(get_metrics_handler))
}

impl From<AdminContentError> for ApiError {
    fn from(error: AdminContentError) -> Self {
        match error {
            AdminContentError::Forbidden => ApiError(StatusCode::FORBIDDEN, "Forbidden".into()),
            AdminContentError::Database(error) => ApiError::from(error),
        }
    }
}

fn bad_request(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.to_owned())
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

/// TS `requireAdminApi` placement, at the top of every handler:
/// `identity()` first (401 when there is no valid session), then the
/// store-level admin resolution (403 for an authenticated non-admin).
/// Running the gate before any body parsing preserves the TS ordering —
/// a non-admin with a malformed body still gets 403, not 400. The store
/// entry points re-resolve internally, so they refuse non-admins even
/// when called directly; this gate exists for the response ordering.
/// Returns the resolved admin plus the allowlist built from
/// `ADMIN_EMAILS`, which the store call reuses.
async fn gate(pool: &PgPool, headers: &HeaderMap) -> Result<(Admin, Vec<String>), ApiError> {
    let ident = identity(pool, headers).await?;
    let allowlist = admin_allowlist(std::env::var("ADMIN_EMAILS").ok().as_deref());
    let admin = require_admin(pool, &ident.system_id, &allowlist).await?;
    Ok((admin, allowlist))
}

/// GET /api/admin/announcements — `ok({ data: rows })` in TS, so the
/// envelope data carries the rows under a nested `data` key.
async fn list_announcements_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let rows = list_announcements(&pool, &admin.system_id, &allowlist).await?;
    Ok(success(StatusCode::OK, json!({ "data": rows })))
}

/// POST /api/admin/announcements
async fn create_announcement_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let object = parse_record(&body)?;

    let title = object
        .get("title")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if title.is_empty() {
        return Err(bad_request("Title is required"));
    }
    let message = object
        .get("body")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if message.is_empty() {
        return Err(bad_request("Body is required"));
    }
    // TS checks the raw (untrimmed) level string against the allowed set.
    let level = object
        .get("level")
        .and_then(Value::as_str)
        .filter(|level| ["info", "warning", "critical"].contains(level))
        .unwrap_or("info")
        .to_owned();
    let push = object.get("push") == Some(&Value::Bool(true));

    let created = create_announcement(
        &pool,
        &admin.system_id,
        &allowlist,
        &NewAnnouncement {
            title: title.to_owned(),
            body: message.to_owned(),
            level,
            push,
        },
    )
    .await?;

    let mut value = json!(created.announcement);
    if let Some(record) = value.as_object_mut() {
        record.insert("recipientCount".to_owned(), json!(created.recipient_count));
    }
    Ok(success(StatusCode::CREATED, value))
}

/// PATCH /api/admin/announcements/{id}
async fn set_announcement_active_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let object = parse_record(&body)?;

    let Some(active) = object.get("active").and_then(Value::as_bool) else {
        return Err(bad_request("active (boolean) is required"));
    };

    let found = set_announcement_active(&pool, &admin.system_id, &allowlist, &id, active).await?;
    if !found {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Announcement not found".into(),
        ));
    }
    Ok(success(
        StatusCode::OK,
        json!({ "id": id, "active": active }),
    ))
}

/// DELETE /api/admin/announcements/{id}
async fn delete_announcement_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    store_delete_announcement(&pool, &admin.system_id, &allowlist, &id).await?;
    Ok(success(
        StatusCode::OK,
        json!({ "id": id, "deleted": true }),
    ))
}

/// GET /api/admin/settings
async fn get_settings(
    State(pool): State<PgPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let maintenance = maintenance_state(&pool, &admin.system_id, &allowlist).await?;
    Ok(success(
        StatusCode::OK,
        json!({ "maintenance": maintenance }),
    ))
}

/// PUT /api/admin/settings
async fn update_settings_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let object = parse_record(&body)?;

    let maintenance_enabled = object.get("maintenanceEnabled").and_then(Value::as_bool);
    let maintenance_message = match object.get("maintenanceMessage").and_then(Value::as_str) {
        Some(raw) => {
            let trimmed = solara_domain::trim_js(raw);
            Some((!trimmed.is_empty()).then(|| trimmed.to_owned()))
        }
        None => None,
    };

    let state = update_settings(
        &pool,
        &admin.system_id,
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled,
            maintenance_message,
        },
    )
    .await?;
    let Some(maintenance) = state else {
        return Err(bad_request("No supported settings to update"));
    };
    Ok(success(
        StatusCode::OK,
        json!({ "maintenance": maintenance }),
    ))
}

/// GET /api/admin/metrics — `ok(metrics)` in TS: the metrics object is
/// the envelope data directly, with no wrapper key.
async fn get_metrics_handler(
    State(pool): State<PgPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (admin, allowlist) = gate(&pool, &headers).await?;
    let now = metrics_now();
    let metrics = get_metrics(&pool, &admin.system_id, &allowlist, &now).await?;
    Ok(success(StatusCode::OK, metrics))
}
