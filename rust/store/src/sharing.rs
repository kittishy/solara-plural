use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::collections::HashMap;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum SharingError {
    #[error("Friend account not found.")]
    FriendAccountNotFound,
    #[error("Sharing is unavailable while either account is blocked.")]
    Blocked,
    #[error("Active friendship required to configure sharing.")]
    ActiveFriendshipRequired,
    #[error("Member not found for your system.")]
    MemberNotFound,
    #[error("Account not found.")]
    AccountNotFound,
    #[error("Block not found.")]
    BlockNotFound,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

/// Mirror `canonicalFriendPair`: lexicographically smaller id first.
pub fn canonical_friend_pair<'a>(first: &'a str, second: &'a str) -> (&'a str, &'a str) {
    if first < second {
        (first, second)
    } else {
        (second, first)
    }
}

/// Mirror `parseFriendMemberVisibility`: exact match, no trimming.
pub fn parse_visibility(value: Option<&str>) -> Option<&'static str> {
    match value {
        Some("hidden") => Some("hidden"),
        Some("profile") => Some("profile"),
        Some("full") => Some("full"),
        _ => None,
    }
}

/// Per-field visibility stored as a JSON string, keys in TS declaration order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldVisibility {
    pub pronouns: bool,
    pub description: bool,
    pub avatar_url: bool,
    pub color: bool,
    pub role: bool,
    pub tags: bool,
    pub notes: bool,
}

/// Mirror `defaultFieldVisibilityForLevel`: `full` shows everything, `hidden`
/// shows nothing, anything else falls through to the `profile` defaults.
pub fn default_field_visibility(visibility: &str) -> FieldVisibility {
    match visibility {
        "full" => FieldVisibility {
            pronouns: true,
            description: true,
            avatar_url: true,
            color: true,
            role: true,
            tags: true,
            notes: true,
        },
        "hidden" => FieldVisibility {
            pronouns: false,
            description: false,
            avatar_url: false,
            color: false,
            role: false,
            tags: false,
            notes: false,
        },
        _ => FieldVisibility {
            pronouns: true,
            description: true,
            avatar_url: true,
            color: true,
            role: true,
            tags: true,
            notes: false,
        },
    }
}

/// Mirror `parseFriendMemberFieldVisibility`: non-objects and objects without
/// any boolean field yield `None`; otherwise boolean entries overlay the
/// `profile` baseline and unknown/non-boolean entries are ignored.
pub fn parse_field_visibility(value: Option<&Value>) -> Option<FieldVisibility> {
    let object = value?.as_object()?;
    let mut parsed = default_field_visibility("profile");
    let mut seen = false;
    macro_rules! overlay {
        ($key:literal, $field:ident) => {
            if let Some(flag) = object.get($key).and_then(Value::as_bool) {
                parsed.$field = flag;
                seen = true;
            }
        };
    }
    overlay!("pronouns", pronouns);
    overlay!("description", description);
    overlay!("avatarUrl", avatar_url);
    overlay!("color", color);
    overlay!("role", role);
    overlay!("tags", tags);
    overlay!("notes", notes);
    seen.then_some(parsed)
}

/// Mirror `parseStoredFieldVisibilityJson`: empty or unparseable stored JSON
/// falls back to the defaults for the stored level.
pub fn parse_stored_field_visibility(value: Option<&str>, visibility: &str) -> FieldVisibility {
    let Some(raw) = value.filter(|s| !s.is_empty()) else {
        return default_field_visibility(visibility);
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(parsed) => parse_field_visibility(Some(&parsed))
            .unwrap_or_else(|| default_field_visibility(visibility)),
        Err(_) => default_field_visibility(visibility),
    }
}

