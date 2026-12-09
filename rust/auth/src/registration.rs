use crate::limits;
use rand::{RngCore, rngs::OsRng};
use sqlx::PgPool;
use std::net::IpAddr;

pub struct Signup {
    pub name: String,
    pub email: String,
    password: String,
    pub description: Option<String>,
    pub account_type: &'static str,
}

#[derive(Debug, Eq, PartialEq)]
pub enum SignupError {
    Required,
    Email,
    Password,
    Duplicate,
    Unavailable,
}

fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn valid_email(email: &str) -> bool {
    let Some((local, host)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !host.contains('@')
        && !email.chars().any(js_space)
        && email.encode_utf16().count() <= 254
        && host
            .char_indices()
            .any(|(i, c)| c == '.' && i > 0 && i + 1 < host.len())
}

impl Signup {
    pub fn validate(
        name: &str,
        email: &str,
        password: &str,
        description: Option<&str>,
        account_type: Option<&str>,
    ) -> Result<Self, SignupError> {
        let name = name.trim_matches(js_space);
        let email = email.trim_matches(js_space).to_lowercase();
        if name.is_empty() || email.is_empty() || password.is_empty() {
            return Err(SignupError::Required);
        }
        if !valid_email(&email) {
            return Err(SignupError::Email);
        }
        if password.encode_utf16().count() < 8 {
            return Err(SignupError::Password);
        }
        Ok(Self {
            name: name.to_owned(),
            email,
            password: password.to_owned(),
            description: description
                .map(|s| s.trim_matches(js_space))
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            account_type: if account_type == Some("singlet") {
                "singlet"
            } else {
                "system"
            },
        })
    }

    pub async fn save(self, pool: &PgPool) -> Result<(), SignupError> {
        let existing: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM systems WHERE email=$1)")
                .bind(&self.email)
                .fetch_one(pool)
                .await
                .map_err(|_| SignupError::Unavailable)?;
        if existing {
            return Err(SignupError::Duplicate);
        }
        let hash = tokio::task::spawn_blocking(move || bcrypt::hash(self.password, 12))
            .await
            .map_err(|_| SignupError::Unavailable)?
            .map_err(|_| SignupError::Unavailable)?;
        let mut bytes = [0u8; 16];
        OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|_| SignupError::Unavailable)?;
        let inserted = sqlx::query("INSERT INTO systems (id,name,email,password_hash,description,account_type,created_at,updated_at)
          VALUES ($1,$2,$3,$4,$5,$6,now() AT TIME ZONE 'UTC',now() AT TIME ZONE 'UTC')
          ON CONFLICT (email) DO NOTHING")
            .bind(hex::encode(bytes)).bind(self.name).bind(self.email).bind(hash).bind(self.description).bind(self.account_type)
            .execute(pool).await.map_err(|_| SignupError::Unavailable)?;
        if inserted.rows_affected() == 0 {
            return Err(SignupError::Duplicate);
        }
        Ok(())
    }
}

pub async fn allow_attempt(pool: &PgPool, ip: IpAddr) -> Result<bool, sqlx::Error> {
    limits::consume_minutes(pool, &format!("register:ip:{ip}"), 5, 60).await
}
