use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{delete, get},
};
use serde_json::{Map, Value, json};
use solara_store::custom_fields::{
    NewCustomField, create, delete as store_delete, get as store_get, list,
    normalize_custom_field_description, normalize_custom_field_name, parse_custom_field_options,
    parse_custom_field_type, update,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/custom-fields", get(list_fields).post(create_field))
        .route(
            "/api/custom-fields/{id}",
            delete(remove_field).patch(update_field),
        )
}

const NAME_ERROR: &str = "Field name is required and must be 80 characters or less.";
const SELECT_ERROR: &str = "Select fields need at least one option.";
const NOT_FOUND_ERROR: &str = "Custom field not found.";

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

// GET /api/custom-fields
async fn list_fields(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let fields = list(&pool, &owner).await.map_err(|_| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not load custom fields".into(),
        )
    })?;
    let mut response = success(StatusCode::OK, json!({ "fields": fields }));
    // TS CACHE_FRESH_LONG.
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60, stale-while-revalidate=300"),
    );
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(response)
}

// POST /api/custom-fields
async fn create_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;

    let name = normalize_custom_field_name(payload.get("name"));
    let field_type =
        parse_custom_field_type(payload.get("type").and_then(Value::as_str)).unwrap_or("text");
    let Some(name) = name else {
        return Err(ApiError(StatusCode::BAD_REQUEST, NAME_ERROR.into()));
    };

    let options = if field_type == "select" {
        parse_custom_field_options(payload.get("options"))
    } else {
        Vec::new()
    };
    if field_type == "select" && options.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, SELECT_ERROR.into()));
    }

    let field = create(
        &pool,
        &owner,
        &NewCustomField {
            name,
            description: normalize_custom_field_description(payload.get("description")),
            field_type: field_type.to_owned(),
            options,
        },
    )
    .await?;
    Ok(success(StatusCode::CREATED, json!({ "field": field })))
}

// PATCH /api/custom-fields/{id}
async fn update_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;

    let Some(current) = store_get(&pool, &owner, &id).await? else {
        return Err(ApiError(StatusCode::NOT_FOUND, NOT_FOUND_ERROR.into()));
    };

    let field_type = parse_custom_field_type(payload.get("type").and_then(Value::as_str))
        .or_else(|| parse_custom_field_type(Some(current.field_type.as_str())))
        .unwrap_or("text");

    let next_name = if payload.contains_key("name") {
        normalize_custom_field_name(payload.get("name"))
    } else {
        Some(current.name.clone())
    };
    let Some(next_name) = next_name else {
        return Err(ApiError(StatusCode::BAD_REQUEST, NAME_ERROR.into()));
    };

    let next_options = if field_type == "select" {
        if payload.contains_key("options") {
            parse_custom_field_options(payload.get("options"))
        } else {
            // TS re-parses the stored options when the payload omits them.
            let stored = serde_json::to_value(&current.options).unwrap_or_default();
            parse_custom_field_options(Some(&stored))
        }
    } else {
        Vec::new()
    };
    if field_type == "select" && next_options.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, SELECT_ERROR.into()));
    }

    let next_description = if payload.contains_key("description") {
        normalize_custom_field_description(payload.get("description"))
    } else {
        current.description.clone()
    };

    let Some(field) = update(
        &pool,
        &owner,
        &id,
        &NewCustomField {
            name: next_name,
            description: next_description,
            field_type: field_type.to_owned(),
            options: next_options,
        },
    )
    .await?
    else {
        return Err(ApiError(StatusCode::NOT_FOUND, NOT_FOUND_ERROR.into()));
    };
    Ok(success(StatusCode::OK, json!({ "field": field })))
}

// DELETE /api/custom-fields/{id}
async fn remove_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    if !store_delete(&pool, &owner, &id).await? {
        return Err(ApiError(StatusCode::NOT_FOUND, NOT_FOUND_ERROR.into()));
    }
    Ok(success(StatusCode::OK, json!({ "deleted": true })))
}
