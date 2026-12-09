use solara_store::push_tokens::{
    PushCryptoSecrets, decrypt_push_subscription, encrypt_push_subscription, find_active_token,
    hash_push_endpoint, insert_delivery, insert_test_notification, register_native_token,
    register_web_token, revoke_native_token, revoke_token_by_id, revoke_web_token,
};
use sqlx::postgres::PgPoolOptions;

const SECRET: &str = "a-strong-secret-for-tests";
const SUBSCRIPTION_JSON: &str =
    r#"{"endpoint":"https://push.example/abc","keys":{"p256dh":"x","auth":"y"}}"#;

// Vectors produced with Node's crypto using exactly the TS operations
// (HKDF-SHA256 derive, AES-256-GCM encrypt, fixed IV 00..0b, secret above):
// the Rust mirror must interoperate byte-for-byte with TS-written rows.
const TS_ENC_VECTOR: &str = "enc.AAECAwQFBgcICQoL.2YlWI0XuByQkSXMExBZnIQ.Ard2WC0VtfGV4JUX3XyTvSIeDzSZLavy89xkZyKq9B0ZBsO46ONCHlYVEg2O_QM6S6C9bgAwgN8n9HMa_0-VJWDfuNCGfZba";
const TS_LEGACY_V2_VECTOR: &str = "v2.AAECAwQFBgcICQoL.PaErAJesGjJgNqPuFdLqEA.9IC6-mpKcAtDIApy1LaBstC-QP6T0dqdj0yP0lcRGzvecTcNBuEjZ_RCkvLexGZeKAR0Soeb2s0oTwg5zbwC88kc_RXPxs48";
const TS_LEGACY_V1_VECTOR: &str = "v1.AAECAwQFBgcICQoL.VTXVFDXvUV409_5ru9i0_g.bzkdpwNdGaa_GDbnKyA489xtx-1eHdwUn-OBpEftK8w2Z49jMMH2_8kE51KhYNSzI31OEf8V6Fq6ji21S6jfgzOms2A4Xtpg";
const TS_PLAIN_VECTOR: &str = "plain.eyJlbmRwb2ludCI6Imh0dHBzOi8vcHVzaC5leGFtcGxlL2FiYyIsImtleXMiOnsicDI1NmRoIjoieCIsImF1dGgiOiJ5In19";

fn secrets() -> PushCryptoSecrets {
    PushCryptoSecrets::from_push_secret(SECRET)
}

#[test]
fn crypto_round_trips_with_a_configured_secret() {
    let stored = secrets()
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap();
    assert!(stored.starts_with("enc."));
    assert!(!stored.contains("push.example"));
    assert_eq!(
        secrets().decrypt_push_subscription(&stored).unwrap(),
        SUBSCRIPTION_JSON
    );
    // A fresh IV per message: the same plaintext never repeats a payload.
    let again = secrets()
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap();
    assert_ne!(stored, again);
}

#[test]
fn decrypts_ts_enc_vector_and_hashes_like_ts() {
    assert_eq!(
        secrets().decrypt_push_subscription(TS_ENC_VECTOR).unwrap(),
        SUBSCRIPTION_JSON
    );
    assert_eq!(
        hash_push_endpoint("https://push.example/abc"),
        "f7a263f8786e9f9540c48a757245e31290708979548c369f207cbcff9e23bb86"
    );
    assert_eq!(
        hash_push_endpoint("fcm:test-device-token-for-android"),
        "feb254d4afe94d849b7e0c286cf84678409212322a5a01c20ec547ccc426ff02"
    );
}

#[test]
fn decrypts_ts_legacy_v1_and_v2_vectors() {
    let legacy = PushCryptoSecrets {
        integrations_token_secret: Some(SECRET.to_owned()),
        ..PushCryptoSecrets::default()
    };
    assert_eq!(
        legacy
            .decrypt_push_subscription(TS_LEGACY_V2_VECTOR)
            .unwrap(),
        SUBSCRIPTION_JSON
    );
    assert_eq!(
        legacy
            .decrypt_push_subscription(TS_LEGACY_V1_VECTOR)
            .unwrap(),
        SUBSCRIPTION_JSON
    );
}

#[test]
fn plain_fallback_is_dev_only_and_still_decrypts_with_a_secret() {
    let no_secret = PushCryptoSecrets::default();
    let stored = no_secret
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap();
    assert_eq!(stored, TS_PLAIN_VECTOR);
    assert_eq!(
        no_secret.decrypt_push_subscription(&stored).unwrap(),
        SUBSCRIPTION_JSON
    );
    // Legacy plaintext rows keep working once a secret exists (TS test).
    assert_eq!(
        secrets().decrypt_push_subscription(&stored).unwrap(),
        SUBSCRIPTION_JSON
    );

    let production = PushCryptoSecrets {
        production: true,
        ..PushCryptoSecrets::default()
    };
    let error = production
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap_err();
    assert!(error.to_string().contains("no encryption secret"));
}

