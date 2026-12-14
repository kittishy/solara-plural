//! PluralKit member sync: planning (`lib/integrations/member-sync-core.js`),
//! persisted integration tokens (`lib/integrations/token-crypto.ts`), and the
//! import-side database application (member upserts, external links, front
//! sync) from `app/api/integrations/member-sync/route.ts`.
//!
//! Token storage mirrors `token-crypto.ts` exactly: AES-256-GCM with HKDF-
//! SHA256 `v2` payloads (`v2.<iv>.<tag>.<data>`, base64url without padding)
//! keyed primarily by `INTEGRATIONS_TOKEN_SECRET` (falling back to
//! `NEXTAUTH_SECRET` outside production), and legacy `v1.` rows keyed by
//! plain SHA-256 of any configured legacy secret. All queries are
//! parameterized and owner-scoped: `system_id` always comes from the caller
//! (the authenticated session in the HTTP layer), never from a payload.

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDateTime;
use hkdf::Hkdf;
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use thiserror::Error;
use uuid::Uuid;

pub const PROVIDER_PLURALKIT: &str = "pluralkit";

const TOKEN_V2_SALT: &[u8] = b"solara-plural.integration-token.salt.v2";
const TOKEN_V2_INFO: &[u8] = b"solara-plural.integration-token.v2";

