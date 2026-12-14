//! Push-token persistence + encryption at rest, mirroring
//! `lib/notifications/push-subscription-crypto.ts` exactly:
//!
//! * AES-256-GCM, key derived with HKDF-SHA256 (32 bytes) from the first
//!   available trimmed secret in this order: `PUSH_SUBSCRIPTION_SECRET`,
//!   `INTEGRATIONS_TOKEN_SECRET`, then `NEXTAUTH_SECRET` (the last one in any
//!   environment, unlike the legacy integration-token fallback below).
//! * Salt `solara-plural.push-subscription.salt.v1`, info
//!   `solara-plural.push-subscription.v1`; random 12-byte IV.
//! * Stored format `enc.<iv>.<tag>.<ciphertext>` with every segment
//!   base64url *without* padding.
//! * No secret at all: encryption ALWAYS fails closed, in every
//!   environment (MJ-3 in `docs/rust/SECURITY_REVIEW.md` — deliberate
//!   deviation from the TS dev-only `plain.<base64url>` write fallback).
//!   Legacy `plain.` rows written before this change still decrypt
//!   (read-only compatibility); nothing new is ever written as `plain.`.
//! * Legacy `v1.` / `v2.` rows written by `lib/integrations/token-crypto.ts`
//!   still decrypt: `v2` is HKDF-SHA256 with salt/info
//!   `solara-plural.integration-token.salt.v2` /
//!   `solara-plural.integration-token.v2`, keyed by
//!   `INTEGRATIONS_TOKEN_SECRET` (or `NEXTAUTH_SECRET` outside production);
//!   `v1` is plain SHA-256(secret), tried against
//!   `INTEGRATIONS_TOKEN_SECRET`, `INTEGRATIONS_LEGACY_TOKEN_SECRET`, then
//!   `NEXTAUTH_SECRET` outside production, de-duplicated.
//! * `hash_push_endpoint` is lowercase-hex SHA-256 of the endpoint string;
//!   the native FCM hash is over `fcm:<token>`.
//! * Delivery request building at the bottom of this file mirrors
//!   `lib/notifications/web-push.ts` (VAPID ES256 + http-ece `aes128gcm`)
//!   and `lib/notifications/fcm.ts` (service-account RS256 OAuth2 exchange
//!   + FCM HTTP v1 `messages:send`) purely; the server crate executes the
//!     built requests over HTTPS.

use aes_gcm::{
    Aes128Gcm, Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD},
};
use hkdf::Hkdf;
use p256::ecdsa::{SigningKey as EcdsaSigningKey, signature::Signer as _};
use p256::{PublicKey as P256PublicKey, SecretKey as P256SecretKey};
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::SignatureEncoding as _;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use std::fmt;
use uuid::Uuid;

const PUSH_SALT: &[u8] = b"solara-plural.push-subscription.salt.v1";
const PUSH_INFO: &[u8] = b"solara-plural.push-subscription.v1";
const LEGACY_V2_SALT: &[u8] = b"solara-plural.integration-token.salt.v2";
const LEGACY_V2_INFO: &[u8] = b"solara-plural.integration-token.v2";

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// The only native platform the TS native-token route accepts today.
pub const NATIVE_FCM_PLATFORM: &str = "android-fcm";

/// Title/body/type of the self-test notification row, copied from
/// `app/api/notifications/test/route.ts`.
const TEST_NOTIFICATION_TYPE: &str = "system_test";
const TEST_NOTIFICATION_TITLE: &str = "Solara";
const TEST_NOTIFICATION_BODY: &str = "Tudo certo! Suas notificações estão ativas. 🌟";

#[derive(Debug)]
pub enum PushCryptoError {
    /// No encryption secret is configured (always an error, any environment).
    NoSecret,
    /// An encrypted payload was found but no decryption secret is configured.
    NoDecryptionSecret,
    /// Malformed `enc.<iv>.<tag>.<data>` payload.
    InvalidEncryptedFormat,
    /// Payload matches no known format (`plain.` / `enc.` / `v1.` / `v2.`).
    InvalidPayload,
    /// AES-GCM verification failed, or the authenticated plaintext is not
    /// valid UTF-8 (Node would lossily decode; valid payloads never hit this).
    DecryptFailed,
}

impl fmt::Display for PushCryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::NoSecret => "push-subscription-crypto: no encryption secret configured",
            Self::NoDecryptionSecret => {
                "Encrypted push token found but no decryption secret available."
            }
            Self::InvalidEncryptedFormat => "Invalid encrypted push subscription format.",
            Self::InvalidPayload => "Invalid push subscription payload.",
            Self::DecryptFailed => "Invalid encrypted push subscription format.",
        };
        f.write_str(message)
    }
}

impl std::error::Error for PushCryptoError {}

/// Secret candidates for push-subscription crypto, pre-trimmed like the TS
/// `process.env.X?.trim()` reads: whitespace-only values are treated as
/// absent. Build one from the process environment with
/// [`PushCryptoSecrets::from_env`]; tests construct it directly instead of
/// mutating process env vars.
#[derive(Debug, Clone, Default)]
pub struct PushCryptoSecrets {
    pub push_subscription_secret: Option<String>,
    pub integrations_token_secret: Option<String>,
    pub integrations_legacy_token_secret: Option<String>,
    pub nextauth_secret: Option<String>,
    /// `NODE_ENV === 'production'` (untrimmed, exactly like the TS check).
    pub production: bool,
}

