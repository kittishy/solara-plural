use crate::api::{ApiError, success};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::Response,
    routing::get,
};
use serde_json::{Map, Value, json};
use solara_store::cron::{
    CronAuthorization, authorize_cron, avatar_data_url_metrics, delete_expired_sessions,
    maintenance_now, purge_due_systems, purge_expired_rate_limits, purge_old_admin_audit_log,
    purge_old_notification_deliveries, purge_old_notifications, purge_old_password_reset_tokens,
    purge_revoked_push_tokens,
};
use sqlx::PgPool;
use std::time::Instant;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/cron/maintenance", get(maintenance))
}

fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Generic per-step error returned to the authorized cron caller (MN-2):
/// raw sqlx errors can carry host/database details, so the detail goes to
/// the server log only and the summary keeps the TS `{error, ms}` shape
/// with this generic message.
const STEP_ERROR: &str = "Database request failed";

/// Mirror the TS `step` helper: run one maintenance step, record
/// `{deleted, ms}` on success or `{error, ms}` on failure, and always let
/// the remaining steps run — one failing table never blocks the others,
/// most importantly the account purge.
async fn step(
    summary: &mut Map<String, Value>,
    name: &str,
    run: impl std::future::Future<Output = Result<u64, sqlx::Error>>,
) {
    let start = Instant::now();
    let value = match run.await {
        Ok(deleted) => json!({ "deleted": deleted, "ms": elapsed_ms(start) }),
        Err(error) => {
            eprintln!("cron maintenance step {name} failed: {error}");
            json!({ "error": STEP_ERROR, "ms": elapsed_ms(start) })
        }
    };
    summary.insert(name.to_owned(), value);
}

async fn clean_temporary_data(summary: &mut Map<String, Value>, pool: &PgPool) {
    step(summary, "expiredImports", async {
        sqlx::query("DELETE FROM import_uploads WHERE expires_at <= now()")
            .execute(pool)
            .await
            .map(|result| result.rows_affected())
    })
    .await;
    step(
        summary,
        "expiredSseTokens",
        solara_store::notification_stream::delete_expired_tokens(pool),
    )
    .await;
}

/// GET /api/cron/maintenance mirrors `app/api/cron/maintenance/route.ts`:
/// Vercel calls it daily (vercel.json `0 6 * * *`) with
/// `Authorization: Bearer $CRON_SECRET`. Without the secret configured
/// the route fails closed with 503; a mismatched header is 401. The
/// Rust server also expires import chunks, SSE tokens and sessions.
async fn maintenance(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let secret = std::env::var("CRON_SECRET").ok();
    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    match authorize_cron(authorization, secret.as_deref()) {
        CronAuthorization::Authorized => {}
        CronAuthorization::SecretNotConfigured => {
            let production = std::env::var("NODE_ENV").is_ok_and(|value| value == "production");
            let message = if production {
                "CRON_SECRET is not configured"
            } else {
                "CRON_SECRET is not configured (dev)"
            };
            return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, message.into()));
        }
        CronAuthorization::Unauthorized => {
            return Err(ApiError(StatusCode::UNAUTHORIZED, "Unauthorized".into()));
        }
    }

    let mut summary = Map::new();
    let now = maintenance_now();

    // 1. Account purge — the deletion-scheduled systems, plus its audit row.
    step(&mut summary, "accountPurge", purge_due_systems(&pool, &now)).await;
    clean_temporary_data(&mut summary, &pool).await;
    // Rust-only step (see handler doc): expired `rust_sessions` rows.
    step(
        &mut summary,
        "expiredSessions",
        delete_expired_sessions(&pool, &now),
    )
    .await;
    // 2. Notifications: read after 60 days, everything after 90 days.
    step(
        &mut summary,
        "notifications",
        purge_old_notifications(&pool, &now),
    )
    .await;
    // 3. Delivery diagnostics: a month of history.
    step(
        &mut summary,
        "notificationDeliveries",
        purge_old_notification_deliveries(&pool, &now),
    )
    .await;
    // 4. Rate-limit counters a day past their window.
    step(
        &mut summary,
        "rateLimits",
        purge_expired_rate_limits(&pool, &now),
    )
    .await;
    // 5. Password-reset tokens: expired, or used more than a week ago.
    step(
        &mut summary,
        "passwordResetTokens",
        purge_old_password_reset_tokens(&pool, &now),
    )
    .await;
    // 6. Admin audit log: 180-day retention.
    step(
        &mut summary,
        "adminAuditLog",
        purge_old_admin_audit_log(&pool, &now),
    )
    .await;
    // 7. Push tokens revoked a month ago.
    step(
        &mut summary,
        "revokedPushTokens",
        purge_revoked_push_tokens(&pool, &now),
    )
    .await;

    // 8. Metric only: total avatar bytes stored as data URLs. Like TS, a
    // failure here still answers success, just without the `avatars` key.
    let metric_start = Instant::now();
    match avatar_data_url_metrics(&pool).await {
        Ok((members, systems)) => {
            summary.insert(
                "avatarMetric".to_owned(),
                json!({ "deleted": 0, "ms": elapsed_ms(metric_start) }),
            );
            Ok(success(
                StatusCode::OK,
                json!({
                    "summary": summary,
                    "avatars": { "members": members, "systems": systems },
                }),
            ))
        }
        Err(error) => {
            eprintln!("cron maintenance step avatarMetric failed: {error}");
            summary.insert(
                "avatarMetric".to_owned(),
                json!({ "error": STEP_ERROR, "ms": elapsed_ms(metric_start) }),
            );
            Ok(success(StatusCode::OK, json!({ "summary": summary })))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
    async fn temporary_cleanup_preserves_live_rows_and_is_idempotent()
    -> Result<(), Box<dyn std::error::Error>> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
            .await?;
        sqlx::raw_sql(
            "CREATE TEMP TABLE import_uploads (expires_at timestamptz);
             CREATE TEMP TABLE notification_sse_tokens (expires_at timestamptz);
             INSERT INTO import_uploads VALUES (now()), (now() + interval '1 hour');
             INSERT INTO notification_sse_tokens SELECT * FROM import_uploads;",
        )
        .execute(&pool)
        .await?;
        for expected in [1, 0] {
            let mut summary = Map::new();
            clean_temporary_data(&mut summary, &pool).await;
            for key in ["expiredImports", "expiredSseTokens"] {
                assert_eq!(summary[key]["deleted"], expected);
            }
        }
        let live: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM import_uploads WHERE expires_at > now())
                  + (SELECT count(*) FROM notification_sse_tokens WHERE expires_at > now())",
        )
        .fetch_one(&pool)
        .await?;
        assert_eq!(live, 2);
        Ok(())
    }

    #[tokio::test]
    async fn temporary_cleanup_reports_both_failures_without_exposing_database_details() {
        let pool = PgPool::connect_lazy("postgres://localhost/disposable").unwrap();
        pool.close().await;
        let mut summary = Map::new();
        clean_temporary_data(&mut summary, &pool).await;
        for key in ["expiredImports", "expiredSseTokens"] {
            assert_eq!(summary[key]["error"], STEP_ERROR);
        }
    }
}