#[test]
fn secret_precedence_matches_ts_read_secret() {
    // PUSH_SUBSCRIPTION_SECRET wins over INTEGRATIONS_TOKEN_SECRET.
    let both = PushCryptoSecrets {
        push_subscription_secret: Some("push-secret".to_owned()),
        integrations_token_secret: Some("integration-secret".to_owned()),
        ..PushCryptoSecrets::default()
    };
    let stored = both.encrypt_push_subscription(SUBSCRIPTION_JSON).unwrap();
    let push_only = PushCryptoSecrets {
        push_subscription_secret: Some("push-secret".to_owned()),
        ..PushCryptoSecrets::default()
    };
    assert_eq!(
        push_only.decrypt_push_subscription(&stored).unwrap(),
        SUBSCRIPTION_JSON
    );
    let integrations_only = PushCryptoSecrets {
        integrations_token_secret: Some("integration-secret".to_owned()),
        ..PushCryptoSecrets::default()
    };
    assert!(
        integrations_only
            .decrypt_push_subscription(&stored)
            .is_err()
    );

    // NEXTAUTH_SECRET is the last push fallback, even in production.
    let auth_only = PushCryptoSecrets {
        nextauth_secret: Some("auth-secret".to_owned()),
        production: true,
        ..PushCryptoSecrets::default()
    };
    let stored = auth_only
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap();
    assert_eq!(
        auth_only.decrypt_push_subscription(&stored).unwrap(),
        SUBSCRIPTION_JSON
    );
}

#[test]
fn env_wrappers_do_not_panic_without_secrets() {
    // Presence depends on the ambient environment; the wrappers must agree
    // with an explicit from_env() read either way and never panic here.
    if let Ok(stored) = encrypt_push_subscription(SUBSCRIPTION_JSON) {
        assert_eq!(
            decrypt_push_subscription(&stored).unwrap(),
            SUBSCRIPTION_JSON
        );
    }
}

type RawTokenRow = (String, String, Option<String>, Option<String>);

