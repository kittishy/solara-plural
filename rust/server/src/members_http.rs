use crate::account_profile::is_valid_avatar_url;
use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use solara_store::members::{NewMember, create, save_custom_values};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    // Avatar data URLs can reach ~600 KB like the profile route.
    Router::new()
        .route("/api/members", get(list).post(create_member))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
}

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<String>,
    offset: Option<String>,
}

async fn list(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?;
    let (limit, offset) =
        solara_domain::members::pagination(query.limit.as_deref(), query.offset.as_deref());
    let page = solara_store::members::list(&pool, &owner.system_id, limit, offset)
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Could not load members".into(),
            )
        })?;
    Ok(success(StatusCode::OK, page))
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

fn read_optional_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

async fn create_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let object = parse_record(&body)?;

    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if name.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "Name is required".into()));
    }
    let Some(tags) = solara_domain::members::read_tags(object.get("tags")) else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "tags must be an array of strings".into(),
        ));
    };

    let cap_error = solara_domain::members::first_cap_violation(&[
        ("Name", object.get("name"), 100),
        ("Pronouns", object.get("pronouns"), 100),
        ("Role", object.get("role"), 100),
        ("Color", object.get("color"), 32),
        ("Description", object.get("description"), 5_000),
        ("Notes", object.get("notes"), 10_000),
    ])
    .or_else(|| solara_domain::members::tags_cap_violation(&tags));
    if let Some(error) = cap_error {
        return Err(ApiError(StatusCode::BAD_REQUEST, error));
    }

    let avatar_url = read_optional_string(object.get("avatarUrl"));
    if let Some(avatar) = &avatar_url
        && !is_valid_avatar_url(solara_domain::trim_js(avatar))
    {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Avatar must be an https:// URL or an image data URL within the size limit".into(),
        ));
    }

    let member = create(
        &pool,
        &owner,
        &NewMember {
            name: name.to_owned(),
            pronouns: read_optional_string(object.get("pronouns")),
            avatar_url,
            description: read_optional_string(object.get("description")),
            color: read_optional_string(object.get("color")),
            role: read_optional_string(object.get("role")),
            tags_json: (!tags.is_empty()).then(|| serde_json::to_string(&tags).unwrap_or_default()),
            notes: read_optional_string(object.get("notes")),
        },
    )
    .await?;

    let custom_values = object.get("customFieldValues").and_then(Value::as_object);
    let saved = save_custom_values(&pool, &owner, &member.id, custom_values).await?;
    let mut custom_field_values = Map::new();
    for (field_id, value) in saved {
        custom_field_values.insert(field_id, Value::String(value));
    }

    Ok(success(
        StatusCode::CREATED,
        json!({
            "id": member.id,
            "systemId": member.system_id,
            "name": member.name,
            "pronouns": member.pronouns,
            "avatarUrl": member.avatar_url,
            "description": member.description,
            "color": member.color,
            "role": member.role,
            "tags": tags,
            "notes": member.notes,
            "isArchived": member.is_archived,
            "createdAt": member.created_at,
            "updatedAt": member.updated_at,
            "customFieldValues": custom_field_values,
        }),
    ))
}