/// Errors from the sync store: the TS 409 link-conflict, token crypto, and
/// database failures (including missing integration tables, which the HTTP
/// layer maps to the TS 503 readiness message).
#[derive(Debug, Error)]
pub enum MemberSyncError {
    #[error("This sync found conflicting existing integration links. Nothing was changed.")]
    ConflictingLinks,
    #[error(transparent)]
    Crypto(#[from] IntegrationCryptoError),
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

/// Whether a database error is the TS `isMissingIntegrationSchemaError` case
/// (SQLite `no such table: member_external_links|system_integrations`; the
/// PostgreSQL wording is `relation "..." does not exist`).
pub fn is_missing_integration_schema(error: &sqlx::Error) -> bool {
    let message = error.to_string();
    (message.contains("member_external_links") || message.contains("system_integrations"))
        && (message.contains("does not exist") || message.contains("no such table"))
}

/// Integration-token crypto failures, mirroring `token-crypto.ts` throws.
#[derive(Debug, Error)]
pub enum IntegrationCryptoError {
    #[error("INTEGRATIONS_TOKEN_SECRET is required for integration token encryption.")]
    NoPrimarySecret,
    #[error("Invalid encrypted integration token format.")]
    InvalidFormat,
    #[error("Invalid encrypted integration token format.")]
    DecryptFailed,
}

/// Secret candidates for integration-token crypto, pre-trimmed like the TS
/// `process.env.X?.trim()` reads. Build one from the process environment
/// with [`IntegrationTokenSecrets::from_env`]; tests construct it directly.
#[derive(Debug, Clone, Default)]
pub struct IntegrationTokenSecrets {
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

impl IntegrationTokenSecrets {
    /// Read every candidate from the environment, mirroring how the TS
    /// module re-reads `process.env` on each encrypt/decrypt call.
    pub fn from_env() -> Self {
        Self {
            integrations_token_secret: trimmed_env("INTEGRATIONS_TOKEN_SECRET"),
            integrations_legacy_token_secret: trimmed_env("INTEGRATIONS_LEGACY_TOKEN_SECRET"),
            nextauth_secret: trimmed_env("NEXTAUTH_SECRET"),
            production: std::env::var("NODE_ENV").is_ok_and(|value| value == "production")
                || std::env::var("VERCEL_ENV").is_ok(),
        }
    }

    /// Convenience for a single explicit integration secret (tests / local
    /// wiring).
    pub fn from_integration_secret(secret: &str) -> Self {
        Self {
            integrations_token_secret: Some(secret.to_owned()),
            ..Self::default()
        }
    }

    /// TS `readPrimarySecret()`: integrations secret, else the auth secret
    /// outside production, else an error.
    fn primary(&self) -> Result<&str, IntegrationCryptoError> {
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
        Err(IntegrationCryptoError::NoPrimarySecret)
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

    /// Mirror `encryptIntegrationToken`: always a fresh `v2` payload.
    pub fn encrypt_integration_token(&self, token: &str) -> Result<String, IntegrationCryptoError> {
        let secret = self.primary()?;
        let key = hkdf_key(secret, TOKEN_V2_SALT, TOKEN_V2_INFO);
        // 12 fresh IV bytes per message, from the OS RNG (same source the
        // id generation relies on, as in `push_tokens`).
        let iv_bytes = Uuid::new_v4().into_bytes();
        let mut iv = [0u8; 12];
        iv.copy_from_slice(&iv_bytes[..12]);
        let (ciphertext, tag) = aes256_gcm_encrypt(&key, &iv, token.as_bytes());
        Ok(format!(
            "v2.{}.{}.{}",
            URL_SAFE_NO_PAD.encode(iv),
            URL_SAFE_NO_PAD.encode(tag),
            URL_SAFE_NO_PAD.encode(ciphertext)
        ))
    }

    /// Mirror `decryptIntegrationToken`: `v2` via the primary secret only,
    /// `v1` via any legacy secret, anything else rejected.
    pub fn decrypt_integration_token(
        &self,
        payload: &str,
    ) -> Result<String, IntegrationCryptoError> {
        let parts: Vec<&str> = payload.split('.').collect();
        let (Some(&iv_b64), Some(&tag_b64), Some(&data_b64)) =
            (parts.get(1), parts.get(2), parts.get(3))
        else {
            return Err(IntegrationCryptoError::InvalidFormat);
        };
        if iv_b64.is_empty() || tag_b64.is_empty() || data_b64.is_empty() {
            return Err(IntegrationCryptoError::InvalidFormat);
        }
        match parts.first().copied().unwrap_or_default() {
            "v2" => {
                let secret = self.primary()?;
                let key = hkdf_key(secret, TOKEN_V2_SALT, TOKEN_V2_INFO);
                decrypt_with_key_b64(iv_b64, tag_b64, data_b64, &key)
            }
            "v1" => {
                for secret in self.legacy_secrets() {
                    // TS `getV1EncryptionKey`: plain SHA-256 of the secret.
                    let key: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
                    if let Ok(plain) = decrypt_with_key_b64(iv_b64, tag_b64, data_b64, &key) {
                        return Ok(plain);
                    }
                }
                Err(IntegrationCryptoError::InvalidFormat)
            }
            _ => Err(IntegrationCryptoError::InvalidFormat),
        }
    }
}

/// Encrypt with secrets read from the process environment (TS entry point).
pub fn encrypt_integration_token(token: &str) -> Result<String, IntegrationCryptoError> {
    IntegrationTokenSecrets::from_env().encrypt_integration_token(token)
}

/// Decrypt with secrets read from the process environment (TS entry point).
pub fn decrypt_integration_token(payload: &str) -> Result<String, IntegrationCryptoError> {
    IntegrationTokenSecrets::from_env().decrypt_integration_token(payload)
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
) -> Result<Vec<u8>, IntegrationCryptoError> {
    if iv.len() != 12 || tag.len() != 16 {
        return Err(IntegrationCryptoError::InvalidFormat);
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
        .map_err(|_| IntegrationCryptoError::DecryptFailed)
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
) -> Result<String, IntegrationCryptoError> {
    let iv = decode_base64url(iv_b64).map_err(|_| IntegrationCryptoError::InvalidFormat)?;
    let tag = decode_base64url(tag_b64).map_err(|_| IntegrationCryptoError::InvalidFormat)?;
    let data = decode_base64url(data_b64).map_err(|_| IntegrationCryptoError::InvalidFormat)?;
    let plain = aes256_gcm_decrypt(key, &iv, &tag, &data)?;
    String::from_utf8(plain).map_err(|_| IntegrationCryptoError::DecryptFailed)
}

/// TS `readPersistedToken`: the decrypted stored token for this system and
/// provider, or `None` when absent, empty, or undecryptable.
pub async fn read_persisted_token(
    pool: &PgPool,
    secrets: &IntegrationTokenSecrets,
    system_id: &str,
    provider: &str,
) -> Result<Option<String>, MemberSyncError> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT encrypted_token FROM system_integrations
         WHERE system_id = $1 AND provider = $2 LIMIT 1",
    )
    .bind(system_id)
    .bind(provider)
    .fetch_optional(pool)
    .await?;
    let Some((encrypted,)) = row.filter(|(encrypted,)| !encrypted.is_empty()) else {
        return Ok(None);
    };
    Ok(secrets.decrypt_integration_token(&encrypted).ok())
}

/// TS `upsertPersistedToken`: encrypt and store under `(system_id, provider)`.
pub async fn upsert_persisted_token(
    pool: &PgPool,
    secrets: &IntegrationTokenSecrets,
    system_id: &str,
    provider: &str,
    token: &str,
) -> Result<(), MemberSyncError> {
    let encrypted = secrets.encrypt_integration_token(token)?;
    let id = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO system_integrations (id, system_id, provider, encrypted_token, created_at, updated_at)
         VALUES ($1, $2, $3, $4, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
         ON CONFLICT (system_id, provider) DO UPDATE SET
             encrypted_token = EXCLUDED.encrypted_token,
             updated_at = EXCLUDED.updated_at",
    )
    .bind(&id)
    .bind(system_id)
    .bind(provider)
    .bind(&encrypted)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Small ports from `lib/integrations/pluralkit-api.js`
// ---------------------------------------------------------------------------

/// Mirror `asArray`: an array as-is, else a record's `data`/`results` array.
pub fn as_array(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        Value::Object(object) => match object.get("data").or_else(|| object.get("results")) {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Mirror `readRetryAfter` over a parsed PluralKit body.
pub fn read_retry_after(value: &Value) -> Option<String> {
    let object = value.as_object()?;
    let retry = object.get("retry_after")?.as_f64()?;
    if !retry.is_finite() {
        return None;
    }
    if retry >= 1000.0 {
        Some(format!("{} seconds", (retry / 1000.0).ceil() as i64))
    } else if retry.fract() == 0.0 {
        Some(format!("{} ms", retry as i64))
    } else {
        Some(format!("{retry} ms"))
    }
}

/// Mirror `readRemoteMessage`: a trimmed string body, or the first
/// non-nullish `message`/`error`/`msg` string field, capped at 240 chars.
pub fn read_remote_message(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        let trimmed = solara_domain::trim_js(text);
        return (!trimmed.is_empty()).then(|| trimmed.chars().take(240).collect());
    }
    let object = value.as_object()?;
    for key in ["message", "error", "msg"] {
        match object.get(key) {
            Some(Value::Null) | None => continue,
            Some(Value::String(text)) => {
                let trimmed = solara_domain::trim_js(text);
                return (!trimmed.is_empty()).then(|| trimmed.chars().take(240).collect());
            }
            Some(_) => return None,
        }
    }
    None
}

/// Mirror `readId`: the first key holding a non-blank string, trimmed.
pub fn read_id(value: &Value, keys: &[&str]) -> Option<String> {
    let object = value.as_object()?;
    for key in keys {
        if let Some(text) = object.get(*key).and_then(Value::as_str) {
            let trimmed = solara_domain::trim_js(text);
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// UTC naive timestamp used for PluralKit front start times (the
/// `front_entries.started_at` column is `timestamp` without time zone).
pub type FrontTimestamp = NaiveDateTime;

/// Parsed PluralKit fronters, mirroring `parsePluralKitFronters`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedFronters {
    pub external_ids: Vec<String>,
    pub started_at: Option<NaiveDateTime>,
}

/// Mirror `parsePluralKitFronters`: member ids (`uuid` preferred over `id`)
/// de-duplicated in order, plus the switch timestamp when parseable.
pub fn parse_pluralkit_fronters(raw: &Value) -> ParsedFronters {
    if raw.is_null() {
        return ParsedFronters::default();
    }
    let member_records = match raw.as_object().and_then(|object| object.get("members")) {
        Some(Value::Array(items)) => items.clone(),
        _ => as_array(raw),
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut external_ids = Vec::new();
    for record in &member_records {
        let Some(id) = read_id(record, &["uuid", "id"]) else {
            continue;
        };
        if seen.insert(id.clone()) {
            external_ids.push(id);
        }
    }
    let started_at = raw
        .as_object()
        .and_then(|object| object.get("timestamp"))
        .and_then(Value::as_str)
        .and_then(clean_string_str)
        .and_then(|text| parse_remote_timestamp(&text));
    ParsedFronters {
        external_ids,
        started_at,
    }
}

fn parse_remote_timestamp(text: &str) -> Option<NaiveDateTime> {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(parsed.naive_utc());
    }
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.fZ")
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok())
}

// ---------------------------------------------------------------------------
// Normalization ports from `member-sync-core.js`
// ---------------------------------------------------------------------------

fn is_js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}'
}

/// Base letter for characters with a canonical NFD decomposition into an
/// ASCII/Greek/Cyrillic base plus combining marks in U+0300..=U+036F (the
/// range TS strips). Full NFD would need a Unicode-normalization dependency
/// this crate does not have; the Latin/Greek/Cyrillic ranges below cover the
/// accented names dedupe is meant to fold, and combining marks already
/// present in the input are stripped by the caller. (Same table as the
/// private one in `import.rs`.)
fn decomposed_base(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{00c0}'..='\u{00c5}' => "A",
        '\u{00c7}' => "C",
        '\u{00c8}'..='\u{00cb}' => "E",
        '\u{00cc}'..='\u{00cf}' => "I",
        '\u{00d1}' => "N",
        '\u{00d2}'..='\u{00d6}' => "O",
        '\u{00d9}'..='\u{00dc}' => "U",
        '\u{00dd}' => "Y",
        '\u{00e0}'..='\u{00e5}' => "a",
        '\u{00e7}' => "c",
        '\u{00e8}'..='\u{00eb}' => "e",
        '\u{00ec}'..='\u{00ef}' => "i",
        '\u{00f1}' => "n",
        '\u{00f2}'..='\u{00f6}' => "o",
        '\u{00f9}'..='\u{00fc}' => "u",
        '\u{00fd}' | '\u{00ff}' => "y",
        '\u{0100}'..='\u{0105}' => "A",
        '\u{0106}'..='\u{010d}' => "C",
        '\u{010e}'..='\u{010f}' => "D",
        '\u{0112}'..='\u{011b}' => "E",
        '\u{011c}'..='\u{011f}' => "G",
        '\u{0124}'..='\u{0125}' => "H",
        '\u{0128}'..='\u{012d}' | '\u{0130}' => "I",
        '\u{0134}'..='\u{0135}' => "J",
        '\u{0136}'..='\u{0137}' => "K",
        '\u{0139}'..='\u{0140}' => "L",
        '\u{0143}'..='\u{0148}' => "N",
        '\u{014c}'..='\u{0151}' => "O",
        '\u{0154}'..='\u{0159}' => "R",
        '\u{015a}'..='\u{015b}' | '\u{0218}'..='\u{0219}' => "S",
        '\u{0162}'..='\u{0165}' | '\u{021a}'..='\u{021b}' => "T",
        '\u{0168}'..='\u{0173}' => "U",
        '\u{0174}'..='\u{0178}' => "Y",
        '\u{0179}'..='\u{017e}' => "Z",
        '\u{0386}' => "\u{0391}",
        '\u{0388}' => "\u{0395}",
        '\u{0389}' => "\u{0397}",
        '\u{038a}' | '\u{03aa}' => "\u{0399}",
        '\u{038c}' => "\u{039f}",
        '\u{038e}' | '\u{03ab}' => "\u{03a5}",
        '\u{038f}' => "\u{03a9}",
        '\u{03ac}' => "\u{03b1}",
        '\u{03ad}' => "\u{03b5}",
        '\u{03ae}' => "\u{03b7}",
        '\u{03af}' | '\u{03b0}' => "\u{03b9}",
        '\u{03cc}' => "\u{03bf}",
        '\u{03cd}' | '\u{03cb}' => "\u{03c5}",
        '\u{03ce}' => "\u{03c9}",
        '\u{0400}' => "\u{0415}",
        '\u{040d}' => "\u{0418}",
        '\u{040e}' => "\u{0423}",
        '\u{0450}' => "\u{0435}",
        '\u{045d}' => "\u{0438}",
        '\u{045e}' => "\u{0443}",
        _ => return None,
    })
}

/// Mirror `normalizeBase`: strip diacritics, lowercase, collapse whitespace
/// runs to one space, trim.
pub fn normalize_base(input: &str) -> String {
    let mut decomposed = String::with_capacity(input.len());
    for c in input.chars() {
        if ('\u{0300}'..='\u{036f}').contains(&c) {
            continue;
        }
        match decomposed_base(c) {
            Some(base) => decomposed.push_str(base),
            None => decomposed.push(c),
        }
    }
    let lowered = decomposed.to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut pending_space = false;
    for c in lowered.chars() {
        if is_js_whitespace(c) {
            if !out.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    out
}

fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let normalized = normalize_base(value?);
    (!normalized.is_empty()).then_some(normalized)
}

/// TS `cleanString`: a trimmed non-empty string, else `None`.
fn clean_string_str(value: &str) -> Option<String> {
    let trimmed = solara_domain::trim_js(value);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn clean_string_value(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).and_then(clean_string_str)
}

/// Mirror `coerceTags`: arrays keep untrimmed non-blank strings; a string is
/// parsed as JSON (non-array JSON is `[]`), falling back to a comma split.
pub fn coerce_tags(raw: Option<&Value>) -> Vec<String> {
    let keep = |items: &[Value]| -> Vec<String> {
        items
            .iter()
            .filter_map(Value::as_str)
            .filter(|tag| !solara_domain::trim_js(tag).is_empty())
            .map(str::to_owned)
            .collect()
    };
    match raw {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => keep(items),
        Some(Value::String(text)) => {
            let trimmed = solara_domain::trim_js(text);
            if trimmed.is_empty() {
                return Vec::new();
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(Value::Array(items)) => keep(&items),
                Ok(_) => Vec::new(),
                Err(_) => trimmed
                    .split(',')
                    .map(solara_domain::trim_js)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_owned)
                    .collect(),
            }
        }
        Some(_) => Vec::new(),
    }
}

/// Mirror `parseStoredTags`: a JSON array string, string items only; any
/// malformed or non-array value yields `[]` (no comma fallback).
pub fn parse_stored_tags(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.filter(|text| !text.is_empty()) else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Mirror `normalizeTags`: normalized, de-duplicated, sorted.
fn normalize_tags_list(tags: &[String]) -> Vec<String> {
    let mut unique = BTreeSet::new();
    for tag in tags {
        let normalized = normalize_base(tag);
        if !normalized.is_empty() {
            unique.insert(normalized);
        }
    }
    unique.into_iter().collect()
}

/// Mirror `normalizeColor`: `#rrggbb` lowercase, else `None`.
pub fn normalize_color(value: Option<&str>) -> Option<String> {
    let value = clean_string_str(value?)?;
    let without_hash = value.strip_prefix('#').unwrap_or(&value);
    let valid = without_hash.len() == 6 && without_hash.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| format!("#{}", without_hash.to_lowercase()))
}

/// Mirror `normalizeUrl` without a URL parser dependency: image data URLs
/// pass through; otherwise an `http(s):` scheme with a non-empty remainder
/// and no whitespace is accepted (TS also tolerates the schemeless-slash
/// `https:host` spelling via `new URL`).
pub fn normalize_url(value: Option<&str>) -> Option<String> {
    let cleaned = clean_string_str(value?)?;
    let lower = cleaned.to_lowercase();
    for kind in ["jpeg", "jpg", "png", "webp"] {
        if lower.starts_with(&format!("data:image/{kind};base64,")) {
            return Some(cleaned);
        }
    }
    if cleaned
        .chars()
        .any(|c| is_js_whitespace(c) || c.is_control())
    {
        return None;
    }
    let (scheme, rest) = cleaned.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    if rest.is_empty() {
        return None;
    }
    if let Some(authority) = rest.strip_prefix("//") {
        let host = authority.split(['/', '?', '#']).next().unwrap_or_default();
        if host.is_empty() {
            return None;
        }
    }
    Some(cleaned)
}

/// JS `Boolean(value)` truthiness for the `isArchived` coercion.
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && n.is_finite()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

// ---------------------------------------------------------------------------
// Sync options, external members, planning
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DedupeMode {
    Smart,
    Strict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverrideFields {
    pub name: bool,
    pub pronouns: bool,
    pub description: bool,
    pub avatar_url: bool,
    pub color: bool,
    pub role: bool,
    pub tags: bool,
    pub notes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOptions {
    pub import_new_members: bool,
    pub update_existing_members: bool,
    pub dedupe_mode: DedupeMode,
    pub override_fields: OverrideFields,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            import_new_members: true,
            update_existing_members: true,
            dedupe_mode: DedupeMode::Smart,
            override_fields: OverrideFields::default(),
        }
    }
}

fn option_bool(value: Option<&Value>, fallback: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(fallback)
}

/// Mirror `sanitizeSyncOptions` over the raw `options` JSON value.
pub fn sanitize_sync_options(input: Option<&Value>) -> SyncOptions {
    let source = input.and_then(Value::as_object);
    let overrides = source
        .and_then(|object| object.get("overrideFields"))
        .and_then(Value::as_object);
    let get = |key: &str| source.and_then(|object| object.get(key));
    let over = |key: &str| overrides.and_then(|object| object.get(key));
    let avatar = match over("avatarUrl") {
        Some(flag @ Value::Bool(_)) => Some(flag.clone()),
        _ => over("avatar").cloned(),
    };
    SyncOptions {
        import_new_members: option_bool(get("importNewMembers"), true),
        update_existing_members: option_bool(get("updateExistingMembers"), true),
        dedupe_mode: if get("dedupeMode").and_then(Value::as_str) == Some("strict") {
            DedupeMode::Strict
        } else {
            DedupeMode::Smart
        },
        override_fields: OverrideFields {
            name: option_bool(over("name"), false),
            pronouns: option_bool(over("pronouns"), false),
            description: option_bool(over("description"), false),
            avatar_url: avatar.as_ref().and_then(Value::as_bool).unwrap_or(false),
            color: option_bool(over("color"), false),
            role: option_bool(over("role"), false),
            tags: option_bool(over("tags"), false),
            notes: option_bool(over("notes"), false),
        },
    }
}

/// A normalized external member (the output of TS `normalizeExternalMember`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalMember {
    pub provider: Option<String>,
    pub external_id: Option<String>,
    pub external_secondary_id: Option<String>,
    pub external_plural_kit_id: Option<String>,
    pub name: Option<String>,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    pub is_archived: bool,
    pub metadata: Map<String, Value>,
}

/// Mirror `normalizeExternalMember` over a camelCase external-member object.
pub fn normalize_external_member(raw: &Value) -> ExternalMember {
    let get = |key: &str| raw.as_object().and_then(|object| object.get(key));
    ExternalMember {
        provider: get("provider").and_then(Value::as_str).map(str::to_owned),
        external_id: clean_string_value(get("externalId")),
        external_secondary_id: clean_string_value(get("externalSecondaryId")),
        external_plural_kit_id: clean_string_value(get("externalPluralKitId")),
        name: clean_string_value(get("name")),
        pronouns: clean_string_value(get("pronouns")),
        avatar_url: normalize_url(get("avatarUrl").and_then(Value::as_str)),
        description: clean_string_value(get("description")),
        color: normalize_color(get("color").and_then(Value::as_str)),
        role: clean_string_value(get("role")),
        tags: coerce_tags(get("tags")),
        notes: clean_string_value(get("notes")),
        is_archived: js_truthy(get("isArchived")),
        metadata: get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Mirror `mapPluralKitMember` over a raw PluralKit v2 member object. The
/// PluralKit mapping never carries tags, role, or notes.
pub fn map_pluralkit_member(raw: &Value) -> ExternalMember {
    let get = |key: &str| raw.as_object().and_then(|object| object.get(key));
    let id = clean_string_value(get("uuid")).or_else(|| clean_string_value(get("id")));
    let short_id = clean_string_value(get("id"));
    let display_name = clean_string_value(get("display_name"));
    let name = display_name
        .clone()
        .or_else(|| clean_string_value(get("name")));
    let avatar_raw = match get("avatar_url") {
        Some(Value::Null) | None => get("webhook_avatar_url"),
        present => present,
    };
    let mut metadata = Map::new();
    if let Some(short) = &short_id {
        metadata.insert("shortId".to_owned(), Value::String(short.clone()));
    }
    if let Some(uuid) = clean_string_value(get("uuid")) {
        metadata.insert("uuid".to_owned(), Value::String(uuid));
    }
    if let Some(display) = &display_name {
        metadata.insert("displayName".to_owned(), Value::String(display.clone()));
    }
    if let Some(birthday) = clean_string_value(get("birthday")) {
        metadata.insert("birthday".to_owned(), Value::String(birthday));
    }
    ExternalMember {
        provider: Some(PROVIDER_PLURALKIT.to_owned()),
        external_id: id.clone(),
        external_secondary_id: short_id.filter(|short| Some(short) != id.as_ref()),
        external_plural_kit_id: None,
        name,
        pronouns: clean_string_value(get("pronouns")),
        avatar_url: normalize_url(avatar_raw.and_then(Value::as_str)),
        description: clean_string_value(get("description")),
        color: normalize_color(get("color").and_then(Value::as_str)),
        role: None,
        tags: Vec::new(),
        notes: None,
        is_archived: false,
        metadata,
    }
}

/// Mirror the route's `isExternalMember` filter for mapped PluralKit rows.
pub fn is_external_member(member: &ExternalMember) -> bool {
    member.provider.as_deref() == Some(PROVIDER_PLURALKIT)
        && member
            .external_id
            .as_deref()
            .is_some_and(|id| !solara_domain::trim_js(id).is_empty())
        && member
            .name
            .as_deref()
            .is_some_and(|name| !solara_domain::trim_js(name).is_empty())
}

/// One stored member row (all columns the sync paths read).
#[derive(Debug, Clone, FromRow)]
pub struct ExistingMember {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Option<String>,
    pub notes: Option<String>,
    pub is_archived: i32,
}

/// One stored external-link row.
#[derive(Debug, Clone, FromRow)]
pub struct ExistingLink {
    pub id: String,
    pub system_id: String,
    pub member_id: String,
    pub provider: String,
    pub external_id: String,
    pub external_secondary_id: Option<String>,
    pub external_name: Option<String>,
    pub metadata: Option<String>,
}

/// Load this system's members (the TS route selects all of them).
pub async fn load_members(
    pool: &PgPool,
    system_id: &str,
) -> Result<Vec<ExistingMember>, MemberSyncError> {
    let rows = sqlx::query_as(
        "SELECT id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived
         FROM members WHERE system_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Load this system's external links.
pub async fn load_links(
    pool: &PgPool,
    system_id: &str,
) -> Result<Vec<ExistingLink>, MemberSyncError> {
    let rows = sqlx::query_as(
        "SELECT id, system_id, member_id, provider, external_id, external_secondary_id, external_name, metadata
         FROM member_external_links WHERE system_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    Create,
    Update,
    Link,
    Skip,
    Unchanged,
}

impl SyncAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Link => "link",
            Self::Skip => "skip",
            Self::Unchanged => "unchanged",
        }
    }
}

/// The member payload of a `create` operation (`memberCreatePayload`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MemberCreatePayload {
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Option<String>,
    pub notes: Option<String>,
    pub is_archived: i32,
}

/// A field patch for an `update` operation. `None` means the field is not in
/// the patch; `Some(None)` sets it to NULL (TS patch object semantics).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MemberPatch {
    pub name: Option<Option<String>>,
    pub pronouns: Option<Option<String>>,
    pub avatar_url: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub color: Option<Option<String>>,
    pub role: Option<Option<String>>,
    pub tags: Option<Option<String>>,
    pub notes: Option<Option<String>>,
}

impl MemberPatch {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.pronouns.is_none()
            && self.avatar_url.is_none()
            && self.description.is_none()
            && self.color.is_none()
            && self.role.is_none()
            && self.tags.is_none()
            && self.notes.is_none()
    }
}

