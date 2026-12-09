//! Admin content persistence: broadcast announcements, operational
//! settings, audit rows and dashboard metrics.
//!
//! Mirrors `lib/auth/admin.ts` (`resolveAdmin`/`requireAdminApi`),
//! `lib/auth/admin-allowlist.ts`, `lib/admin/audit.ts`,
//! `lib/admin/settings.ts`, `lib/admin/metrics.ts` and the four route
//! handlers under `app/api/admin/` (announcements collection + item,
//! settings, metrics).
//!
//! Authorization model, exactly like TS: the session identity alone only
//! proves the caller is signed in (the HTTP layer turns that into 401).
//! Every function here re-resolves the actor against the `systems` table:
//! the account must exist, must not be suspended, and its email must be on
//! the admin allowlist (the hardcoded owner plus `ADMIN_EMAILS`). The
//! `is_admin` database flag NEVER grants access on its own; it is only
//! self-healed to 1 for allowlisted accounts, mirroring `resolveAdmin`.
//! A caller that fails that check gets [`AdminContentError::Forbidden`]
//! (HTTP 403) before any row is read or written. The allowlist itself is
//! passed in by the caller (built with [`admin_allowlist`] from the
//! `ADMIN_EMAILS` environment value), so tests never mutate process env.

use crate::notification_stream::{StreamNotification, publish_notification};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use thiserror::Error;
use uuid::Uuid;

/// The single hardcoded owner account, identical to `OWNER_EMAIL` in
/// `lib/auth/admin-allowlist.ts`.
pub const OWNER_EMAIL: &str = "solara.julia.a@gmail.com";

const MAINTENANCE_MODE_KEY: &str = "maintenance_mode";
const MAINTENANCE_MESSAGE_KEY: &str = "maintenance_message";

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// Mirror `getAdminEmailAllowlist`: the hardcoded owner first, then the
/// `ADMIN_EMAILS` entries split on commas/whitespace, trimmed, lowercased,
/// empties dropped and duplicates removed (owner position retained).
pub fn admin_allowlist(env_value: Option<&str>) -> Vec<String> {
    let mut allowlist = vec![OWNER_EMAIL.to_lowercase()];
    if let Some(raw) = env_value {
        for part in raw.split(|c: char| c == ',' || c.is_whitespace()) {
            let normalized = solara_domain::trim_js(part).to_lowercase();
            if !normalized.is_empty() && !allowlist.contains(&normalized) {
                allowlist.push(normalized);
            }
        }
    }
    allowlist
}

/// Mirror `isAdminEmail`: trimmed, case-insensitive membership; `None` and
/// empty emails never match.
pub fn is_admin_email(email: Option<&str>, allowlist: &[String]) -> bool {
    let Some(email) = email else {
        return false;
    };
    let normalized = solara_domain::trim_js(email).to_lowercase();
    if normalized.is_empty() {
        return false;
    }
    allowlist
        .iter()
        .any(|entry| solara_domain::trim_js(entry).to_lowercase() == normalized)
}

/// Errors from the admin-content surface: the authorization refusal every
/// entry point raises for non-admins, or a database failure.
#[derive(Debug, Error)]
pub enum AdminContentError {
    #[error("Forbidden")]
    Forbidden,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

/// A resolved admin identity, mirroring the `{ systemId, email }` that
/// `resolveAdmin` returns for audit logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admin {
    pub system_id: String,
    pub email: Option<String>,
}

#[derive(FromRow)]
struct AccountRow {
    id: String,
    email: Option<String>,
    is_admin: i32,
    suspended: bool,
}

/// Mirror `resolveAdmin`: re-read the account by id, refuse missing or
/// suspended accounts, require the email allowlist (the `is_admin` flag
/// alone grants nothing), and self-heal `is_admin = 1` for allowlisted
/// accounts whose flag is still 0.
pub async fn resolve_admin(
    pool: &PgPool,
    system_id: &str,
    allowlist: &[String],
) -> Result<Option<Admin>, AdminContentError> {
    let account: Option<AccountRow> = sqlx::query_as(
        "SELECT id, email, is_admin, suspended_at IS NOT NULL AS suspended
         FROM systems WHERE id = $1",
    )
    .bind(system_id)
    .fetch_optional(pool)
    .await?;
    let Some(account) = account else {
        return Ok(None);
    };
    if account.suspended || !is_admin_email(account.email.as_deref(), allowlist) {
        return Ok(None);
    }
    if account.is_admin != 1 {
        sqlx::query("UPDATE systems SET is_admin = 1 WHERE id = $1")
            .bind(&account.id)
            .execute(pool)
            .await?;
    }
    Ok(Some(Admin {
        system_id: account.id,
        email: account.email,
    }))
}

