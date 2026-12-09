mod limits;
pub mod registration;
mod session;

pub use session::{COOKIE_NAME, SessionToken, expired_cookie, session_digest};
use sqlx::PgPool;
use std::net::IpAddr;

pub enum AuthError {
    Database(sqlx::Error),
    Worker,
    Entropy,
}

impl From<sqlx::Error> for AuthError {
    fn from(err: sqlx::Error) -> Self {
        Self::Database(err)
    }
}

pub struct Identity {
    pub system_id: String,
    pub account_type: String,
    pub email: String,
}

pub async fn login(
    pool: &PgPool,
    ip: IpAddr,
    email: &str,
    password: &str,
) -> Result<Option<SessionToken>, AuthError> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || email.len() > 1024 || password.is_empty() {
        return Ok(None);
    }
    let ip_allowed = limits::consume(pool, &format!("login:ip:{ip}"), 30).await?;
    let email_allowed = limits::consume(pool, &format!("login:email:{email}"), 10).await?;
    if !ip_allowed || !email_allowed {
        return Ok(None);
    }

    let record: Option<(String, String)> = sqlx::query_as(
        "SELECT id,password_hash FROM systems WHERE email=$1 AND suspended_at IS NULL",
    )
    .bind(email)
    .fetch_optional(pool)
    .await?;
    let password = password.as_bytes().to_vec();
    // Use the same bcrypt cost for unknown accounts.
    let hash = record
        .as_ref()
        .map(|(_, hash)| hash.clone())
        .unwrap_or_else(|| "$2b$12$N9qo8uLOickgx2ZMRZoMyeIjZAgcfl7p92ldGxad68LJZdL17lhWy".into());
    let saved_hash = hash.clone();
    let matches =
        tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash).unwrap_or(false))
            .await
            .map_err(|_| AuthError::Worker)?;
    let Some((id, _)) = record.filter(|_| matches) else {
        return Ok(None);
    };
    let token = SessionToken::generate().map_err(|_| AuthError::Entropy)?;
    let digest = session_digest(&token.0).ok_or(AuthError::Entropy)?;
    let result = sqlx::query(
        "INSERT INTO rust_sessions (token_digest, system_id, expires_at)
         SELECT $1,id,now()+interval '30 days' FROM systems
         WHERE id=$2 AND suspended_at IS NULL AND password_hash=$3",
    )
    .bind(digest.as_slice())
    .bind(id)
    .bind(saved_hash)
    .execute(pool)
    .await?;
    Ok((result.rows_affected() == 1).then_some(token))
}

pub async fn authenticate(pool: &PgPool, token: &str) -> Result<Option<Identity>, AuthError> {
    let Some(digest) = session_digest(token) else {
        return Ok(None);
    };
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT s.id,s.account_type,s.email FROM rust_sessions r JOIN systems s ON s.id=r.system_id
         WHERE r.token_digest=$1 AND r.expires_at>now() AND s.suspended_at IS NULL",
    )
    .bind(digest.as_slice())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(system_id, account_type, email)| Identity {
        system_id,
        account_type,
        email,
    }))
}

pub async fn logout(pool: &PgPool, token: &str) -> Result<(), AuthError> {
    if let Some(digest) = session_digest(token) {
        sqlx::query("DELETE FROM rust_sessions WHERE token_digest=$1")
            .bind(digest.as_slice())
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Removes sessions past their fixed expiry; returns how many rows were deleted.
/// Wired to the maintenance cron in the F8 slice.
pub async fn delete_expired_sessions(pool: &PgPool) -> Result<u64, AuthError> {
    let result = sqlx::query("DELETE FROM rust_sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}
