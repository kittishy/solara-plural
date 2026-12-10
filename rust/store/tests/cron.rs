use solara_store::cron::{
    AvatarDataMetric, CronAuthorization, authorize_cron, avatar_data_url_metrics,
    delete_expired_sessions, maintenance_now, purge_due_systems, purge_expired_rate_limits,
    purge_old_admin_audit_log, purge_old_notification_deliveries, purge_old_notifications,
    purge_old_password_reset_tokens, purge_revoked_push_tokens,
};
use sqlx::postgres::PgPoolOptions;

async fn count(pool: &sqlx::PgPool, sql: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sql).fetch_one(pool).await
}

/// Pure `authorize_cron` behaviour (MN-1 constant-time compare): correct
/// secrets pass at any length/content, and wrong, truncated, extended or
/// differently-cased secrets are refused — including inputs whose length
/// differs from the expected `Bearer {secret}` value.
#[test]
fn authorize_cron_constant_time_matching() {
    for (header, secret) in [
        ("Bearer s3cret", "s3cret"),
        ("Bearer x", "x"),
        ("Bearer a b c", "a b c"),
        ("Bearer sécrèt-🔑", "sécrèt-🔑"),
        ("Bearer  ", " "),
    ] {
        assert_eq!(
            authorize_cron(Some(header), Some(secret)),
            CronAuthorization::Authorized,
            "header={header:?} secret={secret:?}"
        );
    }
    for (header, secret) in [
        ("Bearer s3creX", "s3cret"),  // same length, last byte differs
        ("Bearer S3CRET", "s3cret"),  // case differs
        ("Bearer s3cre", "s3cret"),   // header shorter than secret
        ("Bearer s3cretX", "s3cret"), // header longer than secret
        ("Bearer s3cret-with-extra-suffix-padding", "s3cret"),
        ("Bearer x", "s3cret-longer"), // secret longer than header
        ("Bearer s3cret", "s3cret-longer"),
        ("Bearer ", "s3cret"),        // prefix only
        ("", "s3cret"),               // empty header
        ("Bearer s3cret ", "s3cret"), // trailing space
        ("Bearer  s3cret", "s3cret"), // double space
        ("s3cret", "s3cret"),         // no prefix
        ("Bearer sécrèt-🔑x", "sécrèt-🔑"),
        ("Bearer sécrèt-", "sécrèt-🔑"),
    ] {
        assert_eq!(
            authorize_cron(Some(header), Some(secret)),
            CronAuthorization::Unauthorized,
            "header={header:?} secret={secret:?}"
        );
    }
    // Fail-closed when unconfigured, regardless of the header.
    assert_eq!(
        authorize_cron(Some("Bearer s3cret"), None),
        CronAuthorization::SecretNotConfigured
    );
    assert_eq!(
        authorize_cron(Some("Bearer s3cret"), Some("")),
        CronAuthorization::SecretNotConfigured
    );
    assert_eq!(
        authorize_cron(None, Some("s3cret")),
        CronAuthorization::Unauthorized
    );
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn maintenance_purges_due_rows_is_idempotent_and_refuses_bad_cron_auth()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    // Every query below uses this connection's private temporary tables.
    // Seed ages are relative to the database clock, far from every
    // retention boundary, so the run instant can be captured afterwards.
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (
            id text PRIMARY KEY, deletion_scheduled_for timestamptz, avatar_url text
        );
        CREATE TEMP TABLE members (id text PRIMARY KEY, avatar_url text);
        CREATE TEMP TABLE notifications (
            id text PRIMARY KEY, read_at timestamptz, created_at timestamptz NOT NULL
        );
        CREATE TEMP TABLE notification_deliveries (
            id text PRIMARY KEY, created_at timestamptz NOT NULL
        );
        CREATE TEMP TABLE rate_limits (
            key text PRIMARY KEY, reset_at timestamptz NOT NULL
        );
        CREATE TEMP TABLE password_reset_tokens (
            id text PRIMARY KEY, expires_at timestamptz NOT NULL, used_at timestamptz
        );
        CREATE TEMP TABLE admin_audit_log (
            id text PRIMARY KEY, actor_system_id text, actor_email text,
            action text NOT NULL, target_type text, target_id text,
            metadata text, created_at timestamptz NOT NULL
        );
        CREATE TEMP TABLE notification_push_tokens (
            id text PRIMARY KEY, revoked_at timestamptz
        );
        CREATE TEMP TABLE rust_sessions (
            token_digest bytea PRIMARY KEY, system_id text, expires_at timestamptz NOT NULL
        );

        INSERT INTO systems VALUES
            ('due', now() - interval '1 hour', NULL),
            ('not-due', now() + interval '1 day', 'data:BB'),
            ('never', NULL, NULL);
        INSERT INTO members VALUES
            ('m-data', 'data:AAAA'),
            ('m-web', 'https://example.test/avatar.png');
        INSERT INTO notifications (id, read_at, created_at) VALUES
            ('read-61d', now() - interval '1 day', now() - interval '61 days'),
            ('unread-89d', NULL, now() - interval '89 days'),
            ('unread-91d', NULL, now() - interval '91 days'),
            ('fresh', now(), now() - interval '1 day');
        INSERT INTO notification_deliveries VALUES
            ('delivery-31d', now() - interval '31 days'),
            ('delivery-29d', now() - interval '29 days');
        INSERT INTO rate_limits VALUES
            ('expired', now() - interval '2 days'),
            ('live', now() - interval '12 hours');
        INSERT INTO password_reset_tokens VALUES
            ('expired-2d', now() - interval '2 days', NULL),
            ('valid-12h', now() - interval '12 hours', NULL),
            ('used-8d', now() + interval '1 day', now() - interval '8 days'),
            ('used-6d', now() + interval '1 day', now() - interval '6 days');
        INSERT INTO admin_audit_log
            (id, actor_system_id, actor_email, action, target_type, target_id, metadata, created_at)
        VALUES
            ('audit-old', NULL, 'someone@example.test', 'old.action', NULL, NULL, '{}', now() - interval '181 days'),
            ('audit-recent', NULL, 'someone@example.test', 'recent.action', NULL, NULL, '{}', now() - interval '179 days');
        INSERT INTO notification_push_tokens VALUES
            ('revoked-31d', now() - interval '31 days'),
            ('revoked-29d', now() - interval '29 days'),
            ('still-active', NULL);
        INSERT INTO rust_sessions VALUES
            (decode('11', 'hex'), 'not-due', now() - interval '1 hour'),
            (decode('22', 'hex'), 'not-due', now()),
            (decode('33', 'hex'), 'not-due', now() + interval '1 hour');
        "#,
    )
    .execute(&pool)
    .await?;

    // TS cron guard, mirrored in `authorize_cron`: no/empty secret fails
    // closed, and only the exact `Bearer $CRON_SECRET` header passes.
    assert_eq!(
        authorize_cron(None, None),
        CronAuthorization::SecretNotConfigured
    );
    assert_eq!(
        authorize_cron(Some("Bearer s3cret"), Some("")),
        CronAuthorization::SecretNotConfigured
    );
    assert_eq!(
        authorize_cron(None, Some("s3cret")),
        CronAuthorization::Unauthorized
    );
    assert_eq!(
        authorize_cron(Some("Bearer wrong"), Some("s3cret")),
        CronAuthorization::Unauthorized
    );
    assert_eq!(
        authorize_cron(Some("bearer s3cret"), Some("s3cret")),
        CronAuthorization::Unauthorized
    );
    // Length mismatches (MN-1): compared without early exit, still refused.
    assert_eq!(
        authorize_cron(Some("Bearer s3cre"), Some("s3cret")),
        CronAuthorization::Unauthorized
    );
    assert_eq!(
        authorize_cron(Some("Bearer s3cretX"), Some("s3cret")),
        CronAuthorization::Unauthorized
    );
    assert_eq!(
        authorize_cron(Some("Bearer x"), Some("s3cret-longer")),
        CronAuthorization::Unauthorized
    );
    assert_eq!(
        authorize_cron(Some("Bearer s3cret"), Some("s3cret")),
        CronAuthorization::Authorized
    );

    let now = maintenance_now();

    // 1. Account purge: only the due system goes, and the cron audit row
    // records the count exactly like the TS insert.
    assert_eq!(purge_due_systems(&pool, &now).await?, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM systems WHERE id = 'due'").await?,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM systems WHERE id = 'not-due'").await?,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM systems WHERE id = 'never'").await?,
        1
    );
    let actor_email: Option<String> = sqlx::query_scalar(
        "SELECT actor_email FROM admin_audit_log WHERE action = 'cron.account_purge'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(actor_email.as_deref(), Some("cron:maintenance"));
    let metadata: Option<String> = sqlx::query_scalar(
        "SELECT metadata FROM admin_audit_log WHERE action = 'cron.account_purge'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(metadata.as_deref(), Some(r#"{"count":1}"#));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log
             WHERE action = 'cron.account_purge' AND actor_system_id IS NULL
               AND target_type = 'system' AND target_id IS NULL",
        )
        .await?,
        1
    );

    // Expired sessions go (including the boundary row seeded at the
    // database instant, already past by the time `now` was captured);
    // the live session stays.
    assert_eq!(delete_expired_sessions(&pool, &now).await?, 2);
    assert_eq!(count(&pool, "SELECT count(*) FROM rust_sessions").await?, 1);

    // 2-7. Retention purges, in TS order.
    assert_eq!(purge_old_notifications(&pool, &now).await?, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notifications WHERE id = 'read-61d'"
        )
        .await?,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notifications WHERE id = 'unread-89d'"
        )
        .await?,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notifications WHERE id = 'unread-91d'"
        )
        .await?,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notifications WHERE id = 'fresh'"
        )
        .await?,
        1
    );

    assert_eq!(purge_old_notification_deliveries(&pool, &now).await?, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notification_deliveries WHERE id = 'delivery-29d'"
        )
        .await?,
        1
    );

    assert_eq!(purge_expired_rate_limits(&pool, &now).await?, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM rate_limits WHERE key = 'live'").await?,
        1
    );

    assert_eq!(purge_old_password_reset_tokens(&pool, &now).await?, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM password_reset_tokens WHERE id = 'valid-12h'"
        )
        .await?,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM password_reset_tokens WHERE id = 'used-6d'"
        )
        .await?,
        1
    );

    // Only the pre-seeded 181-day row goes: the recent row and the cron
    // audit row just inserted by the purge both stay.
    assert_eq!(purge_old_admin_audit_log(&pool, &now).await?, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM admin_audit_log").await?,
        2
    );

    assert_eq!(purge_revoked_push_tokens(&pool, &now).await?, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notification_push_tokens WHERE id = 'revoked-29d'"
        )
        .await?,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM notification_push_tokens WHERE id = 'still-active'"
        )
        .await?,
        1
    );

    // 8. Avatar metric over the survivors: 'data:AAAA' is 9 bytes,
    // 'data:BB' is 7.
    let (members, systems) = avatar_data_url_metrics(&pool).await?;
    assert_eq!(members, AvatarDataMetric { count: 1, bytes: 9 });
    assert_eq!(systems, AvatarDataMetric { count: 1, bytes: 7 });

    // Re-running the whole maintenance with the same instant is a no-op:
    // nothing left to delete and no second purge audit row.
    assert_eq!(purge_due_systems(&pool, &now).await?, 0);
    assert_eq!(delete_expired_sessions(&pool, &now).await?, 0);
    assert_eq!(purge_old_notifications(&pool, &now).await?, 0);
    assert_eq!(purge_old_notification_deliveries(&pool, &now).await?, 0);
    assert_eq!(purge_expired_rate_limits(&pool, &now).await?, 0);
    assert_eq!(purge_old_password_reset_tokens(&pool, &now).await?, 0);
    assert_eq!(purge_old_admin_audit_log(&pool, &now).await?, 0);
    assert_eq!(purge_revoked_push_tokens(&pool, &now).await?, 0);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log WHERE action = 'cron.account_purge'"
        )
        .await?,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM systems WHERE id = 'not-due'").await?,
        1
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM rust_sessions").await?, 1);

    Ok(())
}
