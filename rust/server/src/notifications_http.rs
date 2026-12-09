use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use solara_store::notifications::{
    list as store_list, mark_all_read, parse_data, parse_limit, set_read, unread_count,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/notifications", get(list_notifications))
        .route("/api/notifications/read-all", post(read_all))
        .route("/api/notifications/{id}", patch(mark_read))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListQuery {
    limit: Option<String>,
    unread_only: Option<String>,
}

// GET /api/notifications
async fn list_notifications(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let limit = parse_limit(query.limit.as_deref());
    let unread_only = query.unread_only.as_deref() == Some("1");

    let rows = store_list(&pool, &owner, limit, unread_only).await?;
    let unread = unread_count(&pool, &owner).await?;

    // TS maps each row with `data: parseData(row.data)`; every other field
    // stays the raw stored row.
    let notifications: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut value = json!(row);
            if let Some(object) = value.as_object_mut() {
                let data = parse_data(row.data.as_deref()).unwrap_or(Value::Null);
                object.insert("data".to_owned(), data);
            }
            value
        })
        .collect();

    let mut response = success(
        StatusCode::OK,
        json!({ "notifications": notifications, "unreadCount": unread }),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=0, s-maxage=10, stale-while-revalidate=20"),
    );
    Ok(response)
}

// PATCH /api/notifications/{id}
async fn mark_read(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;

    // TS: `const read = !parsed.error && parsed.data.read !== false`, so an
    // unparseable body marks the notification unread, and only an explicit
    // JSON `false` for `read` does the same; anything else marks it read.
    let parsed = serde_json::from_slice::<Value>(&body);
    let read = match parsed {
        Ok(value) => value.get("read") != Some(&Value::Bool(false)),
        Err(_) => false,
    };

    let Some(notification) = set_read(&pool, &owner, &id, read).await? else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Notification not found.".into(),
        ));
    };
    Ok(success(StatusCode::OK, notification))
}

// POST /api/notifications/read-all
async fn read_all(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let marked_read = mark_all_read(&pool, &owner).await?;
    Ok(success(
        StatusCode::OK,
        json!({ "markedRead": marked_read }),
    ))
}
