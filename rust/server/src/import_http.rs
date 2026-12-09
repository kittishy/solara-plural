use crate::{
    api::{ApiError, success},
    auth_http::identity,
};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::post,
};
use solara_store::import::{ImportError, import_bundle};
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
