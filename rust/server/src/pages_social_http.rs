//! SSR social + settings pages under `/{locale}/friends`,
//! `/{locale}/notifications` and `/{locale}/settings/**`, mirroring the TS
//! pages of the same names. Rendering lives in `solara_ui::pages_social`;
//! this module owns the session gate, the same-origin POST check (both
//! copied from `preview.rs`), form parsing and the store calls.
//!
//! Wiring (orchestrator): declare `mod pages_social_http;` and merge
//! [`routes()`] like the sibling modules. The profile and import routes
//! carry their own body limits (2 MiB / 16 MiB, mirroring
//! `account_profile::REQUIRED_BODY_LIMIT` and
//! `import_http::REQUIRED_BODY_LIMIT`).
//!
//! Deliberate deviations, all forced by the absence of JavaScript:
//! - TS tabs/sheets become stacked sections and plain forms; destructive
//!   confirms become a form whose submit is the confirmation (the TS
//!   delete-account confirm word/e-mail/acknowledge checks are enforced
//!   server-side here, stricter than the JSON API, which checks only
//!   e-mail + acknowledge like the TS page's API contract).
//! - `settings/privacy` hide-previews is device-local `localStorage` in TS
//!   (`lib/use-hide-previews.ts`, key `solara.hide-previews`) with no
//!   store/API behind it; the SSR equivalent is a `solara.hide-previews`
//!   cookie set by the toggle form below.
//! - `settings/notifications` push permission/subscription and the test
//!   notification are browser-only in TS; the SSR page renders the status
//!   copy, the enable/test controls and the public VAPID key (from
//!   `NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY`, trimmed; empty renders the
//!   not-configured state), and `/push-subscribe.js` drives the same
//!   `pushManager.subscribe` + token/test JSON APIs as
//!   `lib/notifications/browser.ts`. The TS page offers no
//!   revoke/disable control, so none is rendered here either (the DELETE
//!   token route exists for API/native clients).
//! - `settings/theme` persists per-device client-side in TS
//!   (`lib/theme.ts`); the SSR page displays the Solara defaults.
//! - `settings/integrations` token save stores the PluralKit token
//!   encrypted (`member_sync::upsert_persisted_token`) and shows the
//!   connected status from a persisted token; the live test/apply preview
//!   stays on the JSON `POST /api/integrations/member-sync` API, which
//!   needs the browser-held token round-trip.
//! - Profile avatar file upload stays the TS client's data-URL conversion;
//!   the SSR form takes the image URL (HTTPS or data URL) as text and
//!   validates it with the same rules as the JSON API.
//! - Import takes the exported JSON as pasted text instead of a file
//!   picker (the urlencoded form posts to the same `import_bundle` logic).

use crate::account_profile::is_valid_avatar_url;
use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use solara_domain::trim_js;
use solara_store::{
    custom_fields::{
        NewCustomField, create, delete as store_delete_field, get as store_get_field, list,
        normalize_custom_field_description, normalize_custom_field_name,
        parse_custom_field_options, parse_custom_field_type, update,
    },
    friends::{
        FriendsList, RespondAction, RespondError, SendError, delete_friend, list_friends,
        normalize_email, respond_request, send_request,
    },
    import::{ImportError, import_bundle},
    member_sync::{IntegrationTokenSecrets, read_persisted_token, upsert_persisted_token},
    notifications::{list as store_list_notifications, mark_all_read, set_read, unread_count},
    sharing::{
        SharingError, ensure_active_friendship, get_sharing, parse_visibility, set_all_visibility,
        unblock_account,
    },
};
use solara_ui::pages_social::{
    BlockRowView, CustomFieldRowView, CustomFieldsView, DeleteAccountView, FriendRequestView,
    FriendRowView, FriendsView, ImportErrorKind, ImportView, IntegrationsView, NotificationRowView,
    NotificationsView, PrivacyView, ProfileView, SettingsIndexView, SharingView,
    render_custom_fields_page, render_delete_account_page, render_friends_page, render_import_page,
    render_integrations_page, render_notification_settings_page, render_notifications_page,
    render_privacy_page, render_profile_page, render_settings_page, render_sharing_page,
    render_theme_page,
};
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

const PROFILE_BODY_LIMIT: usize = 2 * 1024 * 1024;
const IMPORT_BODY_LIMIT: usize = 16 * 1024 * 1024;
const HIDE_PREVIEWS_COOKIE: &str = "solara.hide-previews";
const DEFAULT_AVATAR_EMOJI: &str = "\u{2600}\u{FE0F}";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/friends", get(friends_page))
        .route("/{locale}/friends/invite", post(invite_friend))
        .route("/{locale}/friends/requests/{id}", post(respond_friend))
        .route(
            "/{locale}/friends/{friendSystemId}/remove",
            post(remove_friend),
        )
        .route(
            "/{locale}/friends/blocks/{systemId}/unblock",
            post(unblock_friend),
        )
        .route(
            "/{locale}/friends/sharing/{friendSystemId}",
            get(sharing_page).post(update_sharing),
        )
        .route("/{locale}/notifications", get(notifications_page))
        .route(
            "/{locale}/notifications/read-all",
            post(read_all_notifications),
        )
        .route(
            "/{locale}/notifications/{id}/read",
            post(mark_notification_read),
        )
        .route("/{locale}/settings", get(settings_page))
        .route("/{locale}/settings/account-type", post(update_account_type))
        .route("/{locale}/logout", post(logout_page))
        .route(
            "/{locale}/settings/privacy",
            get(privacy_page).post(save_privacy),
        )
        .route(
            "/{locale}/settings/notifications",
            get(notification_settings_page),
        )
        .route("/{locale}/settings/theme", get(theme_page))
        .route(
            "/{locale}/settings/integrations",
            get(integrations_page).post(save_integration_token),
        )
        .route(
            "/{locale}/settings/integrations/disconnect",
            post(disconnect_integration),
        )
        .route(
            "/{locale}/settings/custom-fields",
            get(custom_fields_page).post(create_custom_field),
        )
        .route(
            "/{locale}/settings/custom-fields/{id}/update",
            post(update_custom_field),
        )
        .route(
            "/{locale}/settings/custom-fields/{id}/delete",
            post(delete_custom_field),
        )
        .route(
            "/{locale}/settings/delete-account",
            get(delete_account_page).post(schedule_deletion),
        )
        .route(
            "/{locale}/settings/delete-account/cancel",
            post(cancel_deletion),
        )
        .merge(
            Router::new()
                .route(
                    "/{locale}/settings/profile",
                    get(profile_page).post(save_profile),
                )
                .layer(DefaultBodyLimit::max(PROFILE_BODY_LIMIT)),
        )
        .merge(
            Router::new()
                .route(
                    "/{locale}/settings/import",
                    get(import_page).post(import_data),
                )
                .layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
}

