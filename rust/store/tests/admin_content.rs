use chrono::DateTime;
use solara_store::admin_content::{
    Admin, AdminContentError, MaintenanceState, Metrics, NewAnnouncement, OWNER_EMAIL,
    SettingsUpdate, SignupDay, admin_allowlist, create_announcement, delete_announcement,
    get_metrics, is_admin_email, list_announcements, maintenance_state, resolve_admin,
    set_announcement_active, update_settings,
};
use sqlx::postgres::PgPoolOptions;

async fn count(pool: &sqlx::PgPool, sql: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sql).fetch_one(pool).await
}

fn fixed_now() -> DateTime<chrono::Utc> {
    "2026-02-15T12:00:00Z".parse().unwrap()
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn admin_content_gates_announcements_settings_and_metrics()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (
            id text PRIMARY KEY, email text, account_type text NOT NULL DEFAULT 'system',
            is_admin integer NOT NULL DEFAULT 0, suspended_at timestamp, created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE admin_announcements (
            id text PRIMARY KEY, title text NOT NULL, body text NOT NULL,
            level text NOT NULL DEFAULT 'info', active integer NOT NULL DEFAULT 1,
            pushed_at timestamp, author_system_id text,
            created_at timestamp NOT NULL, updated_at timestamp NOT NULL
        );
        CREATE TEMP TABLE app_settings (
            key text PRIMARY KEY, value text, updated_by_system_id text, updated_at timestamp NOT NULL
        );
        CREATE TEMP TABLE admin_audit_log (
            id text PRIMARY KEY, actor_system_id text, actor_email text,
            action text NOT NULL, target_type text, target_id text,
            metadata text, created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE notifications (
            id text PRIMARY KEY, recipient_system_id text NOT NULL, actor_system_id text,
            type text NOT NULL, title text NOT NULL, body text NOT NULL,
            data text, read_at timestamp, created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE members (id text PRIMARY KEY);
        CREATE TEMP TABLE system_notes (id text PRIMARY KEY);
        CREATE TEMP TABLE front_entries (id text PRIMARY KEY, ended_at timestamp);
        CREATE TEMP TABLE system_friend_requests (id text PRIMARY KEY, status text NOT NULL);
        CREATE TEMP TABLE system_friendships (id text PRIMARY KEY);
        CREATE TEMP TABLE system_blocks (id text PRIMARY KEY);

        -- 'admin' is the allowlisted owner with the flag still 0 (self-heal).
        -- 'user' carries is_admin = 1 but is NOT on the email allowlist: the
        -- flag alone must never grant admin (TS resolveAdmin).
        -- 'suspended-admin' is allowlisted by email but suspended.
        INSERT INTO systems (id, email, account_type, is_admin, suspended_at, created_at) VALUES
            ('admin', 'solara.julia.a@gmail.com', 'system', 0, NULL, '2026-02-10 10:00:00'),
            ('user', 'user@example.test', 'system', 1, NULL, '2026-02-14 09:00:00'),
            ('singlet-old', 'singlet-old@example.test', 'singlet', 0, NULL, '2026-01-10 10:00:00'),
            ('admin2', 'extra@example.test', 'system', 1, NULL, '2026-02-01 08:00:00'),
            ('suspended-admin', 'suspended-admin@example.test', 'system', 0, '2026-02-02 10:00:00', '2025-12-01 10:00:00'),
            ('suspended-user', 'suspended-user@example.test', 'system', 0, '2026-02-03 10:00:00', '2026-02-15 01:00:00'),
            ('singlet-new', 'singlet-new@example.test', 'singlet', 0, NULL, '2026-01-20 10:00:00'),
            ('plain-old', 'plain-old@example.test', 'system', 0, NULL, '2025-11-01 10:00:00');
        INSERT INTO admin_announcements
            (id, title, body, level, active, pushed_at, author_system_id, created_at, updated_at)
        VALUES
            ('ann-old', 'Older', 'Old body', 'info', 1, NULL, 'admin', '2026-01-01 10:00:00', '2026-01-01 10:00:00'),
            ('ann-new', 'Newer', 'New body', 'warning', 0, '2026-01-03 10:05:00', 'admin', '2026-01-03 10:00:00', '2026-01-03 10:00:00');
        INSERT INTO members VALUES ('m1'), ('m2'), ('m3');
        INSERT INTO system_notes VALUES ('note1'), ('note2');
        INSERT INTO front_entries VALUES
            ('fe1', NULL), ('fe2', NULL), ('fe3', '2026-02-01 10:00:00');
        INSERT INTO system_friend_requests VALUES
            ('fr1', 'pending'), ('fr2', 'pending'), ('fr3', 'accepted');
        INSERT INTO system_friendships VALUES ('fs1'), ('fs2');
        INSERT INTO system_blocks VALUES ('fb1');
        "#,
    )
    .execute(&pool)
    .await?;

    // Pure allowlist semantics (lib/auth/admin-allowlist.ts): owner always
    // first, env entries split on commas/whitespace, lowercased, deduped.
    assert_eq!(admin_allowlist(None), vec![OWNER_EMAIL.to_string()]);
    assert_eq!(
        admin_allowlist(Some(
            "Extra@Example.test, second@EXAMPLE.test\n solara.julia.a@gmail.com, ,"
        )),
        vec![
            "solara.julia.a@gmail.com",
            "extra@example.test",
            "second@example.test"
        ]
    );
    let allowlist = admin_allowlist(Some("extra@example.test, suspended-admin@example.test"));
    assert!(is_admin_email(
        Some(" SOLARA.JULIA.A@GMAIL.COM "),
        &admin_allowlist(None)
    ));
    assert!(is_admin_email(Some("extra@example.test"), &allowlist));
    assert!(!is_admin_email(
        Some("extra@example.test"),
        &admin_allowlist(None)
    ));
    assert!(!is_admin_email(Some("user@example.test"), &allowlist));
    assert!(!is_admin_email(None, &allowlist));
    assert!(!is_admin_email(Some("  "), &allowlist));

    // resolveAdmin: owner resolves and self-heals is_admin; the flagged
    // non-allowlisted user, the suspended allowlisted account and a
    // missing id all resolve to None.
    assert_eq!(
        resolve_admin(&pool, "admin", &allowlist).await?,
        Some(Admin {
            system_id: "admin".to_owned(),
            email: Some(OWNER_EMAIL.to_owned()),
        })
    );
    let healed: i32 = sqlx::query_scalar("SELECT is_admin FROM systems WHERE id = 'admin'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(healed, 1);
    assert_eq!(resolve_admin(&pool, "user", &allowlist).await?, None);
    assert_eq!(
        resolve_admin(&pool, "suspended-admin", &allowlist).await?,
        None
    );
    assert_eq!(resolve_admin(&pool, "missing", &allowlist).await?, None);

    // Non-admin refused on every route-equivalent operation, with no side
    // effects. ('user' even has is_admin = 1; the flag grants nothing.)
    let refused_new = NewAnnouncement {
        title: "Nope".to_owned(),
        body: "Nope".to_owned(),
        level: "info".to_owned(),
        push: false,
    };
    assert!(matches!(
        list_announcements(&pool, "user", &allowlist).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        create_announcement(&pool, "user", &allowlist, &refused_new).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        set_announcement_active(&pool, "user", &allowlist, "ann-old", false).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        delete_announcement(&pool, "user", &allowlist, "ann-old").await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        maintenance_state(&pool, "user", &allowlist).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        update_settings(
            &pool,
            "user",
            &allowlist,
            &SettingsUpdate {
                maintenance_enabled: Some(true),
                maintenance_message: None,
            }
        )
        .await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        get_metrics(&pool, "user", &allowlist, &fixed_now()).await,
        Err(AdminContentError::Forbidden)
    ));
    // Foreign/suspended/missing actors are refused too (isolation).
    assert!(matches!(
        list_announcements(&pool, "singlet-old", &allowlist).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        get_metrics(&pool, "suspended-admin", &allowlist, &fixed_now()).await,
        Err(AdminContentError::Forbidden)
    ));
    assert!(matches!(
        maintenance_state(&pool, "missing", &allowlist).await,
        Err(AdminContentError::Forbidden)
    ));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM admin_announcements").await?,
        2
    );
    let ann_old_active: i32 =
        sqlx::query_scalar("SELECT active FROM admin_announcements WHERE id = 'ann-old'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(ann_old_active, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log WHERE actor_system_id = 'user'"
        )
        .await?,
        0
    );
    assert_eq!(
        maintenance_state(&pool, "admin", &allowlist).await?,
        MaintenanceState {
            enabled: false,
            message: None
        }
    );

    // Admin sees the seeded announcements newest-first, with TS row shape.
    let rows = list_announcements(&pool, "admin", &allowlist).await?;
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec!["ann-new", "ann-old"]
    );
    assert_eq!(
        serde_json::to_value(&rows[0])?,
        serde_json::json!({
            "id": "ann-new",
            "title": "Newer",
            "body": "New body",
            "level": "warning",
            "active": 0,
            "pushedAt": "2026-01-03T10:05:00.000Z",
            "authorSystemId": "admin",
            "createdAt": "2026-01-03T10:00:00.000Z",
            "updatedAt": "2026-01-03T10:00:00.000Z",
        })
    );

    // Admin creates an announcement without push: recipientCount 0,
    // pushed_at null, and the announcement.create audit row in TS shape.
    let created = create_announcement(
        &pool,
        "admin",
        &allowlist,
        &NewAnnouncement {
            title: "Hello world".to_owned(),
            body: "First broadcast".to_owned(),
            level: "warning".to_owned(),
            push: false,
        },
    )
    .await?;
    assert_eq!(created.recipient_count, 0);
    assert_eq!(created.announcement.title, "Hello world");
    assert_eq!(created.announcement.level, "warning");
    assert_eq!(created.announcement.active, 1);
    assert_eq!(created.announcement.pushed_at, None);
    assert_eq!(
        created.announcement.author_system_id.as_deref(),
        Some("admin")
    );
    assert!(created.announcement.created_at.ends_with('Z'));
    let audit_metadata: Option<String> = sqlx::query_scalar(
        "SELECT metadata FROM admin_audit_log
         WHERE action = 'announcement.create' AND target_id = $1",
    )
    .bind(&created.announcement.id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(
        audit_metadata.as_deref(),
        Some(r#"{"title":"Hello world","level":"warning","push":false,"recipientCount":0}"#)
    );
    let audit_actor: Option<String> = sqlx::query_scalar(
        "SELECT actor_email FROM admin_audit_log
         WHERE action = 'announcement.create' AND target_id = $1",
    )
    .bind(&created.announcement.id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(audit_actor.as_deref(), Some(OWNER_EMAIL));

    // Push create: one notification row per non-suspended system (the two
    // suspended accounts are excluded), in the createNotification shape.
    let pushed = create_announcement(
        &pool,
        "admin",
        &allowlist,
        &NewAnnouncement {
            title: "Broadcast".to_owned(),
            body: "For everyone".to_owned(),
            level: "critical".to_owned(),
            push: true,
        },
    )
    .await?;
    assert_eq!(pushed.recipient_count, 6);
    assert!(pushed.announcement.pushed_at.is_some());
    let mut recipients: Vec<String> =
        sqlx::query_scalar("SELECT recipient_system_id FROM notifications")
            .fetch_all(&pool)
            .await?;
    recipients.sort();
    assert_eq!(
        recipients,
        vec![
            "admin",
            "admin2",
            "plain-old",
            "singlet-new",
            "singlet-old",
            "user"
        ]
    );
    let (ntype, ntitle, nbody, ndata, nactor, nread): (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT type, title, body, data, actor_system_id,
                to_char(read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
         FROM notifications WHERE recipient_system_id = 'user'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(ntype, "admin_announcement");
    assert_eq!(ntitle, "Broadcast");
    assert_eq!(nbody, "For everyone");
    assert_eq!(
        ndata.as_deref(),
        Some(
            format!(
                r#"{{"announcementId":"{}","level":"critical"}}"#,
                pushed.announcement.id
            )
            .as_str()
        )
    );
    assert_eq!(nactor, None);
    assert_eq!(nread, None);

    // Toggle active: found -> updates + audits; missing -> false, no audit.
    assert!(set_announcement_active(&pool, "admin", &allowlist, "ann-old", false).await?);
    let ann_old_active: i32 =
        sqlx::query_scalar("SELECT active FROM admin_announcements WHERE id = 'ann-old'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(ann_old_active, 0);
    assert!(!set_announcement_active(&pool, "admin", &allowlist, "missing", true).await?);
    assert!(set_announcement_active(&pool, "admin", &allowlist, "ann-old", true).await?);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log WHERE action = 'announcement.update'"
        )
        .await?,
        2
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log
             WHERE action = 'announcement.update' AND metadata = '{\"active\":false}'"
        )
        .await?,
        1
    );

    // Delete: existing row goes; a missing id still succeeds and audits
    // (metadata null), exactly like TS.
    delete_announcement(&pool, "admin", &allowlist, "ann-new").await?;
    delete_announcement(&pool, "admin", &allowlist, "missing").await?;
    let remaining = list_announcements(&pool, "admin", &allowlist).await?;
    assert!(!remaining.iter().any(|row| row.id == "ann-new"));
    // Newest first: the pushed creation, then the plain creation, then ann-old.
    assert_eq!(remaining[0].id, pushed.announcement.id);
    assert_eq!(remaining[1].id, created.announcement.id);
    assert_eq!(remaining[2].id, "ann-old");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log
             WHERE action = 'announcement.delete' AND metadata IS NULL
               AND target_type = 'announcement'"
        )
        .await?,
        2
    );

    // Settings round-trip: defaults, enable, message, empty-message null,
    // both fields (audit metadata key order), and the no-op 400 case.
    let state = update_settings(
        &pool,
        "admin",
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled: Some(true),
            maintenance_message: None,
        },
    )
    .await?
    .unwrap();
    assert_eq!(
        state,
        MaintenanceState {
            enabled: true,
            message: None
        }
    );
    let mode_value: Option<String> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'maintenance_mode'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(mode_value.as_deref(), Some("true"));

    let state = update_settings(
        &pool,
        "admin",
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled: None,
            maintenance_message: Some(Some("Back soon".to_owned())),
        },
    )
    .await?
    .unwrap();
    assert_eq!(
        state,
        MaintenanceState {
            enabled: true,
            message: Some("Back soon".to_owned())
        }
    );

    // Empty trimmed message stores NULL but still counts as a change.
    let state = update_settings(
        &pool,
        "admin",
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled: None,
            maintenance_message: Some(None),
        },
    )
    .await?
    .unwrap();
    assert_eq!(
        state,
        MaintenanceState {
            enabled: true,
            message: None
        }
    );
    let cleared: Option<Option<String>> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'maintenance_message'")
            .fetch_optional(&pool)
            .await?;
    // The row exists (outer Some) with a NULL value (inner None).
    assert_eq!(cleared, Some(None));

    let state = update_settings(
        &pool,
        "admin",
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled: Some(false),
            maintenance_message: Some(Some("Down".to_owned())),
        },
    )
    .await?
    .unwrap();
    assert_eq!(
        state,
        MaintenanceState {
            enabled: false,
            message: Some("Down".to_owned())
        }
    );
    let updated_by: Option<String> = sqlx::query_scalar(
        "SELECT updated_by_system_id FROM app_settings WHERE key = 'maintenance_mode'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(updated_by.as_deref(), Some("admin"));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log
             WHERE action = 'settings.update' AND target_type = 'app_settings'
               AND target_id IS NULL
               AND metadata = '{\"maintenanceEnabled\":false,\"maintenanceMessage\":\"Down\"}'"
        )
        .await?,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log
             WHERE action = 'settings.update' AND metadata = '{\"maintenanceMessage\":\"\"}'"
        )
        .await?,
        1
    );

    // Neither field: TS 400 path (None here), and no new audit row.
    let audits_before = count(
        &pool,
        "SELECT count(*) FROM admin_audit_log WHERE action = 'settings.update'",
    )
    .await?;
    assert_eq!(audits_before, 4);
    assert_eq!(
        update_settings(
            &pool,
            "admin",
            &allowlist,
            &SettingsUpdate {
                maintenance_enabled: None,
                maintenance_message: None,
            }
        )
        .await?,
        None
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM admin_audit_log WHERE action = 'settings.update'"
        )
        .await?,
        audits_before
    );
    assert_eq!(
        maintenance_state(&pool, "admin", &allowlist).await?,
        MaintenanceState {
            enabled: false,
            message: Some("Down".to_owned())
        }
    );

    // Metrics at the fixed instant 2026-02-15T12:00Z. adminAccounts is 3:
    // 'user' and 'admin2' were seeded flagged, and 'admin' was healed to 1
    // by the first gate above (TS counts the flag, not the allowlist).
    let metrics = get_metrics(&pool, "admin", &allowlist, &fixed_now()).await?;
    assert_eq!(
        metrics,
        Metrics {
            total_accounts: 8,
            system_accounts: 6,
            singlet_accounts: 2,
            suspended_accounts: 2,
            admin_accounts: 3,
            new_accounts_7d: 3,
            new_accounts_30d: 5,
            total_members: 3,
            total_notes: 2,
            active_fronts: 2,
            pending_friend_requests: 2,
            total_friendships: 2,
            total_blocks: 1,
            signups_by_day: vec![
                SignupDay {
                    date: "2026-01-20".to_owned(),
                    count: 1
                },
                SignupDay {
                    date: "2026-02-01".to_owned(),
                    count: 1
                },
                SignupDay {
                    date: "2026-02-10".to_owned(),
                    count: 1
                },
                SignupDay {
                    date: "2026-02-14".to_owned(),
                    count: 1
                },
                SignupDay {
                    date: "2026-02-15".to_owned(),
                    count: 1
                },
            ],
        }
    );
    let metrics_json = serde_json::to_value(&metrics)?;
    assert_eq!(metrics_json["totalAccounts"], 8);
    assert_eq!(metrics_json["newAccounts7d"], 3);
    assert_eq!(
        metrics_json["signupsByDay"][0],
        serde_json::json!({ "date": "2026-01-20", "count": 1 })
    );

    Ok(())
}