fn trimmed_env(name: &str) -> Option<String> {
    let raw = std::env::var(name).ok()?;
    let trimmed = solara_domain::trim_js(&raw);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

impl PushCryptoSecrets {
    /// Read every candidate from the environment, mirroring how the TS module
    /// re-reads `process.env` on each encrypt/decrypt call.
    pub fn from_env() -> Self {
        Self {
            push_subscription_secret: trimmed_env("PUSH_SUBSCRIPTION_SECRET"),
            integrations_token_secret: trimmed_env("INTEGRATIONS_TOKEN_SECRET"),
            integrations_legacy_token_secret: trimmed_env("INTEGRATIONS_LEGACY_TOKEN_SECRET"),
            nextauth_secret: trimmed_env("NEXTAUTH_SECRET"),
            production: std::env::var("NODE_ENV").is_ok_and(|value| value == "production")
                || std::env::var("VERCEL_ENV").is_ok(),
        }
    }

    /// Convenience for a single explicit push secret (tests / local wiring).
    pub fn from_push_secret(secret: &str) -> Self {
        Self {
            push_subscription_secret: Some(secret.to_owned()),
            ..Self::default()
        }
    }

    /// TS `readSecret()`: push secret, then integrations secret, then the
    /// auth secret (in any environment).
    fn push_candidate(&self) -> Option<&str> {
        self.push_subscription_secret
            .as_deref()
            .filter(|secret| !secret.is_empty())
            .or_else(|| {
                self.integrations_token_secret
                    .as_deref()
                    .filter(|secret| !secret.is_empty())
            })
            .or_else(|| {
                self.nextauth_secret
                    .as_deref()
                    .filter(|secret| !secret.is_empty())
            })
    }

    /// TS `readPrimarySecret()` from the legacy module: integrations secret,
    /// else the auth secret outside production, else an error.
    fn legacy_primary(&self) -> Result<&str, PushCryptoError> {
        if let Some(secret) = self
            .integrations_token_secret
            .as_deref()
            .filter(|secret| !secret.is_empty())
        {
            return Ok(secret);
        }
        if !self.production
            && let Some(secret) = self
                .nextauth_secret
                .as_deref()
                .filter(|secret| !secret.is_empty())
        {
            return Ok(secret);
        }
        Err(PushCryptoError::NoDecryptionSecret)
    }

    /// TS `readLegacySecrets()`: de-duplicated candidates for `v1` rows.
    fn legacy_secrets(&self) -> Vec<&str> {
        let mut candidates: Vec<Option<&String>> = vec![
            self.integrations_token_secret.as_ref(),
            self.integrations_legacy_token_secret.as_ref(),
        ];
        if !self.production {
            candidates.push(self.nextauth_secret.as_ref());
        }
        let mut secrets: Vec<&str> = Vec::new();
        for candidate in candidates.into_iter().flatten() {
            if !candidate.is_empty() && !secrets.contains(&candidate.as_str()) {
                secrets.push(candidate.as_str());
            }
        }
        secrets
    }

    pub fn encrypt_push_subscription(&self, json: &str) -> Result<String, PushCryptoError> {
        // MJ-3: fail closed on a missing secret in EVERY environment. The TS
        // version only threw under `NODE_ENV=production` and otherwise wrote
        // a `plain.…` row; that silent plaintext downgrade is removed here.
        // Callers surface this through the generic 500 path (never leak which
        // secret is missing). Decrypting pre-existing `plain.` rows below is
        // read-only compatibility and is unaffected.
        let secret = self.push_candidate().ok_or(PushCryptoError::NoSecret)?;

        let key = hkdf_key(secret, PUSH_SALT, PUSH_INFO);
        // 12 fresh IV bytes per message. `Uuid::new_v4` draws from the OS
        // RNG (getrandom), the same source the id generation below relies on.
        let iv_bytes = Uuid::new_v4().into_bytes();
        let mut iv = [0u8; 12];
        iv.copy_from_slice(&iv_bytes[..12]);
        let (ciphertext, tag) = aes256_gcm_encrypt(&key, &iv, json.as_bytes());
        Ok(format!(
            "enc.{}.{}.{}",
            URL_SAFE_NO_PAD.encode(iv),
            URL_SAFE_NO_PAD.encode(tag),
            URL_SAFE_NO_PAD.encode(ciphertext),
        ))
    }

    pub fn decrypt_push_subscription(&self, payload: &str) -> Result<String, PushCryptoError> {
        // Legacy `plain.` rows (written by the old TS/dev fallback) remain
        // readable so existing subscriptions keep working; MJ-3 only stops
        // WRITING new plaintext rows (see `encrypt_push_subscription`).
        if let Some(b64) = payload.strip_prefix("plain.") {
            let bytes = decode_base64url(b64).map_err(|_| PushCryptoError::InvalidPayload)?;
            return String::from_utf8(bytes).map_err(|_| PushCryptoError::DecryptFailed);
        }

        if let Some(rest) = payload.strip_prefix("enc.") {
            let parts: Vec<&str> = rest.split('.').collect();
            let (Some(iv_b64), Some(tag_b64), Some(data_b64)) =
                (parts.first(), parts.get(1), parts.get(2))
            else {
                return Err(PushCryptoError::InvalidEncryptedFormat);
            };
            if iv_b64.is_empty() || tag_b64.is_empty() || data_b64.is_empty() {
                return Err(PushCryptoError::InvalidEncryptedFormat);
            }
            let Some(secret) = self.push_candidate() else {
                return Err(PushCryptoError::NoDecryptionSecret);
            };
            let key = hkdf_key(secret, PUSH_SALT, PUSH_INFO);
            return decrypt_with_key_b64(iv_b64, tag_b64, data_b64, &key);
        }

        // Legacy `v1.<iv>.<tag>.<data>` / `v2.<iv>.<tag>.<data>` rows from
        // `lib/integrations/token-crypto.ts`.
        let parts: Vec<&str> = payload.split('.').collect();
        let format = parts.first().copied().unwrap_or_default();
        if (format == "v1" || format == "v2")
            && let (Some(&iv_b64), Some(&tag_b64), Some(&data_b64)) =
                (parts.get(1), parts.get(2), parts.get(3))
            && !iv_b64.is_empty()
            && !tag_b64.is_empty()
            && !data_b64.is_empty()
        {
            if format == "v2" {
                let secret = self.legacy_primary()?;
                let key = hkdf_key(secret, LEGACY_V2_SALT, LEGACY_V2_INFO);
                return decrypt_with_key_b64(iv_b64, tag_b64, data_b64, &key);
            }
            for secret in self.legacy_secrets() {
                let key: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
                if let Ok(plain) = decrypt_with_key_b64(iv_b64, tag_b64, data_b64, &key) {
                    return Ok(plain);
                }
            }
            return Err(PushCryptoError::InvalidEncryptedFormat);
        }

        Err(PushCryptoError::InvalidPayload)
    }
}

/// Encrypt with secrets read from the process environment (TS entry point).
pub fn encrypt_push_subscription(json: &str) -> Result<String, PushCryptoError> {
    PushCryptoSecrets::from_env().encrypt_push_subscription(json)
}

/// Decrypt with secrets read from the process environment (TS entry point).
pub fn decrypt_push_subscription(payload: &str) -> Result<String, PushCryptoError> {
    PushCryptoSecrets::from_env().decrypt_push_subscription(payload)
}

/// Mirror `hashPushEndpoint`: lowercase hex SHA-256 of the UTF-8 string.
pub fn hash_push_endpoint(endpoint: &str) -> String {
    let digest: [u8; 32] = Sha256::digest(endpoint.as_bytes()).into();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn hkdf_key(secret: &str, salt: &[u8], info: &[u8]) -> [u8; 32] {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), secret.as_bytes());
    let mut key = [0u8; 32];
    // HKDF-Expand cannot fail for a 32-byte output with SHA-256.
    hkdf.expand(info, &mut key)
        .expect("HKDF-SHA256 expansion to 32 bytes cannot fail");
    key
}

fn aes256_gcm_encrypt(key: &[u8; 32], iv: &[u8; 12], plaintext: &[u8]) -> (Vec<u8>, [u8; 16]) {
    let cipher = Aes256Gcm::new_from_slice(key).expect("a 32-byte key is a valid AES-256 key");
    let nonce = Nonce::from_slice(iv);
    // `encrypt` appends the 16-byte tag to the ciphertext (aes-gcm crate).
    let mut sealed = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: &[],
            },
        )
        .expect("AES-256-GCM encryption of an in-memory payload cannot fail");
    let tag: [u8; 16] = sealed
        .split_off(sealed.len() - 16)
        .try_into()
        .expect("the appended tag is 16 bytes");
    (sealed, tag)
}

