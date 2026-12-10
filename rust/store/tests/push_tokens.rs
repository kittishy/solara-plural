use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use solara_store::push_tokens::{
    FcmConfig, FcmServiceAccount, PushCryptoError, PushCryptoSecrets, PushDeliveryError,
    PushTokenError, VapidConfig, build_fcm_message_request, build_fcm_oauth_jwt,
    build_fcm_oauth_token_request, build_vapid_jwt, build_web_push_request, classify_fcm_response,
    classify_web_push_status, decrypt_push_subscription, encrypt_push_subscription,
    encrypt_web_push_payload, fcm_service_account_from_values, find_active_token,
    hash_push_endpoint, insert_delivery, insert_test_notification, is_allowed_web_push_endpoint,
    is_transient_web_push_error, parse_web_subscription_json, register_native_token,
    register_web_token, revoke_native_token, revoke_token_by_id, revoke_web_token,
    vapid_config_from_values, web_push_payload_json,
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
fn encrypt_without_any_secret_always_fails_closed() {
    // MJ-3: no secret candidates -> error in EVERY environment. The old
    // dev-only `plain.…` write fallback (and its production-only throw)
    // is gone; registration surfaces this as the generic 500 path.
    for candidate in [
        PushCryptoSecrets::default(),
        PushCryptoSecrets {
            production: true,
            ..PushCryptoSecrets::default()
        },
        PushCryptoSecrets {
            push_subscription_secret: Some(String::new()),
            integrations_token_secret: Some(String::new()),
            nextauth_secret: Some(String::new()),
            ..PushCryptoSecrets::default()
        },
    ] {
        let error = candidate
            .encrypt_push_subscription(SUBSCRIPTION_JSON)
            .unwrap_err();
        assert!(
            matches!(error, PushCryptoError::NoSecret),
            "expected NoSecret, got {error:?}"
        );
        assert!(error.to_string().contains("no encryption secret"));
    }
}

#[test]
fn legacy_plain_rows_still_decrypt_read_only() {
    // MJ-3 removes WRITING `plain.…` rows, but rows the TS/dev fallback
    // already wrote must keep decrypting — with and without a secret now
    // configured (the pre-existing read compatibility).
    let no_secret = PushCryptoSecrets::default();
    assert_eq!(
        no_secret
            .decrypt_push_subscription(TS_PLAIN_VECTOR)
            .unwrap(),
        SUBSCRIPTION_JSON
    );
    assert_eq!(
        secrets()
            .decrypt_push_subscription(TS_PLAIN_VECTOR)
            .unwrap(),
        SUBSCRIPTION_JSON
    );
    // And with a secret configured, new writes are never plaintext.
    let stored = secrets()
        .encrypt_push_subscription(SUBSCRIPTION_JSON)
        .unwrap();
    assert!(stored.starts_with("enc."), "{stored}");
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
        Some("web_push_410"),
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
    assert_eq!(error_code.as_deref(), Some("web_push_410"));
    assert_eq!(attempts, 1);
    assert_eq!(sent_at, None);

    // MJ-3: registration without any secret fails closed (Crypto error,
    // surfaced to clients as the generic 500) and writes nothing — for
    // both web and native tokens, in production or not.
    for no_secret in [
        PushCryptoSecrets::default(),
        PushCryptoSecrets {
            production: true,
            ..PushCryptoSecrets::default()
        },
    ] {
        let error = register_web_token(
            &pool,
            &no_secret,
            "owner",
            "https://fcm.googleapis.com/fcm/send/never-stored",
            "x",
            "y",
            "web",
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error, PushTokenError::Crypto(PushCryptoError::NoSecret)),
            "expected Crypto(NoSecret), got {error:?}"
        );
        let error = register_native_token(
            &pool,
            &no_secret,
            "owner",
            "never-stored-native-token-123",
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error, PushTokenError::Crypto(PushCryptoError::NoSecret)),
            "expected Crypto(NoSecret), got {error:?}"
        );
    }
    assert!(
        raw_token(
            &pool,
            "owner",
            &hash_push_endpoint("https://fcm.googleapis.com/fcm/send/never-stored"),
        )
        .await
        .is_err()
    );

    Ok(())
}