/// The external-link upsert payload of an operation (`buildLinkPayload`).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkPayload {
    pub provider: String,
    pub external_id: String,
    pub external_secondary_id: Option<String>,
    pub external_name: Option<String>,
    pub metadata: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncOperation {
    pub action: SyncAction,
    pub provider: Option<String>,
    pub external_id: Option<String>,
    pub external_secondary_id: Option<String>,
    pub name: Option<String>,
    pub reason: String,
    pub member_id: Option<String>,
    pub member: Option<MemberCreatePayload>,
    pub patch: Option<MemberPatch>,
    pub link: Option<LinkPayload>,
    pub changed_fields: Vec<String>,
}

/// The TS core `makeSummary` counts.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub fetched: usize,
    pub create: usize,
    pub update: usize,
    pub link: usize,
    pub skip: usize,
    pub unchanged: usize,
    pub skipped_reasons: BTreeMap<String, usize>,
}

#[derive(Debug, Clone)]
pub struct SyncPlan {
    pub operations: Vec<SyncOperation>,
    pub summary: ImportSummary,
}

struct NormalizedForMatch {
    name: String,
    pronouns: Option<String>,
    role: Option<String>,
    tags: Vec<String>,
}

fn normalize_existing_for_match(member: &ExistingMember) -> NormalizedForMatch {
    NormalizedForMatch {
        name: normalize_base(&member.name),
        pronouns: normalize_optional_text(member.pronouns.as_deref()),
        role: normalize_optional_text(member.role.as_deref()),
        tags: normalize_tags_list(&parse_stored_tags(member.tags.as_deref())),
    }
}

