//! Admin account management mirroring `app/api/admin/users/**` and the
//! gate in `lib/auth/admin.ts` (`requireAdminApi` / `resolveAdmin`).
//!
//! Admin access is granted solely by the email allowlist: the hardcoded
//! owner is always allowed, extra addresses may come from `ADMIN_EMAILS`,
//! and the `systems.is_admin` flag never grants access on its own — it is
//! only self-healed to `1` for allowlisted emails on verified use. Every
//! operation here resolves the admin first and refuses non-admins, exactly
//! like the TS gate. Password hashes are never selected, so they can never
//! be serialized by these response rows.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use serde_json::{Value, json};
use solara_domain::trim_js;
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;
use thiserror::Error;
use uuid::Uuid;

/// The single hardcoded owner account (`OWNER_EMAIL` in
/// `lib/auth/admin-allowlist.ts`). Kept lowercase, like the TS constant.
pub const OWNER_EMAIL: &str = "solara.julia.a@gmail.com";

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

#[derive(Debug, Error)]
pub enum AdminUsersError {
    #[error("Forbidden")]
    Forbidden,
    #[error("Account not found")]
    AccountNotFound,
    #[error("You cannot suspend your own account")]
    CannotSuspendOwnAccount,
    #[error("No supported fields to update")]
    NoSupportedFields,
    #[error("You cannot delete your own account from the admin panel")]
    CannotDeleteOwnAccount,
    #[error("This account is in the ADMIN_EMAILS allowlist and cannot be deleted here")]
    AllowlistedCannotDelete,
    #[error("Service Unavailable")]
    Database(#[from] sqlx::Error),
}

/// Identity of a verified admin, as returned by `resolveAdmin` in TS.
#[derive(Debug, Clone)]
pub struct AdminIdentity {
    pub system_id: String,
    pub email: Option<String>,
}

/// Mirror `getAdminEmailAllowlist` for an explicit env value: the owner
/// first (always), then the env entries split on commas/whitespace,
/// trimmed, lowercased, empties dropped, duplicates removed in order.
pub fn admin_allowlist_from(env_value: Option<&str>) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut allowlist: Vec<String> = Vec::new();
    let owner = OWNER_EMAIL.to_owned();
    seen.insert(owner.clone());
    allowlist.push(owner);
    if let Some(raw) = env_value {
        for entry in raw.split(|c: char| c == ',' || c.is_whitespace()) {
            let normalized = trim_js(entry).to_lowercase();
            if !normalized.is_empty() && seen.insert(normalized.clone()) {
                allowlist.push(normalized);
            }
        }
    }
    allowlist
}

/// The live allowlist: `getAdminEmailAllowlist()` over the current
/// `ADMIN_EMAILS` env var (read on every call, like TS).
pub fn admin_allowlist() -> Vec<String> {
    admin_allowlist_from(std::env::var("ADMIN_EMAILS").ok().as_deref())
}

/// Mirror `isAdminEmail`: null/undefined/empty never match; matching is
/// case-insensitive on the trimmed address.
pub fn is_admin_email(email: Option<&str>) -> bool {
    let Some(email) = email else {
        return false;
    };
    if email.is_empty() {
        return false;
    }
    let normalized = trim_js(email).to_lowercase();
    admin_allowlist().contains(&normalized)
}

/// Mirror `resolveAdmin`: re-reads the account (never trusting a stale
/// flag), refuses missing or suspended accounts, requires the email
/// allowlist, and self-heals `is_admin` to 1 when it is not already set.
pub async fn resolve_admin(
    pool: &PgPool,
    system_id: &str,
) -> Result<AdminIdentity, AdminUsersError> {
    #[derive(FromRow)]
    struct AdminRow {
        id: String,
        email: Option<String>,
        is_admin: i32,
        suspended: bool,
    }

    let account: Option<AdminRow> = sqlx::query_as(
        "SELECT id, email, is_admin, (suspended_at IS NOT NULL) AS suspended
         FROM systems WHERE id = $1",
    )
    .bind(system_id)
    .fetch_optional(pool)
    .await?;
    let Some(account) = account else {
        return Err(AdminUsersError::Forbidden);
    };
    if account.suspended {
        return Err(AdminUsersError::Forbidden);
    }
    if !is_admin_email(account.email.as_deref()) {
        return Err(AdminUsersError::Forbidden);
    }
    if account.is_admin != 1 {
        sqlx::query("UPDATE systems SET is_admin = 1 WHERE id = $1")
            .bind(&account.id)
            .execute(pool)
            .await?;
    }
    Ok(AdminIdentity {
        system_id: account.id,
        email: account.email,
    })
}

