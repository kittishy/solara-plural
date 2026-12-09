use crate::auth_http::identity;
use axum::{
    Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use solara_domain::notes::{Mode, NoteFields, normalize};
use solara_store::notes::{Note, NotesStore, StoreError};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/notes", get(list).post(create))
        .route("/api/notes/pinned", get(pinned))
        .route("/api/notes/{id}", get(detail).put(update).delete(remove))
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"success": false, "error": self.1}))).into_response()
    }
}

impl From<StatusCode> for ApiError {
    fn from(status: StatusCode) -> Self {
        Self(
            status,
            status.canonical_reason().unwrap_or("Request failed").into(),
        )
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        let status = match error {
            StoreError::NotFound => StatusCode::NOT_FOUND,
            StoreError::InvalidMember => StatusCode::BAD_REQUEST,
            StoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
}

fn success(status: StatusCode, data: impl Serialize) -> Response {
    (status, Json(json!({"success": true, "data": data}))).into_response()
}

fn fields(body: Result<Json<Value>, JsonRejection>, mode: Mode) -> Result<NoteFields, ApiError> {
    let Json(value) = body.map_err(|rejection| {
        let status = match rejection.status() {
            StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
            other => other,
        };
        ApiError(status, "Invalid JSON payload".into())
    })?;
    normalize(&value, mode).map_err(|error| ApiError(StatusCode::BAD_REQUEST, error))
}

#[derive(Deserialize)]
struct Pagination {
    limit: Option<String>,
    offset: Option<String>,
}

async fn list(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(page): Query<Pagination>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let limit = page.limit.and_then(|s| s.parse().ok()).unwrap_or(200);
    let offset = page.offset.and_then(|s| s.parse().ok()).unwrap_or(0);
    Ok(success(
        StatusCode::OK,
        NotesStore::new(pool).list(&owner, limit, offset).await?,
    ))
}

async fn pinned(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    Ok(success(
        StatusCode::OK,
        NotesStore::new(pool).pinned(&owner).await?,
    ))
}

async fn detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    Ok(success(
        StatusCode::OK,
        NotesStore::new(pool).get(&owner, &id).await?,
    ))
}

fn saved(status: StatusCode, note: Note) -> Response {
    // Existing create/update responses contain the database note. The detail
    // endpoint adds isPinned, which belongs to the system's Home preference.
    let mut value = json!(note);
    if let Some(object) = value.as_object_mut() {
        object.remove("isPinned");
    }
    success(status, value)
}

async fn create(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let values = fields(body, Mode::Create)?;
    Ok(saved(
        StatusCode::CREATED,
        NotesStore::new(pool).create(&owner, &values).await?,
    ))
}

async fn update(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let values = fields(body, Mode::Update)?;
    Ok(saved(
        StatusCode::OK,
        NotesStore::new(pool).update(&owner, &id, &values).await?,
    ))
}

async fn remove(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    NotesStore::new(pool).delete(&owner, &id).await?;
    Ok(success(StatusCode::OK, json!({"deleted":true})))
}