fn normalize_external_for_match(member: &ExternalMember) -> NormalizedForMatch {
    NormalizedForMatch {
        name: normalize_base(member.name.as_deref().unwrap_or_default()),
        pronouns: normalize_optional_text(member.pronouns.as_deref()),
        role: normalize_optional_text(member.role.as_deref()),
        tags: normalize_tags_list(&member.tags),
    }
}

fn score_smart_match(imported: &NormalizedForMatch, candidate: &NormalizedForMatch) -> (i32, i32) {
    let mut score = 0;
    let mut conflicts = 0;
    if let (Some(a), Some(b)) = (&imported.pronouns, &candidate.pronouns) {
        if a == b {
            score += 2;
        } else {
            conflicts += 1;
        }
    }
    if let (Some(a), Some(b)) = (&imported.role, &candidate.role) {
        if a == b {
            score += 2;
        } else {
            conflicts += 1;
        }
    }
    if !imported.tags.is_empty() && !candidate.tags.is_empty() {
        let candidate_tags: HashSet<&str> = candidate.tags.iter().map(String::as_str).collect();
        if imported
            .tags
            .iter()
            .any(|tag| candidate_tags.contains(tag.as_str()))
        {
            score += 1;
        } else {
            conflicts += 1;
        }
    }
    (score, conflicts)
}

fn is_smart_match(imported: &NormalizedForMatch, candidate: &NormalizedForMatch) -> bool {
    if imported.name.is_empty() || imported.name != candidate.name {
        return false;
    }
    let has_metadata =
        imported.pronouns.is_some() || imported.role.is_some() || !imported.tags.is_empty();
    if !has_metadata {
        return true;
    }
    let (score, conflicts) = score_smart_match(imported, candidate);
    !(conflicts > 0 && score == 0)
}

/// Mirror `findExistingMemberMatch`, returning an index into `existing` (or
/// the ambiguous flag) instead of the member object.
fn find_existing_member_match(
    external: &ExternalMember,
    existing: &[ExistingMember],
    options: &SyncOptions,
) -> (Option<usize>, bool) {
    let normalized_external = normalize_external_for_match(external);
    if normalized_external.name.is_empty() {
        return (None, false);
    }
    let candidates: Vec<usize> = existing
        .iter()
        .enumerate()
        .filter(|(_, member)| normalize_existing_for_match(member).name == normalized_external.name)
        .map(|(index, _)| index)
        .collect();
    if candidates.is_empty() {
        return (None, false);
    }
    if options.dedupe_mode == DedupeMode::Strict {
        return if candidates.len() == 1 {
            (candidates.first().copied(), false)
        } else {
            (None, true)
        };
    }
    if candidates.len() == 1 {
        return (candidates.first().copied(), false);
    }
    let mut best: Option<usize> = None;
    let mut best_score: i32 = -1;
    let mut tie = false;
    for candidate_index in candidates.iter().copied() {
        let normalized_candidate = normalize_existing_for_match(&existing[candidate_index]);
        if !is_smart_match(&normalized_external, &normalized_candidate) {
            continue;
        }
        let (score, _) = score_smart_match(&normalized_external, &normalized_candidate);
        if score > best_score {
            best = Some(candidate_index);
            best_score = score;
            tie = false;
        } else if score == best_score {
            tie = true;
        }
    }
    match best {
        None => (None, false),
        Some(index) => {
            if tie || (candidates.len() > 1 && best_score <= 0) {
                (None, true)
            } else {
                (Some(index), false)
            }
        }
    }
}

fn link_key(provider: &str, external_id: &str) -> String {
    format!("{provider}:{}", normalize_base(external_id))
}

struct LinkIndexes {
    by_provider_external: HashMap<String, usize>,
    pluralkit_by_any_id: HashMap<String, usize>,
}