fn aes256_gcm_decrypt(
    key: &[u8; 32],
    iv: &[u8],
    tag: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, PushCryptoError> {
    if iv.len() != 12 || tag.len() != 16 {
        return Err(PushCryptoError::InvalidEncryptedFormat);
    }
    let cipher = Aes256Gcm::new_from_slice(key).expect("a 32-byte key is a valid AES-256 key");
    let mut sealed = Vec::with_capacity(ciphertext.len() + tag.len());
    sealed.extend_from_slice(ciphertext);
    sealed.extend_from_slice(tag);
    cipher
        .decrypt(
            Nonce::from_slice(iv),
            Payload {
                msg: &sealed,
                aad: &[],
            },
        )
        .map_err(|_| PushCryptoError::DecryptFailed)
}

fn decode_base64url(value: &str) -> Result<Vec<u8>, base64::DecodeError> {
    // Stored segments are unpadded; tolerated trailing padding is trimmed so
    // padded spellings of the same value still decode.
    URL_SAFE_NO_PAD.decode(value.trim_end_matches('='))
}

fn decrypt_with_key_b64(
    iv_b64: &str,
    tag_b64: &str,
    data_b64: &str,
    key: &[u8; 32],
) -> Result<String, PushCryptoError> {
    let iv = decode_base64url(iv_b64).map_err(|_| PushCryptoError::InvalidEncryptedFormat)?;
    let tag = decode_base64url(tag_b64).map_err(|_| PushCryptoError::InvalidEncryptedFormat)?;
    let data = decode_base64url(data_b64).map_err(|_| PushCryptoError::InvalidEncryptedFormat)?;
    let plain = aes256_gcm_decrypt(key, &iv, &tag, &data)?;
    String::from_utf8(plain).map_err(|_| PushCryptoError::DecryptFailed)
}

/// Errors from registering a token: configuration (crypto) vs database.
#[derive(Debug)]
pub enum PushTokenError {
    Crypto(PushCryptoError),
    Database(sqlx::Error),
}

impl fmt::Display for PushTokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crypto(error) => write!(f, "{error}"),
            Self::Database(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PushTokenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Crypto(error) => Some(error),
            Self::Database(error) => Some(error),
        }
    }
}

impl From<PushCryptoError> for PushTokenError {
    fn from(error: PushCryptoError) -> Self {
        Self::Crypto(error)
    }
}

impl From<sqlx::Error> for PushTokenError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// One registered token. `created` is true when the upsert inserted a new row
/// (TS: `saved.id === proposedId`, i.e. HTTP 201 vs 200).
#[derive(Debug, Clone)]
pub struct RegisteredPushToken {
    pub id: String,
    pub platform: String,
    pub last_seen_at: String,
    pub created: bool,
}

/// A stored token row, still encrypted, as the test-send handler reads it
/// (system-scoped, unrevoked).
#[derive(Debug, Clone, FromRow)]
pub struct StoredPushToken {
    pub id: String,
    pub platform: String,
    pub encrypted_token: String,
}

/// The subscription JSON the TS web-token route stores, byte-for-byte:
/// `JSON.stringify({ endpoint, keys: { p256dh, auth } })` with trimmed
/// values (trimming happens in the caller, exactly like `readSubscription`).
fn web_subscription_json(endpoint: &str, p256dh: &str, auth: &str) -> String {
    format!(
        "{{\"endpoint\":{},\"keys\":{{\"p256dh\":{},\"auth\":{}}}}}",
        serde_json::to_string(endpoint).unwrap_or_default(),
        serde_json::to_string(p256dh).unwrap_or_default(),
        serde_json::to_string(auth).unwrap_or_default(),
    )
}

/// The JSON the TS native-token route stores:
/// `JSON.stringify({ provider: 'fcm', token })` (trimmed token).
fn native_token_json(token: &str) -> String {
    format!(
        "{{\"provider\":\"fcm\",\"token\":{}}}",
        serde_json::to_string(token).unwrap_or_default()
    )
}

#[derive(FromRow)]
struct RegisteredRow {
    id: String,
    platform: String,
    last_seen_at: String,
}

async fn upsert_token(
    pool: &PgPool,
    system_id: &str,
    token_hash: &str,
    encrypted_token: &str,
    platform: &str,
    user_agent: Option<&str>,
) -> Result<RegisteredPushToken, PushTokenError> {
    let proposed_id = Uuid::new_v4().simple().to_string();
    let row: RegisteredRow = sqlx::query_as(&format!(
        "INSERT INTO notification_push_tokens
                 (id, system_id, token_hash, encrypted_token, platform, user_agent,
                  last_seen_at, revoked_at, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6,
                     now() AT TIME ZONE 'UTC', NULL,
                     now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
             ON CONFLICT (system_id, token_hash) DO UPDATE SET
                 encrypted_token = EXCLUDED.encrypted_token,
                 platform = EXCLUDED.platform,
                 user_agent = EXCLUDED.user_agent,
                 last_seen_at = EXCLUDED.last_seen_at,
                 revoked_at = NULL,
                 updated_at = EXCLUDED.updated_at
             RETURNING id, platform,
                       to_char(last_seen_at AT TIME ZONE 'UTC', {ISO_UTC}) AS last_seen_at"
    ))
    .bind(&proposed_id)
    .bind(system_id)
    .bind(token_hash)
    .bind(encrypted_token)
    .bind(platform)
    .bind(user_agent)
    .fetch_one(pool)
    .await?;
    let created = row.id == proposed_id;
    Ok(RegisteredPushToken {
        id: row.id,
        platform: row.platform,
        last_seen_at: row.last_seen_at,
        created,
    })
}

/// POST /api/notifications/tokens core: hash the endpoint, encrypt the
/// subscription JSON, upsert on `(system_id, token_hash)` reviving a revoked
/// row. Inputs must already be trimmed/validated by the caller.
#[allow(clippy::too_many_arguments)]
pub async fn register_web_token(
    pool: &PgPool,
    secrets: &PushCryptoSecrets,
    system_id: &str,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    platform: &str,
    user_agent: Option<&str>,
) -> Result<RegisteredPushToken, PushTokenError> {
    let token_hash = hash_push_endpoint(endpoint);
    let encrypted_token =
        secrets.encrypt_push_subscription(&web_subscription_json(endpoint, p256dh, auth))?;
    upsert_token(
        pool,
        system_id,
        &token_hash,
        &encrypted_token,
        platform,
        user_agent,
    )
    .await
}

/// POST /api/notifications/native-tokens core: hash `fcm:<token>`, encrypt
/// `{"provider":"fcm","token":…}`, upsert with platform `android-fcm`.
/// `token` must already be trimmed/validated by the caller.
pub async fn register_native_token(
    pool: &PgPool,
    secrets: &PushCryptoSecrets,
    system_id: &str,
    token: &str,
    user_agent: Option<&str>,
) -> Result<RegisteredPushToken, PushTokenError> {
    let token_hash = hash_push_endpoint(&format!("fcm:{token}"));
    let encrypted_token = secrets.encrypt_push_subscription(&native_token_json(token))?;
    upsert_token(
        pool,
        system_id,
        &token_hash,
        &encrypted_token,
        NATIVE_FCM_PLATFORM,
        user_agent,
    )
    .await
}

async fn revoke_by_hash(
    pool: &PgPool,
    system_id: &str,
    token_hash: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE notification_push_tokens
         SET revoked_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC'
         WHERE system_id = $1 AND token_hash = $2",
    )
    .bind(system_id)
    .bind(token_hash)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// DELETE /api/notifications/tokens core (revoke by endpoint hash, owner-only).
pub async fn revoke_web_token(
    pool: &PgPool,
    system_id: &str,
    endpoint: &str,
) -> Result<u64, sqlx::Error> {
    revoke_by_hash(pool, system_id, &hash_push_endpoint(endpoint)).await
}

/// DELETE /api/notifications/native-tokens core (revoke by `fcm:<token>` hash).
pub async fn revoke_native_token(
    pool: &PgPool,
    system_id: &str,
    token: &str,
) -> Result<u64, sqlx::Error> {
    revoke_by_hash(
        pool,
        system_id,
        &hash_push_endpoint(&format!("fcm:{token}")),
    )
    .await
}

/// The test-send token lookup: this system's unrevoked row with this id.
/// Returns 0 or 1 rows (id is the primary key), like the TS `findMany`.
pub async fn find_active_token(
    pool: &PgPool,
    system_id: &str,
    device_id: &str,
) -> Result<Vec<StoredPushToken>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, platform, encrypted_token FROM notification_push_tokens
         WHERE system_id = $1 AND id = $2 AND revoked_at IS NULL",
    )
    .bind(system_id)
    .bind(device_id)
    .fetch_all(pool)
    .await
}