/// Mirror `requireAdminApi` past the session check: an authenticated
/// caller who is not a resolved admin is refused with
/// [`AdminContentError::Forbidden`] (HTTP 403).
pub async fn require_admin(
    pool: &PgPool,
    system_id: &str,
    allowlist: &[String],
) -> Result<Admin, AdminContentError> {
    resolve_admin(pool, system_id, allowlist)
        .await?
        .ok_or(AdminContentError::Forbidden)
}

/// Mirror `recordAudit`: append-only audit insert, best-effort — a logging
/// failure never blocks or fails the action it describes (TS only surfaces
/// it to the server console).
async fn record_audit(
    pool: &PgPool,
    admin: &Admin,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    metadata: Option<String>,
) {
    let result = sqlx::query(
        "INSERT INTO admin_audit_log
             (id, actor_system_id, actor_email, action, target_type, target_id, metadata, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() AT TIME ZONE 'UTC')",
    )
    .bind(Uuid::new_v4().simple().to_string())
    .bind(&admin.system_id)
    .bind(&admin.email)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(metadata)
    .execute(pool)
    .await;
    if let Err(error) = result {
        eprintln!("[admin-audit] failed to record action {action}: {error}");
    }
}

/// One `admin_announcements` row, in TS schema order. Timestamps are
/// rendered ISO-Z via `to_char` at the SQL boundary.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    pub title: String,
    pub body: String,
    pub level: String,
    pub active: i32,
    pub pushed_at: Option<String>,
    pub author_system_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

const ANNOUNCEMENT_COLUMNS: &str = "id, title, body, level, active, author_system_id";

/// Validated announcement input for `create_announcement`. Trimming and
/// the required-field checks happen in the caller, exactly like the TS
/// route handler, so `title`/`body` arrive already trimmed and non-empty
/// and `level` is one of `info`/`warning`/`critical`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAnnouncement {
    pub title: String,
    pub body: String,
    pub level: String,
    pub push: bool,
}

/// The created announcement plus the fan-out recipient count the TS route
/// appends to its 201 response (`recipientCount`, 0 when `push` is false).
#[derive(Debug)]
pub struct CreatedAnnouncement {
    pub announcement: Announcement,
    pub recipient_count: i64,
}

/// JSON-stringify one value for hand-built metadata/notification payloads,
/// keeping the TS key order (serde_json maps would sort keys).
fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// GET /api/admin/announcements core: every announcement, newest first,
/// capped at 100 rows like the TS query.
pub async fn list_announcements(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
) -> Result<Vec<Announcement>, AdminContentError> {
    require_admin(pool, actor_system_id, allowlist).await?;
    sqlx::query_as(&format!(
        "SELECT {ANNOUNCEMENT_COLUMNS},
                to_char(pushed_at AT TIME ZONE 'UTC', {ISO_UTC}) AS pushed_at,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM admin_announcements
         ORDER BY created_at DESC, id ASC LIMIT 100"
    ))
    .fetch_all(pool)
    .await
    .map_err(AdminContentError::from)
}