enum PageError {
    Status(StatusCode),
    Login(String),
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            // A bare status has no Content-Type/body, so a browser navigating
            // straight to it (e.g. an old sharing URL after unfriending)
            // starts a download instead of showing the error. Mirror
            // `preview.rs`: carry the canonical reason as a plain-text body.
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

impl From<sqlx::Error> for PageError {
    fn from(_: sqlx::Error) -> Self {
        Self::Status(StatusCode::SERVICE_UNAVAILABLE)
    }
}

impl From<SharingError> for PageError {
    fn from(error: SharingError) -> Self {
        Self::Status(match error {
            SharingError::FriendAccountNotFound
            | SharingError::ActiveFriendshipRequired
            | SharingError::MemberNotFound
            | SharingError::AccountNotFound
            | SharingError::BlockNotFound => StatusCode::NOT_FOUND,
            SharingError::Blocked => StatusCode::FORBIDDEN,
            SharingError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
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

/// Same loopback origin rule as `preview.rs::check_origin`.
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

/// Session gate copied from `preview.rs::owner`: identity runs before any
/// other query, so a missing cookie redirects to login without touching
/// the database.
async fn owner(pool: &PgPool, headers: &HeaderMap, locale: &str) -> Result<String, PageError> {
    valid_locale(locale)?;
    match identity(pool, headers).await {
        Ok(identity) => Ok(identity.system_id),
        Err(StatusCode::UNAUTHORIZED) => Err(PageError::Login(locale.to_owned())),
        Err(status) => Err(status.into()),
    }
}

fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

fn redirect_to(path: String) -> Result<Response, PageError> {
    Ok(Redirect::to(&path).into_response())
}

// ---------------------------------------------------------------------------
// Friends
// ---------------------------------------------------------------------------

fn friends_view(list: FriendsList) -> FriendsView {
    FriendsView {
        friends: list
            .friends
            .into_iter()
            .map(|friend| FriendRowView {
                front_names: friend
                    .current_front
                    .map(|front| {
                        front
                            .members
                            .into_iter()
                            .map(|member| member.name)
                            .collect()
                    })
                    .unwrap_or_default(),
                id: friend.id,
                name: friend.name,
                description: friend.description,
                avatar_emoji: friend.avatar_emoji,
            })
            .collect(),
        incoming: list
            .incoming_requests
            .into_iter()
            .map(|request| FriendRequestView {
                request_id: request.request_id,
                name: request.from.name,
                message: request.message,
            })
            .collect(),
        outgoing: list
            .outgoing_requests
            .into_iter()
            .map(|request| FriendRequestView {
                request_id: request.request_id,
                name: request.to.name,
                message: request.message,
            })
            .collect(),
        blocked_by_me: list
            .blocks
            .blocked_by_me
            .into_iter()
            .map(|block| BlockRowView {
                system_id: block.system.id,
                name: block.system.name,
            })
            .collect(),
        error: None,
    }
}

async fn load_friends(
    pool: &PgPool,
    owner: &str,
    error: Option<String>,
) -> Result<FriendsView, PageError> {
    let Some(list) = list_friends(pool, owner).await? else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    let mut view = friends_view(list);
    view.error = error;
    Ok(view)
}

async fn friends_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_friends(&pool, &owner, None).await?;
    Ok(Html(render_friends_page(&locale, &view)))
}

/// Durable fixed-window counter mirroring the TS invite limit
/// (`friend-req:{systemId}`, 20 per hour), copied from `friends_http.rs`.
/// `Err(retry_after_seconds)` when the attempt is over the limit.
async fn consume_invite(pool: &PgPool, system_id: &str) -> Result<Result<(), i64>, sqlx::Error> {
    let key = format!("friend-req:{system_id}");
    let (count, retry_after): (i32, i64) = sqlx::query_as(
        "INSERT INTO rate_limits (key, count, reset_at)
         VALUES ($1, 1, now() + interval '1 hour')
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN rate_limits.reset_at <= now() THEN 1 ELSE rate_limits.count + 1 END,
           reset_at = CASE WHEN rate_limits.reset_at <= now() THEN now() + interval '1 hour'
                           ELSE rate_limits.reset_at END
         RETURNING count,
                   GREATEST(1, CEIL(EXTRACT(EPOCH FROM (reset_at - now())))::bigint)",
    )
    .bind(&key)
    .fetch_one(pool)
    .await?;
    if count > 20 {
        return Ok(Err(retry_after.max(1)));
    }
    Ok(Ok(()))
}

#[derive(Deserialize)]
struct InviteForm {
    email: String,
    #[serde(default)]
    message: Option<String>,
}

fn send_error_message(error: &SendError) -> String {
    match error {
        SendError::Database(_) => "Service Unavailable".to_owned(),
        other => other.to_string(),
    }
}

async fn invite_friend(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<InviteForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/friends");
    let email = normalize_email(&form.email);
    if email.is_empty() {
        return Ok(Html(render_friends_page(
            &locale,
            &load_friends(&pool, &owner, Some("Friend email is required.".to_owned())).await?,
        ))
        .into_response());
    }
    match consume_invite(&pool, &owner).await {
        Ok(Ok(())) => {}
        Ok(Err(retry_after)) => {
            let view = load_friends(
                &pool,
                &owner,
                Some(format!("Too many invites. Try again in {retry_after}s.")),
            )
            .await?;
            return Ok((
                StatusCode::TOO_MANY_REQUESTS,
                Html(render_friends_page(&locale, &view)),
            )
                .into_response());
        }
        Err(error) => return Err(error.into()),
    }
    let message = form
        .message
        .as_deref()
        .map(|text| js_slice(trim_js(text), 280))
        .filter(|text| !text.is_empty());
    match send_request(&pool, &owner, &email, message.as_deref()).await {
        Ok(_) => redirect_to(back),
        Err(error) => {
            let status = match error {
                SendError::ReceiverNotFound => StatusCode::NOT_FOUND,
                SendError::SelfRequest => StatusCode::BAD_REQUEST,
                SendError::YouBlockedReceiver | SendError::ReceiverBlockedYou => {
                    StatusCode::FORBIDDEN
                }
                SendError::AlreadyFriends | SendError::AlreadyPending => StatusCode::CONFLICT,
                SendError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
            };
            let view = load_friends(&pool, &owner, Some(send_error_message(&error))).await?;
            Ok((status, Html(render_friends_page(&locale, &view))).into_response())
        }
    }
}

#[derive(Deserialize)]
struct RespondForm {
    action: String,
}

async fn respond_friend(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<RespondForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/friends");
    let action = match form.action.as_str() {
        "accept" => RespondAction::Accept,
        "decline" => RespondAction::Decline,
        "cancel" => RespondAction::Cancel,
        _ => return Err(StatusCode::BAD_REQUEST.into()),
    };
    match respond_request(&pool, &owner, &id, action).await {
        Ok(_) => redirect_to(back),
        Err(error) => {
            let status = match error {
                RespondError::NotFound => StatusCode::NOT_FOUND,
                RespondError::AlreadyClosed => StatusCode::CONFLICT,
                RespondError::OnlySenderCanCancel
                | RespondError::OnlyReceiverCanRespond
                | RespondError::Blocked => StatusCode::FORBIDDEN,
                RespondError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
            };
            let message = match &error {
                RespondError::Database(_) => "Service Unavailable".to_owned(),
                other => other.to_string(),
            };
            let view = load_friends(&pool, &owner, Some(message)).await?;
            Ok((status, Html(render_friends_page(&locale, &view))).into_response())
        }
    }
}

#[derive(Deserialize)]
struct RemoveForm {
    #[serde(default)]
    confirm: Option<String>,
}

async fn remove_friend(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, friend_id)): Path<(String, String)>,
    Form(form): Form<RemoveForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/friends");
    if form.confirm.as_deref() != Some("remove") {
        let view = load_friends(&pool, &owner, Some("Confirmation required.".to_owned())).await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_friends_page(&locale, &view)),
        )
            .into_response());
    }
    if friend_id.is_empty() || friend_id == owner {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    if !delete_friend(&pool, &owner, &friend_id).await? {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(back)
}

async fn unblock_friend(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, system_id)): Path<(String, String)>,
    Form(_form): Form<RemoveForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/friends");
    if system_id.is_empty() {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    match unblock_account(&pool, &owner, &system_id).await {
        Ok(()) => redirect_to(back),
        Err(error) => {
            let message = match &error {
                SharingError::Database(_) => "Service Unavailable".to_owned(),
                other => other.to_string(),
            };
            let view = load_friends(&pool, &owner, Some(message)).await?;
            let status = match error {
                SharingError::BlockNotFound
                | SharingError::FriendAccountNotFound
                | SharingError::AccountNotFound => StatusCode::NOT_FOUND,
                SharingError::Blocked => StatusCode::FORBIDDEN,
                SharingError::ActiveFriendshipRequired | SharingError::MemberNotFound => {
                    StatusCode::BAD_REQUEST
                }
                SharingError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
            };
            Ok((status, Html(render_friends_page(&locale, &view))).into_response())
        }
    }
}