/// Insert the self-test `notifications` row the delivery rows FK to, exactly
/// as the TS test route does (`selftest-<id>`, already read). Returns the
/// generated notification id.
pub async fn insert_test_notification(
    pool: &PgPool,
    system_id: &str,
) -> Result<String, sqlx::Error> {
    let notification_id = format!("selftest-{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO notifications
             (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
         VALUES ($1, $2, NULL, $3, $4, $5, NULL,
                 now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
    )
    .bind(&notification_id)
    .bind(system_id)
    .bind(TEST_NOTIFICATION_TYPE)
    .bind(TEST_NOTIFICATION_TITLE)
    .bind(TEST_NOTIFICATION_BODY)
    .execute(pool)
    .await?;
    Ok(notification_id)
}

/// Insert one `notification_deliveries` attempt row (attempts = 1, sent_at
/// only on success), as the TS test route logs after each send attempt.
pub async fn insert_delivery(
    pool: &PgPool,
    notification_id: &str,
    push_token_id: &str,
    success: bool,
    error_code: Option<&str>,
) -> Result<(), sqlx::Error> {
    let id = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO notification_deliveries
             (id, notification_id, push_token_id, status, error_code, attempts, sent_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 1,
                 CASE WHEN $6 THEN now() AT TIME ZONE 'UTC' ELSE NULL END,
                 now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
    )
    .bind(&id)
    .bind(notification_id)
    .bind(push_token_id)
    .bind(if success { "sent" } else { "failed" })
    .bind(error_code)
    .bind(success)
    .execute(pool)
    .await?;
    Ok(())
}

/// Revoke a token by id only, exactly like the TS test-send cleanup (the row
/// was already selected owner-scoped; the update itself filters by id).
pub async fn revoke_token_by_id(pool: &PgPool, token_id: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE notification_push_tokens
         SET revoked_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1",
    )
    .bind(token_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

// ---------------------------------------------------------------------------
// Real delivery, mirroring `lib/notifications/web-push.ts` (web-push npm
// 3.6.7) and `lib/notifications/fcm.ts` (firebase-admin 13). This module
// builds and signs the provider requests purely (no network, no clock
// reads except through the explicit `now` parameters); the HTTP transport
// lives in the server crate and only executes `BuiltHttpRequest`s and
// classifies responses through the helpers below.
// ---------------------------------------------------------------------------

/// TS `web_push_not_configured`: VAPID env vars incomplete.
pub const WEB_PUSH_NOT_CONFIGURED: &str = "web_push_not_configured";
/// TS `web_push_failed`: request build/sign/encrypt/transport failure with
/// no HTTP status code.
pub const WEB_PUSH_FAILED: &str = "web_push_failed";
/// MJ-2 (`docs/rust/SECURITY_REVIEW.md`): the stored endpoint is not an
/// allowlisted Web Push service host over HTTPS, so no request is sent.
/// Deliberate deviation from TS, which posts to whatever endpoint was
/// registered; surfaced per-device in the usual `devices[]` entry and
/// logged as the delivery `error_code`. Not transient, never retried,
/// and does not revoke the token (only `web_push_404`/`410` do).
pub const WEB_PUSH_ENDPOINT_BLOCKED: &str = "web_push_endpoint_blocked";
/// TS `fcm_not_configured`: no service account in either env shape.
pub const FCM_NOT_CONFIGURED: &str = "fcm_not_configured";
/// TS `fcm_failed` fallback (auth exchange / transport / unparseable reply).
pub const FCM_FAILED: &str = "fcm_failed";
/// TS options `{ TTL: 60 * 60 * 24, urgency: 'high' }`.
pub const WEB_PUSH_TTL_SECONDS: u32 = 60 * 60 * 24;
/// TS options `urgency: 'high'`.
pub const WEB_PUSH_URGENCY: &str = "high";
/// TS one spaced retry after 1_500 ms for transient Web Push failures.
pub const WEB_PUSH_RETRY_DELAY_MS: u64 = 1_500;
/// FCM OAuth2 token audience/scope, as google-auth-library uses them.
const FCM_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

/// Errors building a delivery request. Messages never carry secret material.
#[derive(Debug)]
pub enum PushDeliveryError {
    InvalidVapidConfig,
    InvalidSubscription,
    InvalidServiceAccount,
    Crypto,
    /// MJ-2: endpoint failed the Web Push host allowlist; nothing is sent.
    EndpointBlocked,
}

impl fmt::Display for PushDeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidVapidConfig => "invalid VAPID configuration",
            Self::InvalidSubscription => "invalid push subscription",
            Self::InvalidServiceAccount => "invalid FCM service account",
            Self::Crypto => "push delivery cryptography failed",
            Self::EndpointBlocked => "web push endpoint is not an allowlisted push service host",
        })
    }
}

impl std::error::Error for PushDeliveryError {}

/// One provider outcome, in the exact `{ success, errorCode }` shape the TS
/// senders return per device.
#[derive(Debug, Clone)]
pub struct DeliveryOutcome {
    pub success: bool,
    pub error_code: Option<String>,
}

impl DeliveryOutcome {
    pub fn success() -> Self {
        Self {
            success: true,
            error_code: None,
        }
    }

    pub fn failure(error_code: impl Into<String>) -> Self {
        Self {
            success: false,
            error_code: Some(error_code.into()),
        }
    }
}

/// A fully-built provider request the caller's HTTP transport executes.
#[derive(Debug, Clone)]
pub struct BuiltHttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl BuiltHttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn push_header(&mut self, name: &str, value: String) {
        self.headers.push((name.to_owned(), value));
    }
}

/// Current Unix time in seconds (JWT `iat`/`exp` inputs).
pub fn now_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn trimmed_string(value: &str) -> Option<String> {
    let trimmed = solara_domain::trim_js(value);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn b64url_encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn decode_b64url(value: &str) -> Result<Vec<u8>, PushDeliveryError> {
    decode_base64url(value).map_err(|_| PushDeliveryError::InvalidSubscription)
}

/// The VAPID env configuration, exactly as TS `getVapidConfig` reads it:
/// `NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY`, `WEB_PUSH_VAPID_PRIVATE_KEY` and
/// `WEB_PUSH_VAPID_SUBJECT`, each trimmed, all required.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VapidConfig {
    pub public_key: String,
    pub private_key: String,
    pub subject: String,
}