/// Mirror `recordAudit`: best-effort insert into `admin_audit_log`. A
/// logging failure is surfaced on stderr but never fails the action it
/// describes, exactly like the TS helper.
async fn record_audit(
    pool: &PgPool,
    actor: &AdminIdentity,
    action: &str,
    target_id: &str,
    metadata: Value,
) {
    let id = Uuid::new_v4().simple().to_string();
    let metadata = serde_json::to_string(&metadata).unwrap_or_default();
    let result = sqlx::query(
        "INSERT INTO admin_audit_log
             (id, actor_system_id, actor_email, action, target_type, target_id, metadata, created_at)
         VALUES ($1, $2, $3, $4, 'system', $5, $6, now() AT TIME ZONE 'UTC')",
    )
    .bind(&id)
    .bind(&actor.system_id)
    .bind(&actor.email)
    .bind(action)
    .bind(target_id)
    .bind(metadata)
    .execute(pool)
    .await;
    if let Err(error) = result {
        eprintln!("[admin-audit] failed to record action {action}: {error}");
    }
}

/// JS `parseInt(value, 10)`: leading whitespace and an optional sign, then
/// ASCII digits; no digits means NaN. A digit run too large for `i64`
/// saturates to the corresponding extreme so the caller's clamp applies.
fn parse_int_js(value: Option<&str>) -> Option<i64> {
    let raw = value?;
    let text =
        raw.trim_start_matches(|c: char| (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}');
    let (negative, digits_text) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (false, rest)
    } else {
        (false, text)
    };
    let digits: String = digits_text
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    match digits.parse::<i64>() {
        Ok(magnitude) => Some(if negative { -magnitude } else { magnitude }),
        Err(_) => Some(if negative { i64::MIN } else { i64::MAX }),
    }
}

/// Mirror the TS list limit:
/// `Math.min(Math.max(parseInt(.. ?? '50', 10) || 50, 1), 200)` — NaN and
/// zero fall back to 50, then the result clamps to 1..=200.
pub fn parse_limit_param(value: Option<&str>) -> i64 {
    let parsed = parse_int_js(value);
    let base = match parsed {
        None | Some(0) => 50,
        Some(n) => n,
    };
    base.clamp(1, 200)
}

/// Mirror the TS list offset: `Math.max(parseInt(.. ?? '0', 10) || 0, 0)`.
pub fn parse_offset_param(value: Option<&str>) -> i64 {
    let parsed = parse_int_js(value);
    let base = match parsed {
        None | Some(0) => 0,
        Some(n) => n,
    };
    base.max(0)
}

/// One row of `GET /api/admin/users`: the TS select list verbatim, plus
/// the member-count subquery. No password data is ever selected.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserSummary {
    pub id: String,
    pub name: String,
    pub email: String,
    pub account_type: String,
    pub is_admin: i32,
    pub suspended_at: Option<String>,
    pub deletion_scheduled_for: Option<String>,
    pub created_at: String,
    pub member_count: i64,
}

