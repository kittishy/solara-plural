use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;
use solara_domain::{
    notes::{Mode, NoteFields, normalize},
    search,
};
use solara_store::notes::{Note, NotesStore, StoreError};
use solara_ui::{
    EditError, ForgotError, LoginError, MemberOption, NoteDetail, NoteDraft, NoteListItem,
    NoteSummary, RegisterDraft, RegisterError, ResetError, render_editable_note_page_with_actions,
    render_editable_notes_page_with_previews, render_editor_page_with_members,
    render_forgot_password_page, render_login_page, render_register_page,
    render_reset_password_page, render_reset_success_page,
};
use sqlx::PgPool;
use std::net::{IpAddr, SocketAddr};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/login", get(login_page).post(login))
        .route(
            "/{locale}/register",
            get(register_page).post(register_submit),
        )
        .route(
            "/{locale}/forgot-password",
            get(forgot_page).post(forgot_submit),
        )
        .route(
            "/{locale}/reset-password",
            get(reset_page).post(reset_submit),
        )
        .route("/{locale}/notes", get(notes).post(search_notes))
        .route("/{locale}/notes/new", get(new_note).post(create_note))
        .route("/{locale}/notes/{id}", get(detail))
        .route("/{locale}/notes/{id}/edit", get(editor).post(update_note))
        .route("/{locale}/notes/{id}/pin", axum::routing::post(set_pin))
        .route(
            "/{locale}/notes/{id}/delete",
            axum::routing::post(delete_note),
        )
}

enum PageError {
    Status(StatusCode),
    Login(String),
}
impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => {
                (status, status.canonical_reason().unwrap_or("Error")).into_response()
            }
            Self::Login(locale) => Redirect::to(&format!("/{locale}/login")).into_response(),
        }
    }
}
impl From<StatusCode> for PageError {
    fn from(status: StatusCode) -> Self {
        Self::Status(status)
    }
}
impl From<StoreError> for PageError {
    fn from(error: StoreError) -> Self {
        Self::Status(match error {
            StoreError::NotFound => StatusCode::NOT_FOUND,
            StoreError::InvalidMember => StatusCode::BAD_REQUEST,
            StoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        })
    }
}