// ---------------------------------------------------------------------------
// Real delivery (Web Push VAPID/http-ece + FCM RS256), mirroring
// `lib/notifications/web-push.ts` (web-push npm) and
// `lib/notifications/fcm.ts` (firebase-admin). No network in any test: the
// builders are pure, and responses are classified from synthetic fixtures.
//
// Fixed P-256 subscription + sender/salt below; the expected ciphertext was
// produced with Node `http_ece` 1.2.0 `encrypt(..., {version:'aes128gcm'})`
// with exactly these parameters (receiver private 01..=32, sender private
// 33..=64, auth 64..=79, salt 80..=95):
// ---------------------------------------------------------------------------

const RECEIVER_PRIV: [u8; 32] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32,
];
const RECEIVER_PUB_B64: &str =
    "BFFcPW6545a5BNP-yn9U_c0MwemXvzddylFa0KbDtANfRTa-OlDzGPv5pUdZAqIhUCvvDVfgjFOyzApW8X2fk1Q";
const AUTH_B64: &str = "QEFCQ0RFRkdISUpLTE1OTw";
const AUTH_BYTES: [u8; 16] = [
    64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
];
const SENDER_PRIV: [u8; 32] = [
    33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56,
    57, 58, 59, 60, 61, 62, 63, 64,
];
const SALT_BYTES: [u8; 16] = [
    80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95,
];
const WEB_PUSH_PAYLOAD: &str =
    r#"{"title":"Solara","body":"hello","notificationId":"selftest-x","url":"/notifications"}"#;
const NODE_ECE_VECTOR_B64: &str = "UFFSU1RVVldYWVpbXF1eXwAAEABBBB8UAUa_sbJR-E9N2-DUzc_Xev2YSpUg41eUAh-DErue7JlaCLH6dwTfPcwLUKlmUmP7dxH5X5-KRJxQluR8iSugDhKS6RjQ2EPsJm24YmpB9tpPIHnVLS9VnMJ4RnCY7MaR9v_qAD63aeA1OlEN1oYughAa2XbJgYPhVxTAmRI7thz4_sdeKtoDhIfwlIySXBnrek2mqDzlWtfvaanD2mZPEtlJQkIy";

/// Manual HMAC-SHA256 (test-local, independent of the production HKDF path).
fn manual_hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    use sha2::Digest;
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let hashed: [u8; 32] = sha2::Sha256::digest(key).into();
        block[..32].copy_from_slice(&hashed);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = sha2::Sha256::new();
    inner.update(block.iter().map(|b| b ^ 0x36).collect::<Vec<u8>>());
    for part in parts {
        inner.update(part);
    }
    let inner_hash: [u8; 32] = inner.finalize().into();
    let mut outer = sha2::Sha256::new();
    outer.update(block.iter().map(|b| b ^ 0x5c).collect::<Vec<u8>>());
    outer.update(inner_hash);
    outer.finalize().into()
}

fn manual_hkdf(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let prk = manual_hmac_sha256(salt, &[ikm]);
    let mut out: Vec<u8> = Vec::new();
    let mut previous: Vec<u8> = Vec::new();
    let mut counter = 1u8;
    while out.len() < len {
        previous = manual_hmac_sha256(&prk, &[&previous, info, &[counter]]).to_vec();
        out.extend_from_slice(&previous);
        counter += 1;
    }
    out.truncate(len);
    out
}