/// TS `getVapidConfig` over explicit values (env reads delegate here so the
/// resolution is testable without mutating process env).
pub fn vapid_config_from_values(
    public_key: Option<&str>,
    private_key: Option<&str>,
    subject: Option<&str>,
) -> Option<VapidConfig> {
    Some(VapidConfig {
        public_key: trimmed_string(public_key?)?,
        private_key: trimmed_string(private_key?)?,
        subject: trimmed_string(subject?)?,
    })
}

impl VapidConfig {
    pub fn from_env() -> Option<Self> {
        let public_key = std::env::var("NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY").ok();
        let private_key = std::env::var("WEB_PUSH_VAPID_PRIVATE_KEY").ok();
        let subject = std::env::var("WEB_PUSH_VAPID_SUBJECT").ok();
        vapid_config_from_values(
            public_key.as_deref(),
            private_key.as_deref(),
            subject.as_deref(),
        )
    }
}

/// TS `validateSubject`: an `https:` URL or a `mailto:` address.
fn validate_vapid_subject(subject: &str) -> bool {
    if let Some(rest) = subject.strip_prefix("mailto:") {
        return !rest.is_empty() && !rest.chars().any(char::is_whitespace);
    }
    if let Some(rest) = subject.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return !host.is_empty() && !host.chars().any(char::is_whitespace);
    }
    false
}

/// web-push `validatePublicKey`/`validatePrivateKey`: URL-safe base64 without
/// padding, decoding to 65 / 32 bytes respectively.
fn decode_vapid_key(value: &str, expected_len: usize) -> Result<Vec<u8>, PushDeliveryError> {
    if value.is_empty()
        || value.contains('=')
        || value.len() % 4 == 1
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(PushDeliveryError::InvalidVapidConfig);
    }
    let bytes = decode_base64url(value).map_err(|_| PushDeliveryError::InvalidVapidConfig)?;
    if bytes.len() != expected_len {
        return Err(PushDeliveryError::InvalidVapidConfig);
    }
    Ok(bytes)
}

/// Exact hosts of the known browser push services (MJ-2 allowlist).
const WEB_PUSH_ALLOWED_HOSTS_EXACT: [&str; 3] = [
    "fcm.googleapis.com",
    "updates.push.services.mozilla.com",
    "web.push.apple.com",
];
/// Windows push services live on arbitrary subdomains of this suffix
/// (`wn.notify.windows.com`, `dm.notify.windows.com`, …); the bare suffix
/// host itself is not a push endpoint and stays blocked.
const WEB_PUSH_ALLOWED_HOST_SUFFIX: &str = ".notify.windows.com";

/// MJ-2 SSRF gate for delivery: is `endpoint` an HTTPS URL on a known
/// Web Push service host?
///
/// This is deliberately a strict subset of WHATWG URL parsing (the store
/// crate has no URL dependency), failing closed on anything unusual:
/// scheme must be `https` (case-insensitive), no whitespace/control or
/// backslash anywhere, no userinfo (`@` in the authority is rejected
/// outright, so `https://fcm.googleapis.com@evil.example/` tricks cannot
/// smuggle a different real host past an eyeball check), the host must be
/// plain ASCII dot-separated labels (no percent-encoding, no trailing
/// dot, no empty labels, no IP literals — IPv4 is rejected explicitly and
/// bracketed IPv6 never survives the port/charset checks), and an
/// optional port must be numeric in `1..=65535`. The host must then match
/// [`WEB_PUSH_ALLOWED_HOSTS_EXACT`] exactly or end with
/// [`WEB_PUSH_ALLOWED_HOST_SUFFIX`] with a non-empty prefix. Lookalike
/// hosts (`fcm.googleapis.com.evil.example`, subdomains of the exact
/// hosts) never match.
///
/// Registration intentionally does NOT use this check: like TS
/// `readSubscription`, registration accepts any non-empty endpoint string
/// and stores it; the allowlist is enforced here, at delivery time, in
/// [`build_web_push_request`] before any network call.
pub fn is_allowed_web_push_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty()
        || endpoint
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = endpoint.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host_raw = match authority.split_once(':') {
        Some((host, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            match port.parse::<u32>() {
                Ok(value) if (1..=65535).contains(&value) => {}
                _ => return false,
            }
            host
        }
        None => authority,
    };
    if host_raw.is_empty() || !host_raw.is_ascii() {
        return false;
    }
    let host = host_raw.to_ascii_lowercase();
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    for label in host.split('.') {
        if label.is_empty()
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    // IP-literal denial, kept explicit so widening the allowlist later
    // cannot silently start accepting address endpoints.
    if host.split('.').count() == 4 && host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    WEB_PUSH_ALLOWED_HOSTS_EXACT.contains(&host.as_str())
        || (host.len() > WEB_PUSH_ALLOWED_HOST_SUFFIX.len()
            && host.ends_with(WEB_PUSH_ALLOWED_HOST_SUFFIX))
}

/// `new URL(endpoint).protocol + '//' + new URL(endpoint).host` — the VAPID
/// audience. Default ports are dropped, as URL `host` serialization does.
fn vapid_audience(endpoint: &str) -> Result<String, PushDeliveryError> {
    let (scheme_raw, authority) = endpoint
        .split_once("://")
        .ok_or(PushDeliveryError::InvalidSubscription)?;
    let scheme = scheme_raw.to_lowercase();
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err(PushDeliveryError::InvalidSubscription);
    }
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    if host_port.is_empty() {
        return Err(PushDeliveryError::InvalidSubscription);
    }
    let host_port = host_port.to_lowercase();
    let host = match (scheme.as_str(), host_port.rsplit_once(':')) {
        ("https", Some((host, "443"))) | ("http", Some((host, "80"))) => host.to_owned(),
        _ => host_port,
    };
    if host.is_empty() {
        return Err(PushDeliveryError::InvalidSubscription);
    }
    Ok(format!("{scheme}://{host}"))
}

/// web-push `getVapidHeaders` for `aes128gcm`: ES256 JWT
/// (`{typ:JWT, alg:ES256}` - `{aud, exp: now+12h, sub}`) signed with the
/// raw 32-byte private scalar, signature in JOSE `r || s` form.
pub fn build_vapid_jwt(
    config: &VapidConfig,
    audience: &str,
    now_seconds: u64,
) -> Result<String, PushDeliveryError> {
    if audience.is_empty() || !validate_vapid_subject(&config.subject) {
        return Err(PushDeliveryError::InvalidVapidConfig);
    }
    // Both keys are validated exactly like `setVapidDetails` does.
    decode_vapid_key(&config.public_key, 65)?;
    let private_bytes = decode_vapid_key(&config.private_key, 32)?;
    let signing_key = EcdsaSigningKey::from_slice(&private_bytes)
        .map_err(|_| PushDeliveryError::InvalidVapidConfig)?;

    let header = r#"{"typ":"JWT","alg":"ES256"}"#;
    let claims = format!(
        "{{\"aud\":{},\"exp\":{},\"sub\":{}}}",
        serde_json::to_string(audience).unwrap_or_default(),
        now_seconds.saturating_add(12 * 60 * 60),
        serde_json::to_string(&config.subject).unwrap_or_default(),
    );
    let signing_input = format!(
        "{}.{}",
        b64url_encode(header.as_bytes()),
        b64url_encode(claims.as_bytes())
    );
    let signature: p256::ecdsa::Signature = signing_key.sign(signing_input.as_bytes());
    let signature_bytes = signature.to_bytes();
    Ok(format!(
        "{signing_input}.{}",
        b64url_encode(&signature_bytes)
    ))
}

