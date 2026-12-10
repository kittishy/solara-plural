use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use solara_store::admin_users::{
    AdminUsersError, delete_user, detail_user, issue_password_reset, list_users, patch_user,
    resolve_admin,
};
use sqlx::{PgPool, postgres::PgPoolOptions};

const ADMIN_ID: &str = "admin-1";
const OWNER: &str = "solara.julia.a@gmail.com";

fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn setup_pool() -> Result<PgPool, Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (
            id text primary key, name text, description text, email text,
            password_hash text, account_type text, is_admin int,
            suspended_at timestamp, suspended_reason text,
            deletion_requested_at timestamp, deletion_scheduled_for timestamp,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE members (id text primary key, system_id text);
        CREATE TEMP TABLE system_notes (id text primary key, system_id text);
        CREATE TEMP TABLE front_entries (id text primary key, system_id text);
        CREATE TEMP TABLE password_reset_tokens (
            id text primary key, system_id text, token_hash text,
            expires_at timestamp, used_at timestamp, created_at timestamp);
        CREATE TEMP TABLE admin_audit_log (
            id text primary key, actor_system_id text, actor_email text,
            action text, target_type text, target_id text, metadata text,
            created_at timestamp);
        CREATE TEMP TABLE rust_sessions (
            token_digest bytea primary key, system_id text, expires_at timestamptz);
        INSERT INTO systems (id, name, description, email, password_hash, account_type,
                             is_admin, suspended_at, suspended_reason,
                             deletion_requested_at, deletion_scheduled_for, created_at, updated_at) VALUES
            ('admin-1', 'Root Admin', 'owner account', 'solara.julia.a@gmail.com', 'admin-hash-value',
             'system', 0, NULL, NULL, NULL, NULL, '2026-01-01 00:00:00', '2026-01-01 00:00:00'),
            ('user-1', 'Alice', 'first user', 'alice@example.test', 'alice-hash-value',
             'system', 0, NULL, NULL, NULL, '2026-03-01 00:00:00', '2026-01-03 00:00:00', '2026-01-03 00:00:00'),
            ('user-2', 'Bob', NULL, 'bob@example.test', 'bob-hash-value',
             'singlet', 1, NULL, NULL, NULL, NULL, '2026-01-02 00:00:00', '2026-01-02 00:00:00'),
            ('user-3', 'Carol', NULL, 'carol@example.test', 'carol-hash-value',
             'system', 0, '2026-01-04 00:00:00', 'spam', NULL, NULL, '2026-01-04 00:00:00', '2026-01-04 00:00:00'),
            ('user-4', 'Dave', NULL, '  SOLARA.Julia.A@gmail.com ', 'dave-hash-value',
             'system', 0, NULL, NULL, NULL, NULL, '2026-01-05 00:00:00', '2026-01-05 00:00:00'),
            ('admin-suspended', 'Suspended Owner', NULL, 'solara.julia.a@gmail.com', 'suspended-hash-value',
             'system', 1, '2026-01-06 00:00:00', 'locked', NULL, NULL, '2026-01-06 00:00:00', '2026-01-06 00:00:00');
        INSERT INTO members VALUES ('m-1', 'user-1'), ('m-2', 'user-1'), ('m-3', 'user-2');
        INSERT INTO system_notes VALUES ('n-1', 'user-1');
        INSERT INTO front_entries VALUES ('f-1', 'user-1'), ('f-2', 'user-1'), ('f-3', 'user-1');
        "#,
    )
    .execute(&pool)
    .await?;
    Ok(pool)
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn admin_lists_and_details_accounts() -> Result<(), Box<dyn std::error::Error>> {
    let pool = setup_pool().await?;

    // Unfiltered: every account, newest first, with member counts. The
    // first call also self-heals the owner's is_admin flag (seeded 0).
    let page = list_users(&pool, ADMIN_ID, None, None, 50, 0).await?;
    assert_eq!((page.total, page.limit, page.offset), (6, 50, 0));
    let ids: Vec<&str> = page.data.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "admin-suspended",
            "user-4",
            "user-3",
            "user-1",
            "user-2",
            "admin-1"
        ]
    );
    let healed: i32 = sqlx::query_scalar("SELECT is_admin FROM systems WHERE id = $1")
        .bind(ADMIN_ID)
        .fetch_one(&pool)
        .await?;
    assert_eq!(healed, 1);

    // Serialized rows expose exactly the TS select list — never a hash.
    let alice = page.data.iter().find(|row| row.id == "user-1").unwrap();
    let alice_json = serde_json::to_value(alice)?;
    assert_eq!(
        alice_json,
        json!({
            "id": "user-1",
            "name": "Alice",
            "email": "alice@example.test",
            "accountType": "system",
            "isAdmin": 0,
            "suspendedAt": Value::Null,
            "deletionScheduledFor": "2026-03-01T00:00:00.000Z",
            "createdAt": "2026-01-03T00:00:00.000Z",
            "memberCount": 2,
        })
    );
    assert!(!alice_json.to_string().contains("hash-value"));

    // Search is a case-insensitive substring over name OR email.
    let by_name = list_users(&pool, ADMIN_ID, Some("ALI"), None, 50, 0).await?;
    assert_eq!(by_name.total, 1);
    assert_eq!(by_name.data[0].id, "user-1");
    let by_email = list_users(&pool, ADMIN_ID, Some("BOB@EXAMPLE"), None, 50, 0).await?;
    assert_eq!(by_email.total, 1);
    assert_eq!(by_email.data[0].id, "user-2");

    // Filters: exact TS values only.
    let suspended = list_users(&pool, ADMIN_ID, Some(""), Some("suspended"), 50, 0).await?;
    let mut suspended_ids: Vec<&str> = suspended.data.iter().map(|row| row.id.as_str()).collect();
    suspended_ids.sort_unstable();
    assert_eq!(suspended_ids, vec!["admin-suspended", "user-3"]);
    assert_eq!(suspended.total, 2);

    // is_admin flag rows: the healed owner, Bob's seeded flag, and the
    // suspended owner's seeded flag.
    let admins = list_users(&pool, ADMIN_ID, None, Some("admin"), 50, 0).await?;
    let mut admin_ids: Vec<&str> = admins.data.iter().map(|row| row.id.as_str()).collect();
    admin_ids.sort_unstable();
    assert_eq!(admin_ids, vec!["admin-1", "admin-suspended", "user-2"]);

    let singlets = list_users(&pool, ADMIN_ID, None, Some("singlet"), 50, 0).await?;
    assert_eq!(singlets.total, 1);
    assert_eq!(singlets.data[0].id, "user-2");

    let unknown = list_users(&pool, ADMIN_ID, None, Some("bogus"), 50, 0).await?;
    assert_eq!(unknown.total, 6);

    // Combined search + filter, and limit/offset pagination with a
    // stable total.
    let combined = list_users(&pool, ADMIN_ID, Some("example.test"), Some("admin"), 50, 0).await?;
    assert_eq!(combined.total, 1);
    assert_eq!(combined.data[0].id, "user-2");
    let first_two = list_users(&pool, ADMIN_ID, None, None, 2, 0).await?;
    assert_eq!(
        first_two
            .data
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        vec!["admin-suspended", "user-4"]
    );
    assert_eq!(first_two.total, 6);
    let last_two = list_users(&pool, ADMIN_ID, None, None, 2, 4).await?;
    assert_eq!(
        last_two
            .data
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        vec!["user-2", "admin-1"]
    );

    // Detail: TS columns plus counts, ISO-Z timestamps, no secrets.
    let detail = detail_user(&pool, ADMIN_ID, "user-1").await?;
    let detail_json = serde_json::to_value(&detail)?;
    assert_eq!(
        detail_json,
        json!({
            "id": "user-1",
            "name": "Alice",
            "email": "alice@example.test",
            "description": "first user",
            "accountType": "system",
            "isAdmin": 0,
            "suspendedAt": Value::Null,
            "suspendedReason": Value::Null,
            "deletionRequestedAt": Value::Null,
            "deletionScheduledFor": "2026-03-01T00:00:00.000Z",
            "createdAt": "2026-01-03T00:00:00.000Z",
            "updatedAt": "2026-01-03T00:00:00.000Z",
            "counts": {"members": 2, "notes": 1, "fronts": 3},
        })
    );
    assert!(!detail_json.to_string().contains("hash-value"));

    let suspended_detail = detail_user(&pool, ADMIN_ID, "user-3").await?;
    assert_eq!(
        suspended_detail.suspended_at.as_deref(),
        Some("2026-01-04T00:00:00.000Z")
    );
    assert_eq!(suspended_detail.suspended_reason.as_deref(), Some("spam"));
    assert_eq!(suspended_detail.counts.members, 0);

    // Missing account is the TS 404.
    assert!(matches!(
        detail_user(&pool, ADMIN_ID, "missing").await,
        Err(AdminUsersError::AccountNotFound)
    ));
    Ok(())
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn non_admin_is_refused_everywhere() -> Result<(), Box<dyn std::error::Error>> {
    let pool = setup_pool().await?;

    // user-1: ordinary account. user-2: is_admin = 1 in the database,
    // but the flag alone never grants admin (TS resolveAdmin).
    for actor in ["user-1", "user-2"] {
        assert!(matches!(
            resolve_admin(&pool, actor).await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            list_users(&pool, actor, None, None, 50, 0).await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            detail_user(&pool, actor, "user-3").await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            patch_user(&pool, actor, "user-3", Some(false), None).await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            delete_user(&pool, actor, "user-3").await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            issue_password_reset(&pool, actor, "user-3").await,
            Err(AdminUsersError::Forbidden)
        ));
    }

    // A suspended allowlisted account and a missing actor are refused
    // by the same gate, before any operation touches data.
    for actor in ["admin-suspended", "missing-actor"] {
        assert!(matches!(
            resolve_admin(&pool, actor).await,
            Err(AdminUsersError::Forbidden)
        ));
        assert!(matches!(
            list_users(&pool, actor, None, None, 50, 0).await,
            Err(AdminUsersError::Forbidden)
        ));
    }

    // Nothing was written while refusing: no suspension change, no
    // deletions, no tokens, no audit rows, and no self-heal on Bob
    // (his seeded flag was already 1 and stays untouched either way —
    // the point is user-1's flag is still 0).
    let carol_suspended: Option<String> =
        sqlx::query_scalar("SELECT to_char(suspended_at, 'YYYY') FROM systems WHERE id = 'user-3'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(carol_suspended.as_deref(), Some("2026"));
    let counts: (i64, i64, i64, i32) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM systems),
                (SELECT count(*) FROM admin_audit_log),
                (SELECT count(*) FROM password_reset_tokens),
                (SELECT is_admin FROM systems WHERE id = 'user-1')",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(counts, (6, 0, 0, 0));
    Ok(())
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn admin_patches_suspension_and_audits() -> Result<(), Box<dyn std::error::Error>> {
    let pool = setup_pool().await?;

    // MJ-1: live sessions for the target and a control account. Suspending
    // must delete the target's sessions; unsuspending must not resurrect
    // them, and the control account's session must survive throughout.
    sqlx::query(
        "INSERT INTO rust_sessions (token_digest, system_id, expires_at) VALUES
             ($1, 'user-1', now() + interval '30 days'),
             ($2, 'user-2', now() + interval '30 days')",
    )
    .bind(vec![1u8; 32])
    .bind(vec![2u8; 32])
    .execute(&pool)
    .await?;

    // Suspend with an explicit reason: the reason is JS-trimmed and the
    // outcome carries it, mirroring `{ id, suspended: true, reason }`.
    let outcome = patch_user(&pool, ADMIN_ID, "user-1", Some(true), Some("  abusive  ")).await?;
    assert_eq!(
        serde_json::to_value(&outcome)?,
        json!({"id": "user-1", "suspended": true, "reason": "abusive"})
    );
    let row: (bool, String) = sqlx::query_as(
        "SELECT suspended_at IS NOT NULL, suspended_reason FROM systems WHERE id = 'user-1'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (true, "abusive".to_owned()));

    // MJ-1: suspension revoked the target's sessions (only theirs).
    let session_rows: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM rust_sessions WHERE system_id = 'user-1'),
                (SELECT count(*) FROM rust_sessions WHERE system_id = 'user-2')",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(session_rows, (0, 1));

    // Blank or absent reasons fall back to the TS default string.
    let outcome = patch_user(&pool, ADMIN_ID, "user-1", Some(true), Some("   ")).await?;
    assert_eq!(
        outcome.reason.as_deref(),
        Some("Suspenso pelo administrador")
    );
    let outcome = patch_user(&pool, ADMIN_ID, "user-1", Some(true), None).await?;
    assert_eq!(
        outcome.reason.as_deref(),
        Some("Suspenso pelo administrador")
    );

    // Unsuspend clears both columns and the outcome has no reason key.
    let outcome = patch_user(&pool, ADMIN_ID, "user-1", Some(false), None).await?;
    assert_eq!(
        serde_json::to_value(&outcome)?,
        json!({"id": "user-1", "suspended": false})
    );
    let row: (bool, Option<String>) = sqlx::query_as(
        "SELECT suspended_at IS NOT NULL, suspended_reason FROM systems WHERE id = 'user-1'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (false, None));

    // MJ-1: unsuspend does not resurrect the deleted sessions.
    let target_sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rust_sessions WHERE system_id = 'user-1'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(target_sessions, 0);

    // Self-suspension is refused and leaves the admin untouched.
    assert!(matches!(
        patch_user(&pool, ADMIN_ID, ADMIN_ID, Some(true), None).await,
        Err(AdminUsersError::CannotSuspendOwnAccount)
    ));
    let admin_suspended: bool =
        sqlx::query_scalar("SELECT suspended_at IS NOT NULL FROM systems WHERE id = 'admin-1'")
            .fetch_one(&pool)
            .await?;
    assert!(!admin_suspended);

    // No boolean `suspended` means no supported fields — and the TS
    // account lookup still runs first, so a missing id is a 404 even
    // with nothing to update.
    let updated_before: String = sqlx::query_scalar(
        "SELECT to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') FROM systems WHERE id = 'user-1'",
    )
    .fetch_one(&pool)
    .await?;
    assert!(matches!(
        patch_user(&pool, ADMIN_ID, "user-1", None, Some("ignored")).await,
        Err(AdminUsersError::NoSupportedFields)
    ));
    let updated_after: String = sqlx::query_scalar(
        "SELECT to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') FROM systems WHERE id = 'user-1'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(updated_before, updated_after);
    assert!(matches!(
        patch_user(&pool, ADMIN_ID, "missing", None, None).await,
        Err(AdminUsersError::AccountNotFound)
    ));
    assert!(matches!(
        patch_user(&pool, ADMIN_ID, "missing", Some(true), None).await,
        Err(AdminUsersError::AccountNotFound)
    ));

    // Audit: exactly the four successful updates, actor = the admin.
    let audits: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT actor_system_id, actor_email, target_id, metadata
         FROM admin_audit_log WHERE action = 'user.update' ORDER BY created_at, id",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(audits.len(), 4);
    assert!(audits.iter().all(|(actor, email, target, _)| {
        actor == ADMIN_ID && email == OWNER && target == "user-1"
    }));
    let metadatas: Vec<Value> = audits
        .iter()
        .map(|(_, _, _, metadata)| serde_json::from_str(metadata).unwrap())
        .collect();
    let expected = vec![
        json!({"suspended": true, "reason": "abusive"}),
        json!({"suspended": true, "reason": "Suspenso pelo administrador"}),
        json!({"suspended": true, "reason": "Suspenso pelo administrador"}),
        json!({"suspended": false}),
    ];
    for want in &expected {
        assert!(metadatas.contains(want), "missing audit metadata {want}");
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn admin_deletes_account_with_guards_and_audit() -> Result<(), Box<dyn std::error::Error>> {
    let pool = setup_pool().await?;

    // The admin cannot delete their own account from the panel.
    assert!(matches!(
        delete_user(&pool, ADMIN_ID, ADMIN_ID).await,
        Err(AdminUsersError::CannotDeleteOwnAccount)
    ));

    // Dave's email trims/lowercases to the owner allowlist entry, so he
    // is protected even though his is_admin flag is 0.
    assert!(matches!(
        delete_user(&pool, ADMIN_ID, "user-4").await,
        Err(AdminUsersError::AllowlistedCannotDelete)
    ));
    let dave_exists: i64 = sqlx::query_scalar("SELECT count(*) FROM systems WHERE id = 'user-4'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(dave_exists, 1);

    assert!(matches!(
        delete_user(&pool, ADMIN_ID, "missing").await,
        Err(AdminUsersError::AccountNotFound)
    ));

    // A normal account is hard-deleted; a later detail is the TS 404.
    delete_user(&pool, ADMIN_ID, "user-1").await?;
    assert!(matches!(
        detail_user(&pool, ADMIN_ID, "user-1").await,
        Err(AdminUsersError::AccountNotFound)
    ));
    assert!(matches!(
        delete_user(&pool, ADMIN_ID, "user-1").await,
        Err(AdminUsersError::AccountNotFound)
    ));

    // The audit row records the deleted account's email and name.
    // metadata is stored as a JSON string in a text column, like TS.
    let audit: (String, String, String) = sqlx::query_as(
        "SELECT actor_email, target_id, metadata FROM admin_audit_log WHERE action = 'user.delete'",
    )
    .fetch_one(&pool)
    .await?;
    let parsed: Value = serde_json::from_str(&audit.2)?;
    assert_eq!(audit.0, OWNER);
    assert_eq!(audit.1, "user-1");
    assert_eq!(
        parsed,
        json!({"email": "alice@example.test", "name": "Alice"})
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn admin_reset_password_issues_a_hashed_one_time_token()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = setup_pool().await?;

    // Pre-existing tokens for Alice: one unused (invalidated by issuing
    // a new one) and one used (kept, as in TS).
    sqlx::raw_sql(
        "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, used_at, created_at) VALUES
            ('tok-old', 'user-1', 'old-unused-hash', now() + interval '10 minutes', NULL, now()),
            ('tok-used', 'user-1', 'used-hash', now() + interval '10 minutes', now(), now());",
    )
    .execute(&pool)
    .await?;

    let issued = issue_password_reset(&pool, ADMIN_ID, "user-1").await?;
    assert_eq!(issued.token.len(), 43);
    assert!(
        issued
            .token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    );
    assert_eq!(
        issued.reset_path,
        format!("/reset-password?token={}", issued.token)
    );
    assert!(issued.expires_at.ends_with('Z'));
    assert_eq!(
        serde_json::to_value(&issued)?,
        json!({
            "token": issued.token,
            "resetPath": issued.reset_path,
            "expiresAt": issued.expires_at,
        })
    );

    // Only the new token's SHA-256 hash is stored; the unused
    // predecessor was deleted, the used one remains, and the raw token
    // appears nowhere in the table.
    let live: Vec<String> =
        sqlx::query_scalar("SELECT token_hash FROM password_reset_tokens WHERE used_at IS NULL")
            .fetch_all(&pool)
            .await?;
    assert_eq!(live, vec![sha256_hex(&issued.token)]);
    let hashes: Vec<String> =
        sqlx::query_scalar("SELECT token_hash FROM password_reset_tokens ORDER BY id")
            .fetch_all(&pool)
            .await?;
    assert!(hashes.contains(&"used-hash".to_owned()));
    assert!(!hashes.iter().any(|hash| hash == &issued.token));

    // Expiry is exactly the TS 30 minutes, and the returned expiresAt
    // is the stored value formatted ISO-Z.
    let ttl_seconds: i64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (expires_at - created_at))::bigint FROM password_reset_tokens WHERE token_hash = $1",
    )
    .bind(sha256_hex(&issued.token))
    .fetch_one(&pool)
    .await?;
    assert_eq!(ttl_seconds, 1800);
    let stored_expiry: String = sqlx::query_scalar(
        "SELECT to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') FROM password_reset_tokens WHERE token_hash = $1",
    )
    .bind(sha256_hex(&issued.token))
    .fetch_one(&pool)
    .await?;
    assert_eq!(stored_expiry, issued.expires_at);

    // TS semantics: issuing the link does NOT change the password.
    // (The brief's "changes hash verifiable by bcrypt" premise does not
    // match app/api/admin/users/[id]/reset-password/route.ts, which
    // only issues a token for the self-service confirm flow; and
    // solara-store has no bcrypt dependency to verify one with. The
    // assertable DB effect is that the stored hash is byte-identical.)
    let password_hash: String =
        sqlx::query_scalar("SELECT password_hash FROM systems WHERE id = 'user-1'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(password_hash, "alice-hash-value");

    // Issuing again replaces the live token.
    let second = issue_password_reset(&pool, ADMIN_ID, "user-1").await?;
    assert_ne!(second.token, issued.token);
    let live_after: Vec<String> =
        sqlx::query_scalar("SELECT token_hash FROM password_reset_tokens WHERE used_at IS NULL")
            .fetch_all(&pool)
            .await?;
    assert_eq!(live_after, vec![sha256_hex(&second.token)]);

    // Missing target is the TS 404; a non-admin is refused.
    assert!(matches!(
        issue_password_reset(&pool, ADMIN_ID, "missing").await,
        Err(AdminUsersError::AccountNotFound)
    ));
    assert!(matches!(
        issue_password_reset(&pool, "user-2", "user-1").await,
        Err(AdminUsersError::Forbidden)
    ));

    // Audit rows for both issuances, never containing a raw token.
    let metadatas: Vec<String> = sqlx::query_scalar(
        "SELECT metadata FROM admin_audit_log WHERE action = 'user.reset_password'",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(metadatas.len(), 2);
    for metadata in &metadatas {
        let parsed: Value = serde_json::from_str(metadata)?;
        assert_eq!(parsed, json!({"email": "alice@example.test"}));
        assert!(!metadata.contains(&issued.token));
        assert!(!metadata.contains(&second.token));
    }
    Ok(())
}