/// Independent http-ece `aes128gcm` decrypt (RFC 8188/8291 + the Node
/// `http_ece` webpushSecret derivation), written from the spec here in the
/// test rather than calling any production decrypt helper.
fn manual_decrypt_aes128gcm(ciphertext: &[u8]) -> Vec<u8> {
    use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
    let receiver_pub = URL_SAFE_NO_PAD.decode(RECEIVER_PUB_B64).unwrap();
    let salt = &ciphertext[0..16];
    let record_size = u32::from_be_bytes(ciphertext[16..20].try_into().unwrap()) as usize;
    let key_id_len = ciphertext[20] as usize;
    let sender_pub = &ciphertext[21..21 + key_id_len];
    let receiver_secret = p256::SecretKey::from_slice(&RECEIVER_PRIV).unwrap();
    let sender_public = p256::PublicKey::from_sec1_bytes(sender_pub).unwrap();
    let shared = p256::ecdh::diffie_hellman(
        &receiver_secret.to_nonzero_scalar(),
        sender_public.as_affine(),
    );
    let mut info = Vec::from(&b"WebPush: info\0"[..]);
    info.extend_from_slice(&receiver_pub);
    info.extend_from_slice(sender_pub);
    let secret = manual_hkdf(&AUTH_BYTES, shared.raw_secret_bytes(), &info, 32);
    let prk = manual_hmac_sha256(salt, &[&secret]);
    let key: [u8; 16] = manual_hkdf_expand_manual(&prk, b"Content-Encoding: aes128gcm\0", 16)
        .try_into()
        .unwrap();
    let nonce_base: [u8; 12] = manual_hkdf_expand_manual(&prk, b"Content-Encoding: nonce\0", 12)
        .try_into()
        .unwrap();
    let cipher = Aes128Gcm::new_from_slice(&key).unwrap();
    let mut body = &ciphertext[21 + key_id_len..];
    let mut plaintext = Vec::new();
    let mut counter = 0u64;
    while !body.is_empty() {
        let take = record_size.min(body.len());
        let record = &body[..take];
        let last = take == body.len();
        let mut nonce = nonce_base;
        let tail = u64::from_be_bytes([
            0, 0, nonce[6], nonce[7], nonce[8], nonce[9], nonce[10], nonce[11],
        ]) ^ counter;
        nonce[6..12].copy_from_slice(&tail.to_be_bytes()[2..]);
        let mut decoded = cipher
            .decrypt(Nonce::from_slice(&nonce), record)
            .expect("aes128gcm record must authenticate");
        // Unpad: trailing delimiter 1 (more records) or 2 (last).
        while decoded.last() == Some(&0) {
            decoded.pop();
        }
        let delimiter = decoded.pop().expect("delimiter byte");
        assert_eq!(delimiter, if last { 2 } else { 1 });
        plaintext.extend_from_slice(&decoded);
        body = &body[take..];
        counter += 1;
    }
    plaintext
}

fn manual_hkdf_expand_manual(prk: &[u8; 32], info: &[u8], len: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut previous: Vec<u8> = Vec::new();
    let mut counter = 1u8;
    while out.len() < len {
        previous = manual_hmac_sha256(prk, &[&previous, info, &[counter]]).to_vec();
        out.extend_from_slice(&previous);
        counter += 1;
    }
    out.truncate(len);
    out
}

#[test]
fn web_push_encryption_matches_node_http_ece_vector() {
    let encrypted = encrypt_web_push_payload(
        RECEIVER_PUB_B64,
        AUTH_B64,
        WEB_PUSH_PAYLOAD.as_bytes(),
        &SENDER_PRIV,
        &SALT_BYTES,
    )
    .unwrap();
    let expected = URL_SAFE_NO_PAD.decode(NODE_ECE_VECTOR_B64).unwrap();
    assert_eq!(encrypted, expected);
    // The independent manual decrypt recovers the payload from both.
    assert_eq!(
        manual_decrypt_aes128gcm(&expected),
        WEB_PUSH_PAYLOAD.as_bytes()
    );
    assert_eq!(
        manual_decrypt_aes128gcm(&encrypted),
        WEB_PUSH_PAYLOAD.as_bytes()
    );
}

#[test]
fn web_push_encryption_chunks_large_payloads_and_manual_decrypt_round_trips() {
    let payload = vec![b'A'; 5000];
    let encrypted = encrypt_web_push_payload(
        RECEIVER_PUB_B64,
        AUTH_B64,
        &payload,
        &SENDER_PRIV,
        &SALT_BYTES,
    )
    .unwrap();
    // Header (16 salt + 4 rs + 1 len + 65 sender pub) + 2 records.
    assert_eq!(encrypted.len(), 21 + 65 + 5000 + 2 * 17);
    assert_eq!(manual_decrypt_aes128gcm(&encrypted), payload);
    // Invalid subscription keys fail closed, never plaintext.
    assert!(encrypt_web_push_payload("AAAA", AUTH_B64, b"x", &SENDER_PRIV, &SALT_BYTES).is_err());
    assert!(
        encrypt_web_push_payload(RECEIVER_PUB_B64, "AAAA", b"x", &SENDER_PRIV, &SALT_BYTES)
            .is_err()
    );
}

