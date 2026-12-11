use crate::{
    api::{ApiError, success},
    auth_http::identity,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{post, put},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use solara_store::import::{ImportError, import_bundle, import_on_connection};
use sqlx::PgPool;

/// Body limit applied to [`routes`]: a Solara export of a system whose
/// members carry data-URL avatars (up to ~600 KB each in TS) or long notes
/// far exceeds the 16 KiB auth limit and the 2 MiB profile limit, so the
/// import route accepts up to 16 MiB of JSON.
pub const REQUIRED_BODY_LIMIT: usize = 16 * 1024 * 1024;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/import", post(import_members))
        .layer(DefaultBodyLimit::max(REQUIRED_BODY_LIMIT))
        .route(
            "/api/import/uploads/{id}/{index}",
            put(upload_chunk).layer(DefaultBodyLimit::max(1_400_000)),
        )
        .route("/api/import/uploads/{id}/complete", post(complete_upload))
}

const CHUNK: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    total_bytes: usize,
    chunk: String,
}

fn upload_id(id: &str) -> Result<String, ApiError> {
    uuid::Uuid::parse_str(id)
        .map(|id| id.to_string())
        .map_err(|_| StatusCode::BAD_REQUEST.into())
}

async fn upload_chunk(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((id, index)): Path<(String, usize)>,
    Json(chunk): Json<Chunk>,
) -> Result<StatusCode, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let id = upload_id(&id)?;
    let total = chunk.total_bytes;
    if !(1..=REQUIRED_BODY_LIMIT).contains(&total) || index >= total.div_ceil(CHUNK) {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    let offset = index * CHUNK;
    let bytes = STANDARD
        .decode(chunk.chunk)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if bytes.len() != CHUNK.min(total - offset) {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    let mut tx = pool.begin().await?;
    if index == 0 {
        // Serialize new reservations for this owner, including concurrent requests on different instances.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 761))")
            .bind(&owner)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM import_uploads WHERE system_id=$1 AND expires_at<=now()")
            .bind(&owner)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO import_uploads(system_id,upload_id,total_bytes)
            SELECT $1,$2::text::uuid,$3 WHERE (SELECT count(*) FROM import_uploads WHERE system_id=$1 AND receipt IS NULL)<2
            AND (SELECT count(*) FROM import_uploads WHERE system_id=$1)<64 ON CONFLICT DO NOTHING")
            .bind(&owner).bind(&id).bind(total as i32).execute(&mut *tx).await?;
    }
    // Only append the next part. A byte-identical retransmission or a replay of a
    // completed upload is acknowledged without growing or importing it again.
    let accepted = sqlx::query("UPDATE import_uploads SET payload=CASE
        WHEN receipt IS NULL AND octet_length(payload)=$4 THEN payload || $5 ELSE payload END
        WHERE system_id=$1 AND upload_id=$2::text::uuid AND total_bytes=$3 AND expires_at>now()
        AND (receipt IS NOT NULL OR octet_length(payload)=$4 OR substring(payload FROM ($4+1) FOR octet_length($5::bytea))=$5)")
        .bind(owner).bind(id).bind(total as i32).bind(offset as i32).bind(bytes)
        .execute(&mut *tx).await?.rows_affected();
    if accepted != 1 {
        return Err(StatusCode::CONFLICT.into());
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn complete_upload(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(_): Json<serde_json::Value>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let id = upload_id(&id)?;
    let mut tx = pool.begin().await?;
    let (payload, receipt, total): (Vec<u8>, Option<String>, i32) = sqlx::query_as(
        "SELECT payload,receipt,total_bytes FROM import_uploads WHERE system_id=$1 AND upload_id=$2::text::uuid AND expires_at>now() FOR UPDATE")
        .bind(&owner).bind(&id).fetch_optional(&mut *tx).await?.ok_or(StatusCode::NOT_FOUND)?;
    if let Some(saved) = receipt {
        let summary: serde_json::Value =
            serde_json::from_str(&saved).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        return Ok(success(StatusCode::OK, summary));
    }
    if payload.len() != total as usize {
        return Err(StatusCode::CONFLICT.into());
    }
    let summary = import_on_connection(&mut tx, &owner, &payload).await?;
    let receipt = serde_json::to_string(&summary).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query("UPDATE import_uploads SET payload=''::bytea,receipt=$3,expires_at=now()+interval '24 hours' WHERE system_id=$1 AND upload_id=$2::text::uuid")
        .bind(owner).bind(id).bind(receipt).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(success(StatusCode::OK, summary))
}

impl From<ImportError> for ApiError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::InvalidJson | ImportError::InvalidFormat => {
                Self(StatusCode::BAD_REQUEST, error.to_string())
            }
            ImportError::Database(_) => Self(
                StatusCode::SERVICE_UNAVAILABLE,
                "Service Unavailable".into(),
            ),
        }
    }
}

/// POST /api/import mirrors the TS handler: authentication (the session's
/// system id is the import target) is checked before the body is parsed,
/// and the store returns the TS counts payload unchanged.
async fn import_members(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let summary = import_bundle(&pool, &owner, &body).await?;
    Ok(success(StatusCode::OK, summary))
}