/// POST /api/admin/announcements core.
///
/// Inserts the announcement (`active = 1`, author = the resolved admin,
/// `pushed_at` set only when pushing). When `push` is true it also fans
/// out one `notifications` row per non-suspended system — the same row
/// `createNotification` inserts in TS (`type = 'admin_announcement'`,
/// actor null, `data` = `{"announcementId":…,"level":…}`, unread).
///
/// The realtime event is published right after each recipient's insert
/// succeeds (TS `createNotification` order). DELIVERY STUB: the network
/// push delivery (Web Push / FCM sends, `notification_deliveries` rows,
/// token revocation) is NOT performed here; it belongs to the push slice.
/// One recipient's failed insert is swallowed per recipient (and not
/// published), mirroring the TS per-recipient catch. Unlike TS
/// `waitUntil`, the rows are inserted synchronously before returning, so
/// `recipient_count` and the stored rows are deterministic. The
/// `announcement.create` audit row is recorded best-effort exactly like
/// TS `recordAudit`.
pub async fn create_announcement(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
    new: &NewAnnouncement,
) -> Result<CreatedAnnouncement, AdminContentError> {
    let admin = require_admin(pool, actor_system_id, allowlist).await?;
    let id = Uuid::new_v4().simple().to_string();
    let announcement: Announcement = sqlx::query_as(&format!(
        "INSERT INTO admin_announcements
             (id, title, body, level, active, pushed_at, author_system_id, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 1,
                 CASE WHEN $6 THEN now() AT TIME ZONE 'UTC' ELSE NULL END,
                 $5, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
         RETURNING {ANNOUNCEMENT_COLUMNS},
                   to_char(pushed_at AT TIME ZONE 'UTC', {ISO_UTC}) AS pushed_at,
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                   to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at"
    ))
    .bind(&id)
    .bind(&new.title)
    .bind(&new.body)
    .bind(&new.level)
    .bind(&admin.system_id)
    .bind(new.push)
    .fetch_one(pool)
    .await?;

    let mut recipient_count: i64 = 0;
    if new.push {
        let recipients: Vec<String> =
            sqlx::query_scalar("SELECT id FROM systems WHERE suspended_at IS NULL")
                .fetch_all(pool)
                .await?;
        recipient_count = i64::try_from(recipients.len()).unwrap_or(i64::MAX);
        let data = format!(
            "{{\"announcementId\":{},\"level\":{}}}",
            json_string(&id),
            json_string(&new.level)
        );
        for recipient in &recipients {
            let notification_id = Uuid::new_v4().simple().to_string();
            let result: Result<String, sqlx::Error> = sqlx::query_scalar(&format!(
                "INSERT INTO notifications
                     (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
                 VALUES ($1, $2, NULL, 'admin_announcement', $3, $4, $5, NULL, now() AT TIME ZONE 'UTC')
                 RETURNING to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC})"
            ))
            .bind(&notification_id)
            .bind(recipient)
            .bind(&new.title)
            .bind(&new.body)
            .bind(&data)
            .fetch_one(pool)
            .await;
            match result {
                Ok(created_at) => {
                    publish_notification(
                        recipient,
                        StreamNotification {
                            id: notification_id,
                            notification_type: "admin_announcement".to_owned(),
                            title: new.title.clone(),
                            body: new.body.clone(),
                            created_at,
                        },
                    );
                }
                Err(error) => {
                    eprintln!("[admin-announcement] delivery failed for {recipient}: {error}");
                }
            }
        }
    }

    let metadata = format!(
        "{{\"title\":{},\"level\":{},\"push\":{},\"recipientCount\":{recipient_count}}}",
        json_string(&new.title),
        json_string(&new.level),
        new.push
    );
    record_audit(
        pool,
        &admin,
        "announcement.create",
        Some("announcement"),
        Some(&id),
        Some(metadata),
    )
    .await;

    Ok(CreatedAnnouncement {
        announcement,
        recipient_count,
    })
}

/// PATCH /api/admin/announcements/[id] core: toggle `active`. Returns
/// `false` when no announcement has that id (the handler maps it to the
/// TS 404 and no audit row is written); the update itself mirrors the TS
/// find-then-update pair, followed by the `announcement.update` audit row.
pub async fn set_announcement_active(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
    id: &str,
    active: bool,
) -> Result<bool, AdminContentError> {
    let admin = require_admin(pool, actor_system_id, allowlist).await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT id FROM admin_announcements WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    if existing.is_none() {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE admin_announcements
         SET active = $2, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1",
    )
    .bind(id)
    .bind(i32::from(active))
    .execute(pool)
    .await?;

    record_audit(
        pool,
        &admin,
        "announcement.update",
        Some("announcement"),
        Some(id),
        Some(format!("{{\"active\":{active}}}")),
    )
    .await;
    Ok(true)
}

/// DELETE /api/admin/announcements/[id] core: delete by id (a missing id
/// is not an error, exactly like TS) and always record the
/// `announcement.delete` audit row with no metadata.
pub async fn delete_announcement(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
    id: &str,
) -> Result<(), AdminContentError> {
    let admin = require_admin(pool, actor_system_id, allowlist).await?;
    sqlx::query("DELETE FROM admin_announcements WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    record_audit(
        pool,
        &admin,
        "announcement.delete",
        Some("announcement"),
        Some(id),
        None,
    )
    .await;
    Ok(())
}