const VAPID_PRIV_B64: &str = "YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXp7fH1-f4A";
const VAPID_PUB_B64: &str =
    "BL1XFLnCBABBHx5R2_9jZH8F0dcLVfwgDGytEML0YU3B5QSFYvcx9UVzwEIk2XOpFqWfUmqCaAdvwc-pKl8UPxk";

#[test]
fn vapid_jwt_signature_verifies_and_claims_match_web_push_lib() {
    use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
    let config = VapidConfig {
        public_key: VAPID_PUB_B64.to_owned(),
        private_key: VAPID_PRIV_B64.to_owned(),
        subject: "mailto:test@example.com".to_owned(),
    };
    let now = 1_700_000_000u64;
    let jwt = build_vapid_jwt(&config, "https://push.example", now).unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    assert_eq!(header, serde_json::json!({"typ":"JWT","alg":"ES256"}));
    let claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], "https://push.example");
    assert_eq!(claims["exp"], now + 12 * 60 * 60);
    assert_eq!(claims["sub"], "mailto:test@example.com");

    let public_bytes = URL_SAFE_NO_PAD.decode(VAPID_PUB_B64).unwrap();
    let verifying = VerifyingKey::from_sec1_bytes(&public_bytes).unwrap();
    let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).unwrap();
    verifying
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .expect("ES256 signature must verify against the VAPID public key");
}

#[test]
fn web_push_request_headers_and_body_match_ts() {
    let config = VapidConfig {
        public_key: VAPID_PUB_B64.to_owned(),
        private_key: VAPID_PRIV_B64.to_owned(),
        subject: "mailto:test@example.com".to_owned(),
    };
    let subscription = solara_store::push_tokens::WebPushSubscriptionKeys {
        // MJ-2: the builder only accepts allowlisted push-service hosts;
        // the placeholder `push.example` endpoint used before is blocked.
        endpoint: "https://fcm.googleapis.com/fcm/send/abc?x=1".to_owned(),
        p256dh: RECEIVER_PUB_B64.to_owned(),
        auth: AUTH_B64.to_owned(),
    };
    let payload = web_push_payload_json("Solara", "hello", "selftest-x", "/notifications");
    assert_eq!(payload, WEB_PUSH_PAYLOAD);
    let request =
        build_web_push_request(&config, &subscription, payload.as_bytes(), 1_700_000_000).unwrap();
    assert_eq!(request.url, "https://fcm.googleapis.com/fcm/send/abc?x=1");
    assert_eq!(request.header("TTL"), Some("86400"));
    assert_eq!(request.header("Urgency"), Some("high"));
    assert_eq!(request.header("Content-Encoding"), Some("aes128gcm"));
    assert_eq!(
        request.header("Content-Type"),
        Some("application/octet-stream")
    );
    let authorization = request.header("Authorization").unwrap();
    assert!(authorization.starts_with("vapid t="), "{authorization}");
    assert!(authorization.ends_with(&format!(", k={VAPID_PUB_B64}")));
    assert_eq!(
        manual_decrypt_aes128gcm(&request.body),
        WEB_PUSH_PAYLOAD.as_bytes()
    );
}

