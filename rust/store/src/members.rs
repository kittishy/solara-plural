use serde::Serialize;
use solara_domain::members::stored_tags;
use sqlx::{FromRow, PgPool};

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
