use solara_store::notification_stream::{
    StreamNotification, create_token, delete_expired_tokens, hash_token, list_since, utc_now_iso,
    validate_token, validate_token_for_system,
};
use sqlx::postgres::PgPoolOptions;

fn ids(rows: &[StreamNotification]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn sse_tokens_and_poll_are_system_scoped() -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE notification_sse_tokens (
            token_hash text PRIMARY KEY,
            system_id text NOT NULL,
            expires_at timestamptz NOT NULL,
            created_at timestamptz NOT NULL
        );
        CREATE TEMP TABLE notifications (
            id text PRIMARY KEY,
            recipient_system_id text NOT NULL,
            actor_system_id text,
            type text NOT NULL,
            title text NOT NULL,
            body text NOT NULL,
            data text,
            read_at timestamp,
            created_at timestamp NOT NULL
        );
        INSERT INTO notifications
            (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
        VALUES
            ('n1', 'owner', NULL, 'mention', 'First', 'Body 1', NULL, NULL, '2026-01-01 10:00:00'),
            ('n2', 'owner', NULL, 'mention', 'Second', 'Body 2', NULL, NULL, '2026-01-02 10:00:00'),
            ('n3', 'owner', NULL, 'mention', 'Third', 'Body 3', NULL, NULL, '2026-01-02 10:00:00'),
            ('n-foreign', 'other', NULL, 'mention', 'Foreign', 'Secret', NULL, NULL, '2026-01-03 10:00:00');
        "#,
    )
    .execute(&pool)
    .await?;

    // Token issuance: opaque 64-hex token, only its hash stored, scoped
    // to the minting system, reusable until expiry (the TS JWT is not
    // single-use and EventSource reconnects reuse it).
    let token = create_token(&pool, "owner").await?;
    assert_eq!(token.len(), 64);
    assert_ne!(token, hash_token(&token));
    let stored_hash: String = sqlx::query_scalar(
        "SELECT token_hash FROM notification_sse_tokens WHERE system_id = 'owner'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(stored_hash, hash_token(&token));

    assert_eq!(
        validate_token(&pool, &token).await?,
        Some("owner".to_owned())
    );
    // Reuse: a second validation still succeeds.
    assert_eq!(
        validate_token(&pool, &token).await?,
        Some("owner".to_owned())
    );
    assert!(validate_token_for_system(&pool, &token, "owner").await?);
    // A foreign system is refused even though the token itself is valid.
    assert!(!validate_token_for_system(&pool, &token, "other").await?);
    assert_eq!(validate_token(&pool, "not-a-token").await?, None);
    assert!(!validate_token_for_system(&pool, "not-a-token", "owner").await?);

    // Expiry: once expires_at passes, validation refuses the token and
    // the cleanup sweep removes the row (the 30-minute TTL mirrors the
    // TS '30m' JWT exp).
    sqlx::query("UPDATE notification_sse_tokens SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await?;
    assert_eq!(validate_token(&pool, &token).await?, None);
    assert!(!validate_token_for_system(&pool, &token, "owner").await?);
    assert_eq!(delete_expired_tokens(&pool).await?, 1);

    // A fresh token survives the sweep and still validates.
    let fresh = create_token(&pool, "owner").await?;
    assert_eq!(delete_expired_tokens(&pool).await?, 0);
    assert!(validate_token_for_system(&pool, &fresh, "owner").await?);

    // Stream poll: only the recipient's rows after the cursor, oldest
    // first (id breaks the n2/n3 timestamp tie), shaped like the TS
    // snapshot { id, type, title, body, createdAt }.
    let rows = list_since(&pool, "owner", "2026-01-01T09:00:00.000Z", 20).await?;
    assert_eq!(ids(&rows), vec!["n1", "n2", "n3"]);
    assert_eq!(
        serde_json::to_value(&rows[0])?,
        serde_json::json!({
            "id": "n1",
            "type": "mention",
            "title": "First",
            "body": "Body 1",
            "createdAt": "2026-01-01T10:00:00.000Z",
        })
    );
    let rows = list_since(&pool, "owner", "2026-01-01T10:00:00.000Z", 20).await?;
    assert_eq!(ids(&rows), vec!["n2", "n3"]);
    let rows = list_since(&pool, "owner", "2026-01-01T09:00:00.000Z", 2).await?;
    assert_eq!(ids(&rows), vec!["n1", "n2"]);
    let foreign = list_since(&pool, "other", "2026-01-01T09:00:00.000Z", 20).await?;
    assert_eq!(ids(&foreign), vec!["n-foreign"]);
    assert!(
        list_since(&pool, "owner", "2999-01-01T00:00:00.000Z", 20)
            .await?
            .is_empty()
    );

    // The connection cursor starts at the database clock.
    let now = utc_now_iso(&pool).await?;
    assert!(now.ends_with('Z'));
    assert!(now.contains('T'));
    assert_eq!(now.len(), 24);

    Ok(())
}