/// Maintenance-mode state, mirroring `getMaintenanceState`:
/// `{ enabled, message }` where `enabled` is the stored
/// `maintenance_mode` value being exactly `'true'` and `message` is the
/// raw stored `maintenance_message` value (or null).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct MaintenanceState {
    pub enabled: bool,
    pub message: Option<String>,
}

async fn read_maintenance_state(pool: &PgPool) -> Result<MaintenanceState, AdminContentError> {
    // `value` is nullable and the row may itself be absent, hence the
    // double Option: outer = row present, inner = stored value.
    let enabled: Option<Option<String>> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
            .bind(MAINTENANCE_MODE_KEY)
            .fetch_optional(pool)
            .await?;
    let message: Option<Option<String>> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
            .bind(MAINTENANCE_MESSAGE_KEY)
            .fetch_optional(pool)
            .await?;
    Ok(MaintenanceState {
        enabled: enabled.flatten().as_deref() == Some("true"),
        message: message.flatten(),
    })
}

/// Mirror `setSetting`: upsert one `app_settings` row by key.
async fn set_setting(
    pool: &PgPool,
    key: &str,
    value: Option<&str>,
    updated_by_system_id: &str,
) -> Result<(), AdminContentError> {
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_by_system_id, updated_at)
         VALUES ($1, $2, $3, now() AT TIME ZONE 'UTC')
         ON CONFLICT (key) DO UPDATE SET
             value = EXCLUDED.value,
             updated_by_system_id = EXCLUDED.updated_by_system_id,
             updated_at = EXCLUDED.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(updated_by_system_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// GET /api/admin/settings core.
pub async fn maintenance_state(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
) -> Result<MaintenanceState, AdminContentError> {
    require_admin(pool, actor_system_id, allowlist).await?;
    read_maintenance_state(pool).await
}

/// PUT /api/admin/settings input, mirroring the TS `typeof` checks in the
/// handler: `maintenance_enabled: Some(_)` only when the body carried a
/// boolean, `maintenance_message: Some(inner)` only when it carried a
/// string (already trimmed by the caller; `inner: None` when the trimmed
/// message was empty, which TS stores as NULL while still recording the
/// changed value as `""`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsUpdate {
    pub maintenance_enabled: Option<bool>,
    pub maintenance_message: Option<Option<String>>,
}

/// PUT /api/admin/settings core. Applies each supported field in TS
/// order, records the `settings.update` audit row with the changed fields
/// as metadata, and returns the fresh state. Returns `None` (the handler
/// maps it to the TS 400 "No supported settings to update") when neither
/// field was supplied; no audit row is written in that case.
pub async fn update_settings(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
    update: &SettingsUpdate,
) -> Result<Option<MaintenanceState>, AdminContentError> {
    let admin = require_admin(pool, actor_system_id, allowlist).await?;
    if update.maintenance_enabled.is_none() && update.maintenance_message.is_none() {
        return Ok(None);
    }

    let mut metadata_parts: Vec<String> = Vec::new();
    if let Some(enabled) = update.maintenance_enabled {
        set_setting(
            pool,
            MAINTENANCE_MODE_KEY,
            Some(if enabled { "true" } else { "false" }),
            &admin.system_id,
        )
        .await?;
        metadata_parts.push(format!("\"maintenanceEnabled\":{enabled}"));
    }
    if let Some(message) = &update.maintenance_message {
        set_setting(
            pool,
            MAINTENANCE_MESSAGE_KEY,
            message.as_deref(),
            &admin.system_id,
        )
        .await?;
        let recorded = message.as_deref().unwrap_or_default();
        metadata_parts.push(format!("\"maintenanceMessage\":{}", json_string(recorded)));
    }

    record_audit(
        pool,
        &admin,
        "settings.update",
        Some("app_settings"),
        None,
        Some(format!("{{{}}}", metadata_parts.join(","))),
    )
    .await;

    Ok(Some(read_maintenance_state(pool).await?))
}

/// One `{ date, count }` bucket of `signupsByDay`.
#[derive(Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct SignupDay {
    pub date: String,
    pub count: i64,
}