fn build_link_indexes(links: &[ExistingLink]) -> LinkIndexes {
    let mut indexes = LinkIndexes {
        by_provider_external: HashMap::new(),
        pluralkit_by_any_id: HashMap::new(),
    };
    for (index, link) in links.iter().enumerate() {
        if link.provider.is_empty() || link.external_id.is_empty() || link.member_id.is_empty() {
            continue;
        }
        indexes
            .by_provider_external
            .insert(link_key(&link.provider, &link.external_id), index);
        if let Some(secondary) = &link.external_secondary_id
            && !secondary.is_empty()
        {
            indexes
                .by_provider_external
                .insert(link_key(&link.provider, secondary), index);
        }
        if link.provider == PROVIDER_PLURALKIT {
            indexes
                .pluralkit_by_any_id
                .insert(normalize_base(&link.external_id), index);
            if let Some(secondary) = &link.external_secondary_id
                && !secondary.is_empty()
            {
                indexes
                    .pluralkit_by_any_id
                    .insert(normalize_base(secondary), index);
            }
        }
    }
    indexes
}

/// Mirror `findLinkedMember`: `(member index, link index, matchedBy)`.
fn find_linked_member(
    external: &ExternalMember,
    indexes: &LinkIndexes,
    links: &[ExistingLink],
    existing_by_id: &HashMap<String, usize>,
) -> Option<(usize, usize, &'static str)> {
    let provider = external.provider.as_deref().unwrap_or_default();
    let external_id = external.external_id.as_deref().unwrap_or_default();
    let mut direct = indexes
        .by_provider_external
        .get(&link_key(provider, external_id))
        .copied();
    if direct.is_none()
        && let Some(secondary) = &external.external_secondary_id
    {
        direct = indexes
            .by_provider_external
            .get(&link_key(provider, secondary))
            .copied();
    }
    if let Some(link_index) = direct
        && let Some(&member_index) = existing_by_id.get(&links[link_index].member_id)
    {
        return Some((member_index, link_index, "external-link"));
    }
    let mut pk_ids: Vec<String> = Vec::new();
    if let Some(pk_id) = normalize_optional_text(external.external_plural_kit_id.as_deref()) {
        pk_ids.push(pk_id);
    }
    if external.provider.as_deref() == Some(PROVIDER_PLURALKIT)
        && let Some(pk_id) = normalize_optional_text(Some(external_id))
    {
        pk_ids.push(pk_id);
    }
    if let Some(pk_id) = normalize_optional_text(external.external_secondary_id.as_deref()) {
        pk_ids.push(pk_id);
    }
    for pk_id in pk_ids {
        if let Some(&link_index) = indexes.pluralkit_by_any_id.get(&pk_id)
            && let Some(&member_index) = existing_by_id.get(&links[link_index].member_id)
        {
            return Some((member_index, link_index, "cross-provider-link"));
        }
    }
    None
}

fn pick_field(
    existing: &Option<String>,
    incoming: &Option<String>,
    allow_override: bool,
) -> Option<String> {
    let incoming_empty = incoming.as_ref().is_none_or(|value| value.is_empty());
    if incoming_empty {
        return existing.clone();
    }
    if allow_override {
        return incoming.clone();
    }
    match existing {
        None => incoming.clone(),
        Some(value) if value.is_empty() => incoming.clone(),
        Some(value) => Some(value.clone()),
    }
}

fn pick_tags(
    existing: &Option<String>,
    incoming: &[String],
    allow_override: bool,
) -> Option<String> {
    // Incoming tags arrive coerced; re-apply the array-branch filter so the
    // patch computation matches `pickTags` on any caller-supplied list.
    let incoming: Vec<String> = incoming
        .iter()
        .filter(|tag| !solara_domain::trim_js(tag).is_empty())
        .cloned()
        .collect();
    if incoming.is_empty() {
        return existing.clone();
    }
    if allow_override {
        return Some(serde_json::to_string(&incoming).unwrap_or_default());
    }
    if parse_stored_tags(existing.as_deref()).is_empty() {
        return Some(serde_json::to_string(&incoming).unwrap_or_default());
    }
    existing.clone()
}

fn compute_member_patch(
    existing: &ExistingMember,
    external: &ExternalMember,
    overrides: &OverrideFields,
) -> (MemberPatch, Vec<String>) {
    let existing_name = Some(existing.name.clone());
    let candidates: [(&str, Option<String>); 8] = [
        (
            "name",
            pick_field(&existing_name, &external.name, overrides.name),
        ),
        (
            "pronouns",
            pick_field(&existing.pronouns, &external.pronouns, overrides.pronouns),
        ),
        (
            "avatarUrl",
            pick_field(
                &existing.avatar_url,
                &external.avatar_url,
                overrides.avatar_url,
            ),
        ),
        (
            "description",
            pick_field(
                &existing.description,
                &external.description,
                overrides.description,
            ),
        ),
        (
            "color",
            pick_field(&existing.color, &external.color, overrides.color),
        ),
        (
            "role",
            pick_field(&existing.role, &external.role, overrides.role),
        ),
        (
            "tags",
            pick_tags(&existing.tags, &external.tags, overrides.tags),
        ),
        (
            "notes",
            pick_field(&existing.notes, &external.notes, overrides.notes),
        ),
    ];
    let currents: [&Option<String>; 8] = [
        &existing_name,
        &existing.pronouns,
        &existing.avatar_url,
        &existing.description,
        &existing.color,
        &existing.role,
        &existing.tags,
        &existing.notes,
    ];
    let mut patch = MemberPatch::default();
    let mut changed = Vec::new();
    for ((field, next), current) in candidates.into_iter().zip(currents) {
        if current.as_ref() == next.as_ref() {
            continue;
        }
        changed.push(field.to_owned());
        match field {
            "name" => patch.name = Some(next),
            "pronouns" => patch.pronouns = Some(next),
            "avatarUrl" => patch.avatar_url = Some(next),
            "description" => patch.description = Some(next),
            "color" => patch.color = Some(next),
            "role" => patch.role = Some(next),
            "tags" => patch.tags = Some(next),
            _ => patch.notes = Some(next),
        }
    }
    (patch, changed)
}

fn sanitize_link_metadata(
    provider: &str,
    metadata: &Map<String, Value>,
    external_pluralkit_id: Option<&str>,
) -> Map<String, Value> {
    let mut safe = Map::new();
    if provider == PROVIDER_PLURALKIT {
        for key in ["shortId", "uuid", "displayName", "birthday"] {
            if let Some(value) = clean_string_value(metadata.get(key)) {
                safe.insert(key.to_owned(), Value::String(value));
            }
        }
    }
    if let Some(value) = external_pluralkit_id.and_then(clean_string_str) {
        safe.insert("externalPluralKitId".to_owned(), Value::String(value));
    }
    safe
}

fn build_link_payload(external: &ExternalMember) -> LinkPayload {
    let metadata = sanitize_link_metadata(
        external.provider.as_deref().unwrap_or_default(),
        &external.metadata,
        external.external_plural_kit_id.as_deref(),
    );
    LinkPayload {
        provider: external.provider.clone().unwrap_or_default(),
        external_id: external.external_id.clone().unwrap_or_default(),
        external_secondary_id: external
            .external_secondary_id
            .clone()
            .or_else(|| external.external_plural_kit_id.clone()),
        external_name: external.name.clone(),
        metadata: Some(
            serde_json::to_string(&Value::Object(metadata)).unwrap_or_else(|_| "{}".to_owned()),
        ),
    }
}

fn member_create_payload(external: &ExternalMember) -> MemberCreatePayload {
    MemberCreatePayload {
        name: external.name.clone().unwrap_or_default(),
        pronouns: external.pronouns.clone(),
        avatar_url: external.avatar_url.clone(),
        description: external.description.clone(),
        color: external.color.clone(),
        role: external.role.clone(),
        tags: (!external.tags.is_empty())
            .then(|| serde_json::to_string(&external.tags).unwrap_or_default()),
        notes: external.notes.clone(),
        is_archived: i32::from(external.is_archived),
    }
}

