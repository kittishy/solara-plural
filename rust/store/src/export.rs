use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// Mirror the TS `safeJsonArray`: a falsy stored value, unparseable JSON, or a
/// parsed non-array all yield an empty list; a parsed array is kept verbatim
/// (element types preserved, unlike `stored_tags`).
fn safe_json_array(raw: Option<&str>) -> Vec<Value> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

/// Raw export bundle returned by `GET /api/export` (no envelope), mirroring
/// the TS top-level shape and key order.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundle {
    pub version: i64,
    pub exported_at: String,
    pub system: ExportSystem,
    pub members: Vec<ExportMember>,
    pub front_history: Vec<ExportFrontEntry>,
    pub notes: Vec<ExportNote>,
    pub custom_fields: ExportCustomFields,
    pub integrations: ExportIntegrations,
    pub social: ExportSocial,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportSystem {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub account_type: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportMember {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Vec<Value>,
    pub notes: Option<String>,
    pub is_archived: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(FromRow)]
struct MemberRow {
    id: String,
    system_id: String,
    name: String,
    pronouns: Option<String>,
    avatar_url: Option<String>,
    description: Option<String>,
    color: Option<String>,
    role: Option<String>,
    tags: Option<String>,
    notes: Option<String>,
    is_archived: i32,
    created_at: String,
    updated_at: String,
}

impl From<MemberRow> for ExportMember {
    fn from(row: MemberRow) -> Self {
        Self {
            id: row.id,
            system_id: row.system_id,
            name: row.name,
            pronouns: row.pronouns,
            avatar_url: row.avatar_url,
            description: row.description,
            color: row.color,
            role: row.role,
            tags: safe_json_array(row.tags.as_deref()),
            notes: row.notes,
            is_archived: row.is_archived,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFrontEntry {
    pub id: String,
    pub system_id: String,
    pub member_ids: Vec<Value>,
    pub member_tiers: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(FromRow)]
struct FrontEntryRow {
    id: String,
    system_id: String,
    member_ids: String,
    member_tiers: Option<String>,
    started_at: String,
    ended_at: Option<String>,
    note: Option<String>,
    created_at: String,
}

impl From<FrontEntryRow> for ExportFrontEntry {
    fn from(row: FrontEntryRow) -> Self {
        Self {
            id: row.id,
            system_id: row.system_id,
            member_ids: safe_json_array(Some(&row.member_ids)),
            member_tiers: row.member_tiers,
            started_at: row.started_at,
            ended_at: row.ended_at,
            note: row.note,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportNote {
    pub id: String,
    pub system_id: String,
    pub member_id: Option<String>,
    pub title: Option<String>,
    pub content: String,
    pub category: Option<String>,
    pub is_private: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCustomFields {
    pub definitions: Vec<ExportCustomFieldDefinition>,
    pub member_values: Vec<ExportMemberFieldValue>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCustomFieldDefinition {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub field_type: String,
    pub options: Vec<Value>,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(FromRow)]
struct CustomFieldRow {
    id: String,
    system_id: String,
    name: String,
    description: Option<String>,
    #[sqlx(rename = "type")]
    field_type: String,
    options: Option<String>,
    sort_order: i32,
    created_at: String,
    updated_at: String,
}

impl From<CustomFieldRow> for ExportCustomFieldDefinition {
    fn from(row: CustomFieldRow) -> Self {
        Self {
            id: row.id,
            system_id: row.system_id,
            name: row.name,
            description: row.description,
            field_type: row.field_type,
            options: safe_json_array(row.options.as_deref()),
            sort_order: row.sort_order,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportMemberFieldValue {
    pub id: String,
    pub system_id: String,
    pub member_id: String,
    pub field_id: String,
    pub value: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportIntegrations {
    pub member_external_links: Vec<ExportMemberExternalLink>,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportMemberExternalLink {
    pub id: String,
    pub system_id: String,
    pub member_id: String,
    pub provider: String,
    pub external_id: String,
    pub external_secondary_id: Option<String>,
    pub external_name: Option<String>,
    pub metadata: Option<String>,
    pub last_synced_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSocial {
    pub friend_requests: Vec<ExportFriendRequest>,
    pub friendships: Vec<ExportFriendship>,
    pub blocks: Vec<ExportBlock>,
    pub member_sharing: Vec<ExportMemberShare>,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportFriendRequest {
    pub id: String,
    pub sender_system_id: String,
    pub receiver_system_id: String,
    pub status: String,
    pub message: Option<String>,
    pub created_at: String,
    pub responded_at: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportFriendship {
    pub id: String,
    pub system_a_id: String,
    pub system_b_id: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportBlock {
    pub id: String,
    pub blocker_system_id: String,
    pub blocked_system_id: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExportMemberShare {
    pub id: String,
    pub owner_system_id: String,
    pub friend_system_id: String,
    pub member_id: String,
    pub visibility: String,
    pub field_visibility: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Load the full export bundle for one system, mirroring `GET /api/export`:
/// the system row first (missing system yields `None`, like the TS 404), then
/// every owned row. Social sections use the same sender/receiver OR filters
/// as TS, so counterparties' rows that touch this system are included while
/// unrelated systems' rows never appear. Archived members are included.
pub async fn export_system(
    pool: &PgPool,
    system_id: &str,
) -> Result<Option<ExportBundle>, sqlx::Error> {
    let system: Option<ExportSystem> =
        sqlx::query_as("SELECT id, name, description, account_type FROM systems WHERE id = $1")
            .bind(system_id)
            .fetch_optional(pool)
            .await?;
    let Some(system) = system else {
        return Ok(None);
    };

    let members: Vec<MemberRow> = sqlx::query_as(&format!(
        "SELECT id, system_id, name, pronouns, avatar_url, description, color, role, tags,
                notes, is_archived,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM members WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let members = members.into_iter().map(ExportMember::from).collect();

    let front_history: Vec<FrontEntryRow> = sqlx::query_as(&format!(
        "SELECT id, system_id, member_ids, member_tiers,
                to_char(started_at AT TIME ZONE 'UTC', {ISO_UTC}) AS started_at,
                to_char(ended_at AT TIME ZONE 'UTC', {ISO_UTC}) AS ended_at,
                note,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM front_entries WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let front_history = front_history
        .into_iter()
        .map(ExportFrontEntry::from)
        .collect();

    let notes: Vec<ExportNote> = sqlx::query_as(&format!(
        "SELECT id, system_id, member_id, title, content, category, is_private,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM system_notes WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let definitions: Vec<CustomFieldRow> = sqlx::query_as(&format!(
        "SELECT id, system_id, name, description, type, options, sort_order,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM custom_fields WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let definitions = definitions
        .into_iter()
        .map(ExportCustomFieldDefinition::from)
        .collect();

    let member_values: Vec<ExportMemberFieldValue> = sqlx::query_as(&format!(
        "SELECT id, system_id, member_id, field_id, value,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM member_field_values WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let member_external_links: Vec<ExportMemberExternalLink> = sqlx::query_as(&format!(
        "SELECT id, system_id, member_id, provider, external_id, external_secondary_id,
                external_name, metadata,
                to_char(last_synced_at AT TIME ZONE 'UTC', {ISO_UTC}) AS last_synced_at,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM member_external_links WHERE system_id = $1 ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let friend_requests: Vec<ExportFriendRequest> = sqlx::query_as(&format!(
        "SELECT id, sender_system_id, receiver_system_id, status, message,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(responded_at AT TIME ZONE 'UTC', {ISO_UTC}) AS responded_at
         FROM system_friend_requests
         WHERE sender_system_id = $1 OR receiver_system_id = $1
         ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let friendships: Vec<ExportFriendship> = sqlx::query_as(&format!(
        "SELECT id, system_a_id, system_b_id,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_friendships
         WHERE system_a_id = $1 OR system_b_id = $1
         ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let blocks: Vec<ExportBlock> = sqlx::query_as(&format!(
        "SELECT id, blocker_system_id, blocked_system_id,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_blocks
         WHERE blocker_system_id = $1 OR blocked_system_id = $1
         ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let member_sharing: Vec<ExportMemberShare> = sqlx::query_as(&format!(
        "SELECT id, owner_system_id, friend_system_id, member_id, visibility, field_visibility,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM system_friend_member_shares
         WHERE owner_system_id = $1 OR friend_system_id = $1
         ORDER BY created_at ASC, id ASC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    Ok(Some(ExportBundle {
        version: 5,
        exported_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        system,
        members,
        front_history,
        notes,
        custom_fields: ExportCustomFields {
            definitions,
            member_values,
        },
        integrations: ExportIntegrations {
            member_external_links,
        },
        social: ExportSocial {
            friend_requests,
            friendships,
            blocks,
            member_sharing,
        },
    }))
}
