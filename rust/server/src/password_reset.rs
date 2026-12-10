use crate::api::ApiError;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use rand::RngCore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::net::SocketAddr;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/password-reset/request", post(request))
        .route("/api/password-reset/confirm", post(confirm))
}

// These two routes use the TS `{ success, code }` shape, not the data envelope.
fn success_true() -> Response {
    (StatusCode::OK, Json(json!({"success": true}))).into_response()
}

fn coded(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"success": false, "code": code}))).into_response()
}

fn rate_limited(retry_after_seconds: i64) -> Response {
    let mut response = coded(StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.max(0).to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// Durable fixed-window counter mirroring `consumeDurableRateLimit`:
/// returns whether the attempt is allowed and seconds until the window resets.
async fn consume(
    pool: &PgPool,
    key: &str,
    limit: i32,
    window_minutes: i64,
) -> Result<(bool, i64), sqlx::Error> {
    let (count, retry_after): (i32, i64) = sqlx::query_as(
        "INSERT INTO rate_limits (key, count, reset_at)
         VALUES ($1, 1, now() + $2::interval)
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN rate_limits.reset_at <= now() THEN 1 ELSE rate_limits.count + 1 END,
           reset_at = CASE WHEN rate_limits.reset_at <= now() THEN now() + $2::interval
                           ELSE rate_limits.reset_at END
         RETURNING count,
                  GREATEST(0, CEIL(EXTRACT(EPOCH FROM (reset_at - now())))::bigint)",
    )
    .bind(key)
    .bind(format!("{window_minutes} minutes"))
    .fetch_one(pool)
    .await?;
    Ok((count <= limit, retry_after))
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'
                | '\u{000A}'
                | '\u{000B}'
                | '\u{000C}'
                | '\u{000D}'
                | '\u{0020}'
                | '\u{00A0}'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

fn normalize_email(value: Option<&Value>) -> Option<String> {
    let normalized = js_trim(value.and_then(Value::as_str)?).to_lowercase();
    if normalized.is_empty() || !normalized.contains('@') {
        None
    } else {
        Some(normalized)
    }
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(B64URL[(n >> 18) as usize & 63] as char);
        out.push(B64URL[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(B64URL[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL[n as usize & 63] as char);
        }
    }
    out
}

fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64url(&bytes)
}

fn hash_token(token: &str) -> String {
    hex_encode(&Sha256::digest(token.as_bytes()))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex_encode(&bytes)
}

fn is_strong_enough(password: Option<&Value>) -> Option<String> {
    let password = password.and_then(Value::as_str)?;
    (password.encode_utf16().count() >= 8).then(|| password.to_owned())
}

fn parse_record(body: &Bytes) -> Result<serde_json::Map<String, Value>, ApiError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    value.as_object().cloned().ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        )
    })
}

fn email_configured() -> bool {
    ["SMTP_HOST", "SMTP_USER", "SMTP_PASS"]
        .iter()
        .all(|key| std::env::var(key).is_ok_and(|v| !v.is_empty()))
}

/// Public base URL for reset links. Never derived from the request
/// `Host` header (MJ-4): an attacker-supplied Host would poison the
/// emailed link with the reset token. Precedence: `NEXTAUTH_URL`, then
/// `SOLARA_PUBLIC_URL`, then the loopback default.
fn reset_base_url() -> String {
    reset_base_url_from(
        std::env::var("NEXTAUTH_URL").ok().as_deref(),
        std::env::var("SOLARA_PUBLIC_URL").ok().as_deref(),
    )
}

fn reset_base_url_from(nextauth_url: Option<&str>, solara_public_url: Option<&str>) -> String {
    for url in [nextauth_url, solara_public_url] {
        if let Some(url) = url
            && !url.trim().is_empty()
        {
            return url.trim().trim_end_matches('/').to_owned();
        }
    }
    "http://127.0.0.1:39180".to_owned()
}