#[test]
fn web_push_endpoint_allowlist_accepts_only_known_push_hosts_over_https() {
    // MJ-2 allow table: the three exact browser push hosts plus the
    // Windows `*.notify.windows.com` suffix.
    for allowed in [
        "https://fcm.googleapis.com/fcm/send/abc123",
        "https://updates.push.services.mozilla.com/wpush/v2/xyz",
        "https://web.push.apple.com/QWERTY123",
        "https://wn.notify.windows.com/w/?token=abc",
        "https://dm.notify.windows.com/w/?token=abc",
        "https://a.b.notify.windows.com/w/?token=abc",
        "https://fcm.googleapis.com:443/fcm/send/abc",
        "https://fcm.googleapis.com:8443/fcm/send/abc",
        "HTTPS://FCM.GOOGLEAPIS.COM/fcm/send/abc",
        "https://fcm.googleapis.com",
    ] {
        assert!(is_allowed_web_push_endpoint(allowed), "allow: {allowed}");
    }

    // Deny table: lookalikes, wrong scheme, userinfo tricks, IP literals,
    // unknown hosts, and malformed authorities all fail closed.
    for blocked in [
        // Lookalike / sibling hosts.
        "https://fcm.googleapis.com.evil.example/fcm/send/x",
        "https://evilfcm.googleapis.com/fcm/send/x",
        "https://sub.fcm.googleapis.com/fcm/send/x",
        "https://updates.push.services.mozilla.com.evil.example/x",
        "https://web.push.apple.com.evil.example/x",
        "https://wn.notify.windows.com.evil.example/x",
        "https://notify.windows.com/w/?token=abc",
        "https://fcm.googleapis.com./fcm/send/x",
        "https://push.example/abc",
        // Wrong or missing scheme.
        "http://fcm.googleapis.com/fcm/send/x",
        "ftp://fcm.googleapis.com/fcm/send/x",
        "//fcm.googleapis.com/fcm/send/x",
        "fcm.googleapis.com/fcm/send/x",
        "https:fcm.googleapis.com/fcm/send/x",
        // Userinfo tricks (any `@` in the authority is rejected).
        "https://fcm.googleapis.com@evil.example/x",
        "https://evil.example@fcm.googleapis.com/x",
        "https://user:pass@fcm.googleapis.com/x",
        // IP literals: loopback, metadata link-local, private, IPv6.
        "https://127.0.0.1/fcm/send/x",
        "https://169.254.169.254/latest/meta-data/",
        "https://10.0.0.5/x",
        "https://192.168.1.1/x",
        "https://[::1]/x",
        "https://[2606:4700:4700::1111]/x",
        // Malformed authorities / encodings.
        "https:///fcm/send/x",
        "https://fcm.googleapis.com:0/x",
        "https://fcm.googleapis.com:99999/x",
        "https://fcm.googleapis.com:abc/x",
        "https://fcm.googleapis.com:443:443/x",
        "https://fcm%2egoogleapis.com/x",
        "https://fcm.googleapis.com\\@evil.example/x",
        " https://fcm.googleapis.com/fcm/send/x",
        "https://fcm.googleapis.com/fcm/send/x y",
        "",
        "not a url",
    ] {
        assert!(!is_allowed_web_push_endpoint(blocked), "block: {blocked}");
    }
}

#[test]
fn web_push_builder_blocks_non_allowlisted_endpoints_before_building() {
    // MJ-2: the builder refuses to even build a request for a blocked
    // endpoint; the server maps this variant to the per-device
    // `web_push_endpoint_blocked` code (no network call happens).
    let config = VapidConfig {
        public_key: VAPID_PUB_B64.to_owned(),
        private_key: VAPID_PRIV_B64.to_owned(),
        subject: "mailto:test@example.com".to_owned(),
    };
    for endpoint in [
        "https://push.example/abc",
        "http://fcm.googleapis.com/fcm/send/x",
        "https://fcm.googleapis.com.evil.example/fcm/send/x",
        "https://169.254.169.254/latest/meta-data/",
    ] {
        let subscription = solara_store::push_tokens::WebPushSubscriptionKeys {
            endpoint: endpoint.to_owned(),
            p256dh: RECEIVER_PUB_B64.to_owned(),
            auth: AUTH_B64.to_owned(),
        };
        let error =
            build_web_push_request(&config, &subscription, b"{}", 1_700_000_000).unwrap_err();
        assert!(
            matches!(error, PushDeliveryError::EndpointBlocked),
            "endpoint {endpoint}: expected EndpointBlocked, got {error:?}"
        );
    }
    assert!(!solara_store::push_tokens::is_transient_web_push_error(
        solara_store::push_tokens::WEB_PUSH_ENDPOINT_BLOCKED
    ));
}