/// Mirror `planMemberSync` from `member-sync-core.js`.
pub fn plan_member_sync(
    existing_members: &[ExistingMember],
    existing_links: &[ExistingLink],
    external_members: &[ExternalMember],
    options: &SyncOptions,
) -> SyncPlan {
    let indexes = build_link_indexes(existing_links);
    let existing_by_id: HashMap<String, usize> = existing_members
        .iter()
        .enumerate()
        .map(|(index, member)| (member.id.clone(), index))
        .collect();

    let mut source_name_counts: HashMap<String, usize> = HashMap::new();
    for external in external_members {
        let Some(name) = &external.name else {
            continue;
        };
        let normalized = normalize_base(name);
        *source_name_counts.entry(normalized).or_insert(0) += 1;
    }

    let mut operations: Vec<SyncOperation> = Vec::new();
    let mut seen_external_ids: HashSet<String> = HashSet::new();

    for external in external_members {
        let base = |action: SyncAction, reason: &str| SyncOperation {
            action,
            provider: external.provider.clone(),
            external_id: external.external_id.clone(),
            external_secondary_id: external.external_secondary_id.clone(),
            name: external.name.clone(),
            reason: reason.to_owned(),
            member_id: None,
            member: None,
            patch: None,
            link: None,
            changed_fields: Vec::new(),
        };

        let invalid = external
            .provider
            .as_deref()
            .is_none_or(|provider| provider.is_empty())
            || external.external_id.is_none()
            || external.name.is_none();
        if invalid {
            operations.push(base(SyncAction::Skip, "invalid_external_member"));
            continue;
        }
        let provider = external.provider.clone().unwrap_or_default();
        let external_id = external.external_id.clone().unwrap_or_default();
        let key = link_key(&provider, &external_id);
        if !seen_external_ids.insert(key.clone()) {
            operations.push(base(SyncAction::Skip, "duplicate_external_id"));
            continue;
        }

        let linked = find_linked_member(external, &indexes, existing_links, &existing_by_id);
        let (mut matched_index, mut matched_by) = match linked {
            Some((member_index, _, matched_by)) => (Some(member_index), Some(matched_by)),
            None => (None, None),
        };

        if matched_index.is_none() {
            let normalized_name = normalize_base(external.name.as_deref().unwrap_or_default());
            if source_name_counts
                .get(&normalized_name)
                .copied()
                .unwrap_or(0)
                > 1
            {
                operations.push(base(SyncAction::Skip, "ambiguous_source_name"));
                continue;
            }
            let (member_index, ambiguous) =
                find_existing_member_match(external, existing_members, options);
            if ambiguous {
                operations.push(base(SyncAction::Skip, "ambiguous_existing_match"));
                continue;
            }
            matched_index = member_index;
            matched_by = member_index.map(|_| "dedupe");
        }

        if let Some(member_index) = matched_index {
            let matched = &existing_members[member_index];
            let link_payload = build_link_payload(external);
            let reason = matched_by.unwrap_or("matched").to_owned();
            if !options.update_existing_members {
                let mut operation = base(SyncAction::Link, &reason);
                operation.member_id = Some(matched.id.clone());
                operation.link = Some(link_payload);
                operations.push(operation);
                continue;
            }
            let (patch, changed_fields) =
                compute_member_patch(matched, external, &options.override_fields);
            let action = if changed_fields.is_empty() {
                SyncAction::Unchanged
            } else {
                SyncAction::Update
            };
            let mut operation = base(action, &reason);
            operation.member_id = Some(matched.id.clone());
            operation.patch = Some(patch);
            operation.link = Some(link_payload);
            operation.changed_fields = changed_fields;
            operations.push(operation);
            continue;
        }

        if !options.import_new_members {
            operations.push(base(SyncAction::Skip, "new_members_disabled"));
            continue;
        }

        let create_payload = member_create_payload(external);
        let mut changed_fields: Vec<String> = Vec::new();
        for field in [
            "name",
            "pronouns",
            "avatarUrl",
            "description",
            "color",
            "role",
            "tags",
            "notes",
        ] {
            let include = if field == "tags" {
                !external.tags.is_empty()
            } else {
                match field {
                    "name" => external.name.is_some(),
                    "pronouns" => external.pronouns.is_some(),
                    "avatarUrl" => external.avatar_url.is_some(),
                    "description" => external.description.is_some(),
                    "color" => external.color.is_some(),
                    "role" => external.role.is_some(),
                    _ => external.notes.is_some(),
                }
            };
            if include {
                changed_fields.push(field.to_owned());
            }
        }
        let mut operation = base(SyncAction::Create, "new_external_member");
        operation.member = Some(create_payload);
        operation.link = Some(build_link_payload(external));
        operation.changed_fields = changed_fields;
        operations.push(operation);
    }

    let mut summary = ImportSummary {
        fetched: operations.len(),
        ..ImportSummary::default()
    };
    for operation in &operations {
        match operation.action {
            SyncAction::Create => summary.create += 1,
            SyncAction::Update => summary.update += 1,
            SyncAction::Link => summary.link += 1,
            SyncAction::Skip => {
                summary.skip += 1;
                *summary
                    .skipped_reasons
                    .entry(operation.reason.clone())
                    .or_insert(0) += 1;
            }
            SyncAction::Unchanged => summary.unchanged += 1,
        }
    }
    SyncPlan {
        operations,
        summary,
    }
}

// ---------------------------------------------------------------------------
// Export planning (the route's `planExportToPluralKit`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportAction {
    Create,
    Update,
    Skip,
}

impl ExportAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Skip => "skip",
        }
    }
}

/// One planned PluralKit write. `payload` is the POST body for creates and
/// `patch` the PUT body for updates, keyed with PluralKit field names.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportOperation {
    pub action: ExportAction,
    pub provider: String,
    pub external_id: String,
    pub name: String,
    pub reason: String,
    pub member_id: Option<String>,
    pub payload: Option<Map<String, Value>>,
    pub patch: Option<Map<String, Value>>,
    pub link: Option<LinkPayload>,
    pub changed_fields: Vec<String>,
}

/// The route's export `makeSummary` counts.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ExportSummary {
    pub create: usize,
    pub update: usize,
    pub skip: usize,
    pub unchanged: usize,
}

#[derive(Debug, Clone)]
pub struct ExportPlan {
    pub operations: Vec<ExportOperation>,
    pub summary: ExportSummary,
}

/// Build the PluralKit update patch and changed-fields list shared by the
/// `linked` and `linked_by_name` export branches, in TS field order.
fn export_patch(member: &ExistingMember) -> (Map<String, Value>, Vec<String>) {
    let mut patch = Map::new();
    let mut changed_fields: Vec<String> = Vec::new();
    if !member.name.is_empty() {
        patch.insert("name".to_owned(), Value::String(member.name.clone()));
        patch.insert(
            "display_name".to_owned(),
            Value::String(member.name.clone()),
        );
        changed_fields.push("name".to_owned());
        changed_fields.push("display_name".to_owned());
    }
    if let Some(color) = &member.color
        && !color.is_empty()
    {
        patch.insert("color".to_owned(), Value::String(color.replace('#', "")));
        changed_fields.push("color".to_owned());
    }
    if let Some(pronouns) = &member.pronouns
        && !pronouns.is_empty()
    {
        patch.insert("pronouns".to_owned(), Value::String(pronouns.clone()));
        changed_fields.push("pronouns".to_owned());
    }
    if let Some(description) = &member.description
        && !description.is_empty()
    {
        patch.insert("description".to_owned(), Value::String(description.clone()));
        changed_fields.push("description".to_owned());
    }
    if let Some(avatar_url) = &member.avatar_url
        && !avatar_url.is_empty()
    {
        patch.insert("avatar_url".to_owned(), Value::String(avatar_url.clone()));
        changed_fields.push("avatar_url".to_owned());
    }
    (patch, changed_fields)
}

