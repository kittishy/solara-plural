use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::{Map, Value};
use solara_store::front_history::{
    FrontHistoryStore, HistoryFields, StoreError, parse_datetime_local_value,
};
use sqlx::PgPool;
use std::collections::BTreeMap;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/front/history", get(list).post(create))
        .route("/api/front/history/{id}", put(update))
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        let status = match error {
            StoreError::NotFound => StatusCode::NOT_FOUND,
            StoreError::InvalidMember => StatusCode::BAD_REQUEST,
            StoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
            StoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
}

const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];
const FRONT_NOTE_MAX: usize = 2_000;

/// Mirror TS `parseJsonRecord`: invalid JSON and non-object payloads are
/// distinct 400s.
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

/// JS `String(value)` for the tier error message (same helper shape as the
/// domain front normalizer): objects render `[object Object]`, arrays join
/// with commas and nullish items vanish.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Array(values) => values
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        _ => value.to_string(),
    }
}

/// JS `Number(raw)`: missing stays missing, blank is 0, anything else that
/// does not parse whole is NaN (`None` here).
fn js_number(raw: Option<&str>) -> Option<f64> {
    let raw = raw?;
    let text = solara_domain::trim_js(raw);
    if text.is_empty() {
        return Some(0.0);
    }
    text.parse::<f64>().ok()
}

/// TS: `limit = Math.min(Number(limit ?? 50), 100)`, `offset = Number(offset
/// ?? 0)`. NaN (which crashes the TS/Postgres path) falls back to the
/// defaults, fractions truncate, and negatives clamp to 0.
fn page_params(limit: Option<&str>, offset: Option<&str>) -> (i64, i64) {
    let limit_value = js_number(limit)
        .filter(|value| !value.is_nan())
        .unwrap_or(50.0)
        .min(100.0);
    let offset_value = js_number(offset)
        .filter(|value| !value.is_nan())
        .unwrap_or(0.0);
    let limit = if limit_value <= 0.0 {
        0
    } else {
        limit_value as i64
    };
    let offset = if offset_value <= 0.0 {
        0
    } else {
        offset_value as i64
    };
    (limit, offset)
}

/// Shared POST/PUT validation in the TS order: note length, memberIds
/// shape, dates present, end not before start, member ownership (DB),
/// then memberTiers references and tier values.
async fn validate_fields(
    store: &FrontHistoryStore,
    system_id: &str,
    body: &Map<String, Value>,
) -> Result<HistoryFields, ApiError> {
    let bad_request = |message: String| ApiError(StatusCode::BAD_REQUEST, message);

    let note_text = body
        .get("note")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or("");
    if note_text.encode_utf16().count() > FRONT_NOTE_MAX {
        return Err(bad_request(format!(
            "Note is too long (max {FRONT_NOTE_MAX} characters)"
        )));
    }
    let note = (!note_text.is_empty()).then(|| note_text.to_owned());

    let raw_member_ids = body
        .get("memberIds")
        .and_then(Value::as_array)
        .filter(|ids| !ids.is_empty())
        .ok_or_else(|| bad_request("memberIds must be a non-empty array".into()))?;

    let started_at = body
        .get("startedAt")
        .and_then(Value::as_str)
        .and_then(parse_datetime_local_value);
    let ended_at = body
        .get("endedAt")
        .and_then(Value::as_str)
        .and_then(parse_datetime_local_value);
    let (started_at, ended_at) = match (started_at, ended_at) {
        (Some(started_at), Some(ended_at)) => (started_at, ended_at),
        _ => return Err(bad_request("startedAt and endedAt are required".into())),
    };
    if ended_at < started_at {
        return Err(bad_request("endedAt must be after startedAt".into()));
    }

    // Non-string ids can never match a member row; TS surfaces them through
    // the same count mismatch, before the tier checks.
    let mut member_ids = Vec::with_capacity(raw_member_ids.len());
    for raw_id in raw_member_ids {
        let Some(member_id) = raw_id.as_str() else {
            return Err(bad_request("One or more memberIds are invalid".into()));
        };
        member_ids.push(member_id.to_owned());
    }
    store.validate_members(system_id, &member_ids).await?;

    let mut member_tiers = BTreeMap::new();
    if let Some(raw_tiers) = body.get("memberTiers").filter(|value| !value.is_null()) {
        let Some(tiers) = raw_tiers.as_object() else {
            return Err(bad_request(
                "memberTiers must be an object mapping member IDs to tier values".into(),
            ));
        };
        for (member_id, tier) in tiers {
            if !member_ids.iter().any(|id| id == member_id) {
                return Err(bad_request(format!(
                    "memberTiers references member \"{member_id}\" not in memberIds"
                )));
            }
            let Some(tier) = tier.as_str().filter(|role| TIERS.contains(role)) else {
                return Err(bad_request(format!(
                    "Invalid tier \"{}\" for member \"{member_id}\". Must be one of: {}",
                    js_string(tier),
                    TIERS.join(", ")
                )));
            };
            member_tiers.insert(member_id.clone(), tier.to_owned());
        }
    }

    Ok(HistoryFields {
        member_ids,
        member_tiers,
        started_at,
        ended_at,
        note,
    })
}

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<String>,
    offset: Option<String>,
}

// GET /api/front/history — ended front entries, newest first
async fn list(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let (limit, offset) = page_params(query.limit.as_deref(), query.offset.as_deref());
    let entries = FrontHistoryStore::new(pool)
        .list(&owner, limit, offset)
        .await?;
    let mut response = success(StatusCode::OK, entries);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=0, s-maxage=20, stale-while-revalidate=60"),
    );
    Ok(response)
}

// POST /api/front/history — create a retroactive front entry
async fn create(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let record = parse_record(&body)?;
    let store = FrontHistoryStore::new(pool);
    let fields = validate_fields(&store, &owner, &record).await?;
    let entry = store.create(&owner, &fields).await?;
    Ok(success(StatusCode::CREATED, entry))
}

// PUT /api/front/history/{id} — replace one of this system's entries.
// TS resolves the existing entry (404) before parsing the body.
async fn update(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let store = FrontHistoryStore::new(pool);
    if !store.exists(&owner, &id).await? {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Front entry not found".into(),
        ));
    }
    let record = parse_record(&body)?;
    let fields = validate_fields(&store, &owner, &record).await?;
    let entry = store.update(&owner, &id, &fields).await?;
    Ok(success(StatusCode::OK, entry))
}