#[test]
fn vapid_config_resolution_trims_and_requires_all_parts() {
    assert!(vapid_config_from_values(None, Some("k"), Some("s")).is_none());
    assert!(vapid_config_from_values(Some("   "), Some("k"), Some("s")).is_none());
    let config =
        vapid_config_from_values(Some("  pub\n"), Some("\tpriv "), Some(" mailto:a@b.c ")).unwrap();
    assert_eq!(config.public_key, "pub");
    assert_eq!(config.private_key, "priv");
    assert_eq!(config.subject, "mailto:a@b.c");
}

// Synthetic RSA service-account key generated for these tests only (Node
// generateKeyPairSync); it must never be reused outside tests.
const TEST_RSA_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCjsq+NlYKJkOFY
C9bzISvX8sGML/oA7yimsvFk9DOcoPDqBYKkmfyoVLTm3Cxwb49Lt7Fo786Js90I
5cJn5vrXyiJO/AN4g8CnrLGcMQSwkDEMAd8Ihb7rxrBYnMchscodJdHd6kbmqYFf
cOKP5pMgnMy0WH2ZqponyOAJiV+3jYwfVOhVn178iv9/H7D15hVMgNfp1flPYnC2
kYHmc1NHSVH6AYT5Ay9SP/beXnSCfCzc6rZiIxVbVYsHbSmLMy5RjxWGJuQMexRC
fiKD5orMq5Q9ZZqoFkh7GMpFqpGuFAClROi46NbxTBt2fg5x0nPOFwbXsQE6l/G+
9hGguvYzAgMBAAECggEAUQdJzpOLIf0NDkAODhsFUMdg9rtozL2VKa65vncCdS1V
EwHXQRLX9Zq4UO37MUyHabtrnb3WRmM5rgXMzRGQaPAtO1uTfDv7SQQ6hk3dPGij
XoYumFFbx+l5sOMpzovqt7LYxzgIEHUnDM8b1o8TlLkIutxyj3XbCIZuH0pYjso+
spSj8CD+pTFFgAShL5QqNkeLUcZDTh9XZMKqw4GjpTKfa0rHRdwzXyIGTwBjGSAH
xcolJMpP26xQ3MVy6dcXWJeyDRdIfYRxwNSVWQ6FenFK9ToSrTRiXcAkO+erDhh8
70Q7w7IT58L9BvwKXSJMWIPwZadgb/1OH/cJg7ObwQKBgQDcaq0K7/85ti4wuxRR
Kab0l78mNBs5v5QAEjSsJsMb4OECw+NDcLIBzeyRyTOgN3vFwTjIxe6t24OGQIJy
mYA1a+OzrhrRfVS1xMqu/5dAboC6Lord63lVer2fqx++XVHuhCCg2Qj7MbZ8FUlN
m8w+DJczcvx7fhBzEKwfaQhSbwKBgQC+H/Qj0Ig6cDg7qICJnwB8m10cxW/VbxVL
LCSmutsGzDCXMsE+DiEf6s83fkrSEkjO2eV72tX8QQjICReqw+mimSk/FWafbojs
fwo1eg1EHDRHagpW6SDl+rezwefj36ksRJzWvh2q7tDdnLsmiEWlWdWdZytJ5HJM
IjizEGOqfQKBgQCAAUO1UmN6dJ6mlj7aU8It0eKkoSYeh2/ACtKkF26/xf1mybQ1
+kCmY5y7nYlpxk8PLYN4tdpDBXSAhv4654JZg+qc8sOIXazQUxUSRETmmkYP2e+z
qYixZ7KwA4VP3Io0Zm88ek6I8vnzXblQZOZcMpusuV5/qVqMOGZ9Z1X56QKBgGSa
1f6JnzyFG0x+Sp4INCK7t5a85wOixzrC/hX39GRxchjf85+ZrG+OOd5chs0Ifdxv
Mt7KGsdjxnjLTum+x4eR0mCeO3KL9Apo4wcPMavj3MoZU6VPsWfgtop5RfKv7H4P
RIrhiSNlQcKy59lo7KmlksK60A5GwzCEP0qJlqOlAoGAM5erW3gSinZiA/dqkijV
4ccyeK9XzmSJJBY8cCbHFtaOHy1NxMmzG/lFmMzhQZtLRQ1rFIKiqPcX/Gjg23bC
Lgtbu+QHzNs8WyvSPVO0QXxBWzgJDMDrxB2RKmRHS8T+kgCWEh06FkhVqn7GYTuT
7b39Upw1Ir/hiqwzi+B+hg8=
-----END PRIVATE KEY-----"#;