fn sharing_current(members: &[solara_store::sharing::SharedMember]) -> String {
    let active: Vec<&str> = members
        .iter()
        .filter(|member| !member.is_archived)
        .map(|member| member.visibility.as_str())
        .collect();
    if active.is_empty() {
        return "hidden".to_owned();
    }
    let first = active[0];
    if active.iter().all(|value| *value == first) {
        first.to_owned()
    } else {
        "hidden".to_owned()
    }
}

async fn load_sharing(
    pool: &PgPool,
    owner: &str,
    friend_id: &str,
    error: Option<String>,
) -> Result<SharingView, PageError> {
    let view = get_sharing(pool, owner, friend_id).await?;
    Ok(SharingView {
        friend_id: view.friend.id,
        friend_name: view.friend.name,
        current: sharing_current(&view.members),
        error,
    })
}

async fn sharing_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, friend_id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    if friend_id.is_empty() || friend_id == owner {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    let view = load_sharing(&pool, &owner, &friend_id, None).await?;
    Ok(Html(render_sharing_page(&locale, &view)))
}

#[derive(Deserialize)]
struct SharingForm {
    visibility: String,
}

async fn update_sharing(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, friend_id)): Path<(String, String)>,
    Form(form): Form<SharingForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/friends/sharing/{friend_id}");
    if friend_id.is_empty() || friend_id == owner {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    ensure_active_friendship(&pool, &owner, &friend_id).await?;
    let Some(visibility) = parse_visibility(Some(form.visibility.as_str())) else {
        let view = load_sharing(
            &pool,
            &owner,
            &friend_id,
            Some("Invalid visibility. Use \"hidden\", \"profile\", or \"full\".".to_owned()),
        )
        .await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_sharing_page(&locale, &view)),
        )
            .into_response());
    };
    set_all_visibility(&pool, &owner, &friend_id, visibility).await?;
    redirect_to(back)
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