fn hkdf_expand_with_salt(salt: &[u8], ikm: &[u8], info: &[u8], out: &mut [u8]) {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), ikm);
    hkdf.expand(info, out)
        .expect("HKDF-SHA256 expansion to the requested length cannot fail");
}

/// OS-random P-256 sender scalar, drawn through `Uuid::new_v4` (the same
/// OS-RNG source the at-rest IV generation relies on) with rejection of
/// out-of-range scalars.
fn random_p256_secret() -> [u8; 32] {
    loop {
        let mut bytes = [0u8; 32];
        bytes[..16].copy_from_slice(&Uuid::new_v4().into_bytes());
        bytes[16..].copy_from_slice(&Uuid::new_v4().into_bytes());
        if P256SecretKey::from_slice(&bytes).is_ok() {
            return bytes;
        }
    }
}

fn random_salt() -> [u8; 16] {
    Uuid::new_v4().into_bytes()
}

/// `http_ece` `aes128gcm` encryption (RFC 8188/8291) exactly as the Node
/// `http_ece` 1.2.0 `encrypt()` with `version: 'aes128gcm'` performs it for
/// web-push 3.6.7:
///
/// * shared secret = ECDH(sender private, subscription `p256dh`);
/// * `secret = HKDF(auth_secret, shared, "WebPush: info\0" ||
///   receiver_pub || sender_pub, 32)`;
/// * `PRK = HKDF-Extract(salt, secret)`; CEK/NONCE are HKDF-Expand outputs
///   over `"Content-Encoding: aes128gcm\0"` / `"Content-Encoding: nonce\0"`;
/// * body = `salt(16) || rs=4096 BE || keyid_len(65) || sender_pub ||
///   records`, each record being the next `rs - 17` plaintext bytes plus a
///   `0x01`/`0x02` delimiter encrypted with AES-128-GCM under
///   `nonce_base XOR counter` (counter in the last 6 nonce bytes), tag
///   appended by the AEAD.
///
/// The sender private key and salt are parameters so tests can pin the
/// Node-produced vector; production callers go through
/// [`build_web_push_request`], which draws both from the OS RNG.
pub fn encrypt_web_push_payload(
    p256dh_b64: &str,
    auth_b64: &str,
    payload: &[u8],
    sender_private: &[u8; 32],
    salt: &[u8; 16],
) -> Result<Vec<u8>, PushDeliveryError> {
    // web-push encryption-helper guards: 65-byte public key, auth >= 16.
    let receiver_pub_bytes = decode_b64url(p256dh_b64)?;
    if receiver_pub_bytes.len() != 65 {
        return Err(PushDeliveryError::InvalidSubscription);
    }
    let receiver_public = P256PublicKey::from_sec1_bytes(&receiver_pub_bytes)
        .map_err(|_| PushDeliveryError::InvalidSubscription)?;
    let auth_bytes = decode_b64url(auth_b64)?;
    if auth_bytes.len() < 16 {
        return Err(PushDeliveryError::InvalidSubscription);
    }
    let sender_secret =
        P256SecretKey::from_slice(sender_private).map_err(|_| PushDeliveryError::Crypto)?;
    let sender_pub = sender_secret.public_key().to_sec1_bytes();
    let sender_pub_bytes: &[u8] = &sender_pub;

    let shared = p256::ecdh::diffie_hellman(
        &sender_secret.to_nonzero_scalar(),
        receiver_public.as_affine(),
    );
    let mut info = Vec::with_capacity(16 + 65 + 65);
    info.extend_from_slice(b"WebPush: info\0");
    info.extend_from_slice(&receiver_pub_bytes);
    info.extend_from_slice(sender_pub_bytes);
    let mut secret = [0u8; 32];
    hkdf_expand_with_salt(&auth_bytes, shared.raw_secret_bytes(), &info, &mut secret);

    let mut key = [0u8; 16];
    hkdf_expand_with_salt(salt, &secret, b"Content-Encoding: aes128gcm\0", &mut key);
    let mut nonce_base = [0u8; 12];
    hkdf_expand_with_salt(salt, &secret, b"Content-Encoding: nonce\0", &mut nonce_base);

    const RECORD_SIZE: usize = 4096;
    const OVERHEAD: usize = 1 + 16; // delimiter + GCM tag
    let cipher = Aes128Gcm::new_from_slice(&key).map_err(|_| PushDeliveryError::Crypto)?;

    let mut out = Vec::with_capacity(21 + sender_pub_bytes.len() + payload.len() + 34);
    out.extend_from_slice(salt);
    out.extend_from_slice(&(RECORD_SIZE as u32).to_be_bytes());
    out.push(sender_pub_bytes.len() as u8);
    out.extend_from_slice(sender_pub_bytes);

    let capacity = RECORD_SIZE - OVERHEAD;
    let chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![&[]]
    } else {
        payload.chunks(capacity).collect()
    };
    let last_index = chunks.len() - 1;
    for (counter, chunk) in chunks.iter().enumerate() {
        let mut record_plain = Vec::with_capacity(chunk.len() + 1);
        record_plain.extend_from_slice(chunk);
        record_plain.push(if counter == last_index { 2 } else { 1 });
        let mut nonce = nonce_base;
        let tail = u64::from_be_bytes([
            0, 0, nonce[6], nonce[7], nonce[8], nonce[9], nonce[10], nonce[11],
        ]) ^ counter as u64;
        nonce[6..12].copy_from_slice(&tail.to_be_bytes()[2..]);
        let sealed = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &record_plain,
                    aad: &[],
                },
            )
            .map_err(|_| PushDeliveryError::Crypto)?;
        out.extend_from_slice(&sealed);
    }
    Ok(out)
}