/// Mirror the route's `planExportToPluralKit`. `pk_name_map` maps a
/// lowercased PluralKit member name to its uuid (best-effort name dedupe).
pub fn plan_export_to_pluralkit(
    local_members: &[ExistingMember],
    existing_links: &[ExistingLink],
    pk_name_map: &HashMap<String, String>,
) -> ExportPlan {
    let link_by_member_id: HashMap<&str, &ExistingLink> = existing_links
        .iter()
        .filter(|link| link.provider == PROVIDER_PLURALKIT)
        .map(|link| (link.member_id.as_str(), link))
        .collect();

    let mut operations: Vec<ExportOperation> = Vec::new();
    for member in local_members {
        let base = |action: ExportAction, reason: &str| ExportOperation {
            action,
            provider: PROVIDER_PLURALKIT.to_owned(),
            external_id: String::new(),
            name: member.name.clone(),
            reason: reason.to_owned(),
            member_id: None,
            payload: None,
            patch: None,
            link: None,
            changed_fields: Vec::new(),
        };

        if member.is_archived != 0 {
            operations.push(base(ExportAction::Skip, "archived"));
            continue;
        }

        if let Some(link) = link_by_member_id.get(member.id.as_str()) {
            let (patch, changed_fields) = export_patch(member);
            let mut operation = base(ExportAction::Update, "linked");
            operation.external_id = link.external_id.clone();
            operation.member_id = Some(member.id.clone());
            operation.patch = Some(patch);
            operation.changed_fields = changed_fields;
            operation.link = Some(LinkPayload {
                provider: PROVIDER_PLURALKIT.to_owned(),
                external_id: link.external_id.clone(),
                external_secondary_id: link.external_secondary_id.clone(),
                external_name: Some(member.name.clone()),
                metadata: link.metadata.clone(),
            });
            operations.push(operation);
            continue;
        }

        let lower_name = solara_domain::trim_js(&member.name).to_lowercase();
        if let Some(matched_uuid) = pk_name_map.get(&lower_name) {
            let (patch, changed_fields) = export_patch(member);
            let mut operation = base(ExportAction::Update, "linked_by_name");
            operation.external_id = matched_uuid.clone();
            operation.member_id = Some(member.id.clone());
            operation.patch = Some(patch);
            operation.changed_fields = changed_fields;
            operation.link = Some(LinkPayload {
                provider: PROVIDER_PLURALKIT.to_owned(),
                external_id: matched_uuid.clone(),
                external_secondary_id: None,
                external_name: Some(member.name.clone()),
                metadata: None,
            });
            operations.push(operation);
            continue;
        }

        // `new_local_member`: the create payload keeps field order
        // name, color, pronouns, description, avatar_url, with `name`
        // unshifted to the front of `changedFields`.
        let mut payload = Map::new();
        payload.insert("name".to_owned(), Value::String(member.name.clone()));
        let mut changed_fields: Vec<String> = Vec::new();
        if let Some(color) = &member.color
            && !color.is_empty()
        {
            payload.insert("color".to_owned(), Value::String(color.replace('#', "")));
            changed_fields.push("color".to_owned());
        }
        if let Some(pronouns) = &member.pronouns
            && !pronouns.is_empty()
        {
            payload.insert("pronouns".to_owned(), Value::String(pronouns.clone()));
            changed_fields.push("pronouns".to_owned());
        }
        if let Some(description) = &member.description
            && !description.is_empty()
        {
            payload.insert("description".to_owned(), Value::String(description.clone()));
            changed_fields.push("description".to_owned());
        }
        if let Some(avatar_url) = &member.avatar_url
            && !avatar_url.is_empty()
        {
            payload.insert("avatar_url".to_owned(), Value::String(avatar_url.clone()));
            changed_fields.push("avatar_url".to_owned());
        }
        changed_fields.insert(0, "name".to_owned());
        let mut operation = base(ExportAction::Create, "new_local_member");
        operation.member_id = Some(member.id.clone());
        operation.payload = Some(payload);
        operation.changed_fields = changed_fields;
        operations.push(operation);
    }

    let mut summary = ExportSummary::default();
    for operation in &operations {
        match operation.action {
            ExportAction::Create => summary.create += 1,
            ExportAction::Update => summary.update += 1,
            ExportAction::Skip => summary.skip += 1,
        }
    }
    ExportPlan {
        operations,
        summary,
    }
}

// ---------------------------------------------------------------------------
// Import application (the route's transaction: plan + front sync)
// ---------------------------------------------------------------------------