/// Days from civil date (Howard Hinnant's algorithm), for ISO timestamps
/// rendered by the store (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn iso_epoch_seconds(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |range: std::ops::Range<usize>| value.get(range)?.parse::<i64>().ok();
    let year = num(0..4)?;
    if bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' {
        return None;
    }
    let month = num(5..7)?;
    let day = num(8..10)?;
    let hour = num(11..13)?;
    let minute = num(14..16)?;
    let second = num(17..19)?;
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// TS `formatRelative`: whole days, then hours, then minutes, else "now".
fn relative_label(created_at: &str, now_seconds: i64, now_word: &str) -> String {
    let Some(created) = iso_epoch_seconds(created_at) else {
        return created_at.to_owned();
    };
    let seconds = (now_seconds - created).max(0);
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    if days > 0 {
        format!("{days}d")
    } else if hours > 0 {
        format!("{hours}h")
    } else if minutes > 0 {
        format!("{minutes}min")
    } else {
        now_word.to_owned()
    }
}

fn now_word(locale: &str) -> &'static str {
    match locale {
        "pt-BR" => "agora",
        "es" => "ahora",
        _ => "now",
    }
}

fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

async fn load_notifications(
    pool: &PgPool,
    owner: &str,
    locale: &str,
    error: Option<String>,
) -> Result<NotificationsView, PageError> {
    let rows = store_list_notifications(pool, owner, 30, false).await?;
    let unread = unread_count(pool, owner).await?;
    let now = now_epoch_seconds();
    let word = now_word(locale);
    Ok(NotificationsView {
        items: rows
            .into_iter()
            .map(|row| NotificationRowView {
                id: row.id,
                title: row.title,
                body: row.body,
                read: row.read_at.is_some(),
                when: relative_label(&row.created_at, now, word),
            })
            .collect(),
        unread_count: unread,
        error,
    })
}

async fn notifications_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_notifications(&pool, &owner, &locale, None).await?;
    Ok(Html(render_notifications_page(&locale, &view)))
}

async fn read_all_notifications(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(_form): Form<RemoveForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    mark_all_read(&pool, &owner).await?;
    redirect_to(format!("/{locale}/notifications"))
}

async fn mark_notification_read(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<RemoveForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    if set_read(&pool, &owner, &id, true).await?.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(format!("/{locale}/notifications"))
}

// ---------------------------------------------------------------------------
// Settings index + account type + logout
// ---------------------------------------------------------------------------

type AccountRow = (String, String, String, i32);

async fn load_account_row(pool: &PgPool, owner: &str) -> Result<AccountRow, PageError> {
    let row: Option<AccountRow> =
        sqlx::query_as("SELECT name, email, account_type, is_admin FROM systems WHERE id = $1")
            .bind(owner)
            .fetch_optional(pool)
            .await?;
    row.ok_or(PageError::Status(StatusCode::NOT_FOUND))
}

async fn settings_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let ident = {
        valid_locale(&locale)?;
        match identity(&pool, &headers).await {
            Ok(identity) => identity,
            Err(StatusCode::UNAUTHORIZED) => {
                return Err(PageError::Login(locale.to_owned()));
            }
            Err(status) => return Err(status.into()),
        }
    };
    let (name, email, account_type, is_admin) = load_account_row(&pool, &ident.system_id).await?;
    let show_admin = is_admin == 1 || solara_store::admin_users::is_admin_email(Some(&email));
    let view = SettingsIndexView {
        name,
        email,
        account_type,
        is_admin: show_admin,
    };
    Ok(Html(render_settings_page(&locale, &view)))
}

#[derive(Deserialize)]
struct AccountTypeForm {
    account_type: String,
    #[serde(default)]
    acknowledge_data_risk: Option<String>,
}

/// Mirrors `account_type.rs::update_account_type`'s atomic UPDATE; the TS
/// settings sheet always sends `acknowledgeDataRisk: true`.
async fn update_account_type(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<AccountTypeForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    if !matches!(form.account_type.as_str(), "system" | "singlet") {
        return Err(StatusCode::BAD_REQUEST.into());
    }
    let acknowledge = form.acknowledge_data_risk.as_deref() == Some("true");
    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE systems
         SET account_type = $2, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
           AND ($2 <> 'singlet' OR account_type = 'singlet' OR $3)
         RETURNING id",
    )
    .bind(&owner)
    .bind(&form.account_type)
    .bind(acknowledge)
    .fetch_optional(&pool)
    .await?;
    if updated.is_none() {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM systems WHERE id = $1)")
            .bind(&owner)
            .fetch_one(&pool)
            .await?;
        return Err(if exists {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::NOT_FOUND
        }
        .into());
    }
    redirect_to(format!("/{locale}/settings"))
}

fn session_cookie(headers: &HeaderMap) -> Option<String> {
    for line in headers.get_all(header::COOKIE) {
        let Ok(text) = line.to_str() else { continue };
        for item in text.split(';') {
            if let Some((name, value)) = item.trim().split_once('=')
                && name == solara_auth::COOKIE_NAME
            {
                return Some(value.to_owned());
            }
        }
    }
    None
}

#[derive(Deserialize)]
struct EmptyForm {}

