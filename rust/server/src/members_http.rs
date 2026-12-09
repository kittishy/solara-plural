use crate::account_profile::is_valid_avatar_url;
use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use solara_store::members::{
    FullMember, NewMember, create, delete as store_delete, get as store_get, read_custom_values,
    save_custom_values, update as store_update,
};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    // Avatar data URLs can reach ~600 KB like the profile route.
    Router::new()
        .route("/api/members", get(list).post(create_member))
        .route("/api/members/{id}", get(detail).put(update).delete(remove))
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

/// Validated member fields plus the `tags` array the create/update responses
/// echo back (mirrors the TS handlers returning the validated `tags`).
struct MemberInput {
    new_member: NewMember,
    tags: Vec<String>,
}

/// Shared POST/PUT validation, in TS order: trimmed required name, tags
/// array shape, field/tag caps, then avatar URL validity.
fn validated_member(object: &Map<String, Value>) -> Result<MemberInput, ApiError> {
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

    let new_member = NewMember {
        name: name.to_owned(),
        pronouns: read_optional_string(object.get("pronouns")),
        avatar_url,
        description: read_optional_string(object.get("description")),
        color: read_optional_string(object.get("color")),
        role: read_optional_string(object.get("role")),
        tags_json: (!tags.is_empty()).then(|| serde_json::to_string(&tags).unwrap_or_default()),
        notes: read_optional_string(object.get("notes")),
    };
    Ok(MemberInput { new_member, tags })
}

fn member_json(member: &FullMember, tags: Vec<String>, custom: Vec<(String, String)>) -> Value {
    let mut custom_field_values = Map::new();
    for (field_id, value) in custom {
        custom_field_values.insert(field_id, Value::String(value));
    }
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
    })
}

async fn create_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let object = parse_record(&body)?;
    let MemberInput { new_member, tags } = validated_member(&object)?;

    let member = create(&pool, &owner, &new_member).await?;

    let custom_values = object.get("customFieldValues").and_then(Value::as_object);
    let saved = save_custom_values(&pool, &owner, &member.id, custom_values).await?;

    Ok(success(
        StatusCode::CREATED,
        member_json(&member, tags, saved),
    ))
}

async fn detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let Some(member) = store_get(&pool, &owner, &id).await? else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Member not found".into()));
    };
    let custom = read_custom_values(&pool, &owner, &id).await?;
    let tags = solara_domain::members::stored_tags(member.tags.as_deref());
    Ok(success(StatusCode::OK, member_json(&member, tags, custom)))
}

async fn update(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let object = parse_record(&body)?;
    let MemberInput { new_member, tags } = validated_member(&object)?;

    // Absent `notes` key preserves the stored value; a present key (even
    // null/non-string, which reads as None) overwrites it.
    let notes_present = object.contains_key("notes");
    let Some(member) = store_update(&pool, &owner, &id, &new_member, notes_present).await? else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Member not found".into()));
    };

    let custom_values = object.get("customFieldValues").and_then(Value::as_object);
    let saved = save_custom_values(&pool, &owner, &id, custom_values).await?;

    Ok(success(StatusCode::OK, member_json(&member, tags, saved)))
}