fn test_service_account() -> FcmServiceAccount {
    FcmServiceAccount {
        project_id: "solara-test".to_owned(),
        client_email: "svc@solara-test.iam.gserviceaccount.com".to_owned(),
        private_key_pem: TEST_RSA_PEM.to_owned(),
    }
}

#[test]
fn fcm_oauth_jwt_signature_verifies_rs256() {
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::signature::Verifier;
    let now = 1_700_000_000u64;
    let jwt = build_fcm_oauth_jwt(&test_service_account(), now).unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    assert_eq!(header, serde_json::json!({"alg":"RS256","typ":"JWT"}));
    let claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["iss"], "svc@solara-test.iam.gserviceaccount.com");
    assert_eq!(claims["sub"], "svc@solara-test.iam.gserviceaccount.com");
    assert_eq!(claims["aud"], "https://oauth2.googleapis.com/token");
    assert_eq!(
        claims["scope"],
        "https://www.googleapis.com/auth/firebase.messaging"
    );
    assert_eq!(claims["iat"], now);
    assert_eq!(claims["exp"], now + 3600);

    let private = rsa::RsaPrivateKey::from_pkcs8_pem(TEST_RSA_PEM).unwrap();
    let verifying =
        rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new(rsa::RsaPublicKey::from(&private));
    let signature =
        rsa::pkcs1v15::Signature::try_from(URL_SAFE_NO_PAD.decode(parts[2]).unwrap().as_slice())
            .unwrap();
    verifying
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .expect("RS256 signature must verify");
}

#[test]
fn fcm_oauth_token_request_and_message_request_shapes_match_ts() {
    let account = test_service_account();
    let jwt = build_fcm_oauth_jwt(&account, 1_700_000_000).unwrap();
    let token_request = build_fcm_oauth_token_request(&jwt);
    assert_eq!(token_request.url, "https://oauth2.googleapis.com/token");
    assert_eq!(
        token_request.header("Content-Type"),
        Some("application/x-www-form-urlencoded")
    );
    let body = String::from_utf8(token_request.body).unwrap();
    assert!(body.starts_with(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion="
    ));
    assert!(body.ends_with(&jwt));

    let request = build_fcm_message_request(
        &account,
        "device-token",
        "Solara",
        "hello",
        "selftest-x",
        "/notifications",
    );
    assert_eq!(
        request.url,
        "https://fcm.googleapis.com/v1/projects/solara-test/messages:send"
    );
    let parsed: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({
            "message": {
                "token": "device-token",
                "notification": {"title": "Solara", "body": "hello"},
                "data": {"notificationId": "selftest-x", "url": "/notifications"},
                "android": {"priority": "high", "notification": {"tag": "selftest-x"}}
            }
        })
    );
}