async fn logout_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    valid_locale(&locale)?;
    if let Some(token) = session_cookie(&headers) {
        let _ = solara_auth::logout(&pool, &token).await;
    }
    let cookie = HeaderValue::from_str(&solara_auth::expired_cookie())
        .map_err(|_| PageError::Status(StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut response = Redirect::to(&format!("/{locale}/login")).into_response();
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(response)
}

// ---------------------------------------------------------------------------
// Settings: profile
// ---------------------------------------------------------------------------

type ProfileRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

async fn load_profile(pool: &PgPool, owner: &str) -> Result<ProfileView, PageError> {
    let row: Option<ProfileRow> = sqlx::query_as(
        "SELECT name, email, description, avatar_mode, avatar_emoji, avatar_url
         FROM systems WHERE id = $1",
    )
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    let Some((name, email, description, avatar_mode, avatar_emoji, avatar_url)) = row else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    Ok(ProfileView {
        name,
        email,
        description: description.unwrap_or_default(),
        avatar_mode: avatar_mode.unwrap_or_else(|| "emoji".to_owned()),
        avatar_emoji: avatar_emoji.unwrap_or_else(|| DEFAULT_AVATAR_EMOJI.to_owned()),
        avatar_url,
        error: None,
    })
}

async fn profile_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    Ok(Html(render_profile_page(
        &locale,
        &load_profile(&pool, &owner).await?,
    )))
}

#[derive(Deserialize)]
struct ProfileForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    avatar_mode: Option<String>,
    #[serde(default)]
    avatar_emoji: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
}

/// Mirrors the validation in `account_profile.rs` (JS trim, UTF-16 caps,
/// avatar URL allowlist) and its owner-scoped UPDATE.
async fn save_profile(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<ProfileForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;

    let trimmed_name = trim_js(&form.name);
    let mut view = load_profile(&pool, &owner).await?;
    if trimmed_name.is_empty() {
        view.error = Some(match locale.as_str() {
            "pt-BR" => "Nome é obrigatório".to_owned(),
            "es" => "El nombre es obligatorio".to_owned(),
            _ => "Name is required.".to_owned(),
        });
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_profile_page(&locale, &view)),
        )
            .into_response());
    }
    let name = js_slice(trimmed_name, 80);
    let description = form
        .description
        .as_deref()
        .map(|text| {
            let trimmed = trim_js(text);
            (!trimmed.is_empty()).then(|| js_slice(trimmed, 600))
        })
        .unwrap_or(None);
    let url_mode = form.avatar_mode.as_deref() == Some("url");
    let avatar_mode = if url_mode { "url" } else { "emoji" };
    let avatar_emoji = form
        .avatar_emoji
        .as_deref()
        .map(|text| {
            let trimmed = trim_js(text);
            if trimmed.is_empty() {
                DEFAULT_AVATAR_EMOJI.to_owned()
            } else {
                js_slice(trimmed, 16)
            }
        })
        .unwrap_or_else(|| DEFAULT_AVATAR_EMOJI.to_owned());
    let avatar_url = form.avatar_url.as_deref().and_then(|raw| {
        let trimmed = trim_js(raw);
        (!trimmed.is_empty() && is_valid_avatar_url(trimmed)).then(|| trimmed.to_owned())
    });
    if url_mode && avatar_url.is_none() {
        view.error = Some("Please provide a valid image URL for URL avatar mode.".to_owned());
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_profile_page(&locale, &view)),
        )
            .into_response());
    }

    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE systems
         SET name = $2, description = $3, avatar_mode = $4, avatar_emoji = $5,
             avatar_url = $6, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING id",
    )
    .bind(&owner)
    .bind(name)
    .bind(description)
    .bind(avatar_mode)
    .bind(avatar_emoji)
    .bind(avatar_url)
    .fetch_optional(&pool)
    .await?;
    if updated.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(format!("/{locale}/settings"))
}

// ---------------------------------------------------------------------------
// Settings: privacy (hide-previews cookie, see module docs)
// ---------------------------------------------------------------------------

fn hide_previews_cookie(headers: &HeaderMap) -> bool {
    for line in headers.get_all(header::COOKIE) {
        let Ok(text) = line.to_str() else { continue };
        for item in text.split(';') {
            if let Some((name, value)) = item.trim().split_once('=')
                && name == HIDE_PREVIEWS_COOKIE
            {
                return value == "true";
            }
        }
    }
    false
}

async fn privacy_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    owner(&pool, &headers, &locale).await?;
    Ok(Html(render_privacy_page(
        &locale,
        &PrivacyView {
            hide_previews: hide_previews_cookie(&headers),
        },
    )))
}

#[derive(Deserialize)]
struct PrivacyForm {
    #[serde(default)]
    hide_previews: Option<String>,
}

async fn save_privacy(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<PrivacyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    owner(&pool, &headers, &locale).await?;
    let hidden = form.hide_previews.as_deref() == Some("true");
    let cookie =
        format!("{HIDE_PREVIEWS_COOKIE}={hidden}; Path=/; Secure; Max-Age=31536000; SameSite=Lax");
    let value = HeaderValue::from_str(&cookie)
        .map_err(|_| PageError::Status(StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut response = Redirect::to(&format!("/{locale}/settings/privacy")).into_response();
    response.headers_mut().insert(header::SET_COOKIE, value);
    Ok(response)
}

// ---------------------------------------------------------------------------
// Settings: notifications / theme (display pages; see module docs)
// ---------------------------------------------------------------------------

/// Trimmed `NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY` (a public key, exposed
/// to the page exactly like the TS `NEXT_PUBLIC_` env); `None` when the
/// value is unset or blank, which renders the not-configured state.
fn web_push_public_key_from(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

async fn notification_settings_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    owner(&pool, &headers, &locale).await?;
    let env_key = std::env::var("NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY").ok();
    let public_key = web_push_public_key_from(env_key.as_deref());
    Ok(Html(render_notification_settings_page(&locale, public_key)))
}

async fn theme_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    owner(&pool, &headers, &locale).await?;
    Ok(Html(render_theme_page(&locale)))
}

// ---------------------------------------------------------------------------
// Settings: integrations
// ---------------------------------------------------------------------------

async fn integration_connected(pool: &PgPool, owner: &str) -> Result<bool, PageError> {
    let secrets = IntegrationTokenSecrets::from_env();
    match read_persisted_token(pool, &secrets, owner, "pluralkit").await {
        Ok(token) => Ok(token.is_some()),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into()),
    }
}