async fn remove(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    if !store_delete(&pool, &owner, &id).await? {
        return Err(ApiError(StatusCode::NOT_FOUND, "Member not found".into()));
    }
    Ok(success(StatusCode::OK, json!({"deleted": true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use serde_json::json;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    async fn unauthenticated_requests_get_401_before_body_parsing() {
        // Lazy pool: identity() rejects the missing cookie before any query
        // or body parsing, so this runs without a database.
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();

        let response = detail(
            State(pool.clone()),
            HeaderMap::new(),
            Path("m-a".to_string()),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let response = update(
            State(pool.clone()),
            HeaderMap::new(),
            Path("m-a".to_string()),
            Bytes::from_static(b"not json"),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let json: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(json, json!({"success": false, "error": "Unauthorized"}));

        let response = remove(State(pool), HeaderMap::new(), Path("m-a".to_string()))
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn member_detail_only_accesses_the_session_owner() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TEMP TABLE systems (id text primary key, email text, account_type text, suspended_at timestamptz);
             CREATE TEMP TABLE rust_sessions (token_digest bytea, system_id text, expires_at timestamptz);
             CREATE TEMP TABLE members (id text primary key, system_id text, name text, pronouns text, avatar_url text, description text, color text, role text, tags text, notes text, is_archived int, created_at timestamp, updated_at timestamp);
             CREATE TEMP TABLE custom_fields (id text primary key, system_id text, type text, options text);
             CREATE TEMP TABLE member_field_values (id text primary key, system_id text, member_id text, field_id text, value text, created_at timestamp, updated_at timestamp, UNIQUE (member_id, field_id));
             INSERT INTO systems (id, email, account_type) VALUES
               ('a', 'a@example.test', 'system'),
               ('b', 'b@example.test', 'system');
             INSERT INTO members (id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived, created_at, updated_at) VALUES
               ('m-a', 'a', 'Alpha', 'she/her', 'https://example.test/a.png', 'first', '#aabbcc', 'host', '[\"calm\",\"bright\"]', 'keep me', 0, '2026-01-01 00:00:00', '2026-01-01 00:00:00'),
               ('m-b', 'b', 'Beta', NULL, NULL, NULL, NULL, NULL, '[\"secret\"]', 'b notes', 0, '2026-01-01 00:00:00', '2026-01-01 00:00:00');
             INSERT INTO custom_fields (id, system_id, type, options) VALUES ('field-1', 'a', 'text', NULL);
             INSERT INTO member_field_values (id, system_id, member_id, field_id, value, created_at, updated_at)
               VALUES ('fv-1', 'a', 'm-a', 'field-1', 'calm', '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let headers_for = |token: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(
                "cookie",
                format!("{}={token}", solara_auth::COOKIE_NAME)
                    .parse()
                    .unwrap(),
            );
            headers
        };
        for (token, system_id) in [("00".repeat(32), "a"), ("11".repeat(32), "b")] {
            sqlx::query("INSERT INTO rust_sessions VALUES ($1, $2, now() + interval '1 hour')")
                .bind(solara_auth::session_digest(&token).unwrap().to_vec())
                .bind(system_id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let headers_a = headers_for(&"00".repeat(32));
        let headers_b = headers_for(&"11".repeat(32));

        async fn body_json(response: Response) -> (StatusCode, Value) {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
            (status, serde_json::from_slice(&bytes).unwrap())
        }

        // Unauthenticated: 401 before any member lookup.
        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                HeaderMap::new(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body, json!({"success": false, "error": "Unauthorized"}));

        // GET returns the owner's own member with parsed tags and custom values.
        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({
                "success": true,
                "data": {
                    "id": "m-a",
                    "systemId": "a",
                    "name": "Alpha",
                    "pronouns": "she/her",
                    "avatarUrl": "https://example.test/a.png",
                    "description": "first",
                    "color": "#aabbcc",
                    "role": "host",
                    "tags": ["calm", "bright"],
                    "notes": "keep me",
                    "isArchived": 0,
                    "createdAt": "2026-01-01T00:00:00.000Z",
                    "updatedAt": "2026-01-01T00:00:00.000Z",
                    "customFieldValues": {"field-1": "calm"}
                }
            })
        );

        // Isolation: A's token cannot read B's member by id.
        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-b".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({"success": false, "error": "Member not found"}));

        // PUT without a `notes` key updates fields, trims the name, saves
        // custom values, and preserves the stored notes.
        let payload = json!({
            "name": " Alpha Prime ",
            "pronouns": "they/them",
            "avatarUrl": "https://example.test/new.png",
            "description": "updated",
            "color": "#112233",
            "role": "member",
            "tags": ["calm"],
            "customFieldValues": {"field-1": "brave"}
        })
        .to_string();
        let (status, body) = body_json(
            update(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
                Bytes::from(payload),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["name"], "Alpha Prime");
        assert_eq!(body["data"]["pronouns"], "they/them");
        assert_eq!(body["data"]["avatarUrl"], "https://example.test/new.png");
        assert_eq!(body["data"]["description"], "updated");
        assert_eq!(body["data"]["color"], "#112233");
        assert_eq!(body["data"]["role"], "member");
        assert_eq!(body["data"]["tags"], json!(["calm"]));
        assert_eq!(body["data"]["notes"], "keep me");
        assert_eq!(
            body["data"]["customFieldValues"],
            json!({"field-1": "brave"})
        );

        // PUT with a present non-string `notes` overwrites it (null).
        let payload = json!({
            "name": "Alpha Prime",
            "tags": ["calm"],
            "notes": 42
        })
        .to_string();
        let (status, body) = body_json(
            update(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
                Bytes::from(payload),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["notes"], Value::Null);

        // The null is persisted, not just echoed.
        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["notes"], Value::Null);
        assert_eq!(
            body["data"]["customFieldValues"],
            json!({"field-1": "brave"})
        );

        // PUT against a foreign id is a 404 after validation passes.
        let payload = json!({"name": "Nope", "tags": []}).to_string();
        let (status, body) = body_json(
            update(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-b".to_string()),
                Bytes::from(payload),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({"success": false, "error": "Member not found"}));

        // DELETE removes the member; a second DELETE and a later GET are 404.
        let (status, body) = body_json(
            remove(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"success": true, "data": {"deleted": true}}));

        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({"success": false, "error": "Member not found"}));

        let (status, body) = body_json(
            remove(
                State(pool.clone()),
                headers_a.clone(),
                Path("m-a".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({"success": false, "error": "Member not found"}));

        // B's member survived all of A's operations.
        let (status, body) = body_json(
            detail(
                State(pool.clone()),
                headers_b.clone(),
                Path("m-b".to_string()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["name"], "Beta");
        assert_eq!(body["data"]["notes"], "b notes");
    }
}