/// Aggregate dashboard stats, mirroring `AdminMetrics` field-for-field.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub total_accounts: i64,
    pub system_accounts: i64,
    pub singlet_accounts: i64,
    pub suspended_accounts: i64,
    pub admin_accounts: i64,
    pub new_accounts_7d: i64,
    pub new_accounts_30d: i64,
    pub total_members: i64,
    pub total_notes: i64,
    pub active_fronts: i64,
    pub pending_friend_requests: i64,
    pub total_friendships: i64,
    pub total_blocks: i64,
    pub signups_by_day: Vec<SignupDay>,
}

/// The single metrics instant, mirroring the `new Date()` captures behind
/// `daysAgo(7)`/`daysAgo(30)` in `lib/admin/metrics.ts`.
pub fn metrics_now() -> DateTime<Utc> {
    Utc::now()
}

async fn count_rows(pool: &PgPool, sql: &str) -> Result<i64, AdminContentError> {
    Ok(sqlx::query_scalar(sql).fetch_one(pool).await?)
}

async fn count_since(
    pool: &PgPool,
    sql: &str,
    since: &DateTime<Utc>,
) -> Result<i64, AdminContentError> {
    Ok(sqlx::query_scalar(sql).bind(since).fetch_one(pool).await?)
}

/// GET /api/admin/metrics core (`getAdminMetrics`): the same thirteen
/// counts in TS order, then signups per day over the last 30 days grouped
/// by `to_char(created_at, 'YYYY-MM-DD')` ascending. `now` is the single
/// captured instant the 7d/30d cutoffs derive from. Note `adminAccounts`
/// counts the `is_admin` flag (TS), regardless of the email allowlist.
pub async fn get_metrics(
    pool: &PgPool,
    actor_system_id: &str,
    allowlist: &[String],
    now: &DateTime<Utc>,
) -> Result<Metrics, AdminContentError> {
    require_admin(pool, actor_system_id, allowlist).await?;
    let since_7d = *now - Duration::days(7);
    let since_30d = *now - Duration::days(30);

    let total_accounts = count_rows(pool, "SELECT count(*) FROM systems").await?;
    let system_accounts = count_rows(
        pool,
        "SELECT count(*) FROM systems WHERE account_type <> 'singlet'",
    )
    .await?;
    let singlet_accounts = count_rows(
        pool,
        "SELECT count(*) FROM systems WHERE account_type = 'singlet'",
    )
    .await?;
    let suspended_accounts = count_rows(
        pool,
        "SELECT count(*) FROM systems WHERE suspended_at IS NOT NULL",
    )
    .await?;
    let admin_accounts =
        count_rows(pool, "SELECT count(*) FROM systems WHERE is_admin = 1").await?;
    let new_accounts_7d = count_since(
        pool,
        "SELECT count(*) FROM systems WHERE created_at >= $1",
        &since_7d,
    )
    .await?;
    let new_accounts_30d = count_since(
        pool,
        "SELECT count(*) FROM systems WHERE created_at >= $1",
        &since_30d,
    )
    .await?;
    let total_members = count_rows(pool, "SELECT count(*) FROM members").await?;
    let total_notes = count_rows(pool, "SELECT count(*) FROM system_notes").await?;
    let active_fronts = count_rows(
        pool,
        "SELECT count(*) FROM front_entries WHERE ended_at IS NULL",
    )
    .await?;
    let pending_friend_requests = count_rows(
        pool,
        "SELECT count(*) FROM system_friend_requests WHERE status = 'pending'",
    )
    .await?;
    let total_friendships = count_rows(pool, "SELECT count(*) FROM system_friendships").await?;
    let total_blocks = count_rows(pool, "SELECT count(*) FROM system_blocks").await?;

    let signups_by_day: Vec<SignupDay> = sqlx::query_as(
        "SELECT to_char(created_at, 'YYYY-MM-DD') AS date, count(*) AS count
         FROM systems
         WHERE created_at >= $1
         GROUP BY to_char(created_at, 'YYYY-MM-DD')
         ORDER BY to_char(created_at, 'YYYY-MM-DD')",
    )
    .bind(since_30d)
    .fetch_all(pool)
    .await?;

    Ok(Metrics {
        total_accounts,
        system_accounts,
        singlet_accounts,
        suspended_accounts,
        admin_accounts,
        new_accounts_7d,
        new_accounts_30d,
        total_members,
        total_notes,
        active_fronts,
        pending_friend_requests,
        total_friendships,
        total_blocks,
        signups_by_day,
    })
}
