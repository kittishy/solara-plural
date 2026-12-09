use crate::api::ApiError;
use crate::auth_http::identity;
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use solara_store::export::export_system;
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/export", get(export_bundle))
}

fn export_filename() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    format!("solara-export-{millis}.json")
}

// GET /api/export mirrors the TS raw bundle (no envelope): pretty-printed
// JSON with attachment headers. Errors keep the shared envelope via ApiError.
async fn export_bundle(
    State(pool): State<PgPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let Some(bundle) = export_system(&pool, &owner).await? else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "System profile not found.".into(),
        ));
    };
    let body = serde_json::to_string_pretty(&bundle).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not serialize export".into(),
        )
    })?;
    let disposition = format!("attachment; filename=\"{}\"", export_filename());
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let disposition_value = HeaderValue::from_str(&disposition).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not serialize export".into(),
        )
    })?;
    response_headers.insert(header::CONTENT_DISPOSITION, disposition_value);
    Ok((StatusCode::OK, response_headers, body).into_response())
}