/// The TS `FrontSyncResult` returned inside the import response.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontSyncResult {
    pub status: String,
    pub remote_front_count: usize,
    pub applied_member_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn parse_member_ids(raw: &str) -> Option<Vec<String>> {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// Apply an import plan and then sync the remote front, in one transaction,
/// mirroring the TS `db.transaction(...)` block. `remote_front_ids` are the
/// current PluralKit fronter external ids (already parsed); the front sync
/// is skipped by the caller passing the parsed empty state for preview runs
/// (which never call this function).
pub async fn apply_import_sync(
    pool: &PgPool,
    system_id: &str,
    operations: &[SyncOperation],
    remote_front_ids: &[String],
    remote_front_started_at: Option<NaiveDateTime>,
) -> Result<FrontSyncResult, MemberSyncError> {
    let mut tx = pool.begin().await?;
    apply_sync_plan_tx(&mut tx, system_id, operations).await?;
    let front = sync_front_tx(
        &mut tx,
        system_id,
        remote_front_ids,
        remote_front_started_at,
    )
    .await?;
    tx.commit().await?;
    Ok(front)
}

async fn apply_sync_plan_tx(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    operations: &[SyncOperation],
) -> Result<(), MemberSyncError> {
    for operation in operations {
        if operation.action == SyncAction::Skip {
            continue;
        }
        if operation.action == SyncAction::Create {
            let (Some(member), Some(link)) = (&operation.member, &operation.link) else {
                continue;
            };
            let member_id = Uuid::new_v4().simple().to_string();
            sqlx::query(
                "INSERT INTO members (id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
            )
            .bind(&member_id)
            .bind(system_id)
            .bind(&member.name)
            .bind(&member.pronouns)
            .bind(&member.avatar_url)
            .bind(&member.description)
            .bind(&member.color)
            .bind(&member.role)
            .bind(&member.tags)
            .bind(&member.notes)
            .bind(member.is_archived)
            .execute(&mut **tx)
            .await?;
            upsert_external_link_tx(tx, system_id, &member_id, link).await?;
            continue;
        }

        let (Some(member_id), Some(link)) = (&operation.member_id, &operation.link) else {
            continue;
        };
        if operation.action == SyncAction::Update
            && let Some(patch) = &operation.patch
            && !patch.is_empty()
        {
            update_member_patch_tx(tx, system_id, member_id, patch).await?;
        }
        upsert_external_link_tx(tx, system_id, member_id, link).await?;
    }
    Ok(())
}

async fn update_member_patch_tx(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    member_id: &str,
    patch: &MemberPatch,
) -> Result<(), MemberSyncError> {
    // Static SQL with per-field presence flags: a present field is set to
    // its bound value (possibly NULL), an absent field keeps its value.
    sqlx::query(
        "UPDATE members SET
             name = CASE WHEN $3 THEN $4 ELSE name END,
             pronouns = CASE WHEN $5 THEN $6 ELSE pronouns END,
             avatar_url = CASE WHEN $7 THEN $8 ELSE avatar_url END,
             description = CASE WHEN $9 THEN $10 ELSE description END,
             color = CASE WHEN $11 THEN $12 ELSE color END,
             role = CASE WHEN $13 THEN $14 ELSE role END,
             tags = CASE WHEN $15 THEN $16 ELSE tags END,
             notes = CASE WHEN $17 THEN $18 ELSE notes END,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1 AND system_id = $2",
    )
    .bind(member_id)
    .bind(system_id)
    .bind(patch.name.is_some())
    .bind(patch.name.clone().flatten())
    .bind(patch.pronouns.is_some())
    .bind(patch.pronouns.clone().flatten())
    .bind(patch.avatar_url.is_some())
    .bind(patch.avatar_url.clone().flatten())
    .bind(patch.description.is_some())
    .bind(patch.description.clone().flatten())
    .bind(patch.color.is_some())
    .bind(patch.color.clone().flatten())
    .bind(patch.role.is_some())
    .bind(patch.role.clone().flatten())
    .bind(patch.tags.is_some())
    .bind(patch.tags.clone().flatten())
    .bind(patch.notes.is_some())
    .bind(patch.notes.clone().flatten())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Mirror `upsertExternalLink`, including the 409 conflict when the external
/// id and the member+provider lookups disagree.
async fn upsert_external_link_tx(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    member_id: &str,
    link: &LinkPayload,
) -> Result<(), MemberSyncError> {
    let by_external: Option<String> = sqlx::query_scalar(
        "SELECT id FROM member_external_links
         WHERE system_id = $1 AND provider = $2 AND external_id = $3 LIMIT 1",
    )
    .bind(system_id)
    .bind(&link.provider)
    .bind(&link.external_id)
    .fetch_optional(&mut **tx)
    .await?;
    let by_member_provider: Option<String> = sqlx::query_scalar(
        "SELECT id FROM member_external_links
         WHERE system_id = $1 AND provider = $2 AND member_id = $3 LIMIT 1",
    )
    .bind(system_id)
    .bind(&link.provider)
    .bind(member_id)
    .fetch_optional(&mut **tx)
    .await?;

    if let (Some(external_id), Some(member_link_id)) = (&by_external, &by_member_provider)
        && external_id != member_link_id
    {
        return Err(MemberSyncError::ConflictingLinks);
    }

    if let Some(existing_id) = by_external.or(by_member_provider) {
        sqlx::query(
            "UPDATE member_external_links SET
                 member_id = $2, external_id = $3, external_secondary_id = $4,
                 external_name = $5, metadata = $6,
                 last_synced_at = now() AT TIME ZONE 'UTC',
                 updated_at = now() AT TIME ZONE 'UTC'
             WHERE id = $1",
        )
        .bind(&existing_id)
        .bind(member_id)
        .bind(&link.external_id)
        .bind(&link.external_secondary_id)
        .bind(&link.external_name)
        .bind(&link.metadata)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }

    let id = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, external_secondary_id, external_name, metadata, last_synced_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
    )
    .bind(&id)
    .bind(system_id)
    .bind(member_id)
    .bind(&link.provider)
    .bind(&link.external_id)
    .bind(&link.external_secondary_id)
    .bind(&link.external_name)
    .bind(&link.metadata)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(FromRow)]
struct LinkedRow {
    member_id: String,
    external_id: String,
    external_secondary_id: Option<String>,
}

/// Mirror `syncFrontFromPluralKit` inside the import transaction.
async fn sync_front_tx(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    current_front_external_ids: &[String],
    current_front_started_at: Option<NaiveDateTime>,
) -> Result<FrontSyncResult, MemberSyncError> {
    let mut remote_ids: Vec<String> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    for id in current_front_external_ids {
        let trimmed = solara_domain::trim_js(id);
        if !trimmed.is_empty() && seen_ids.insert(trimmed.to_owned()) {
            remote_ids.push(trimmed.to_owned());
        }
    }

    if remote_ids.is_empty() {
        let ended: Vec<String> = sqlx::query_scalar(
            "UPDATE front_entries SET ended_at = now() AT TIME ZONE 'UTC'
             WHERE system_id = $1 AND ended_at IS NULL RETURNING id",
        )
        .bind(system_id)
        .fetch_all(&mut **tx)
        .await?;
        let any_ended = !ended.is_empty();
        return Ok(FrontSyncResult {
            status: if any_ended { "ended" } else { "unchanged" }.to_owned(),
            remote_front_count: 0,
            applied_member_count: 0,
            reason: Some(
                if any_ended {
                    "remote_front_empty"
                } else {
                    "already_empty"
                }
                .to_owned(),
            ),
        });
    }

    let linked_rows: Vec<LinkedRow> = sqlx::query_as(
        "SELECT member_id, external_id, external_secondary_id FROM member_external_links
         WHERE system_id = $1 AND provider = $2
           AND (external_id = ANY($3) OR external_secondary_id = ANY($3))",
    )
    .bind(system_id)
    .bind(PROVIDER_PLURALKIT)
    .bind(&remote_ids)
    .fetch_all(&mut **tx)
    .await?;

    let mut link_by_external_id: HashMap<String, String> = HashMap::new();
    let mut link_by_secondary_id: HashMap<String, String> = HashMap::new();
    for row in &linked_rows {
        if !row.external_id.is_empty() {
            link_by_external_id.insert(row.external_id.clone(), row.member_id.clone());
        }
        if let Some(secondary) = &row.external_secondary_id
            && !secondary.is_empty()
        {
            link_by_secondary_id.insert(secondary.clone(), row.member_id.clone());
        }
    }

    let mut member_ids_in_remote_order: Vec<String> = Vec::new();
    let mut seen_member_ids: HashSet<String> = HashSet::new();
    for remote_id in &remote_ids {
        let member_id = link_by_external_id
            .get(remote_id)
            .or_else(|| link_by_secondary_id.get(remote_id));
        if let Some(member_id) = member_id
            && seen_member_ids.insert(member_id.clone())
        {
            member_ids_in_remote_order.push(member_id.clone());
        }
    }

    if member_ids_in_remote_order.is_empty() {
        return Ok(FrontSyncResult {
            status: "skipped".to_owned(),
            remote_front_count: remote_ids.len(),
            applied_member_count: 0,
            reason: Some("no_linked_members_for_front".to_owned()),
        });
    }

    let available: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM members
         WHERE system_id = $1 AND is_archived = 0 AND id = ANY($2)",
    )
    .bind(system_id)
    .bind(&member_ids_in_remote_order)
    .fetch_all(&mut **tx)
    .await?;
    let available_set: HashSet<&str> = available.iter().map(String::as_str).collect();
    let resolved_member_ids: Vec<String> = member_ids_in_remote_order
        .iter()
        .filter(|member_id| available_set.contains(member_id.as_str()))
        .cloned()
        .collect();

    if resolved_member_ids.is_empty() {
        return Ok(FrontSyncResult {
            status: "skipped".to_owned(),
            remote_front_count: remote_ids.len(),
            applied_member_count: 0,
            reason: Some("linked_members_not_available".to_owned()),
        });
    }

    let active: Option<(String, String)> = sqlx::query_as(
        "SELECT id, member_ids FROM front_entries
         WHERE system_id = $1 AND ended_at IS NULL
         ORDER BY started_at DESC, id ASC LIMIT 1",
    )
    .bind(system_id)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some((_, active_member_ids_raw)) = &active
        && let Some(active_member_ids) = parse_member_ids(active_member_ids_raw)
        && active_member_ids == resolved_member_ids
    {
        return Ok(FrontSyncResult {
            status: "unchanged".to_owned(),
            remote_front_count: remote_ids.len(),
            applied_member_count: resolved_member_ids.len(),
            reason: Some("already_in_sync".to_owned()),
        });
    }

    sqlx::query(
        "UPDATE front_entries SET ended_at = now() AT TIME ZONE 'UTC'
         WHERE system_id = $1 AND ended_at IS NULL",
    )
    .bind(system_id)
    .execute(&mut **tx)
    .await?;

    let id = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at, note, created_at)
         VALUES ($1, $2, $3, COALESCE($4, now() AT TIME ZONE 'UTC'), NULL, $5, now() AT TIME ZONE 'UTC')",
    )
    .bind(&id)
    .bind(system_id)
    .bind(serde_json::to_string(&resolved_member_ids).unwrap_or_default())
    .bind(current_front_started_at)
    .bind("Synced from PluralKit")
    .execute(&mut **tx)
    .await?;

    Ok(FrontSyncResult {
        status: "started".to_owned(),
        remote_front_count: remote_ids.len(),
        applied_member_count: resolved_member_ids.len(),
        reason: Some("applied_remote_front".to_owned()),
    })
}

// ---------------------------------------------------------------------------
// Export link persistence (the route's post-write link upserts)
// ---------------------------------------------------------------------------

/// After a successful PluralKit create during export: point the member's
/// existing PluralKit link at the new uuid, or insert a fresh link row.
/// Mirrors the create branch of `applyExportToPluralKit` (the link lookup
/// uses the pre-export snapshot, exactly like TS).
pub async fn record_export_created_link(
    pool: &PgPool,
    system_id: &str,
    member_id: &str,
    external_id: &str,
    external_secondary_id: Option<&str>,
    external_name: &str,
    existing_links: &[ExistingLink],
) -> Result<(), MemberSyncError> {
    if let Some(link_row) = existing_links
        .iter()
        .find(|link| link.member_id == member_id && link.provider == PROVIDER_PLURALKIT)
    {
        sqlx::query(
            "UPDATE member_external_links SET
                 external_id = $2, external_secondary_id = $3, external_name = $4,
                 last_synced_at = now() AT TIME ZONE 'UTC',
                 updated_at = now() AT TIME ZONE 'UTC'
             WHERE id = $1",
        )
        .bind(&link_row.id)
        .bind(external_id)
        .bind(external_secondary_id)
        .bind(external_name)
        .execute(pool)
        .await?;
        return Ok(());
    }
    insert_export_link(
        pool,
        system_id,
        member_id,
        external_id,
        external_secondary_id,
        external_name,
    )
    .await
}

/// Insert the link row stored after a successful PluralKit create or a
/// name-matched update during export.
pub async fn insert_export_link(
    pool: &PgPool,
    system_id: &str,
    member_id: &str,
    external_id: &str,
    external_secondary_id: Option<&str>,
    external_name: &str,
) -> Result<(), MemberSyncError> {
    let id = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, external_secondary_id, external_name, created_at, updated_at, last_synced_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
    )
    .bind(&id)
    .bind(system_id)
    .bind(member_id)
    .bind(PROVIDER_PLURALKIT)
    .bind(external_id)
    .bind(external_secondary_id)
    .bind(external_name)
    .execute(pool)
    .await?;
    Ok(())
}