/// A validated Web Push subscription (`endpoint` + `keys.p256dh`/`auth`).
#[derive(Debug, Clone)]
pub struct WebPushSubscriptionKeys {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// Parse the decrypted stored payload like the TS test route's
/// `JSON.parse` + web-push subscription shape: string `endpoint` and
/// string `keys.p256dh` / `keys.auth` are all required.
pub fn parse_web_subscription_json(json: &str) -> Option<WebPushSubscriptionKeys> {
    let parsed: serde_json::Value = serde_json::from_str(json).ok()?;
    let subscription = parsed.as_object()?;
    Some(WebPushSubscriptionKeys {
        endpoint: subscription.get("endpoint")?.as_str()?.to_owned(),
        p256dh: subscription
            .get("keys")?
            .as_object()?
            .get("p256dh")?
            .as_str()?
            .to_owned(),
        auth: subscription
            .get("keys")?
            .as_object()?
            .get("auth")?
            .as_str()?
            .to_owned(),
    })
}

/// TS payload `JSON.stringify({ title, body, notificationId, url })` in
/// that key order.
pub fn web_push_payload_json(title: &str, body: &str, notification_id: &str, url: &str) -> String {
    format!(
        "{{\"title\":{},\"body\":{},\"notificationId\":{},\"url\":{}}}",
        serde_json::to_string(title).unwrap_or_default(),
        serde_json::to_string(body).unwrap_or_default(),
        serde_json::to_string(notification_id).unwrap_or_default(),
        serde_json::to_string(url).unwrap_or_default(),
    )
}

/// web-push `generateRequestDetails` + `getVapidHeaders` for `aes128gcm`
/// with the TS options (`TTL: 86400`, `urgency: 'high'`): encrypted body,
/// `Authorization: vapid t=<jwt>, k=<publicKey>`, no `Crypto-Key` header
/// (that is only used by the legacy `aesgcm` encoding).
pub fn build_web_push_request(
    config: &VapidConfig,
    subscription: &WebPushSubscriptionKeys,
    payload: &[u8],
    now_seconds: u64,
) -> Result<BuiltHttpRequest, PushDeliveryError> {
    // MJ-2: never build (let alone send) a request for a non-allowlisted
    // endpoint. The stored endpoint is user-controlled; the server maps
    // this variant to the per-device `web_push_endpoint_blocked` code.
    if !is_allowed_web_push_endpoint(&subscription.endpoint) {
        return Err(PushDeliveryError::EndpointBlocked);
    }
    let audience = vapid_audience(&subscription.endpoint)?;
    let jwt = build_vapid_jwt(config, &audience, now_seconds)?;
    let body = encrypt_web_push_payload(
        &subscription.p256dh,
        &subscription.auth,
        payload,
        &random_p256_secret(),
        &random_salt(),
    )?;
    Ok(BuiltHttpRequest {
        url: subscription.endpoint.clone(),
        headers: vec![
            ("TTL".to_owned(), WEB_PUSH_TTL_SECONDS.to_string()),
            ("Content-Length".to_owned(), body.len().to_string()),
            (
                "Content-Type".to_owned(),
                "application/octet-stream".to_owned(),
            ),
            ("Content-Encoding".to_owned(), "aes128gcm".to_owned()),
            (
                "Authorization".to_owned(),
                format!("vapid t={jwt}, k={}", config.public_key),
            ),
            ("Urgency".to_owned(), WEB_PUSH_URGENCY.to_owned()),
        ],
        body,
    })
}

/// web-push/lib response handling: 2xx resolves, anything else rejects
/// with `statusCode`, which TS maps to `web_push_<statusCode>`.
pub fn classify_web_push_status(status: u16) -> Option<String> {
    if (200..=299).contains(&status) {
        None
    } else {
        Some(format!("web_push_{status}"))
    }
}

/// TS `TRANSIENT_ERROR_CODES` (the one-retry set).
pub fn is_transient_web_push_error(error_code: &str) -> bool {
    matches!(
        error_code,
        "web_push_429" | "web_push_500" | "web_push_502" | "web_push_503" | "web_push_failed"
    )
}

/// The FCM service account, exactly as TS `fcm.ts` resolves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FcmServiceAccount {
    pub project_id: String,
    pub client_email: String,
    pub private_key_pem: String,
}

/// TS `getFirebaseApp` outcome before initialization: missing, ready, or a
/// config error whose errorCode already has the TS `fcm_config_error…`
/// shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FcmConfig {
    Missing,
    Ready(FcmServiceAccount),
    ConfigError(String),
}

fn normalize_firebase_private_key(value: &str) -> String {
    value.replace("\\n", "\n")
}

/// A non-empty string field from parsed JSON, `project_id`/`projectId`
/// style (TS checks `typeof === 'string'` then non-empty, without trim).
fn service_account_field(
    object: &serde_json::Map<String, serde_json::Value>,
    snake: &str,
    camel: &str,
) -> Option<String> {
    object
        .get(snake)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            object
                .get(camel)
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
        })
        .map(ToOwned::to_owned)
}

fn fcm_config_error(message: &str) -> FcmConfig {
    // TS: `fcm_config_error:${error.message.slice(0, 120)}`.
    FcmConfig::ConfigError(format!(
        "fcm_config_error:{}",
        message.chars().take(120).collect::<String>()
    ))
}

/// TS service-account resolution over explicit env values (env reads
/// delegate here): `FIREBASE_SERVICE_ACCOUNT_JSON` (raw `{` JSON or
/// standard-base64 JSON) first, then the split
/// `FIREBASE_PROJECT_ID` / `FIREBASE_CLIENT_EMAIL` / `FIREBASE_PRIVATE_KEY`
/// vars. A malformed JSON blob is a config error (TS `JSON.parse` throw);
/// missing fields fall through to the split vars, then to `Missing`.
/// Private keys have literal `\n` sequences turned into real newlines.
pub fn fcm_service_account_from_values(
    service_account_json: Option<&str>,
    project_id: Option<&str>,
    client_email: Option<&str>,
    private_key: Option<&str>,
) -> FcmConfig {
    if let Some(raw) = service_account_json.and_then(trimmed_string) {
        let json_text: String = if raw.starts_with('{') {
            raw
        } else {
            match STANDARD.decode(&raw).or_else(|_| URL_SAFE.decode(&raw)) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) => return fcm_config_error(&error.to_string()),
            }
        };
        let parsed: serde_json::Value = match serde_json::from_str(&json_text) {
            Ok(value) => value,
            Err(error) => return fcm_config_error(&error.to_string()),
        };
        if let Some(object) = parsed.as_object()
            && let (Some(project), Some(email), Some(key)) = (
                service_account_field(object, "project_id", "projectId"),
                service_account_field(object, "client_email", "clientEmail"),
                service_account_field(object, "private_key", "privateKey"),
            )
        {
            return FcmConfig::Ready(FcmServiceAccount {
                project_id: project,
                client_email: email,
                private_key_pem: normalize_firebase_private_key(&key),
            });
        }
        // TS returns null from the JSON reader here and falls through.
    }

    let (Some(project), Some(email), Some(key)) = (
        project_id.and_then(trimmed_string),
        client_email.and_then(trimmed_string),
        private_key.and_then(trimmed_string),
    ) else {
        return FcmConfig::Missing;
    };
    FcmConfig::Ready(FcmServiceAccount {
        project_id: project,
        client_email: email,
        private_key_pem: normalize_firebase_private_key(&key),
    })
}

impl FcmServiceAccount {
    pub fn from_env() -> FcmConfig {
        let read = |name: &str| std::env::var(name).ok();
        fcm_service_account_from_values(
            read("FIREBASE_SERVICE_ACCOUNT_JSON").as_deref(),
            read("FIREBASE_PROJECT_ID").as_deref(),
            read("FIREBASE_CLIENT_EMAIL").as_deref(),
            read("FIREBASE_PRIVATE_KEY").as_deref(),
        )
    }
}

fn parse_rsa_private_key(pem: &str) -> Result<rsa::RsaPrivateKey, PushDeliveryError> {
    // Firebase service-account keys are PKCS#8 ("BEGIN PRIVATE KEY"); the
    // PKCS#1 ("BEGIN RSA PRIVATE KEY") spelling is accepted as a fallback,
    // matching what firebase-admin's cert() accepts.
    rsa::RsaPrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| {
            use rsa::pkcs1::DecodeRsaPrivateKey;
            rsa::RsaPrivateKey::from_pkcs1_pem(pem)
        })
        .map_err(|_| PushDeliveryError::InvalidServiceAccount)
}