async fn integrations_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let connected = integration_connected(&pool, &owner).await?;
    Ok(Html(render_integrations_page(
        &locale,
        &IntegrationsView {
            connected,
            saved: false,
            error: None,
        },
    )))
}

#[derive(Deserialize)]
struct IntegrationForm {
    #[serde(default)]
    token: String,
}

async fn save_integration_token(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<IntegrationForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let connected = integration_connected(&pool, &owner).await?;
    let token = trim_js(&form.token);
    if token.is_empty() {
        return Ok(Html(render_integrations_page(
            &locale,
            &IntegrationsView {
                connected,
                saved: false,
                error: Some("Enter a PluralKit token to test the connection.".to_owned()),
            },
        ))
        .into_response());
    }
    let secrets = IntegrationTokenSecrets::from_env();
    if upsert_persisted_token(&pool, &secrets, &owner, "pluralkit", token)
        .await
        .is_err()
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into());
    }
    Ok(Html(render_integrations_page(
        &locale,
        &IntegrationsView {
            connected: true,
            saved: true,
            error: None,
        },
    ))
    .into_response())
}

async fn disconnect_integration(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    sqlx::query("DELETE FROM system_integrations WHERE system_id = $1 AND provider = 'pluralkit'")
        .bind(&owner)
        .execute(&pool)
        .await?;
    redirect_to(format!("/{locale}/settings/integrations"))
}

// ---------------------------------------------------------------------------
// Settings: custom fields
// ---------------------------------------------------------------------------

const FIELD_NAME_ERROR: &str = "Field name is required and must be 80 characters or less.";
const FIELD_SELECT_ERROR: &str = "Select fields need at least one option.";
const FIELD_NOT_FOUND_ERROR: &str = "Custom field not found.";

async fn load_custom_fields(
    pool: &PgPool,
    owner: &str,
    error: Option<String>,
) -> Result<CustomFieldsView, PageError> {
    let fields = list(pool, owner).await?;
    Ok(CustomFieldsView {
        fields: fields
            .into_iter()
            .map(|field| {
                let options_text = field
                    .options
                    .iter()
                    .map(|option| option.label.clone())
                    .collect::<Vec<_>>()
                    .join("\n");
                CustomFieldRowView {
                    id: field.id,
                    name: field.name,
                    description: field.description,
                    field_type: field.field_type,
                    options_count: field.options.len(),
                    options_text,
                }
            })
            .collect(),
        error,
    })
}

async fn custom_fields_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_custom_fields(&pool, &owner, None).await?;
    Ok(Html(render_custom_fields_page(&locale, &view)))
}

#[derive(Deserialize)]
struct CustomFieldForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "type")]
    field_type: Option<String>,
    #[serde(default)]
    options: Option<String>,
}

fn custom_field_input(
    form: &CustomFieldForm,
) -> Result<
    (
        String,
        Option<String>,
        String,
        Vec<solara_store::custom_fields::CustomFieldOption>,
    ),
    String,
> {
    let name_value = json!(form.name);
    let Some(name) = normalize_custom_field_name(Some(&name_value)) else {
        return Err(FIELD_NAME_ERROR.to_owned());
    };
    let field_type = parse_custom_field_type(form.field_type.as_deref()).unwrap_or("text");
    let description_value = json!(form.description.as_deref().unwrap_or(""));
    let description = normalize_custom_field_description(Some(&description_value));
    let options = if field_type == "select" {
        let options_value = json!(form.options.as_deref().unwrap_or(""));
        parse_custom_field_options(Some(&options_value))
    } else {
        Vec::new()
    };
    if field_type == "select" && options.is_empty() {
        return Err(FIELD_SELECT_ERROR.to_owned());
    }
    Ok((name, description, field_type.to_owned(), options))
}

async fn create_custom_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<CustomFieldForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/settings/custom-fields");
    let (name, description, field_type, options) = match custom_field_input(&form) {
        Ok(input) => input,
        Err(message) => {
            let view = load_custom_fields(&pool, &owner, Some(message)).await?;
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_custom_fields_page(&locale, &view)),
            )
                .into_response());
        }
    };
    create(
        &pool,
        &owner,
        &NewCustomField {
            name,
            description,
            field_type,
            options,
        },
    )
    .await?;
    redirect_to(back)
}

async fn update_custom_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<CustomFieldForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/settings/custom-fields");
    let Some(current) = store_get_field(&pool, &owner, &id).await? else {
        let view =
            load_custom_fields(&pool, &owner, Some(FIELD_NOT_FOUND_ERROR.to_owned())).await?;
        return Ok((
            StatusCode::NOT_FOUND,
            Html(render_custom_fields_page(&locale, &view)),
        )
            .into_response());
    };
    let field_type = parse_custom_field_type(form.field_type.as_deref())
        .or_else(|| parse_custom_field_type(Some(current.field_type.as_str())))
        .unwrap_or("text");
    let name_value = json!(form.name);
    let Some(name) = normalize_custom_field_name(Some(&name_value)) else {
        let view = load_custom_fields(&pool, &owner, Some(FIELD_NAME_ERROR.to_owned())).await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_custom_fields_page(&locale, &view)),
        )
            .into_response());
    };
    let options = if field_type == "select" {
        match &form.options {
            Some(text) if !text.trim().is_empty() => parse_custom_field_options(Some(&json!(text))),
            _ => current.options.clone(),
        }
    } else {
        Vec::new()
    };
    if field_type == "select" && options.is_empty() {
        let view = load_custom_fields(&pool, &owner, Some(FIELD_SELECT_ERROR.to_owned())).await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_custom_fields_page(&locale, &view)),
        )
            .into_response());
    }
    let description_value = json!(form.description.as_deref().unwrap_or(""));
    let description = normalize_custom_field_description(Some(&description_value));
    let updated = update(
        &pool,
        &owner,
        &id,
        &NewCustomField {
            name,
            description,
            field_type: field_type.to_owned(),
            options,
        },
    )
    .await?;
    if updated.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(back)
}