#[test]
fn fcm_service_account_resolution_mirrors_ts_env_handling() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    // Nothing configured.
    assert_eq!(
        fcm_service_account_from_values(None, None, None, None),
        FcmConfig::Missing
    );
    // Split env vars, with literal \n in the private key normalized.
    let split = fcm_service_account_from_values(
        Some("   "),
        Some(" proj "),
        Some(" svc@example "),
        Some("-----BEGIN PRIVATE KEY-----\\nABC\\n-----END PRIVATE KEY-----"),
    );
    match split {
        FcmConfig::Ready(account) => {
            assert_eq!(account.project_id, "proj");
            assert_eq!(account.client_email, "svc@example");
            assert_eq!(
                account.private_key_pem,
                "-----BEGIN PRIVATE KEY-----\nABC\n-----END PRIVATE KEY-----"
            );
        }
        other => panic!("expected Ready, got {other:?}"),
    }
    // Base64-encoded JSON service account (TS non-{ branch).
    let json = r#"{"project_id":"p1","client_email":"e1","private_key":"line1\\nline2"}"#;
    let encoded = STANDARD.encode(json);
    match fcm_service_account_from_values(Some(&encoded), None, None, None) {
        FcmConfig::Ready(account) => {
            assert_eq!(account.project_id, "p1");
            assert_eq!(account.private_key_pem, "line1\nline2");
        }
        other => panic!("expected Ready from base64 JSON, got {other:?}"),
    }
    // Malformed JSON is a config error (TS catches JSON.parse), not missing.
    match fcm_service_account_from_values(Some("{not json"), None, None, None) {
        FcmConfig::ConfigError(code) => assert!(code.starts_with("fcm_config_error"), "{code}"),
        other => panic!("expected ConfigError, got {other:?}"),
    }
}

#[test]
fn delivery_error_classification_mirrors_ts() {
    assert_eq!(classify_web_push_status(201), None);
    assert_eq!(
        classify_web_push_status(404).as_deref(),
        Some("web_push_404")
    );
    assert_eq!(
        classify_web_push_status(410).as_deref(),
        Some("web_push_410")
    );
    for code in [
        "web_push_429",
        "web_push_500",
        "web_push_502",
        "web_push_503",
        "web_push_failed",
    ] {
        assert!(is_transient_web_push_error(code), "{code}");
    }
    assert!(!is_transient_web_push_error("web_push_404"));
    assert!(!is_transient_web_push_error("web_push_not_configured"));

    let unregistered = r#"{"error":{"code":404,"message":"not registered","status":"UNREGISTERED","details":[{"@type":"type.googleapis.com/google.firebase.fcm.v1.FcmError","errorCode":"UNREGISTERED"}]}}"#;
    assert_eq!(
        classify_fcm_response(404, unregistered).as_deref(),
        Some("messaging/registration-token-not-registered")
    );
    let invalid_registration = r#"{"error":{"message":"bad token","details":[{"@type":"type.googleapis.com/google.firebase.fcm.v1.FcmError","errorCode":"InvalidRegistration"}]}}"#;
    assert_eq!(
        classify_fcm_response(400, invalid_registration).as_deref(),
        Some("messaging/invalid-registration-token")
    );
    let invalid_argument = r#"{"error":{"code":400,"message":"bad","status":"INVALID_ARGUMENT","details":[{"@type":"type.googleapis.com/google.firebase.fcm.v1.FcmError","errorCode":"INVALID_ARGUMENT"}]}}"#;
    assert_eq!(
        classify_fcm_response(400, invalid_argument).as_deref(),
        Some("messaging/invalid-argument")
    );
    // Status-string fallback (no details array), like firebase-admin.
    let status_only = r#"{"error":{"code":404,"message":"x","status":"UNREGISTERED"}}"#;
    assert_eq!(
        classify_fcm_response(404, status_only).as_deref(),
        Some("messaging/registration-token-not-registered")
    );
    // Non-JSON responses map by HTTP status, like firebase-admin.
    assert_eq!(
        classify_fcm_response(503, "oops").as_deref(),
        Some("messaging/server-unavailable")
    );
    assert_eq!(
        classify_fcm_response(400, "oops").as_deref(),
        Some("messaging/invalid-argument")
    );
    assert_eq!(
        classify_fcm_response(401, "oops").as_deref(),
        Some("messaging/authentication-error")
    );
    assert_eq!(classify_fcm_response(200, "{}"), None);
}

#[test]
fn stored_web_subscription_parsing_requires_string_keys() {
    let json = r#"{"endpoint":"https://push.example/abc","keys":{"p256dh":"p","auth":"a"}}"#;
    let parsed = parse_web_subscription_json(json).unwrap();
    assert_eq!(parsed.endpoint, "https://push.example/abc");
    assert_eq!(parsed.p256dh, "p");
    assert_eq!(parsed.auth, "a");
    assert!(parse_web_subscription_json(r#"{"endpoint":42}"#).is_none());
    assert!(parse_web_subscription_json("not json").is_none());
}