async fn raw_token(
    pool: &sqlx::PgPool,
    system_id: &str,
    token_hash: &str,
) -> Result<RawTokenRow, Box<dyn std::error::Error>> {
    Ok(sqlx::query_as(
        "SELECT encrypted_token, platform, user_agent,
                to_char(revoked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
         FROM notification_push_tokens WHERE system_id = $1 AND token_hash = $2",
    )
    .bind(system_id)
    .bind(token_hash)
    .fetch_one(pool)
    .await?)
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn push_tokens_are_encrypted_idempotent_revocable_and_owner_scoped()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE notification_push_tokens (
            id text PRIMARY KEY,
            system_id text NOT NULL,
            token_hash text NOT NULL,
            encrypted_token text NOT NULL,
            platform text NOT NULL DEFAULT 'web',
            user_agent text,
            last_seen_at timestamp NOT NULL,
            revoked_at timestamp,
            created_at timestamp NOT NULL,
            updated_at timestamp NOT NULL
        );
        CREATE UNIQUE INDEX ux_notification_push_tokens_system_hash
            ON notification_push_tokens (system_id, token_hash);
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
        CREATE TEMP TABLE notification_deliveries (
            id text PRIMARY KEY,
            notification_id text NOT NULL,
            push_token_id text NOT NULL,
            status text NOT NULL,
            error_code text,
            attempts integer NOT NULL DEFAULT 1,
            sent_at timestamp,
            created_at timestamp NOT NULL,
            updated_at timestamp NOT NULL
        );
        "#,
    )
    .execute(&pool)
    .await?;

    let secrets = secrets();
    let endpoint = "https://push.example/abc";
    let endpoint_hash = hash_push_endpoint(endpoint);

    // Register: 201-shaped `created`, ISO last-seen, encrypted at rest.
    let saved = register_web_token(
        &pool,
        &secrets,
        "owner",
        endpoint,
        "x",
        "y",
        "web",
        Some("UA-1"),
    )
    .await?;
    assert!(saved.created);
    assert!(!saved.id.is_empty());
    assert!(saved.last_seen_at.ends_with('Z'));
    assert_eq!(saved.platform, "web");

    let raw = raw_token(&pool, "owner", &endpoint_hash).await?;
    assert!(raw.0.starts_with("enc."));
    assert!(!raw.0.contains("push.example"));
    assert_eq!(raw.1, "web");
    assert_eq!(raw.2.as_deref(), Some("UA-1"));
    assert_eq!(raw.3, None);
    assert_eq!(
        secrets.decrypt_push_subscription(&raw.0)?,
        SUBSCRIPTION_JSON
    );

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_push_tokens WHERE system_id = 'owner'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(count, 1);

    // Duplicate register is idempotent per TS: same id, 200-shaped, the
    // registration fields (platform/user agent) are refreshed in place.
    let dupe = register_web_token(
        &pool,
        &secrets,
        "owner",
        endpoint,
        "x",
        "y",
        "twa",
        Some("UA-2"),
    )
    .await?;
    assert!(!dupe.created);
    assert_eq!(dupe.id, saved.id);
    let raw = raw_token(&pool, "owner", &endpoint_hash).await?;
    assert_eq!(raw.1, "twa");
    assert_eq!(raw.2.as_deref(), Some("UA-2"));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_push_tokens WHERE system_id = 'owner'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(count, 1);

    // Native FCM registration: platform forced, hash over `fcm:<token>`,
    // stored payload is the provider/token JSON.
    let native = register_native_token(
        &pool,
        &secrets,
        "owner",
        "test-device-token-for-android",
        Some("UA-3"),
    )
    .await?;
    assert!(native.created);
    assert_eq!(native.platform, "android-fcm");
    let native_hash = hash_push_endpoint("fcm:test-device-token-for-android");
    assert_eq!(
        native_hash,
        "feb254d4afe94d849b7e0c286cf84678409212322a5a01c20ec547ccc426ff02"
    );
    let raw_native = raw_token(&pool, "owner", &native_hash).await?;
    assert_eq!(raw_native.1, "android-fcm");
    assert!(!raw_native.0.contains("test-device-token"));
    assert_eq!(
        secrets.decrypt_push_subscription(&raw_native.0)?,
        r#"{"provider":"fcm","token":"test-device-token-for-android"}"#
    );

    // Foreign isolation: the same endpoint under another system is its own
    // row, and owner-scoped lookups/revokes never cross systems.
    let foreign =
        register_web_token(&pool, &secrets, "other", endpoint, "x", "y", "web", None).await?;
    assert!(foreign.created);
    assert_ne!(foreign.id, saved.id);
    assert_eq!(
        find_active_token(&pool, "owner", &foreign.id).await?.len(),
        0
    );
    assert_eq!(find_active_token(&pool, "other", &saved.id).await?.len(), 0);
    assert_eq!(
        find_active_token(&pool, "other", &foreign.id).await?.len(),
        1
    );

    // Revoke (web): owner row revoked, foreign row untouched.
    assert_eq!(revoke_web_token(&pool, "owner", endpoint).await?, 1);
    let raw = raw_token(&pool, "owner", &endpoint_hash).await?;
    assert!(raw.3.is_some_and(|revoked| revoked.ends_with('Z')));
    let raw_foreign = raw_token(&pool, "other", &endpoint_hash).await?;
    assert_eq!(raw_foreign.3, None);
    assert!(
        find_active_token(&pool, "owner", &saved.id)
            .await?
            .is_empty()
    );

    // Re-registering a revoked token revives it in place (TS upsert clears
    // revoked_at), keeping the original id.
    let revived = register_web_token(
        &pool,
        &secrets,
        "owner",
        endpoint,
        "x",
        "y",
        "web",
        Some("UA-4"),
    )
    .await?;
    assert!(!revived.created);
    assert_eq!(revived.id, saved.id);
    let raw = raw_token(&pool, "owner", &endpoint_hash).await?;
    assert_eq!(raw.3, None);
    assert_eq!(find_active_token(&pool, "owner", &saved.id).await?.len(), 1);

    // Revoke (native) and revoke-by-id (test-send cleanup).
    assert_eq!(
        revoke_native_token(&pool, "owner", "test-device-token-for-android").await?,
        1
    );
    assert!(
        find_active_token(&pool, "owner", &native.id)
            .await?
            .is_empty()
    );
    assert_eq!(revoke_token_by_id(&pool, &foreign.id).await?, 1);
    assert!(
        find_active_token(&pool, "other", &foreign.id)
            .await?
            .is_empty()
    );

    // Test-send logging rows: self-test notification + a failed delivery.
    let notification_id = insert_test_notification(&pool, "owner").await?;
    assert!(notification_id.starts_with("selftest-"));
    let (recipient, actor, kind, title, body, data, read_at): (
        String,
        Option<String>,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT recipient_system_id, actor_system_id, type, title, body, data,
                to_char(read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
         FROM notifications WHERE id = $1",
    )
    .bind(&notification_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(recipient, "owner");
    assert_eq!(actor, None);
    assert_eq!(kind, "system_test");
    assert_eq!(title, "Solara");
    assert_eq!(body, "Tudo certo! Suas notificações estão ativas. 🌟");
    assert_eq!(data, None);
    assert!(read_at.is_some_and(|value| value.ends_with('Z')));

    insert_delivery(
        &pool,
        &notification_id,
        &saved.id,
        false,
        Some("web_push_not_implemented"),
    )
    .await?;
    let (status, error_code, attempts, sent_at): (String, Option<String>, i32, Option<String>) =
        sqlx::query_as(
            "SELECT status, error_code, attempts,
                    to_char(sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
             FROM notification_deliveries WHERE notification_id = $1 AND push_token_id = $2",
        )
        .bind(&notification_id)
        .bind(&saved.id)
        .fetch_one(&pool)
        .await?;
    assert_eq!(status, "failed");
    assert_eq!(error_code.as_deref(), Some("web_push_not_implemented"));
    assert_eq!(attempts, 1);
    assert_eq!(sent_at, None);

    Ok(())
}