async fn delete_custom_field(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    if !store_delete_field(&pool, &owner, &id).await? {
        let view =
            load_custom_fields(&pool, &owner, Some(FIELD_NOT_FOUND_ERROR.to_owned())).await?;
        return Ok((
            StatusCode::NOT_FOUND,
            Html(render_custom_fields_page(&locale, &view)),
        )
            .into_response());
    }
    redirect_to(format!("/{locale}/settings/custom-fields"))
}

// ---------------------------------------------------------------------------
// Settings: import
// ---------------------------------------------------------------------------

async fn import_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    owner(&pool, &headers, &locale).await?;
    Ok(Html(render_import_page(&locale, &ImportView::default())))
}

#[derive(Deserialize)]
struct ImportForm {
    json: String,
}

async fn import_data(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<ImportForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    if serde_json::from_str::<serde_json::Value>(form.json.as_str()).is_err() {
        return Ok(Html(render_import_page(
            &locale,
            &ImportView {
                error: Some(ImportErrorKind::InvalidJson),
                ..ImportView::default()
            },
        ))
        .into_response());
    }
    match import_bundle(&pool, &owner, form.json.as_bytes()).await {
        Ok(summary) => Ok(Html(render_import_page(
            &locale,
            &ImportView {
                imported: Some(summary.imported),
                updated: Some(summary.updated),
                skipped: Some(summary.skipped),
                error: None,
            },
        ))
        .into_response()),
        Err(ImportError::InvalidJson) => {
            Ok(Html(render_import_page(
                &locale,
                &ImportView {
                    error: Some(ImportErrorKind::InvalidJson),
                    ..ImportView::default()
                },
            ))
            .into_response())
        }
        Err(ImportError::InvalidFormat) => Ok(Html(render_import_page(
            &locale,
            &ImportView {
                error: Some(ImportErrorKind::Failed(
                    "Invalid file format. Expected a Solara export ({ members: [...] }) or a bare member array ([...])."
                        .to_owned(),
                )),
                ..ImportView::default()
            },
        ))
        .into_response()),
        Err(ImportError::Database(_)) => Err(StatusCode::SERVICE_UNAVAILABLE.into()),
    }
}

// ---------------------------------------------------------------------------
// Settings: delete account (schedule / cancel, 72-hour recovery window)
// ---------------------------------------------------------------------------

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

fn confirm_word(locale: &str) -> &'static str {
    match locale {
        "pt-BR" => "EXCLUIR",
        "es" => "ELIMINAR",
        _ => "DELETE",
    }
}

type DeletionRow = (String, Option<String>, Option<String>);

async fn load_deletion(
    pool: &PgPool,
    owner: &str,
) -> Result<(String, Option<String>, Option<String>), PageError> {
    let row: Option<DeletionRow> = sqlx::query_as(&format!(
        "SELECT email,
                to_char(deletion_requested_at AT TIME ZONE 'UTC', {ISO_UTC}),
                to_char(deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC})
         FROM systems WHERE id = $1"
    ))
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    row.ok_or(PageError::Status(StatusCode::NOT_FOUND))
}

async fn delete_account_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let (email, _requested, scheduled_for) = load_deletion(&pool, &owner).await?;
    Ok(Html(render_delete_account_page(
        &locale,
        &DeleteAccountView {
            email,
            scheduled_for: scheduled_for.clone(),
            already_scheduled: scheduled_for.is_some(),
            error: None,
        },
    )))
}

/// Which delete-account validation failed; the SSR copy is localized per
/// locale (the JSON API keeps the TS English strings — see
/// `account_deletion.rs` — but the pt-BR/es pages must not render them).
#[derive(Clone, Copy)]
enum DeletionValidation {
    ConfirmationWord,
    ConfirmEmail,
    AcknowledgeWindow,
}

fn deletion_validation_error(locale: &str, kind: DeletionValidation) -> &'static str {
    match (locale, kind) {
        ("pt-BR", DeletionValidation::ConfirmationWord) => {
            "Digite a palavra de confirmação para agendar a exclusão."
        }
        ("pt-BR", DeletionValidation::ConfirmEmail) => {
            "Digite o e-mail da conta para confirmar o agendamento da exclusão."
        }
        ("pt-BR", DeletionValidation::AcknowledgeWindow) => {
            "Confirme a janela de recuperação de 72 horas antes de agendar a exclusão."
        }
        ("es", DeletionValidation::ConfirmationWord) => {
            "Escribe la palabra de confirmación para programar la eliminación."
        }
        ("es", DeletionValidation::ConfirmEmail) => {
            "Escribe el correo de la cuenta para confirmar la programación de la eliminación."
        }
        ("es", DeletionValidation::AcknowledgeWindow) => {
            "Confirma la ventana de recuperación de 72 horas antes de programar la eliminación."
        }
        (_, DeletionValidation::ConfirmationWord) => {
            "Type the confirmation word to schedule deletion."
        }
        (_, DeletionValidation::ConfirmEmail) => {
            "Type your account email to confirm deletion scheduling."
        }
        (_, DeletionValidation::AcknowledgeWindow) => {
            "Please acknowledge the 72-hour recovery window before scheduling deletion."
        }
    }
}

#[derive(Deserialize)]
struct DeleteAccountForm {
    #[serde(default)]
    confirm_email: String,
    #[serde(default)]
    confirmation: String,
    #[serde(default)]
    acknowledge: Option<String>,
}