/// Sends the same plain-text body as the TS mailer. Returns false (like the
/// TS `delivery.sent == false` path) on any transport failure; the caller
/// still answers `{ success: true }` and never logs the URL or token.
async fn deliver(email: &str, reset_url: &str) -> bool {
    use lettre::transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    };
    use lettre::{Message, SmtpTransport, Transport};

    let (host, user, pass) = (
        std::env::var("SMTP_HOST").unwrap_or_default(),
        std::env::var("SMTP_USER").unwrap_or_default(),
        std::env::var("SMTP_PASS").unwrap_or_default(),
    );
    let port: u16 = std::env::var("SMTP_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(587);
    let from_raw =
        std::env::var("SMTP_FROM").unwrap_or_else(|_| format!("\"Solara Plural\" <{user}>"));

    let build = Message::builder()
        .from(match from_raw.parse() {
            Ok(from) => from,
            Err(_) => return false,
        })
        .to(match email.parse() {
            Ok(to) => to,
            Err(_) => return false,
        })
        .subject("Reset your Solara Plural password")
        .body(format!(
            "Someone requested a password reset for your Solara Plural account.\n\n\
             Use the link below to set a new password. This link expires in 30 minutes.\n\n\
             {reset_url}\n\n\
             If you did not request this, you can safely ignore this email.\n\
             Your password will not change until you click the link above."
        ));
    let Ok(message) = build else { return false };

    let tls_params = match TlsParameters::new(host.clone()) {
        Ok(params) => params,
        Err(_) => return false,
    };
    let tls = if port == 465 {
        Tls::Wrapper(tls_params)
    } else {
        Tls::Opportunistic(tls_params)
    };

    let transport = SmtpTransport::builder_dangerous(&host)
        .port(port)
        .credentials(Credentials::new(user, pass))
        .tls(tls)
        .build();
    transport.send(&message).is_ok()
}

async fn request(
    State(pool): State<PgPool>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let (allowed, retry_after) = consume(
        &pool,
        &format!("password-reset-request:ip:{}", peer.ip()),
        10,
        15,
    )
    .await?;
    if !allowed {
        return Ok(rate_limited(retry_after));
    }

    let object = parse_record(&body)?;
    let Some(email) = normalize_email(object.get("email")) else {
        return Ok(success_true());
    };

    let (allowed, retry_after) = consume(
        &pool,
        &format!("password-reset-request:email:{email}"),
        3,
        60,
    )
    .await?;
    if !allowed {
        return Ok(rate_limited(retry_after));
    }

    if !email_configured() {
        return Ok(coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "EMAIL_NOT_CONFIGURED",
        ));
    }

    let system_id: Option<String> = sqlx::query_scalar("SELECT id FROM systems WHERE email = $1")
        .bind(&email)
        .fetch_optional(&pool)
        .await?;
    let Some(system_id) = system_id else {
        return Ok(success_true());
    };

    let raw_token = generate_token();
    let token_hash = hash_token(&raw_token);
    let token_id = random_id();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE system_id = $1 AND used_at IS NULL",
    )
    .bind(&system_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at)
         VALUES ($1, $2, $3, now() + interval '30 minutes', now())",
    )
    .bind(&token_id)
    .bind(&system_id)
    .bind(&token_hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let reset_url = format!("{}/reset-password?token={}", reset_base_url(), raw_token);
    if !deliver(&email, &reset_url).await {
        eprintln!("Password reset email was not delivered (system {system_id}).");
    }
    Ok(success_true())
}