fn field_visibility_json(visibility: &FieldVisibility) -> String {
    serde_json::to_string(visibility).unwrap_or_default()
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct FriendAccount {
    pub id: String,
    pub name: String,
    pub account_type: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedMember {
    pub id: String,
    pub name: String,
    pub is_archived: bool,
    pub visibility: String,
    pub field_visibility: FieldVisibility,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SharingView {
    pub friend: FriendAccount,
    pub members: Vec<SharedMember>,
}

#[derive(Debug, Serialize)]
pub struct SetAllSharing {
    pub visibility: String,
    pub count: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct MemberRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetMemberSharing {
    pub friend: FriendAccount,
    pub member: MemberRef,
    pub visibility: String,
    pub field_visibility: FieldVisibility,
}

#[derive(Debug)]
pub struct BlockResult {
    pub created: bool,
    pub block_id: Option<String>,
    pub created_at: Option<String>,
    pub account: FriendAccount,
}

#[derive(FromRow)]
struct MemberRow {
    id: String,
    name: String,
    is_archived: i32,
}

#[derive(FromRow)]
struct ShareRow {
    member_id: String,
    visibility: String,
    field_visibility: Option<String>,
    updated_at: Option<String>,
}

#[derive(FromRow)]
struct BlockRow {
    id: String,
    created_at: String,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// Mirror `ensureActiveFriendship`: friend account, then either-direction
/// block, then the canonical friendship row.
pub async fn ensure_active_friendship(
    pool: &PgPool,
    owner: &str,
    friend: &str,
) -> Result<FriendAccount, SharingError> {
    let friend_account: Option<FriendAccount> =
        sqlx::query_as("SELECT id, name, account_type FROM systems WHERE id = $1")
            .bind(friend)
            .fetch_optional(pool)
            .await?;
    let Some(friend_account) = friend_account else {
        return Err(SharingError::FriendAccountNotFound);
    };

    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_blocks
         WHERE (blocker_system_id = $1 AND blocked_system_id = $2)
            OR (blocker_system_id = $2 AND blocked_system_id = $1)
         LIMIT 1",
    )
    .bind(owner)
    .bind(friend)
    .fetch_optional(pool)
    .await?;
    if blocked.is_some() {
        return Err(SharingError::Blocked);
    }

    let (system_a, system_b) = canonical_friend_pair(owner, friend);
    let friendship: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_friendships WHERE system_a_id = $1 AND system_b_id = $2",
    )
    .bind(system_a)
    .bind(system_b)
    .fetch_optional(pool)
    .await?;
    if friendship.is_none() {
        return Err(SharingError::ActiveFriendshipRequired);
    }

    Ok(friend_account)
}

/// GET sharing view: every owned member (archived included) ordered by name,
/// defaulting to `hidden` with all-false field visibility when no share row
/// exists for the owner/friend pair.
pub async fn get_sharing(
    pool: &PgPool,
    owner: &str,
    friend: &str,
) -> Result<SharingView, SharingError> {
    let friend_account = ensure_active_friendship(pool, owner, friend).await?;

    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT id, name, is_archived FROM members WHERE system_id = $1 ORDER BY name ASC, id ASC",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    let shares: Vec<ShareRow> = sqlx::query_as(&format!(
        "SELECT member_id, visibility, field_visibility,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM system_friend_member_shares
         WHERE owner_system_id = $1 AND friend_system_id = $2"
    ))
    .bind(owner)
    .bind(friend)
    .fetch_all(pool)
    .await?;

    let share_by_member: HashMap<String, ShareRow> = shares
        .into_iter()
        .map(|row| (row.member_id.clone(), row))
        .collect();

    let members = members
        .into_iter()
        .map(|member| {
            let share = share_by_member.get(&member.id);
            let visibility = share
                .map(|row| row.visibility.clone())
                .unwrap_or_else(|| "hidden".to_owned());
            let field_visibility = match share {
                Some(row) => {
                    parse_stored_field_visibility(row.field_visibility.as_deref(), &row.visibility)
                }
                None => default_field_visibility("hidden"),
            };
            SharedMember {
                id: member.id,
                name: member.name,
                is_archived: member.is_archived == 1,
                visibility,
                field_visibility,
                updated_at: share.and_then(|row| row.updated_at.clone()),
            }
        })
        .collect();

    Ok(SharingView {
        friend: friend_account,
        members,
    })
}

/// PATCH semantics: `hidden` deletes every share row for the pair; any other
/// level replaces all share rows with the level's defaults for the owner's
/// non-archived members. `count` is the non-archived member count either way.
pub async fn set_all_visibility(
    pool: &PgPool,
    owner: &str,
    friend: &str,
    visibility: &str,
) -> Result<SetAllSharing, SharingError> {
    ensure_active_friendship(pool, owner, friend).await?;

    let member_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM members WHERE system_id = $1 AND is_archived = 0")
            .bind(owner)
            .fetch_all(pool)
            .await?;
    let count = member_ids.len() as i64;

    if visibility == "hidden" {
        sqlx::query(
            "DELETE FROM system_friend_member_shares
             WHERE owner_system_id = $1 AND friend_system_id = $2",
        )
        .bind(owner)
        .bind(friend)
        .execute(pool)
        .await?;
    } else {
        let field_visibility = field_visibility_json(&default_field_visibility(visibility));
        let mut tx = pool.begin().await?;
        sqlx::query(
            "DELETE FROM system_friend_member_shares
             WHERE owner_system_id = $1 AND friend_system_id = $2",
        )
        .bind(owner)
        .bind(friend)
        .execute(&mut *tx)
        .await?;
        for member_id in &member_ids {
            let id = Uuid::new_v4().simple().to_string();
            sqlx::query(
                "INSERT INTO system_friend_member_shares
                    (id, owner_system_id, friend_system_id, member_id, visibility, field_visibility, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
            )
            .bind(&id)
            .bind(owner)
            .bind(friend)
            .bind(member_id)
            .bind(visibility)
            .bind(&field_visibility)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    }

    Ok(SetAllSharing {
        visibility: visibility.to_owned(),
        count,
    })
}

/// PUT semantics: the member must belong to the owner; `hidden` deletes that
/// member's share row, any other level upserts it with the effective field
/// visibility supplied by the caller.
pub async fn set_member_sharing(
    pool: &PgPool,
    owner: &str,
    friend: &str,
    member_id: &str,
    visibility: &str,
    field_visibility: &FieldVisibility,
) -> Result<SetMemberSharing, SharingError> {
    let friend_account = ensure_active_friendship(pool, owner, friend).await?;

    let member: Option<MemberRef> =
        sqlx::query_as("SELECT id, name FROM members WHERE id = $1 AND system_id = $2")
            .bind(member_id)
            .bind(owner)
            .fetch_optional(pool)
            .await?;
    let Some(member) = member else {
        return Err(SharingError::MemberNotFound);
    };

    if visibility == "hidden" {
        sqlx::query(
            "DELETE FROM system_friend_member_shares
             WHERE owner_system_id = $1 AND friend_system_id = $2 AND member_id = $3",
        )
        .bind(owner)
        .bind(friend)
        .bind(member_id)
        .execute(pool)
        .await?;
    } else {
        let id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO system_friend_member_shares
                (id, owner_system_id, friend_system_id, member_id, visibility, field_visibility, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
             ON CONFLICT (owner_system_id, friend_system_id, member_id)
             DO UPDATE SET visibility = EXCLUDED.visibility,
                           field_visibility = EXCLUDED.field_visibility,
                           updated_at = now() AT TIME ZONE 'UTC'",
        )
        .bind(&id)
        .bind(owner)
        .bind(friend)
        .bind(member_id)
        .bind(visibility)
        .bind(field_visibility_json(field_visibility))
        .execute(pool)
        .await?;
    }

    Ok(SetMemberSharing {
        friend: friend_account,
        member,
        visibility: visibility.to_owned(),
        field_visibility: field_visibility.clone(),
    })
}

/// POST block semantics: insert the directional block (idempotent), then in
/// the same transaction delete the canonical friendship, pending friend
/// requests in either direction, and share rows in either direction.
pub async fn block_account(
    pool: &PgPool,
    owner: &str,
    blocked: &str,
) -> Result<BlockResult, SharingError> {
    let account: Option<FriendAccount> =
        sqlx::query_as("SELECT id, name, account_type FROM systems WHERE id = $1")
            .bind(blocked)
            .fetch_optional(pool)
            .await?;
    let Some(account) = account else {
        return Err(SharingError::AccountNotFound);
    };

    let (system_a, system_b) = canonical_friend_pair(owner, blocked);
    let mut tx = pool.begin().await?;

    let block_id = Uuid::new_v4().simple().to_string();
    let created: Option<BlockRow> = sqlx::query_as(&format!(
        "INSERT INTO system_blocks (id, blocker_system_id, blocked_system_id, created_at)
         VALUES ($1, $2, $3, now() AT TIME ZONE 'UTC')
         ON CONFLICT (blocker_system_id, blocked_system_id) DO NOTHING
         RETURNING id, to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at"
    ))
    .bind(&block_id)
    .bind(owner)
    .bind(blocked)
    .fetch_optional(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM system_friendships WHERE system_a_id = $1 AND system_b_id = $2")
        .bind(system_a)
        .bind(system_b)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "DELETE FROM system_friend_requests
         WHERE status = 'pending'
           AND ((sender_system_id = $1 AND receiver_system_id = $2)
             OR (sender_system_id = $2 AND receiver_system_id = $1))",
    )
    .bind(owner)
    .bind(blocked)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "DELETE FROM system_friend_member_shares
         WHERE (owner_system_id = $1 AND friend_system_id = $2)
            OR (owner_system_id = $2 AND friend_system_id = $1)",
    )
    .bind(owner)
    .bind(blocked)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(BlockResult {
        created: created.is_some(),
        block_id: created.as_ref().map(|row| row.id.clone()),
        created_at: created.as_ref().map(|row| row.created_at.clone()),
        account,
    })
}

/// DELETE block semantics: removes only the directional block owned by the
/// caller; friendships, requests, and shares are not restored.
pub async fn unblock_account(
    pool: &PgPool,
    owner: &str,
    blocked: &str,
) -> Result<(), SharingError> {
    let deleted: Option<String> = sqlx::query_scalar(
        "DELETE FROM system_blocks
         WHERE blocker_system_id = $1 AND blocked_system_id = $2
         RETURNING id",
    )
    .bind(owner)
    .bind(blocked)
    .fetch_optional(pool)
    .await?;
    if deleted.is_none() {
        return Err(SharingError::BlockNotFound);
    }
    Ok(())
}