async fn schedule_deletion(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<DeleteAccountForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let (email, _requested, scheduled_for) = load_deletion(&pool, &owner).await?;

    let error_view = |message: String| {
        Html(render_delete_account_page(
            &locale,
            &DeleteAccountView {
                email: email.clone(),
                scheduled_for: scheduled_for.clone(),
                already_scheduled: scheduled_for.is_some(),
                error: Some(message),
            },
        ))
    };

    if scheduled_for.is_some() {
        // The view renders the already-scheduled message from the date.
        return Ok(Html(render_delete_account_page(
            &locale,
            &DeleteAccountView {
                email: email.clone(),
                scheduled_for: scheduled_for.clone(),
                already_scheduled: true,
                error: None,
            },
        ))
        .into_response());
    }
    if trim_js(&form.confirmation).to_uppercase() != confirm_word(&locale) {
        return Ok((
            StatusCode::BAD_REQUEST,
            error_view(
                deletion_validation_error(&locale, DeletionValidation::ConfirmationWord).to_owned(),
            ),
        )
            .into_response());
    }
    if trim_js(&form.confirm_email).to_lowercase() != email.to_lowercase() {
        return Ok((
            StatusCode::BAD_REQUEST,
            error_view(
                deletion_validation_error(&locale, DeletionValidation::ConfirmEmail).to_owned(),
            ),
        )
            .into_response());
    }
    if form.acknowledge.as_deref() != Some("true") {
        return Ok((
            StatusCode::BAD_REQUEST,
            error_view(
                deletion_validation_error(&locale, DeletionValidation::AcknowledgeWindow)
                    .to_owned(),
            ),
        )
            .into_response());
    }

    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE systems
         SET deletion_requested_at = now() AT TIME ZONE 'UTC',
             deletion_scheduled_for = now() AT TIME ZONE 'UTC' + interval '72 hours',
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING id",
    )
    .bind(&owner)
    .fetch_optional(&pool)
    .await?;
    if updated.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(format!("/{locale}/settings/delete-account"))
}

async fn cancel_deletion(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE systems
         SET deletion_requested_at = NULL,
             deletion_scheduled_for = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING id",
    )
    .bind(&owner)
    .fetch_optional(&pool)
    .await?;
    if updated.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(format!("/{locale}/settings/delete-account"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap()
    }

    fn same_origin_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("localhost:39180"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:39180"),
        );
        headers
    }

    #[test]
    fn deletion_validation_errors_are_localized_with_english_fallback() {
        use DeletionValidation::*;
        assert_eq!(
            deletion_validation_error("pt-BR", ConfirmationWord),
            "Digite a palavra de confirmação para agendar a exclusão."
        );
        assert!(deletion_validation_error("pt-BR", ConfirmEmail).contains("e-mail da conta"));
        assert!(deletion_validation_error("pt-BR", AcknowledgeWindow).contains("72 horas"));
        assert_eq!(
            deletion_validation_error("es", ConfirmationWord),
            "Escribe la palabra de confirmación para programar la eliminación."
        );
        assert_eq!(
            deletion_validation_error("en", ConfirmEmail),
            "Type your account email to confirm deletion scheduling."
        );
        assert_eq!(
            deletion_validation_error("fr", AcknowledgeWindow),
            "Please acknowledge the 72-hour recovery window before scheduling deletion."
        );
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
    fn routes_construct_without_panic() {
        let _router = routes();
    }

    #[test]
    fn web_push_public_key_trims_and_rejects_blank() {
        assert_eq!(web_push_public_key_from(None), None);
        assert_eq!(web_push_public_key_from(Some("")), None);
        assert_eq!(web_push_public_key_from(Some("   ")), None);
        assert_eq!(
            web_push_public_key_from(Some(" BKey123-_ ")),
            Some("BKey123-_")
        );
    }

    #[tokio::test]
    async fn bare_status_responses_carry_a_plain_text_body() {
        // Regression: a bare 404 (no Content-Type/body) makes Chromium start
        // a download on direct navigation to e.g. an old sharing URL after
        // unfriending, instead of showing the error. The body also gives
        // `preview.rs`-style navigability to every bare status here.
        let response = PageError::Status(StatusCode::NOT_FOUND).into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        assert!(
            content_type.contains("text/plain"),
            "content-type={content_type:?}"
        );
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"Not Found");
    }

    #[test]
    fn relative_labels_mirror_ts_format() {
        // 2026-01-02T00:00:00Z is epoch 1767312000.
        let created = "2026-01-02T00:00:00.000Z";
        let epoch = 1_767_312_000;
        assert_eq!(iso_epoch_seconds(created), Some(epoch));
        assert_eq!(relative_label(created, epoch + 30, "now"), "now");
        assert_eq!(relative_label(created, epoch + 5 * 60, "now"), "5min");
        assert_eq!(relative_label(created, epoch + 2 * 3_600, "now"), "2h");
        assert_eq!(relative_label(created, epoch + 3 * 86_400, "now"), "3d");
        assert_eq!(relative_label("junk", epoch, "now"), "junk");
    }

    #[tokio::test]
    async fn unauthenticated_pages_redirect_to_login_before_any_query() {
        // Lazy pool: identity() rejects the missing cookie before any query.
        let pool = lazy_pool();

        let response = friends_page(State(pool.clone()), HeaderMap::new(), Path("en".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response =
            notifications_page(State(pool.clone()), HeaderMap::new(), Path("pt-BR".into()))
                .await
                .err()
                .unwrap()
                .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR/login");

        let response = settings_page(State(pool.clone()), HeaderMap::new(), Path("es".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/es/login");

        let response = save_profile(
            State(pool.clone()),
            same_origin_headers(),
            Path("en".into()),
            Form(ProfileForm {
                name: "X".into(),
                description: None,
                avatar_mode: None,
                avatar_emoji: None,
                avatar_url: None,
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response = import_data(
            State(pool.clone()),
            same_origin_headers(),
            Path("pt-BR".into()),
            Form(ImportForm { json: "{}".into() }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR/login");

        let response = schedule_deletion(
            State(pool),
            same_origin_headers(),
            Path("es".into()),
            Form(DeleteAccountForm {
                confirm_email: "a@example.test".into(),
                confirmation: "ELIMINAR".into(),
                acknowledge: Some("true".into()),
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/es/login");
    }

    #[tokio::test]
    async fn invalid_locale_is_404_before_gate() {
        let pool = lazy_pool();
        let response = friends_page(State(pool), HeaderMap::new(), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