async fn confirm(
    State(pool): State<PgPool>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let (allowed, retry_after) = consume(
        &pool,
        &format!("password-reset-confirm:ip:{}", peer.ip()),
        20,
        15,
    )
    .await?;
    if !allowed {
        return Ok(rate_limited(retry_after));
    }

    let object = parse_record(&body)?;
    let token = object.get("token").and_then(Value::as_str);
    if token.is_none_or(|t| t.encode_utf16().count() < 32) {
        return Ok(coded(StatusCode::BAD_REQUEST, "INVALID_TOKEN"));
    }
    let token = token.unwrap();
    let Some(password) = is_strong_enough(object.get("password")) else {
        return Ok(coded(StatusCode::BAD_REQUEST, "WEAK_PASSWORD"));
    };

    let token_hash = hash_token(token);
    let (allowed, retry_after) = consume(
        &pool,
        &format!("password-reset-confirm:token:{token_hash}"),
        5,
        15,
    )
    .await?;
    if !allowed {
        return Ok(rate_limited(retry_after));
    }

    let claimed: Option<String> = sqlx::query_scalar(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING system_id",
    )
    .bind(&token_hash)
    .fetch_optional(&pool)
    .await?;
    let Some(system_id) = claimed else {
        return Ok(coded(StatusCode::BAD_REQUEST, "INVALID_TOKEN"));
    };

    let password_hash = tokio::task::spawn_blocking(move || bcrypt::hash(password, 12))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;

    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE systems SET password_hash = $2, updated_at = now() WHERE id = $1")
        .bind(&system_id)
        .bind(&password_hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE system_id = $1 AND used_at IS NULL",
    )
    .bind(&system_id)
    .execute(&mut *tx)
    .await?;
    // MJ-1: a password reset revokes every existing session, so a stolen
    // token cannot survive the victim changing their password.
    sqlx::query("DELETE FROM rust_sessions WHERE system_id = $1")
        .bind(&system_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(success_true())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use sqlx::postgres::PgPoolOptions;

    #[test]
    fn email_normalization_matches_ts() {
        assert_eq!(
            normalize_email(Some(&json!("  A@B.COM "))).as_deref(),
            Some("a@b.com")
        );
        assert_eq!(normalize_email(Some(&json!("no-at-sign"))), None);
        assert_eq!(normalize_email(Some(&json!("   "))), None);
        assert_eq!(normalize_email(Some(&json!(42))), None);
        assert_eq!(normalize_email(None), None);
    }

    #[test]
    fn token_shape_and_hash_match_ts() {
        let token = generate_token();
        assert_eq!(token.len(), 43);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(base64url(&[0xff, 0xff, 0xff]), "____");
        assert_eq!(base64url(&[0xfb]), "-w");
    }

    #[test]
    fn password_strength_counts_utf16_units() {
        assert_eq!(is_strong_enough(Some(&json!("1234567"))), None);
        assert!(is_strong_enough(Some(&json!("12345678"))).is_some());
        // 7 astral characters = 14 UTF-16 units, like JS `.length`.
        assert!(is_strong_enough(Some(&json!("\u{1F600}".repeat(7)))).is_some());
        assert_eq!(is_strong_enough(Some(&json!(12345678))), None);
    }

    #[test]
    fn reset_base_url_never_uses_request_host() {
        // NEXTAUTH_URL wins over SOLARA_PUBLIC_URL; trailing slash trimmed.
        assert_eq!(
            reset_base_url_from(Some("https://app.example/"), Some("https://public.example")),
            "https://app.example"
        );
        // Empty/whitespace NEXTAUTH_URL falls through to SOLARA_PUBLIC_URL.
        assert_eq!(
            reset_base_url_from(Some("  "), Some("https://public.example/")),
            "https://public.example"
        );
        assert_eq!(
            reset_base_url_from(None, Some("https://public.example")),
            "https://public.example"
        );
        // Neither set: loopback default, never a request-derived host.
        assert_eq!(reset_base_url_from(None, None), "http://127.0.0.1:39180");
        assert_eq!(
            reset_base_url_from(Some(""), Some("")),
            "http://127.0.0.1:39180"
        );
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn confirm_consumes_token_and_rehashes_only_its_account() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TEMP TABLE systems (id text primary key, email text, password_hash text, updated_at timestamp, account_type text, suspended_at timestamptz);
             CREATE TEMP TABLE password_reset_tokens (id text primary key, system_id text, token_hash text, expires_at timestamptz, used_at timestamptz, created_at timestamptz);
             CREATE TEMP TABLE rate_limits (key text primary key, count int, reset_at timestamptz);
             CREATE TEMP TABLE rust_sessions (token_digest bytea, system_id text, expires_at timestamptz);",
        )
        .execute(&pool)
        .await
        .unwrap();

        let old_hash = bcrypt::hash("old-password", 4).unwrap();
        sqlx::query("INSERT INTO systems (id, email, password_hash, account_type) VALUES ('a', 'a@example.test', $1, 'system'), ('b', 'b@example.test', $2, 'system')")
            .bind(&old_hash)
            .bind(&old_hash)
            .execute(&pool)
            .await
            .unwrap();

        // Live sessions for both accounts (MJ-1): 'a' must be revoked by
        // the confirm, 'b' (control) must survive untouched.
        let session_a = "a".repeat(64);
        let session_b = "b".repeat(64);
        for (token, system_id) in [(&session_a, "a"), (&session_b, "b")] {
            let digest = solara_auth::session_digest(token).unwrap();
            sqlx::query(
                "INSERT INTO rust_sessions (token_digest, system_id, expires_at)
                 VALUES ($1, $2, now() + interval '30 days')",
            )
            .bind(digest.as_slice())
            .bind(system_id)
            .execute(&pool)
            .await
            .unwrap();
        }
        let before_a = solara_auth::authenticate(&pool, &session_a)
            .await
            .ok()
            .flatten();
        assert_eq!(
            before_a.map(|identity| identity.system_id),
            Some("a".to_owned())
        );

        let token = "a".repeat(43);
        let other_token = "b".repeat(43);
        for (id, hash) in [("t1", hash_token(&token)), ("t2", hash_token(&other_token))] {
            sqlx::query(
                "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at)
                 VALUES ($1, 'a', $2, now() + interval '30 minutes', now())",
            )
            .bind(id)
            .bind(&hash)
            .execute(&pool)
            .await
            .unwrap();
        }

        let peer: SocketAddr = "127.0.0.1:1234".parse().unwrap();
        let call = |pool: PgPool, token: String, password: &str| {
            let body = Bytes::from(json!({"token": token, "password": password}).to_string());
            async move {
                let response = confirm(State(pool), ConnectInfo(peer), body)
                    .await
                    .unwrap_or_else(|error| error.into_response());
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap())
            }
        };

        // Weak password is rejected before the token is consumed.
        let (status, body) = call(pool.clone(), token.clone(), "short").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, json!({"success": false, "code": "WEAK_PASSWORD"}));

        let (status, body) = call(pool.clone(), token.clone(), "new-password").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"success": true}));

        let stored: String = sqlx::query_scalar("SELECT password_hash FROM systems WHERE id = 'a'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(bcrypt::verify("new-password", &stored).unwrap());
        assert!(!bcrypt::verify("old-password", &stored).unwrap());
        let other: String = sqlx::query_scalar("SELECT password_hash FROM systems WHERE id = 'b'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(other, old_hash);

        // Both tokens for the account are now spent.
        let spent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM password_reset_tokens WHERE system_id = 'a' AND used_at IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(spent, 2);

        // MJ-1: the confirm revoked every session of the reset account
        // in the same transaction; the other account keeps its session.
        assert!(
            solara_auth::authenticate(&pool, &session_a)
                .await
                .ok()
                .flatten()
                .is_none()
        );
        let after_b = solara_auth::authenticate(&pool, &session_b)
            .await
            .ok()
            .flatten();
        assert_eq!(
            after_b.map(|identity| identity.system_id),
            Some("b".to_owned())
        );
        let rows: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM rust_sessions WHERE system_id = 'a'),
                    (SELECT count(*) FROM rust_sessions WHERE system_id = 'b')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(rows, (0, 1));

        // Reuse and unknown tokens are refused the same way.
        for reused in [token.clone(), "z".repeat(43)] {
            let (status, body) = call(pool.clone(), reused, "another-password").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body, json!({"success": false, "code": "INVALID_TOKEN"}));
        }
    }
}