fn valid_locale(locale: &str) -> Result<(), StatusCode> {
    if matches!(locale, "en" | "pt-BR" | "es") {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

// The SSR listener accepts only loopback traffic. Reject missing or unrelated browser
// origins on URL-encoded POSTs, including the endpoint that establishes a session.
fn check_origin(headers: &HeaderMap) -> Result<(), StatusCode> {
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("http");
    match (host, origin) {
        (Some(host), Some(origin)) if origin == format!("{scheme}://{host}") => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

pub(crate) const HIDE_PREVIEWS_COOKIE: &str = "solara.hide-previews";

/// Home, Notes and Settings must agree even on the first visit after a
/// TWA upgrade. The old localStorage preference cannot be read by SSR.
/// Only a single explicit opt-in can reveal previews. Conflicting cookies
/// (for example from different paths) fail closed.
pub(crate) fn hide_previews(headers: &HeaderMap) -> bool {
    let mut opted_in = false;
    for line in headers.get_all(header::COOKIE) {
        let Ok(text) = line.to_str() else { return true };
        for item in text.split(';') {
            let (name, value) = item.trim().split_once('=').unwrap_or((item.trim(), ""));
            if name.trim() == HIDE_PREVIEWS_COOKIE {
                if opted_in || value != "false" {
                    return true;
                }
                opted_in = true;
            }
        }
    }
    !opted_in
}

fn preview_excerpt(content: &str) -> String {
    content.chars().take(300).collect()
}

fn encode_path_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Redirect with the session cookie set exactly like `auth_http::login`
/// (`SessionToken::set_cookie`).
fn session_redirect(location: &str, cookie: &str) -> Result<Response, StatusCode> {
    let mut response = Redirect::to(location).into_response();
    let cookie = HeaderValue::from_str(cookie).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(response)
}

async fn owner(pool: &PgPool, headers: &HeaderMap, locale: &str) -> Result<String, PageError> {
    valid_locale(locale)?;
    match identity(pool, headers).await {
        Ok(identity) => Ok(identity.system_id),
        Err(StatusCode::UNAUTHORIZED) => Err(PageError::Login(locale.to_owned())),
        Err(status) => Err(status.into()),
    }
}

async fn login_page(Path(locale): Path<String>) -> Result<Html<String>, StatusCode> {
    valid_locale(&locale)?;
    Ok(Html(render_login_page(&locale, String::new(), None)))
}

#[derive(Deserialize)]
struct LoginForm {
    email: String,
    password: String,
}

async fn login(
    State(pool): State<PgPool>,
    Path(locale): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Result<Response, StatusCode> {
    valid_locale(&locale)?;
    check_origin(&headers)?;
    let (status, error) =
        match solara_auth::login(&pool, peer.ip(), &form.email, &form.password).await {
            // TS login sends the browser to "/" (the locale home).
            Ok(Some(token)) => return session_redirect(&format!("/{locale}"), &token.set_cookie()),
            Ok(None) => (StatusCode::UNAUTHORIZED, LoginError::Credentials),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, LoginError::Unavailable),
        };
    Ok((
        status,
        Html(render_login_page(&locale, form.email, Some(error))),
    )
        .into_response())
}

// --- Register -------------------------------------------------------------
// Mirrors app/(auth)/register/page.tsx: POST /api/register, then an
// immediate credentials sign-in landing on the locale home. Validation runs
// before the sign-up rate-limit consume so malformed submits re-render
// without touching the database (the JSON API keeps its original order).

async fn register_page(Path(locale): Path<String>) -> Result<Html<String>, StatusCode> {
    valid_locale(&locale)?;
    Ok(Html(render_register_page(
        &locale,
        RegisterDraft::default(),
        None,
    )))
}

#[derive(Deserialize)]
struct RegisterForm {
    name: String,
    email: String,
    password: String,
    #[serde(rename = "accountType", default)]
    account_type: Option<String>,
}

impl RegisterForm {
    fn draft(&self) -> RegisterDraft {
        RegisterDraft {
            name: self.name.clone(),
            email: self.email.clone(),
            account_type: if self.account_type.as_deref() == Some("singlet") {
                "singlet".to_owned()
            } else {
                "system".to_owned()
            },
        }
    }
}

fn signup_failure(error: solara_auth::registration::SignupError) -> (StatusCode, RegisterError) {
    use solara_auth::registration::SignupError;
    match error {
        SignupError::Required => (StatusCode::BAD_REQUEST, RegisterError::Required),
        SignupError::Email => (StatusCode::BAD_REQUEST, RegisterError::Email),
        SignupError::Password => (StatusCode::BAD_REQUEST, RegisterError::Password),
        SignupError::Duplicate => (StatusCode::CONFLICT, RegisterError::Duplicate),
        SignupError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, RegisterError::Unavailable),
    }
}

fn register_failure(
    locale: &str,
    draft: RegisterDraft,
    status: StatusCode,
    error: RegisterError,
) -> Response {
    (
        status,
        Html(render_register_page(locale, draft, Some(error))),
    )
        .into_response()
}

async fn register_submit(
    State(pool): State<PgPool>,
    Path(locale): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<RegisterForm>,
) -> Result<Response, StatusCode> {
    valid_locale(&locale)?;
    check_origin(&headers)?;
    let draft = form.draft();
    let signup = match solara_auth::registration::Signup::validate(
        &form.name,
        &form.email,
        &form.password,
        None,
        form.account_type.as_deref(),
    ) {
        Ok(signup) => signup,
        Err(error) => {
            let (status, error) = signup_failure(error);
            return Ok(register_failure(&locale, draft, status, error));
        }
    };
    match solara_auth::registration::allow_attempt(&pool, peer.ip()).await {
        Ok(true) => {}
        Ok(false) => {
            return Ok(register_failure(
                &locale,
                draft,
                StatusCode::TOO_MANY_REQUESTS,
                RegisterError::RateLimited,
            ));
        }
        Err(_) => {
            return Ok(register_failure(
                &locale,
                draft,
                StatusCode::SERVICE_UNAVAILABLE,
                RegisterError::Unavailable,
            ));
        }
    }
    let email = signup.email.clone();
    match signup.save(&pool).await {
        Ok(()) => match solara_auth::login(&pool, peer.ip(), &email, &form.password).await {
            // TS register signs in right after creating the account.
            Ok(Some(token)) => session_redirect(&format!("/{locale}"), &token.set_cookie()),
            _ => Ok(Redirect::to(&format!("/{locale}/login")).into_response()),
        },
        Err(error) => {
            let (status, error) = signup_failure(error);
            Ok(register_failure(&locale, draft, status, error))
        }
    }
}

// --- Password reset -------------------------------------------------------
// The request/confirm logic mirrors crate::password_reset (its helpers are
// private to that module, so the SQL/token/mail steps are repeated here for
// the SSR forms; fold them into shared pub(crate) helpers when that module
// opens up). Observable behaviour matches the JSON API, including the
// anti-enumeration generic success. Cheap pre-checks (email shape, token
// length, password strength) run before any rate-limit consume.

#[derive(Debug, PartialEq, Eq)]
enum ResetRequestOutcome {
    Sent,
    RateLimited,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
enum ResetConfirmOutcome {
    Done,
    InvalidToken,
    WeakPassword,
    RateLimited,
    Unavailable,
}

fn reset_js_trim(value: &str) -> &str {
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

fn normalize_reset_email(value: &str) -> Option<String> {
    let normalized = reset_js_trim(value).to_lowercase();
    if normalized.is_empty() || !normalized.contains('@') {
        None
    } else {
        Some(normalized)
    }
}

async fn consume_reset(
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

const RESET_B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn reset_base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(RESET_B64URL[(n >> 18) as usize & 63] as char);
        out.push(RESET_B64URL[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(RESET_B64URL[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(RESET_B64URL[n as usize & 63] as char);
        }
    }
    out
}

fn reset_hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn reset_generate_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    reset_base64url(&bytes)
}

fn reset_hash_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    reset_hex_encode(&Sha256::digest(token.as_bytes()))
}

fn reset_random_id() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    reset_hex_encode(&bytes)
}

fn reset_email_configured() -> bool {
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

/// Same plain-text body as the TS mailer / `password_reset::deliver`.
/// Returns false on any transport failure; the caller still answers with
/// the generic success state and never logs the URL or token.
async fn deliver_reset(email: &str, reset_url: &str) -> bool {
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

async fn forgot_page(Path(locale): Path<String>) -> Result<Html<String>, StatusCode> {
    valid_locale(&locale)?;
    Ok(Html(render_forgot_password_page(
        &locale,
        String::new(),
        None,
        false,
    )))
}

#[derive(Deserialize)]
struct ForgotForm {
    email: String,
}

async fn request_reset(
    pool: &PgPool,
    ip: IpAddr,
    locale: &str,
    raw_email: &str,
) -> ResetRequestOutcome {
    let Some(email) = normalize_reset_email(raw_email) else {
        return ResetRequestOutcome::Sent;
    };
    let (allowed, _) =
        match consume_reset(pool, &format!("password-reset-request:ip:{ip}"), 10, 15).await {
            Ok(value) => value,
            Err(_) => return ResetRequestOutcome::Unavailable,
        };
    if !allowed {
        return ResetRequestOutcome::RateLimited;
    }
    let (allowed, _) = match consume_reset(
        pool,
        &format!("password-reset-request:email:{email}"),
        3,
        60,
    )
    .await
    {
        Ok(value) => value,
        Err(_) => return ResetRequestOutcome::Unavailable,
    };
    if !allowed {
        return ResetRequestOutcome::RateLimited;
    }
    if !reset_email_configured() {
        return ResetRequestOutcome::Unavailable;
    }
    let system_id: Option<String> =
        match sqlx::query_scalar("SELECT id FROM systems WHERE email = $1")
            .bind(&email)
            .fetch_optional(pool)
            .await
        {
            Ok(value) => value,
            Err(_) => return ResetRequestOutcome::Unavailable,
        };
    let Some(system_id) = system_id else {
        return ResetRequestOutcome::Sent;
    };
    let raw_token = reset_generate_token();
    let token_hash = reset_hash_token(&raw_token);
    let token_id = reset_random_id();
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return ResetRequestOutcome::Unavailable,
    };
    let steps = async {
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
        tx.commit().await
    };
    if steps.await.is_err() {
        return ResetRequestOutcome::Unavailable;
    }
    let reset_url = format!(
        "{}/{locale}/reset-password?token={}",
        reset_base_url(),
        raw_token
    );
    if !deliver_reset(&email, &reset_url).await {
        eprintln!("Password reset email was not delivered (system {system_id}).");
    }
    ResetRequestOutcome::Sent
}

async fn forgot_submit(
    State(pool): State<PgPool>,
    Path(locale): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<ForgotForm>,
) -> Result<Response, StatusCode> {
    valid_locale(&locale)?;
    check_origin(&headers)?;
    // TS shows the generic "sent" state for unknown emails and malformed
    // addresses alike; only rate-limit / configuration failures re-render
    // the form (with the send-failed message).
    match request_reset(&pool, peer.ip(), &locale, &form.email).await {
        ResetRequestOutcome::Sent => Ok((
            StatusCode::OK,
            Html(render_forgot_password_page(
                &locale,
                String::new(),
                None,
                true,
            )),
        )
            .into_response()),
        ResetRequestOutcome::RateLimited => Ok((
            StatusCode::TOO_MANY_REQUESTS,
            Html(render_forgot_password_page(
                &locale,
                form.email,
                Some(ForgotError::SendFailed),
                false,
            )),
        )
            .into_response()),
        ResetRequestOutcome::Unavailable => Ok((
            StatusCode::SERVICE_UNAVAILABLE,
            Html(render_forgot_password_page(
                &locale,
                form.email,
                Some(ForgotError::SendFailed),
                false,
            )),
        )
            .into_response()),
    }
}

#[derive(Deserialize)]
struct ResetQuery {
    token: Option<String>,
}

async fn reset_page(
    Path(locale): Path<String>,
    Query(query): Query<ResetQuery>,
) -> Result<Html<String>, StatusCode> {
    valid_locale(&locale)?;
    let token = query.token.unwrap_or_default();
    let error = if reset_js_trim(&token).is_empty() {
        Some(ResetError::NoToken)
    } else {
        None
    };
    Ok(Html(render_reset_password_page(&locale, token, error)))
}

#[derive(Deserialize)]
struct ResetForm {
    #[serde(default)]
    token: String,
    password: String,
    confirm: String,
}

async fn confirm_reset(
    pool: &PgPool,
    ip: IpAddr,
    token: &str,
    password: &str,
) -> ResetConfirmOutcome {
    if token.encode_utf16().count() < 32 {
        return ResetConfirmOutcome::InvalidToken;
    }
    if password.encode_utf16().count() < 8 {
        return ResetConfirmOutcome::WeakPassword;
    }
    let (allowed, _) =
        match consume_reset(pool, &format!("password-reset-confirm:ip:{ip}"), 20, 15).await {
            Ok(value) => value,
            Err(_) => return ResetConfirmOutcome::Unavailable,
        };
    if !allowed {
        return ResetConfirmOutcome::RateLimited;
    }
    let token_hash = reset_hash_token(token);
    let (allowed, _) = match consume_reset(
        pool,
        &format!("password-reset-confirm:token:{token_hash}"),
        5,
        15,
    )
    .await
    {
        Ok(value) => value,
        Err(_) => return ResetConfirmOutcome::Unavailable,
    };
    if !allowed {
        return ResetConfirmOutcome::RateLimited;
    }
    let claimed: Option<String> = match sqlx::query_scalar(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING system_id",
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    {
        Ok(value) => value,
        Err(_) => return ResetConfirmOutcome::Unavailable,
    };
    let Some(system_id) = claimed else {
        return ResetConfirmOutcome::InvalidToken;
    };
    let password = password.to_owned();
    let password_hash = match tokio::task::spawn_blocking(move || bcrypt::hash(password, 12)).await
    {
        Ok(Ok(hash)) => hash,
        _ => return ResetConfirmOutcome::Unavailable,
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return ResetConfirmOutcome::Unavailable,
    };
    let steps = async {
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
        // MJ-1: a password reset revokes every existing session, so a
        // stolen token cannot survive the victim changing their password.
        sqlx::query("DELETE FROM rust_sessions WHERE system_id = $1")
            .bind(&system_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    };
    if steps.await.is_err() {
        return ResetConfirmOutcome::Unavailable;
    }
    ResetConfirmOutcome::Done
}

async fn reset_submit(
    State(pool): State<PgPool>,
    Path(locale): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<ResetForm>,
) -> Result<Response, StatusCode> {
    valid_locale(&locale)?;
    check_origin(&headers)?;
    // TS checks the confirmation client-side before calling the API.
    if form.password != form.confirm {
        let page = render_reset_password_page(&locale, form.token, Some(ResetError::Mismatch));
        return Ok((StatusCode::BAD_REQUEST, Html(page)).into_response());
    }
    let (status, error) = match confirm_reset(&pool, peer.ip(), &form.token, &form.password).await {
        ResetConfirmOutcome::Done => {
            return Ok((StatusCode::OK, Html(render_reset_success_page(&locale))).into_response());
        }
        ResetConfirmOutcome::InvalidToken => (StatusCode::BAD_REQUEST, ResetError::Invalid),
        ResetConfirmOutcome::WeakPassword => (StatusCode::BAD_REQUEST, ResetError::WeakPassword),
        ResetConfirmOutcome::RateLimited => {
            (StatusCode::TOO_MANY_REQUESTS, ResetError::RateLimited)
        }
        ResetConfirmOutcome::Unavailable => {
            (StatusCode::SERVICE_UNAVAILABLE, ResetError::Unavailable)
        }
    };
    Ok((
        status,
        Html(render_reset_password_page(&locale, form.token, Some(error))),
    )
        .into_response())
}

async fn list(
    pool: PgPool,
    headers: HeaderMap,
    locale: String,
    query: &str,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let hide = hide_previews(&headers);
    let needle = search::normalize(query);
    let store = NotesStore::new(pool);
    let mut offset = 0;
    let mut summaries = Vec::new();
    loop {
        let batch = store.list(&owner, 200, offset).await?;
        let size = batch.len();
        for note in batch {
            let title = note.title.unwrap_or_default();
            if needle.is_empty()
                || [
                    title.as_str(),
                    &note.content,
                    note.category.as_deref().unwrap_or(""),
                ]
                .iter()
                .any(|value| search::normalize(value).contains(&needle))
            {
                summaries.push(NoteListItem {
                    summary: NoteSummary {
                        id: note.id,
                        title,
                        category: note.category,
                        is_private: note.is_private != 0,
                    },
                    // Hidden previews keep the body out of the HTML entirely.
                    preview: if hide {
                        None
                    } else {
                        Some(preview_excerpt(&note.content))
                    },
                });
            }
        }
        if size < 200 {
            break;
        }
        offset += size as i64;
    }
    Ok(Html(render_editable_notes_page_with_previews(
        &locale, summaries, query, hide,
    )))
}

async fn notes(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    list(pool, headers, locale, "").await
}

#[derive(Deserialize)]
struct SearchForm {
    q: String,
}

async fn search_notes(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<SearchForm>,
) -> Result<Html<String>, PageError> {
    check_origin(&headers)?;
    list(pool, headers, locale, &form.q).await
}

async fn detail(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let row = NotesStore::new(pool).get(&owner, &id).await?;
    let is_pinned = row.is_pinned;
    let note = NoteDetail {
        summary: NoteSummary {
            id: row.id,
            title: row.title.unwrap_or_default(),
            category: row.category,
            is_private: row.is_private != 0,
        },
        content: row.content,
    };
    Ok(Html(render_editable_note_page_with_actions(
        &locale, note, is_pinned,
    )))
}

fn draft(row: Note) -> NoteDraft {
    NoteDraft {
        title: row.title.unwrap_or_default(),
        content: row.content,
        category: row.category.unwrap_or_default(),
        private: row.is_private != 0,
        pinned: row.is_pinned,
        was_pinned: row.is_pinned,
        member_id: row.member_id,
    }
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    id: String,
    name: String,
}

/// The signed-in system's own active (non-archived) members for the editor
/// picker, name-ordered like the members list. When `selected` points at a
/// member who is archived now, that member is appended so saving the editor
/// does not silently drop an existing link (the store accepts any owned
/// member; the picker only offers active ones for new links).
async fn member_options(
    pool: &PgPool,
    owner: &str,
    selected: Option<&str>,
) -> Result<Vec<MemberOption>, PageError> {
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT id, name FROM members
         WHERE system_id = $1 AND is_archived = 0
         ORDER BY name ASC, id ASC LIMIT 500",
    )
    .bind(owner)
    .fetch_all(pool)
    .await
    .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;
    let mut options: Vec<MemberOption> = rows
        .into_iter()
        .map(|row| MemberOption {
            id: row.id,
            name: row.name,
        })
        .collect();
    if let Some(selected) = selected.filter(|v| !v.trim().is_empty())
        && !options.iter().any(|member| member.id == selected)
    {
        let existing: Option<MemberRow> =
            sqlx::query_as("SELECT id, name FROM members WHERE system_id = $1 AND id = $2")
                .bind(owner)
                .bind(selected)
                .fetch_optional(pool)
                .await
                .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;
        if let Some(row) = existing {
            options.push(MemberOption {
                id: row.id,
                name: row.name,
            });
        }
    }
    Ok(options)
}

async fn editor(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let note = NotesStore::new(pool.clone()).get(&owner, &id).await?;
    let members = member_options(&pool, &owner, note.member_id.as_deref()).await?;
    Ok(Html(render_editor_page_with_members(
        &locale,
        Some(&id),
        draft(note),
        &members,
        None,
    )))
}

async fn new_note(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let members = member_options(&pool, &owner, None).await?;
    Ok(Html(render_editor_page_with_members(
        &locale,
        None,
        NoteDraft::default(),
        &members,
        None,
    )))
}

#[derive(Deserialize)]
struct EditorForm {
    #[serde(default)]
    title: String,
    content: String,
    #[serde(default)]
    category: String,
    #[serde(rename = "memberId", alias = "member_id", default)]
    member_id: Option<String>,
    private: Option<bool>,
    pinned: Option<bool>,
    was_pinned: Option<bool>,
}

impl EditorForm {
    fn fields(&self, mode: Mode) -> Result<NoteFields, String> {
        let pinned = self.pinned.unwrap_or(false);
        let mut values =
            json!({ "title": self.title, "content": self.content, "category": self.category });
        // Absent on create means private (the domain default for new notes);
        // absent on update preserves the stored audience/member.
        match self.private {
            Some(private) => values["isPrivate"] = json!(private),
            None if mode == Mode::Create => values["isPrivate"] = json!(true),
            None => {}
        }
        if let Some(member_id) = &self.member_id {
            values["memberId"] = json!(member_id);
        }
        if mode == Mode::Create || self.was_pinned != Some(pinned) {
            values["isPinned"] = json!(pinned);
        }
        normalize(&values, mode)
    }
    fn into_draft(self, mode: Mode) -> NoteDraft {
        NoteDraft {
            title: self.title,
            content: self.content,
            category: self.category,
            private: self.private.unwrap_or(mode == Mode::Create),
            pinned: self.pinned.unwrap_or(false),
            was_pinned: self.was_pinned.unwrap_or(false),
            member_id: self
                .member_id
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
        }
    }
}

async fn save(
    pool: PgPool,
    headers: HeaderMap,
    locale: String,
    id: Option<String>,
    form: EditorForm,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let store = NotesStore::new(pool.clone());
    let mode = if id.is_some() {
        Mode::Update
    } else {
        Mode::Create
    };
    let (status, error) = match form.fields(mode) {
        Err(_) => (StatusCode::UNPROCESSABLE_ENTITY, EditError::Invalid),
        Ok(fields) => {
            let result = match id.as_deref() {
                None => store.create(&owner, &fields).await,
                Some(id) => store.update(&owner, id, &fields).await,
            };
            match result {
                Ok(_) => return Ok(Redirect::to(&format!("/{locale}/notes")).into_response()),
                Err(StoreError::Database(_)) => {
                    (StatusCode::SERVICE_UNAVAILABLE, EditError::Unavailable)
                }
                Err(other) => return Err(other.into()),
            }
        }
    };
    let draft = form.into_draft(mode);
    // Re-rendering a failed submit keeps the draft; a picker reload failure
    // degrades to an empty picker instead of losing the draft behind a 503.
    let members = member_options(&pool, &owner, draft.member_id.as_deref())
        .await
        .unwrap_or_default();
    Ok((
        status,
        Html(render_editor_page_with_members(
            &locale,
            id.as_deref(),
            draft,
            &members,
            Some(error),
        )),
    )
        .into_response())
}

async fn create_note(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<EditorForm>,
) -> Result<Response, PageError> {
    save(pool, headers, locale, None, form).await
}
async fn update_note(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<EditorForm>,
) -> Result<Response, PageError> {
    save(pool, headers, locale, Some(id), form).await
}

#[derive(Deserialize)]
struct PinForm {
    #[serde(default)]
    pinned: Option<String>,
    #[serde(default)]
    action: Option<String>,
}

/// Desired pin state from the detail-page form: an explicit `pinned`
/// true/false wins, then `action=pin|unpin`, otherwise toggle.
fn pin_desired(form: &PinForm, current: bool) -> bool {
    match form.pinned.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => match form.action.as_deref() {
            Some("pin") => true,
            Some("unpin") => false,
            _ => !current,
        },
    }
}

async fn set_pin(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<PinForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let store = NotesStore::new(pool);
    let row = store.get(&owner, &id).await?;
    let desired = pin_desired(&form, row.is_pinned);
    let fields = NoteFields {
        title: row.title,
        content: row.content,
        category: row.category,
        member_id: None,
        is_private: None,
        is_pinned: Some(desired),
    };
    store.update(&owner, &id, &fields).await?;
    Ok(Redirect::to(&format!("/{locale}/notes/{}", encode_path_segment(&id))).into_response())
}

async fn delete_note(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    NotesStore::new(pool).delete(&owner, &id).await?;
    Ok(Redirect::to(&format!("/{locale}/notes")).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn note_form_ignores_an_unchanged_pin() {
        let form = EditorForm {
            title: "Updated".into(),
            content: "text".into(),
            category: "".into(),
            member_id: None,
            private: Some(true),
            pinned: Some(true),
            was_pinned: Some(true),
        };
        assert_eq!(form.fields(Mode::Update).unwrap().is_pinned, None);
    }

    fn editor_form(private: Option<bool>, member_id: Option<&str>) -> EditorForm {
        EditorForm {
            title: "T".into(),
            content: "text".into(),
            category: "".into(),
            member_id: member_id.map(str::to_owned),
            private,
            pinned: None,
            was_pinned: Some(false),
        }
    }

    #[test]
    fn new_notes_default_to_private_and_updates_preserve_audience_and_member() {
        let created = editor_form(None, None).fields(Mode::Create).unwrap();
        assert_eq!(created.is_private, Some(true));
        assert_eq!(created.member_id, Some(None));

        let updated = editor_form(None, None).fields(Mode::Update).unwrap();
        assert_eq!(updated.is_private, None);
        assert_eq!(updated.member_id, None);

        let linked = editor_form(Some(false), Some("  m1  "))
            .fields(Mode::Create)
            .unwrap();
        assert_eq!(linked.is_private, Some(false));
        assert_eq!(linked.member_id, Some(Some("m1".to_owned())));

        let cleared = editor_form(Some(true), Some(""))
            .fields(Mode::Update)
            .unwrap();
        assert_eq!(cleared.member_id, Some(None));
    }

    #[test]
    fn hide_previews_cookie_defaults_to_hidden_and_only_explicit_false_shows() {
        let with_cookie = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(&format!("solara.hide-previews={value}")).unwrap(),
            );
            headers
        };
        assert!(hide_previews(&HeaderMap::new()));
        assert!(hide_previews(&with_cookie("true")));
        assert!(!hide_previews(&with_cookie("false")));
        assert!(hide_previews(&with_cookie("garbage")));
        let mut mixed = HeaderMap::new();
        mixed.insert(
            header::COOKIE,
            HeaderValue::from_static("other=1; solara.hide-previews=false; theme=dark"),
        );
        assert!(!hide_previews(&mixed));
        mixed.append(
            header::COOKIE,
            HeaderValue::from_static("solara.hide-previews=true"),
        );
        assert!(hide_previews(&mixed));
        assert!(hide_previews(&with_cookie("false; solara.hide-previews")));
        assert!(hide_previews(&with_cookie(
            "false; solara.hide-previews=false"
        )));
    }

    #[test]
    fn preview_excerpt_truncates_on_char_boundaries() {
        let long = "á".repeat(400);
        let excerpt = preview_excerpt(&long);
        assert_eq!(excerpt.chars().count(), 300);
        assert_eq!(preview_excerpt("short"), "short");
    }

    #[test]
    fn pin_desired_prefers_explicit_state_then_action_then_toggle() {
        let form = |pinned: Option<&str>, action: Option<&str>| PinForm {
            pinned: pinned.map(str::to_owned),
            action: action.map(str::to_owned),
        };
        assert!(pin_desired(&form(Some("true"), Some("unpin")), false));
        assert!(!pin_desired(&form(Some("false"), Some("pin")), true));
        assert!(pin_desired(&form(None, Some("pin")), false));
        assert!(!pin_desired(&form(None, Some("unpin")), true));
        assert!(pin_desired(&form(None, None), false));
        assert!(!pin_desired(&form(None, None), true));
    }

    #[test]
    fn note_paths_encode_the_id_segment() {
        assert_eq!(encode_path_segment("a/b?c"), "a%2Fb%3Fc");
        assert_eq!(encode_path_segment("abc-1"), "abc-1");
    }

    #[test]
    fn same_origin_post_is_required() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("localhost:39180"));
        assert!(check_origin(&headers).is_err());
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:39180"),
        );
        assert!(check_origin(&headers).is_ok());
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://other.example"),
        );
        assert!(check_origin(&headers).is_err());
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

    fn lazy_pool() -> PgPool {
        // Never queried: every test below exits before the first DB call.
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap()
    }

    fn peer() -> ConnectInfo<SocketAddr> {
        ConnectInfo("127.0.0.1:39180".parse().unwrap())
    }

    fn origin_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("localhost:39180"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:39180"),
        );
        headers
    }

    async fn body_text(response: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(response.into_body(), 64 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn auth_pages_reject_unknown_locale() {
        assert_eq!(
            register_page(Path("fr".into())).await.unwrap_err(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            forgot_page(Path("fr".into())).await.unwrap_err(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            reset_page(Path("fr".into()), Query(ResetQuery { token: None }))
                .await
                .unwrap_err(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            login_page(Path("fr".into())).await.unwrap_err(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn auth_posts_require_same_origin_before_db() {
        let response = register_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            HeaderMap::new(),
            Form(RegisterForm {
                name: "Sys".into(),
                email: "a@example.test".into(),
                password: "long-enough".into(),
                account_type: None,
            }),
        )
        .await;
        assert_eq!(response.unwrap_err(), StatusCode::FORBIDDEN);

        let response = forgot_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            HeaderMap::new(),
            Form(ForgotForm {
                email: "a@example.test".into(),
            }),
        )
        .await;
        assert_eq!(response.unwrap_err(), StatusCode::FORBIDDEN);

        let response = reset_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            HeaderMap::new(),
            Form(ResetForm {
                token: "t".repeat(40),
                password: "long-enough".into(),
                confirm: "long-enough".into(),
            }),
        )
        .await;
        assert_eq!(response.unwrap_err(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn pin_and_delete_posts_require_same_origin_before_db() {
        let pin = set_pin(
            State(lazy_pool()),
            HeaderMap::new(),
            Path(("pt-BR".into(), "n1".into())),
            Form(PinForm {
                pinned: Some("true".into()),
                action: None,
            }),
        )
        .await;
        assert!(matches!(pin, Err(PageError::Status(StatusCode::FORBIDDEN))));

        let delete = delete_note(
            State(lazy_pool()),
            HeaderMap::new(),
            Path(("pt-BR".into(), "n1".into())),
        )
        .await;
        assert!(matches!(
            delete,
            Err(PageError::Status(StatusCode::FORBIDDEN))
        ));
    }

    #[tokio::test]
    async fn reset_mismatch_rerenders_without_db_or_password_echo() {
        let token = "t".repeat(40);
        let response = reset_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            origin_headers(),
            Form(ResetForm {
                token: token.clone(),
                password: "sentinel-password-1".into(),
                confirm: "sentinel-password-2".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(html.contains("As senhas não coincidem"), "{html}");
        assert!(html.contains(&token), "{html}");
        assert!(!html.contains("sentinel-password-1"), "{html}");
        assert!(!html.contains("sentinel-password-2"), "{html}");
    }

    #[tokio::test]
    async fn reset_short_token_and_weak_password_stop_before_db() {
        let response = reset_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            origin_headers(),
            Form(ResetForm {
                token: "short".into(),
                password: "long-enough".into(),
                confirm: "long-enough".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(
            html.contains("Esse link de redefinição é inválido ou expirou."),
            "{html}"
        );

        let response = reset_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            origin_headers(),
            Form(ResetForm {
                token: "t".repeat(40),
                password: "short".into(),
                confirm: "short".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(
            html.contains("A senha precisa ter pelo menos 8 caracteres."),
            "{html}"
        );
        assert!(!html.contains("value=\"short\""), "{html}");
    }

    #[tokio::test]
    async fn register_invalid_email_rerenders_before_db_without_password() {
        let response = register_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            origin_headers(),
            Form(RegisterForm {
                name: "My system".into(),
                email: "not-an-email".into(),
                password: "sentinel-password".into(),
                account_type: Some("singlet".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(
            html.contains("Please enter a valid email address"),
            "{html}"
        );
        assert!(html.contains("not-an-email"), "{html}");
        assert!(html.contains("value=\"singlet\" checked"), "{html}");
        assert!(!html.contains("sentinel-password"), "{html}");
    }

    #[tokio::test]
    async fn forgot_malformed_email_gets_generic_success_before_db() {
        let response = forgot_submit(
            State(lazy_pool()),
            Path("pt-BR".into()),
            peer(),
            origin_headers(),
            Form(ForgotForm {
                email: "no-at-sign".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(
            html.contains("Link enviado! Verifique seu e-mail."),
            "{html}"
        );
        assert!(!html.contains("no-at-sign"), "{html}");
    }

    #[tokio::test]
    async fn reset_get_renders_token_or_no_token_message() {
        let token = "t".repeat(40);
        let page = reset_page(
            Path("pt-BR".into()),
            Query(ResetQuery {
                token: Some(token.clone()),
            }),
        )
        .await
        .unwrap();
        let html = page.0;
        assert!(html.contains("Nova senha"), "{html}");
        assert!(html.contains(&token), "{html}");

        let page = reset_page(Path("en".into()), Query(ResetQuery { token: None }))
            .await
            .unwrap();
        assert!(page.0.contains("No reset token found."), "{}", page.0);
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn confirm_reset_consumes_token_and_rehashes_only_its_account() {
        let pool = sqlx::postgres::PgPoolOptions::new()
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
        sqlx::query(
            "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at)
             VALUES ('t1', 'a', $1, now() + interval '30 minutes', now())",
        )
        .bind(reset_hash_token(&token))
        .execute(&pool)
        .await
        .unwrap();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();

        // Weak password is rejected before the token is consumed.
        assert_eq!(
            confirm_reset(&pool, ip, &token, "short").await,
            ResetConfirmOutcome::WeakPassword
        );
        assert_eq!(
            confirm_reset(&pool, ip, &token, "new-password").await,
            ResetConfirmOutcome::Done
        );
        let stored: String = sqlx::query_scalar("SELECT password_hash FROM systems WHERE id = 'a'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(bcrypt::verify("new-password", &stored).unwrap());
        let other: String = sqlx::query_scalar("SELECT password_hash FROM systems WHERE id = 'b'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(other, old_hash);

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
            assert_eq!(
                confirm_reset(&pool, ip, &reused, "another-password").await,
                ResetConfirmOutcome::InvalidToken
            );
        }
    }
}