/// google-auth-library service-account JWT for the OAuth2 token exchange:
/// RS256, `iss`/`sub` = client email, `aud` = token endpoint,
/// `scope` = firebase.messaging, `[iat, iat + 3600]`.
pub fn build_fcm_oauth_jwt(
    account: &FcmServiceAccount,
    now_seconds: u64,
) -> Result<String, PushDeliveryError> {
    let private_key = parse_rsa_private_key(&account.private_key_pem)?;
    let signing_key = rsa::pkcs1v15::SigningKey::<Sha256>::new(private_key);
    let header = r#"{"alg":"RS256","typ":"JWT"}"#;
    let claims = format!(
        "{{\"iss\":{},\"scope\":{},\"aud\":{},\"exp\":{},\"iat\":{},\"sub\":{}}}",
        serde_json::to_string(&account.client_email).unwrap_or_default(),
        serde_json::to_string(FCM_SCOPE).unwrap_or_default(),
        serde_json::to_string(FCM_OAUTH_TOKEN_URL).unwrap_or_default(),
        now_seconds.saturating_add(3600),
        now_seconds,
        serde_json::to_string(&account.client_email).unwrap_or_default(),
    );
    let signing_input = format!(
        "{}.{}",
        b64url_encode(header.as_bytes()),
        b64url_encode(claims.as_bytes())
    );
    let signature: rsa::pkcs1v15::Signature = signing_key.sign(signing_input.as_bytes());
    let signature_bytes = signature.to_bytes();
    Ok(format!(
        "{signing_input}.{}",
        b64url_encode(&signature_bytes)
    ))
}

/// The OAuth2 form POST google-auth-library makes for a service-account
/// JWT assertion (`grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`).
pub fn build_fcm_oauth_token_request(assertion_jwt: &str) -> BuiltHttpRequest {
    BuiltHttpRequest {
        url: FCM_OAUTH_TOKEN_URL.to_owned(),
        headers: vec![(
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        )],
        body: format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion_jwt}"
        )
        .into_bytes(),
    }
}

/// Parse the OAuth2 token reply. Any failure (non-2xx, malformed JSON,
/// missing `access_token`) collapses to TS's `fcm_failed` fallback: the
/// google-auth-library errors that reach TS's `readFcmErrorCode` here have
/// no firebase `messaging/…` code.
pub fn parse_fcm_access_token(status: u16, body: &str) -> Result<String, String> {
    if !(200..=299).contains(&status) {
        return Err(FCM_FAILED.to_owned());
    }
    let parsed: serde_json::Value =
        serde_json::from_str(body).map_err(|_| FCM_FAILED.to_owned())?;
    parsed
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| FCM_FAILED.to_owned())
}

/// FCM HTTP v1 `messages:send` request with the exact message shape TS
/// builds for firebase-admin `messaging.send`. The caller attaches the
/// `Authorization: Bearer …` header from the OAuth2 exchange.
pub fn build_fcm_message_request(
    account: &FcmServiceAccount,
    token: &str,
    title: &str,
    body: &str,
    notification_id: &str,
    url: &str,
) -> BuiltHttpRequest {
    let payload = serde_json::json!({
        "message": {
            "token": token,
            "notification": {"title": title, "body": body},
            "data": {"notificationId": notification_id, "url": url},
            "android": {
                "priority": "high",
                "notification": {"tag": notification_id},
            },
        }
    });
    BuiltHttpRequest {
        url: format!(
            "https://fcm.googleapis.com/v1/projects/{}/messages:send",
            account.project_id
        ),
        headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
        body: payload.to_string().into_bytes(),
    }
}

/// firebase-admin server->client messaging code map
/// (`MESSAGING_SERVER_TO_CLIENT_CODE` inlined to the client codes it
/// resolves to), so classified codes match what TS returns.
fn fcm_client_code(server_code: &str) -> &'static str {
    match server_code {
        "InvalidParameters" | "INVALID_ARGUMENT" => "messaging/invalid-argument",
        "MismatchSenderId" | "SENDER_ID_MISMATCH" | "PERMISSION_DENIED" => {
            "messaging/mismatched-credential"
        }
        "Unavailable" | "UNAVAILABLE" => "messaging/server-unavailable",
        "InternalServerError" | "INTERNAL" => "messaging/internal-error",
        "InvalidRegistration" => "messaging/invalid-registration-token",
        "NotRegistered" | "UNREGISTERED" | "NOT_FOUND" => {
            "messaging/registration-token-not-registered"
        }
        "InvalidPackageName" => "messaging/invalid-package-name",
        "MessageTooBig" => "messaging/payload-size-limit-exceeded",
        "InvalidDataKey" => "messaging/invalid-data-payload-key",
        "InvalidTtl" => "messaging/invalid-options",
        "DeviceMessageRateExceeded" => "messaging/device-message-rate-exceeded",
        "TopicsMessageRateExceeded" => "messaging/topics-message-rate-exceeded",
        "RESOURCE_EXHAUSTED" | "QUOTA_EXCEEDED" => "messaging/message-rate-exceeded",
        "InvalidApnsCredential"
        | "APNS_AUTH_ERROR"
        | "UNAUTHENTICATED"
        | "THIRD_PARTY_AUTH_ERROR" => "messaging/third-party-auth-error",
        _ => "messaging/unknown-error",
    }
}

/// firebase-admin `createFirebaseError` mapping for an HTTP v1 reply:
/// JSON errors resolve through the FcmError detail / gRPC status string,
/// non-JSON replies map by HTTP status. TS's `readFcmErrorCode` then
/// surfaces the resulting `messaging/…` code verbatim.
pub fn classify_fcm_response(status: u16, body: &str) -> Option<String> {
    if (200..=299).contains(&status) {
        return None;
    }
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(error) = parsed.get("error")
    {
        let server_code: Option<String> = if let Some(text) = error.as_str() {
            Some(text.to_owned())
        } else {
            error
                .get("details")
                .and_then(serde_json::Value::as_array)
                .and_then(|details| {
                    details.iter().find_map(|detail| {
                        (detail.get("@type").and_then(serde_json::Value::as_str)
                            == Some("type.googleapis.com/google.firebase.fcm.v1.FcmError"))
                        .then(|| detail.get("errorCode"))
                        .and_then(|code| code.and_then(serde_json::Value::as_str))
                        .map(ToOwned::to_owned)
                    })
                })
                .or_else(|| {
                    error
                        .get("status")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned)
                })
                .or_else(|| {
                    error
                        .get("message")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned)
                })
        };
        return Some(
            server_code
                .as_deref()
                .map(fcm_client_code)
                .unwrap_or("messaging/unknown-error")
                .to_owned(),
        );
    }
    Some(
        match status {
            400 => "messaging/invalid-argument",
            401 | 403 => "messaging/authentication-error",
            500 => "messaging/internal-error",
            503 => "messaging/server-unavailable",
            _ => "messaging/unknown-error",
        }
        .to_owned(),
    )
}