/// The `ok({ data, total, limit, offset })` payload of the list route.
#[derive(Debug, Serialize)]
pub struct AdminUserPage {
    pub data: Vec<AdminUserSummary>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// `GET /api/admin/users`: newest accounts first, optionally filtered by a
/// case-insensitive name/email substring (`q`, already JS-trimmed by the
/// caller; `%`/`_` keep their TS `ilike` wildcard meaning) and by the
/// exact `filter` values `suspended`, `admin`, or `singlet` — any other
/// value, including none, applies no filter.
pub async fn list_users(
    pool: &PgPool,
    actor_system_id: &str,
    q: Option<&str>,
    filter: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<AdminUserPage, AdminUsersError> {
    resolve_admin(pool, actor_system_id).await?;
    let pattern = q.map(|q| format!("%{q}%"));
    let want_suspended = filter == Some("suspended");
    let want_admin = filter == Some("admin");
    let want_singlet = filter == Some("singlet");

    let where_clause = "WHERE ($1::text IS NULL OR s.name ILIKE $1 OR s.email ILIKE $1)
         AND ($2 = false OR s.suspended_at IS NOT NULL)
         AND ($3 = false OR s.is_admin = 1)
         AND ($4 = false OR s.account_type = 'singlet')";
    let rows: Vec<AdminUserSummary> = sqlx::query_as(&format!(
        "SELECT s.id, s.name, s.email, s.account_type, s.is_admin,
                to_char(s.suspended_at AT TIME ZONE 'UTC', {ISO_UTC}) AS suspended_at,
                to_char(s.deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC}) AS deletion_scheduled_for,
                to_char(s.created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                (SELECT count(*) FROM members WHERE members.system_id = s.id) AS member_count
         FROM systems s
         {where_clause}
         ORDER BY s.created_at DESC
         LIMIT $5 OFFSET $6"
    ))
    .bind(pattern.clone())
    .bind(want_suspended)
    .bind(want_admin)
    .bind(want_singlet)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM systems s {where_clause}"))
        .bind(pattern)
        .bind(want_suspended)
        .bind(want_admin)
        .bind(want_singlet)
        .fetch_one(pool)
        .await?;

    Ok(AdminUserPage {
        data: rows,
        total,
        limit,
        offset,
    })
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDetail {
    pub id: String,
    pub name: String,
    pub email: String,
    pub description: Option<String>,
    pub account_type: String,
    pub is_admin: i32,
    pub suspended_at: Option<String>,
    pub suspended_reason: Option<String>,
    pub deletion_requested_at: Option<String>,
    pub deletion_scheduled_for: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub counts: AdminUserCounts,
}

#[derive(Debug, Serialize)]
pub struct AdminUserCounts {
    pub members: i64,
    pub notes: i64,
    pub fronts: i64,
}

/// `GET /api/admin/users/{id}`: the TS column list plus content counts
/// for members, system notes, and front entries.
pub async fn detail_user(
    pool: &PgPool,
    actor_system_id: &str,
    id: &str,
) -> Result<AdminUserDetail, AdminUsersError> {
    resolve_admin(pool, actor_system_id).await?;

    #[derive(FromRow)]
    struct DetailRow {
        id: String,
        name: String,
        email: String,
        description: Option<String>,
        account_type: String,
        is_admin: i32,
        suspended_at: Option<String>,
        suspended_reason: Option<String>,
        deletion_requested_at: Option<String>,
        deletion_scheduled_for: Option<String>,
        created_at: String,
        updated_at: String,
    }

    let account: Option<DetailRow> = sqlx::query_as(&format!(
        "SELECT id, name, email, description, account_type, is_admin,
                to_char(suspended_at AT TIME ZONE 'UTC', {ISO_UTC}) AS suspended_at,
                suspended_reason,
                to_char(deletion_requested_at AT TIME ZONE 'UTC', {ISO_UTC}) AS deletion_requested_at,
                to_char(deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC}) AS deletion_scheduled_for,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM systems WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some(account) = account else {
        return Err(AdminUsersError::AccountNotFound);
    };

    let (members, notes, fronts): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM members WHERE system_id = $1),
                (SELECT count(*) FROM system_notes WHERE system_id = $1),
                (SELECT count(*) FROM front_entries WHERE system_id = $1)",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;

    Ok(AdminUserDetail {
        id: account.id,
        name: account.name,
        email: account.email,
        description: account.description,
        account_type: account.account_type,
        is_admin: account.is_admin,
        suspended_at: account.suspended_at,
        suspended_reason: account.suspended_reason,
        deletion_requested_at: account.deletion_requested_at,
        deletion_scheduled_for: account.deletion_scheduled_for,
        created_at: account.created_at,
        updated_at: account.updated_at,
        counts: AdminUserCounts {
            members,
            notes,
            fronts,
        },
    })
}

/// The `ok({ id, ...audited })` payload of the PATCH route. `reason` is
/// present only on suspension, exactly as in TS.
#[derive(Debug, Serialize)]
pub struct PatchUserOutcome {
    pub id: String,
    pub suspended: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `PATCH /api/admin/users/{id}`: suspend or unsuspend only — there is
/// intentionally no "make admin" action, because admin access is locked
/// to the email allowlist. `suspended` is `Some` only when the JSON body
/// held a boolean; `reason` is the raw string body value, if any, and
/// the TS trimming/defaulting rules are applied here.
pub async fn patch_user(
    pool: &PgPool,
    actor_system_id: &str,
    id: &str,
    suspended: Option<bool>,
    reason: Option<&str>,
) -> Result<PatchUserOutcome, AdminUsersError> {
    let admin = resolve_admin(pool, actor_system_id).await?;

    let account_id: Option<String> = sqlx::query_scalar("SELECT id FROM systems WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some(account_id) = account_id else {
        return Err(AdminUsersError::AccountNotFound);
    };

    match suspended {
        None => Err(AdminUsersError::NoSupportedFields),
        Some(true) => {
            if account_id == admin.system_id {
                return Err(AdminUsersError::CannotSuspendOwnAccount);
            }
            let resolved_reason = reason
                .map(trim_js)
                .filter(|r| !r.is_empty())
                .unwrap_or("Suspenso pelo administrador")
                .to_owned();
            let mut tx = pool.begin().await?;
            sqlx::query(
                "UPDATE systems
                 SET suspended_at = now() AT TIME ZONE 'UTC', suspended_reason = $2,
                     updated_at = now() AT TIME ZONE 'UTC'
                 WHERE id = $1",
            )
            .bind(&account_id)
            .bind(&resolved_reason)
            .execute(&mut *tx)
            .await?;
            // MJ-1: suspension also deletes the target's sessions in the
            // same transaction, so unsuspending cannot resurrect tokens
            // issued before the suspension. Unsuspend restores nothing.
            sqlx::query("DELETE FROM rust_sessions WHERE system_id = $1")
                .bind(&account_id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            record_audit(
                pool,
                &admin,
                "user.update",
                id,
                json!({"suspended": true, "reason": resolved_reason}),
            )
            .await;
            Ok(PatchUserOutcome {
                id: account_id,
                suspended: true,
                reason: Some(resolved_reason),
            })
        }
        Some(false) => {
            sqlx::query(
                "UPDATE systems
                 SET suspended_at = NULL, suspended_reason = NULL,
                     updated_at = now() AT TIME ZONE 'UTC'
                 WHERE id = $1",
            )
            .bind(&account_id)
            .execute(pool)
            .await?;
            record_audit(pool, &admin, "user.update", id, json!({"suspended": false})).await;
            Ok(PatchUserOutcome {
                id: account_id,
                suspended: false,
                reason: None,
            })
        }
    }
}

/// `DELETE /api/admin/users/{id}`: hard-delete the account (cascades via
/// FKs in the real schema). Self-deletion and allowlisted accounts are
/// refused before any lookup/write, in TS order.
pub async fn delete_user(
    pool: &PgPool,
    actor_system_id: &str,
    id: &str,
) -> Result<(), AdminUsersError> {
    let admin = resolve_admin(pool, actor_system_id).await?;

    if id == admin.system_id {
        return Err(AdminUsersError::CannotDeleteOwnAccount);
    }

    #[derive(FromRow)]
    struct DeletableAccount {
        email: Option<String>,
        name: String,
    }

    let account: Option<DeletableAccount> =
        sqlx::query_as("SELECT email, name FROM systems WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some(account) = account else {
        return Err(AdminUsersError::AccountNotFound);
    };

    if is_admin_email(account.email.as_deref()) {
        return Err(AdminUsersError::AllowlistedCannotDelete);
    }

    sqlx::query("DELETE FROM systems WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    record_audit(
        pool,
        &admin,
        "user.delete",
        id,
        json!({"email": account.email, "name": account.name}),
    )
    .await;
    Ok(())
}

/// The `ok({ token, resetPath, expiresAt })` payload of the admin
/// reset-password route. The raw token is returned exactly once; only
/// its SHA-256 hash is persisted.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedPasswordReset {
    pub token: String,
    pub reset_path: String,
    pub expires_at: String,
}

/// Mirror `generatePasswordResetToken`: 32 random bytes as base64url (43
/// chars, no padding). The store crate has no `rand` dependency, so the
/// bytes come from two OS-RNG-backed UUIDs — the same source
/// `push_tokens` relies on for IVs (244 of 256 bits are entropy; the
/// version/variant nibble of each UUID is fixed).
fn generate_reset_token() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Mirror `hashPasswordResetToken`: lowercase hex SHA-256 of the token.
fn hash_reset_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `POST /api/admin/users/{id}/reset-password`: issue a one-time reset
/// token the admin hands to the user out of band. Like the TS route, no
/// email is sent here and the account's password hash is not touched —
/// the user sets a new password through the self-service confirm flow.
/// A new token invalidates every unused predecessor for the account,
/// and the expiry is 30 minutes out.
pub async fn issue_password_reset(
    pool: &PgPool,
    actor_system_id: &str,
    id: &str,
) -> Result<IssuedPasswordReset, AdminUsersError> {
    let admin = resolve_admin(pool, actor_system_id).await?;

    #[derive(FromRow)]
    struct ResettableAccount {
        id: String,
        email: Option<String>,
    }

    let account: Option<ResettableAccount> =
        sqlx::query_as("SELECT id, email FROM systems WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some(account) = account else {
        return Err(AdminUsersError::AccountNotFound);
    };

    let raw_token = generate_reset_token();
    let token_hash = hash_reset_token(&raw_token);
    let token_id = Uuid::new_v4().simple().to_string();

    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM password_reset_tokens WHERE system_id = $1 AND used_at IS NULL")
        .bind(&account.id)
        .execute(&mut *tx)
        .await?;
    let expires_at: String = sqlx::query_scalar(&format!(
        "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at)
         VALUES ($1, $2, $3, now() AT TIME ZONE 'UTC' + interval '30 minutes', now() AT TIME ZONE 'UTC')
         RETURNING to_char(expires_at AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .bind(&token_id)
    .bind(&account.id)
    .bind(&token_hash)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    record_audit(
        pool,
        &admin,
        "user.reset_password",
        &account.id,
        json!({"email": account.email}),
    )
    .await;

    // The token alphabet (base64url) contains only characters that
    // `encodeURIComponent` leaves untouched, so the TS `resetPath` is
    // byte-identical without an escaping pass.
    Ok(IssuedPasswordReset {
        reset_path: format!("/reset-password?token={raw_token}"),
        token: raw_token,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_always_contains_the_owner() {
        assert_eq!(admin_allowlist_from(None), vec![OWNER_EMAIL.to_owned()]);
        assert_eq!(admin_allowlist_from(Some("")), vec![OWNER_EMAIL.to_owned()]);
    }

    #[test]
    fn allowlist_adds_env_entries_after_the_owner() {
        assert_eq!(
            admin_allowlist_from(Some("A@x.com, B@Y.com\n  c@z.com")),
            vec![
                OWNER_EMAIL.to_owned(),
                "a@x.com".to_owned(),
                "b@y.com".to_owned(),
                "c@z.com".to_owned(),
            ]
        );
    }

    #[test]
    fn allowlist_ignores_empty_entries_and_deduplicates_the_owner() {
        assert_eq!(
            admin_allowlist_from(Some(&format!(" , ,{OWNER_EMAIL},a@x.com,"))),
            vec![OWNER_EMAIL.to_owned(), "a@x.com".to_owned()]
        );
    }

    #[test]
    fn owner_email_matches_case_insensitively_and_trimmed() {
        assert!(is_admin_email(Some(&OWNER_EMAIL.to_uppercase())));
        assert!(is_admin_email(Some(&format!("  {OWNER_EMAIL}  "))));
        assert!(!is_admin_email(None));
        assert!(!is_admin_email(Some("")));
    }

    #[test]
    fn limit_param_mirrors_ts_parse_int_semantics() {
        assert_eq!(parse_limit_param(None), 50);
        assert_eq!(parse_limit_param(Some("50")), 50);
        assert_eq!(parse_limit_param(Some("0")), 50);
        assert_eq!(parse_limit_param(Some("abc")), 50);
        assert_eq!(parse_limit_param(Some("")), 50);
        assert_eq!(parse_limit_param(Some("-5")), 1);
        assert_eq!(parse_limit_param(Some("1")), 1);
        assert_eq!(parse_limit_param(Some("200")), 200);
        assert_eq!(parse_limit_param(Some("201")), 200);
        assert_eq!(parse_limit_param(Some(" 12abc")), 12);
        assert_eq!(parse_limit_param(Some("+7")), 7);
        assert_eq!(parse_limit_param(Some("999999999999999999999")), 200);
    }

    #[test]
    fn offset_param_mirrors_ts_parse_int_semantics() {
        assert_eq!(parse_offset_param(None), 0);
        assert_eq!(parse_offset_param(Some("0")), 0);
        assert_eq!(parse_offset_param(Some("abc")), 0);
        assert_eq!(parse_offset_param(Some("-5")), 0);
        assert_eq!(parse_offset_param(Some("42")), 42);
        assert_eq!(parse_offset_param(Some(" 3x")), 3);
    }

    #[test]
    fn generated_token_shape_and_hash_match_ts() {
        let token = generate_reset_token();
        assert_eq!(token.len(), 43);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_eq!(
            hash_reset_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
