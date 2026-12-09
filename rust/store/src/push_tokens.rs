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
//! * No secret at all: production (`NODE_ENV=production`) fails closed;
//!   outside production the dev-only `plain.<base64url>` marker fallback is
//!   stored, and `plain.` rows keep decrypting even once a secret exists.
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

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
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
    /// `NODE_ENV=production` and no encryption secret is configured (TS throw).
    NoSecretInProduction,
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
            Self::NoSecretInProduction => {
                "push-subscription-crypto: no encryption secret configured"
            }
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
            production: std::env::var("NODE_ENV").is_ok_and(|value| value == "production"),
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
        let Some(secret) = self.push_candidate() else {
            if self.production {
                return Err(PushCryptoError::NoSecretInProduction);
            }
            return Ok(format!("plain.{}", URL_SAFE_NO_PAD.encode(json.as_bytes())));
        };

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
