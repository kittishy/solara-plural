use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

/// Authorization outcome for `GET /api/cron/maintenance`, mirroring the
/// secret check at the top of `app/api/cron/maintenance/route.ts`: without
/// a configured `CRON_SECRET` the route fails closed, and any
/// `Authorization` header other than exactly `Bearer $CRON_SECRET` is
/// refused.
#[derive(Debug, PartialEq, Eq)]
pub enum CronAuthorization {
    Authorized,
    SecretNotConfigured,
    Unauthorized,
}

/// Mirror the TS guard: an absent or empty secret is "not configured"
/// (TS `if (!secret)`), otherwise the header must equal
/// `Bearer ${secret}` byte-for-byte.
pub fn authorize_cron(authorization: Option<&str>, secret: Option<&str>) -> CronAuthorization {
    let Some(secret) = secret.filter(|secret| !secret.is_empty()) else {
        return CronAuthorization::SecretNotConfigured;
    };
    match authorization {
        Some(header) if bearer_header_matches(header, secret) => CronAuthorization::Authorized,
        _ => CronAuthorization::Unauthorized,
    }
}

/// Constant-time comparison of `header` against `Bearer {secret}`
/// (MN-1): every byte position up to the longer of the two inputs is
/// compared and differences are accumulated into `diff`, so a mismatch
/// never short-circuits on the first differing byte. A length mismatch
/// folds into `diff` and missing bytes compare as `0`, so shorter/longer
/// inputs go through the same loop instead of an early return. The
/// expected value is streamed (`Bearer ` prefix + secret bytes) rather
/// than allocated with `format!` per request. Hand-rolled: no new
/// dependency for one comparison.
fn bearer_header_matches(header: &str, secret: &str) -> bool {
    const PREFIX: &[u8] = b"Bearer ";
    let header = header.as_bytes();
    let secret = secret.as_bytes();
    let expected_len = PREFIX.len() + secret.len();
    let mut diff = header.len() ^ expected_len;
    for i in 0..header.len().max(expected_len) {
        let actual = if i < header.len() { header[i] } else { 0 };
        let expected = if i < PREFIX.len() {
            PREFIX[i]
        } else if i < expected_len {
            secret[i - PREFIX.len()]
        } else {
            0
        };
        diff |= usize::from(actual ^ expected);
    }
    diff == 0
}

/// The single maintenance instant for one cron run, mirroring the TS
/// route's `const now = new Date()` captured before the first step. Every
/// retention cutoff below is derived from this instant and bound as a
/// query parameter.
pub fn maintenance_now() -> DateTime<Utc> {
    Utc::now()
}

fn cutoff(now: &DateTime<Utc>, days: i64) -> DateTime<Utc> {
    *now - Duration::days(days)
}

/// Step 1 (`accountPurge`): delete every system whose scheduled deletion
/// time has been reached. The 72h grace period ends at
/// `deletion_scheduled_for`, so a row is due when that timestamp is
/// non-null and `<= now`; every user-data table cascades from
/// `systems.id`. When at least one system was purged, mirror the TS
/// `adminAuditLog` insert recording the purge count.
pub async fn purge_due_systems(pool: &PgPool, now: &DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let purged: Vec<String> = sqlx::query_scalar(
        "DELETE FROM systems
         WHERE deletion_scheduled_for IS NOT NULL AND deletion_scheduled_for <= $1
         RETURNING id",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    let count = purged.len() as u64;
    if count > 0 {
        let metadata = serde_json::json!({ "count": count }).to_string();
        sqlx::query(
            "INSERT INTO admin_audit_log
                 (id, actor_system_id, actor_email, action, target_type, target_id, metadata, created_at)
             VALUES ($1, NULL, 'cron:maintenance', 'cron.account_purge', 'system', NULL, $2, $3)",
        )
        .bind(Uuid::new_v4().simple().to_string())
        .bind(metadata)
        .bind(now)
        .execute(pool)
        .await?;
    }
    Ok(count)
}

/// Expired Rust sessions (`rust_sessions`), the table owned by
/// `solara-auth`. The SQL is identical to
/// `solara_auth::delete_expired_sessions` (`expires_at <= now()`); that
/// function cannot be called from this crate because `solara-store` does
/// not depend on `solara-auth`, so the statement is mirrored here with
/// the run instant bound as a parameter.
pub async fn delete_expired_sessions(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM rust_sessions WHERE expires_at <= $1")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Step 2 (`notifications`): read notifications older than 60 days, and
/// everything older than 90 days.
pub async fn purge_old_notifications(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM notifications
         WHERE (read_at IS NOT NULL AND created_at < $1) OR created_at < $2",
    )
    .bind(cutoff(now, 60))
    .bind(cutoff(now, 90))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Step 3 (`notificationDeliveries`): delivery diagnostics only need a
/// month of history.
pub async fn purge_old_notification_deliveries(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM notification_deliveries WHERE created_at < $1")
        .bind(cutoff(now, 30))
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Step 4 (`rateLimits`): counters a day past their reset window.
pub async fn purge_expired_rate_limits(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM rate_limits WHERE reset_at < $1")
        .bind(cutoff(now, 1))
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Step 5 (`passwordResetTokens`): tokens expired more than a day ago, or
/// used more than a week ago.
pub async fn purge_old_password_reset_tokens(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM password_reset_tokens
         WHERE expires_at < $1 OR (used_at IS NOT NULL AND used_at < $2)",
    )
    .bind(cutoff(now, 1))
    .bind(cutoff(now, 7))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Step 6 (`adminAuditLog`): 180-day retention.
pub async fn purge_old_admin_audit_log(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM admin_audit_log WHERE created_at < $1")
        .bind(cutoff(now, 180))
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Step 7 (`revokedPushTokens`): push tokens revoked a month ago.
pub async fn purge_revoked_push_tokens(
    pool: &PgPool,
    now: &DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM notification_push_tokens
         WHERE revoked_at IS NOT NULL AND revoked_at < $1",
    )
    .bind(cutoff(now, 30))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Avatar data-URL totals for one table (`avatarMetric` step): how many
/// rows still store their avatar as a data URL, and how many bytes those
/// URLs occupy in total.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct AvatarDataMetric {
    pub count: i64,
    pub bytes: i64,
}

/// Step 8 (`avatarMetric`): member totals first, then system totals,
/// exactly like the two SELECTs in the TS route. `length()` is the same
/// SQL function the TS query uses.
pub async fn avatar_data_url_metrics(
    pool: &PgPool,
) -> Result<(AvatarDataMetric, AvatarDataMetric), sqlx::Error> {
    let (member_count, member_bytes): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(length(avatar_url)), 0)
         FROM members WHERE avatar_url LIKE 'data:%'",
    )
    .fetch_one(pool)
    .await?;
    let (system_count, system_bytes): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(length(avatar_url)), 0)
         FROM systems WHERE avatar_url LIKE 'data:%'",
    )
    .fetch_one(pool)
    .await?;
    Ok((
        AvatarDataMetric {
            count: member_count,
            bytes: member_bytes,
        },
        AvatarDataMetric {
            count: system_count,
            bytes: system_bytes,
        },
    ))
}
