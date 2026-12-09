use serde::Serialize;
use serde_json::{Map, Value};
use solara_domain::members::{
    normalize_custom_value, parse_custom_field_type, stored_option_values, stored_tags,
};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MemberSummary {
    id: String,
    name: String,
    pronouns: Option<String>,
    role: Option<String>,
    color: Option<String>,
    avatar_url: Option<String>,
    #[serde(serialize_with = "serialize_tags")]
    tags: Option<String>,
}

fn serialize_tags<S: serde::Serializer>(
    raw: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    stored_tags(raw.as_deref()).serialize(serializer)
}

#[derive(Serialize)]
pub struct MemberPage {
    pub data: Vec<MemberSummary>,
    pub total: i64,
}

pub async fn list(
    pool: &PgPool,
    owner: &str,
    limit: i64,
    offset: i64,
) -> Result<MemberPage, sqlx::Error> {
    let rows = sqlx::query_as(
        "SELECT id, name, pronouns, role, tags, color, avatar_url
        FROM members WHERE system_id = $1 AND is_archived = 0 ORDER BY name, id LIMIT $2 OFFSET $3",
    )
    .bind(owner)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool);
    let total =
        sqlx::query_scalar("SELECT count(*) FROM members WHERE system_id = $1 AND is_archived = 0")
            .bind(owner)
            .fetch_one(pool);
    let (data, total) = tokio::try_join!(rows, total)?;
    Ok(MemberPage { data, total })
}

pub struct NewMember {
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags_json: Option<String>,
    pub notes: Option<String>,
}

#[derive(FromRow)]
pub struct FullMember {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Option<String>,
    pub notes: Option<String>,
    pub is_archived: i32,
    pub created_at: String,
    pub updated_at: String,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";
const FULL_COLUMNS: &str = "id, system_id, name, pronouns, avatar_url, description, \
     color, role, tags, notes, is_archived";

pub async fn create(
    pool: &PgPool,
    owner: &str,
    new: &NewMember,
) -> Result<FullMember, sqlx::Error> {
    let id = Uuid::new_v4().simple().to_string();
    sqlx::query_as(&format!(
        "INSERT INTO members (id, system_id, name, pronouns, avatar_url, description,
                              color, role, tags, notes, is_archived, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 0,
                 now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
         RETURNING {FULL_COLUMNS},
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                   to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at"
    ))
    .bind(&id)
    .bind(owner)
    .bind(&new.name)
    .bind(&new.pronouns)
    .bind(&new.avatar_url)
    .bind(&new.description)
    .bind(&new.color)
    .bind(&new.role)
    .bind(&new.tags_json)
    .bind(&new.notes)
    .fetch_one(pool)
    .await
}

/// Mirror `saveMemberCustomFieldValues`: only fields defined for this system,
/// only ids present in the payload; blank or disallowed select values delete
/// the stored row. Returns the saved (fieldId, value) pairs in field order.
pub async fn save_custom_values(
    pool: &PgPool,
    owner: &str,
    member_id: &str,
    raw: Option<&Map<String, Value>>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let fields: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id, type, options FROM custom_fields WHERE system_id = $1")
            .bind(owner)
            .fetch_all(pool)
            .await?;

    let mut saved = Vec::new();
    for (field_id, field_type, options) in fields {
        let Some(value) = raw.get(&field_id) else {
            continue;
        };
        let field_type = parse_custom_field_type(Some(&field_type)).unwrap_or("text");
        let normalized = normalize_custom_value(field_type, Some(value));
        let allowed = field_type != "select"
            || normalized.is_none()
            || normalized.as_deref().is_some_and(|v| {
                stored_option_values(options.as_deref())
                    .iter()
                    .any(|o| o == v)
            });

        if !allowed || normalized.is_none() {
            sqlx::query(
                "DELETE FROM member_field_values
                 WHERE system_id = $1 AND member_id = $2 AND field_id = $3",
            )
            .bind(owner)
            .bind(member_id)
            .bind(&field_id)
            .execute(pool)
            .await?;
            continue;
        }

        let normalized = normalized.unwrap();
        let id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO member_field_values (id, system_id, member_id, field_id, value, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
             ON CONFLICT (member_id, field_id)
             DO UPDATE SET value = EXCLUDED.value, updated_at = now() AT TIME ZONE 'UTC'",
        )
        .bind(&id)
        .bind(owner)
        .bind(member_id)
        .bind(&field_id)
        .bind(&normalized)
        .execute(pool)
        .await?;
        saved.push((field_id, normalized));
    }
    Ok(saved)
}

pub async fn get(pool: &PgPool, owner: &str, id: &str) -> Result<Option<FullMember>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {FULL_COLUMNS},
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM members WHERE id = $1 AND system_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await
}

/// `notes_present` mirrors the TS `body.notes === undefined` check: when the
/// key is absent the stored notes are preserved instead of overwritten.
pub async fn update(
    pool: &PgPool,
    owner: &str,
    id: &str,
    new: &NewMember,
    notes_present: bool,
) -> Result<Option<FullMember>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE members
         SET name = $3, pronouns = $4, avatar_url = $5, description = $6,
             color = $7, role = $8, tags = $9,
             notes = CASE WHEN $10 THEN $11 ELSE notes END,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1 AND system_id = $2
         RETURNING {FULL_COLUMNS},
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                   to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at"
    ))
    .bind(id)
    .bind(owner)
    .bind(&new.name)
    .bind(&new.pronouns)
    .bind(&new.avatar_url)
    .bind(&new.description)
    .bind(&new.color)
    .bind(&new.role)
    .bind(&new.tags_json)
    .bind(notes_present)
    .bind(&new.notes)
    .fetch_optional(pool)
    .await
}

pub async fn delete(pool: &PgPool, owner: &str, id: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM members WHERE id = $1 AND system_id = $2")
        .bind(id)
        .bind(owner)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn read_custom_values(
    pool: &PgPool,
    owner: &str,
    member_id: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT field_id, value FROM member_field_values
         WHERE system_id = $1 AND member_id = $2 AND value IS NOT NULL AND value <> ''",
    )
    .bind(owner)
    .bind(member_id)
    .fetch_all(pool)
    .await
}
