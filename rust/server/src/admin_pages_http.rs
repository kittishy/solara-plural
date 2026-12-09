//! SSR admin pages under `/{locale}/admin`, mirroring `app/(admin)/admin/**`.
//!
//! Gate (identical to the admin APIs): [`crate::auth_http::identity`] first
//! (no cookie => unauthorized before any DB query), then
//! `solara_store::admin_content::require_admin` with the `ADMIN_EMAILS`
//! allowlist. TS `requireAdmin` redirects non-admins to `/`
//! (`lib/auth/admin.ts:53-58`); the page equivalent is a redirect to
//! `/{locale}` for both missing sessions and resolved non-admins. The
//! store entry points re-resolve the admin internally, so a direct call
//! can never bypass the gate.
//!
//! Audit and moderation have no store read functions (TS queries the DB
//! directly in the page), so after the gate this module runs the same
//! SELECTs the TS pages run. All other data flows through store fns.
//!
//! Mutations are plain form POSTs (TS confirm/prompt dialogs become a
//! required confirm checkbox + server-side checks) with redirect-after-post,
//! except password reset, which re-renders `/{locale}/admin/users/{id}`
//! once with the one-time link like TS. Same-origin POST origin check
//! mirrors `preview.rs` (loopback SSR listener).

use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use solara_store::admin_content::{
    AdminContentError, NewAnnouncement, SettingsUpdate, admin_allowlist, create_announcement,
    delete_announcement as store_delete_announcement, get_metrics, list_announcements,
    maintenance_state, metrics_now, require_admin, set_announcement_active, update_settings,
};
use solara_store::admin_users::{
    AdminUserDetail, AdminUsersError, delete_user as store_delete_user,
    detail_user as store_detail_user, issue_password_reset as store_issue_reset,
    list_users as store_list_users, parse_limit_param, parse_offset_param,
    patch_user as store_patch_user,
};
use solara_ui::{
    AdminDashboardView, AdminUserDetailView, AdminUserRowView, AdminUsersView, AnnouncementView,
    AuditEntryView, MaintenanceView, ModerationView, PendingRequestView, RecentBlockView,
    SuspendedAccountView, render_admin_audit_page, render_admin_dashboard_page,
    render_admin_maintenance_page, render_admin_moderation_page, render_admin_user_detail_page,
    render_admin_users_page,
};
use sqlx::{FromRow, PgPool};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/admin", get(dashboard_page))
        .route("/{locale}/admin/audit", get(audit_page))
        .route("/{locale}/admin/maintenance", get(maintenance_page))
        .route(
            "/{locale}/admin/maintenance/settings",
            post(update_maintenance_settings),
        )
        .route(
            "/{locale}/admin/maintenance/announcements",
            post(create_announcement_page),
        )
        .route(
            "/{locale}/admin/maintenance/announcements/{id}/toggle",
            post(toggle_announcement_page),
        )
        .route(
            "/{locale}/admin/maintenance/announcements/{id}/delete",
            post(delete_announcement_page),
        )
        .route("/{locale}/admin/moderation", get(moderation_page))
        .route("/{locale}/admin/users", get(users_page))
        .route("/{locale}/admin/users/{id}", get(user_detail_page))
        .route(
            "/{locale}/admin/users/{id}/suspend",
            post(suspend_user_page),
        )
        .route(
            "/{locale}/admin/users/{id}/reset-password",
            post(reset_password_page),
        )
        .route("/{locale}/admin/users/{id}/delete", post(delete_user_page))
}

enum PageError {
    Status(StatusCode),
    /// TS `requireAdmin` refusal: redirect to the localized app root.
    Home(String),
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => status.into_response(),
            Self::Home(locale) => Redirect::to(&format!("/{locale}")).into_response(),
        }
    }
}

impl From<StatusCode> for PageError {
    fn from(status: StatusCode) -> Self {
        Self::Status(status)
    }
}

impl From<AdminContentError> for PageError {
    fn from(error: AdminContentError) -> Self {
        match error {
            AdminContentError::Forbidden => Self::Status(StatusCode::FORBIDDEN),
            AdminContentError::Database(_) => Self::Status(StatusCode::SERVICE_UNAVAILABLE),
        }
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

fn allowlist() -> Vec<String> {
    admin_allowlist(std::env::var("ADMIN_EMAILS").ok().as_deref())
}

/// Identity + admin gate. Returns `(system_id, allowlist)` for store calls.
/// Missing/invalid session and authenticated non-admin both map to the TS
/// page refusal (`Home`); DB failures map to 503.
async fn gate(
    pool: &PgPool,
    headers: &HeaderMap,
    locale: &str,
) -> Result<(String, Vec<String>), PageError> {
    valid_locale(locale)?;
    let system_id = match identity(pool, headers).await {
        Ok(identity) => identity.system_id,
        Err(StatusCode::UNAUTHORIZED) => return Err(PageError::Home(locale.to_owned())),
        Err(status) => return Err(status.into()),
    };
    let allowlist = allowlist();
    match require_admin(pool, &system_id, &allowlist).await {
        Ok(admin) => Ok((admin.system_id, allowlist)),
        Err(AdminContentError::Forbidden) => Err(PageError::Home(locale.to_owned())),
        Err(error) => Err(error.into()),
    }
}

fn html(body: String) -> Result<Html<String>, PageError> {
    Ok(Html(body))
}

// ---------------------------------------------------------------------------
// Dashboard: app/(admin)/admin/page.tsx
// ---------------------------------------------------------------------------

async fn dashboard_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;
    let now = metrics_now();
    let metrics = get_metrics(&pool, &actor, &allowlist, &now).await?;
    let maintenance = maintenance_state(&pool, &actor, &allowlist).await?;
    html(render_admin_dashboard_page(
        &locale,
        &AdminDashboardView {
            total_accounts: metrics.total_accounts,
            system_accounts: metrics.system_accounts,
            singlet_accounts: metrics.singlet_accounts,
            suspended_accounts: metrics.suspended_accounts,
            admin_accounts: metrics.admin_accounts,
            new_accounts_7d: metrics.new_accounts_7d,
            new_accounts_30d: metrics.new_accounts_30d,
            total_members: metrics.total_members,
            total_notes: metrics.total_notes,
            active_fronts: metrics.active_fronts,
            pending_friend_requests: metrics.pending_friend_requests,
            total_friendships: metrics.total_friendships,
            total_blocks: metrics.total_blocks,
            signups_by_day: metrics
                .signups_by_day
                .into_iter()
                .map(|d| (d.date, d.count))
                .collect(),
            maintenance_enabled: maintenance.enabled,
        },
    ))
}

// ---------------------------------------------------------------------------
// Audit: app/(admin)/admin/audit/page.tsx (direct SELECT, like TS)
// ---------------------------------------------------------------------------

#[derive(FromRow)]
struct AuditRow {
    action: String,
    target_type: Option<String>,
    target_id: Option<String>,
    actor_email: Option<String>,
    actor_system_id: Option<String>,
    metadata: Option<String>,
    created_at: String,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

async fn audit_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let (_actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    let rows: Vec<AuditRow> = sqlx::query_as(&format!(
        "SELECT action, target_type, target_id, actor_email, actor_system_id, metadata,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM admin_audit_log ORDER BY created_at DESC LIMIT 200"
    ))
    .fetch_all(&pool)
    .await
    .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;
    let entries: Vec<AuditEntryView> = rows
        .into_iter()
        .map(|r| AuditEntryView {
            action: r.action,
            target_type: r.target_type,
            target_id: r.target_id,
            actor_email: r.actor_email,
            actor_system_id: r.actor_system_id,
            metadata: r.metadata,
            created_at: r.created_at,
        })
        .collect();
    html(render_admin_audit_page(&locale, &entries))
}

// ---------------------------------------------------------------------------
// Maintenance & announcements: app/(admin)/admin/maintenance/page.tsx
// ---------------------------------------------------------------------------

async fn load_maintenance(
    pool: &PgPool,
    actor: &str,
    allowlist: &[String],
    error: Option<String>,
) -> Result<MaintenanceView, PageError> {
    let state = maintenance_state(pool, actor, allowlist).await?;
    let rows = list_announcements(pool, actor, allowlist).await?;
    Ok(MaintenanceView {
        enabled: state.enabled,
        message: state.message,
        announcements: rows
            .into_iter()
            .map(|a| AnnouncementView {
                id: a.id,
                title: a.title,
                body: a.body,
                level: a.level,
                active: a.active == 1,
                pushed_at: a.pushed_at,
                created_at: a.created_at,
            })
            .collect(),
        error,
    })
}

async fn maintenance_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;
    let view = load_maintenance(&pool, &actor, &allowlist, None).await?;
    html(render_admin_maintenance_page(&locale, &view))
}

#[derive(Deserialize, Default)]
struct MaintenanceSettingsForm {
    #[serde(default)]
    intent: Option<String>,
    #[serde(default)]
    maintenance_message: Option<String>,
}

async fn update_maintenance_settings(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<MaintenanceSettingsForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;

    let current = maintenance_state(&pool, &actor, &allowlist).await?;
    let maintenance_enabled = match form.intent.as_deref() {
        Some("toggle") => Some(!current.enabled),
        Some("save") => None,
        _ => None,
    };
    let maintenance_message = form.maintenance_message.as_deref().map(|raw| {
        let trimmed = solara_domain::trim_js(raw);
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    });

    if maintenance_enabled.is_none() && maintenance_message.is_none() {
        let view = load_maintenance(
            &pool,
            &actor,
            &allowlist,
            Some("No supported settings to update".into()),
        )
        .await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_admin_maintenance_page(&locale, &view)),
        )
            .into_response());
    }

    match update_settings(
        &pool,
        &actor,
        &allowlist,
        &SettingsUpdate {
            maintenance_enabled,
            maintenance_message,
        },
    )
    .await
    {
        Ok(Some(_)) => Ok(Redirect::to(&format!("/{locale}/admin/maintenance")).into_response()),
        Ok(None) => {
            let view = load_maintenance(
                &pool,
                &actor,
                &allowlist,
                Some("No supported settings to update".into()),
            )
            .await?;
            Ok((
                StatusCode::BAD_REQUEST,
                Html(render_admin_maintenance_page(&locale, &view)),
            )
                .into_response())
        }
        Err(error) => Err(error.into()),
    }
}

#[derive(Deserialize, Default)]
struct AnnouncementCreateForm {
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    push: Option<bool>,
}

async fn create_announcement_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<AnnouncementCreateForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;

    let title = solara_domain::trim_js(&form.title);
    let body = solara_domain::trim_js(&form.body);
    let validation = if title.is_empty() {
        Some("Title is required")
    } else if body.is_empty() {
        Some("Body is required")
    } else {
        None
    };
    if let Some(message) = validation {
        let view = load_maintenance(&pool, &actor, &allowlist, Some(message.to_owned())).await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_admin_maintenance_page(&locale, &view)),
        )
            .into_response());
    }
    let level = form
        .level
        .as_deref()
        .filter(|level| ["info", "warning", "critical"].contains(level))
        .unwrap_or("info")
        .to_owned();

    create_announcement(
        &pool,
        &actor,
        &allowlist,
        &NewAnnouncement {
            title: title.to_owned(),
            body: body.to_owned(),
            level,
            push: form.push.unwrap_or(false),
        },
    )
    .await?;
    Ok(Redirect::to(&format!("/{locale}/admin/maintenance")).into_response())
}

#[derive(Deserialize, Default)]
struct AnnouncementToggleForm {
    #[serde(default)]
    active: Option<String>,
}

async fn toggle_announcement_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<AnnouncementToggleForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;
    let active = match form.active.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => {
            let view = load_maintenance(
                &pool,
                &actor,
                &allowlist,
                Some("active (boolean) is required".into()),
            )
            .await?;
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_admin_maintenance_page(&locale, &view)),
            )
                .into_response());
        }
    };
    let found = set_announcement_active(&pool, &actor, &allowlist, &id, active).await?;
    if !found {
        let view = load_maintenance(
            &pool,
            &actor,
            &allowlist,
            Some("Announcement not found".into()),
        )
        .await?;
        return Ok((
            StatusCode::NOT_FOUND,
            Html(render_admin_maintenance_page(&locale, &view)),
        )
            .into_response());
    }
    Ok(Redirect::to(&format!("/{locale}/admin/maintenance")).into_response())
}

#[derive(Deserialize, Default)]
struct ConfirmForm {
    #[serde(default)]
    confirm: Option<bool>,
}

async fn delete_announcement_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<ConfirmForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, allowlist) = gate(&pool, &headers, &locale).await?;
    if form.confirm != Some(true) {
        let view = load_maintenance(
            &pool,
            &actor,
            &allowlist,
            Some("Delete requires confirmation".into()),
        )
        .await?;
        return Ok((
            StatusCode::BAD_REQUEST,
            Html(render_admin_maintenance_page(&locale, &view)),
        )
            .into_response());
    }
    store_delete_announcement(&pool, &actor, &allowlist, &id).await?;
    Ok(Redirect::to(&format!("/{locale}/admin/maintenance")).into_response())
}

// ---------------------------------------------------------------------------
// Moderation & health: app/(admin)/admin/moderation/page.tsx (direct SELECTs)
// ---------------------------------------------------------------------------

#[derive(FromRow)]
struct PendingRow {
    sender_name: Option<String>,
    receiver_name: Option<String>,
    created_at: String,
}

#[derive(FromRow)]
struct BlockRow {
    blocker_name: Option<String>,
    blocked_name: Option<String>,
    created_at: String,
}

#[derive(FromRow)]
struct SuspendedRow {
    id: String,
    name: String,
    email: String,
    suspended_reason: Option<String>,
}

async fn moderation_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let (_actor, _allowlist) = gate(&pool, &headers, &locale).await?;

    let pending_rows: Vec<PendingRow> = sqlx::query_as(&format!(
        "SELECT sender.name AS sender_name, receiver.name AS receiver_name,
                to_char(r.created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_friend_requests r
         LEFT JOIN systems sender ON sender.id = r.sender_system_id
         LEFT JOIN systems receiver ON receiver.id = r.receiver_system_id
         WHERE r.status = 'pending' ORDER BY r.created_at DESC LIMIT 50"
    ))
    .fetch_all(&pool)
    .await
    .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;

    let block_rows: Vec<BlockRow> = sqlx::query_as(&format!(
        "SELECT blocker.name AS blocker_name, blocked.name AS blocked_name,
                to_char(b.created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_blocks b
         LEFT JOIN systems blocker ON blocker.id = b.blocker_system_id
         LEFT JOIN systems blocked ON blocked.id = b.blocked_system_id
         ORDER BY b.created_at DESC LIMIT 50"
    ))
    .fetch_all(&pool)
    .await
    .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;

    let suspended_rows: Vec<SuspendedRow> = sqlx::query_as(
        "SELECT id, name, email, suspended_reason FROM systems
         WHERE suspended_at IS NOT NULL ORDER BY suspended_at DESC LIMIT 50",
    )
    .fetch_all(&pool)
    .await
    .map_err(|_| PageError::Status(StatusCode::SERVICE_UNAVAILABLE))?;

    // TS catches a failed version() probe and shows "unavailable".
    let db_version: String = match sqlx::query_scalar::<_, String>("SELECT version()")
        .fetch_one(&pool)
        .await
    {
        Ok(version) => version,
        Err(_) => "unavailable".to_owned(),
    };

    html(render_admin_moderation_page(
        &locale,
        &ModerationView {
            pending_requests: pending_rows
                .into_iter()
                .map(|r| PendingRequestView {
                    sender_name: r.sender_name,
                    receiver_name: r.receiver_name,
                    created_at: r.created_at,
                })
                .collect(),
            recent_blocks: block_rows
                .into_iter()
                .map(|b| RecentBlockView {
                    blocker_name: b.blocker_name,
                    blocked_name: b.blocked_name,
                    created_at: b.created_at,
                })
                .collect(),
            suspended: suspended_rows
                .into_iter()
                .map(|s| SuspendedAccountView {
                    id: s.id,
                    name: s.name,
                    email: s.email,
                    suspended_reason: s.suspended_reason,
                })
                .collect(),
            db_version,
            environment: std::env::var("NODE_ENV").unwrap_or_default(),
        },
    ))
}

// ---------------------------------------------------------------------------
// Users list + detail: app/(admin)/admin/users/**.tsx
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct UsersQuery {
    q: Option<String>,
    filter: Option<String>,
    limit: Option<String>,
    offset: Option<String>,
}

async fn users_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Query(query): Query<UsersQuery>,
) -> Result<Html<String>, PageError> {
    let (actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    let q_trimmed = query.q.as_deref().map(solara_domain::trim_js);
    let q = q_trimmed.filter(|q| !q.is_empty());
    let filter = query.filter.clone().unwrap_or_default();
    let limit = parse_limit_param(query.limit.as_deref());
    let offset = parse_offset_param(query.offset.as_deref());
    let page = store_list_users(
        &pool,
        &actor,
        q,
        if filter.is_empty() {
            None
        } else {
            Some(filter.as_str())
        },
        limit,
        offset,
    )
    .await
    .map_err(|error| match error {
        AdminUsersError::Forbidden => PageError::Home(locale.clone()),
        AdminUsersError::Database(_) => PageError::Status(StatusCode::SERVICE_UNAVAILABLE),
        _ => PageError::Status(StatusCode::BAD_REQUEST),
    })?;
    html(render_admin_users_page(
        &locale,
        &AdminUsersView {
            rows: page
                .data
                .into_iter()
                .map(|r| AdminUserRowView {
                    id: r.id,
                    name: r.name,
                    email: r.email,
                    account_type: r.account_type,
                    is_admin: r.is_admin == 1,
                    suspended: r.suspended_at.is_some(),
                    member_count: r.member_count,
                    created_at: r.created_at,
                })
                .collect(),
            total: page.total,
            query: query.q.clone().unwrap_or_default(),
            filter,
        },
    ))
}

fn detail_view(
    detail: AdminUserDetail,
    reset_path: Option<String>,
    error: Option<String>,
) -> AdminUserDetailView {
    AdminUserDetailView {
        id: detail.id,
        name: detail.name,
        email: detail.email,
        description: detail.description,
        account_type: detail.account_type,
        is_admin: detail.is_admin == 1,
        suspended_at: detail.suspended_at,
        suspended_reason: detail.suspended_reason,
        deletion_scheduled_for: detail.deletion_scheduled_for,
        created_at: detail.created_at,
        updated_at: detail.updated_at,
        members: detail.counts.members,
        notes: detail.counts.notes,
        fronts: detail.counts.fronts,
        reset_path,
        error,
    }
}

fn users_error_status(error: &AdminUsersError, locale: &str) -> PageError {
    match error {
        AdminUsersError::Forbidden => PageError::Home(locale.to_owned()),
        AdminUsersError::AccountNotFound => PageError::Status(StatusCode::NOT_FOUND),
        AdminUsersError::CannotSuspendOwnAccount
        | AdminUsersError::NoSupportedFields
        | AdminUsersError::CannotDeleteOwnAccount
        | AdminUsersError::AllowlistedCannotDelete => PageError::Status(StatusCode::BAD_REQUEST),
        AdminUsersError::Database(_) => PageError::Status(StatusCode::SERVICE_UNAVAILABLE),
    }
}

async fn user_detail_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let (actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    match store_detail_user(&pool, &actor, &id).await {
        Ok(detail) => html(render_admin_user_detail_page(
            &locale,
            Some(&detail_view(detail, None, None)),
        )),
        Err(AdminUsersError::AccountNotFound) => {
            // TS shows the not-found text in-place with a 200.
            html(render_admin_user_detail_page(&locale, None))
        }
        Err(error) => Err(users_error_status(&error, &locale)),
    }
}

/// Reload the detail view with an action error attached (or the TS in-place
/// not-found body when the account is gone).
async fn detail_with_error(
    pool: &PgPool,
    actor: &str,
    locale: &str,
    id: &str,
    message: String,
) -> Result<Response, PageError> {
    match store_detail_user(pool, actor, id).await {
        Ok(detail) => Ok((
            StatusCode::BAD_REQUEST,
            Html(render_admin_user_detail_page(
                locale,
                Some(&detail_view(detail, None, Some(message))),
            )),
        )
            .into_response()),
        Err(AdminUsersError::AccountNotFound) => Ok((
            StatusCode::NOT_FOUND,
            Html(render_admin_user_detail_page(locale, None)),
        )
            .into_response()),
        Err(AdminUsersError::Forbidden) => Err(PageError::Home(locale.to_owned())),
        Err(AdminUsersError::Database(_)) => {
            Err(PageError::Status(StatusCode::SERVICE_UNAVAILABLE))
        }
        Err(_) => Err(PageError::Status(StatusCode::BAD_REQUEST)),
    }
}

#[derive(Deserialize, Default)]
struct SuspendForm {
    #[serde(default)]
    suspended: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

async fn suspend_user_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<SuspendForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    let suspended = match form.suspended.as_deref() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    };
    match store_patch_user(&pool, &actor, &id, suspended, form.reason.as_deref()).await {
        Ok(_) => Ok(Redirect::to(&format!("/{locale}/admin/users/{id}")).into_response()),
        Err(AdminUsersError::Forbidden) => Err(PageError::Home(locale)),
        Err(error) => {
            let message = error.to_string();
            detail_with_error(&pool, &actor, &locale, &id, message).await
        }
    }
}

async fn reset_password_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<ConfirmForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    match store_issue_reset(&pool, &actor, &id).await {
        Ok(issued) => {
            let detail = store_detail_user(&pool, &actor, &id)
                .await
                .map_err(|error| users_error_status(&error, &locale))?;
            Ok(Html(render_admin_user_detail_page(
                &locale,
                Some(&detail_view(detail, Some(issued.reset_path), None)),
            ))
            .into_response())
        }
        Err(AdminUsersError::Forbidden) => Err(PageError::Home(locale)),
        Err(error) => {
            let message = error.to_string();
            detail_with_error(&pool, &actor, &locale, &id, message).await
        }
    }
}

async fn delete_user_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<ConfirmForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let (actor, _allowlist) = gate(&pool, &headers, &locale).await?;
    if form.confirm != Some(true) {
        return detail_with_error(
            &pool,
            &actor,
            &locale,
            &id,
            "Delete requires confirmation".into(),
        )
        .await;
    }
    match store_delete_user(&pool, &actor, &id).await {
        Ok(()) => Ok(Redirect::to(&format!("/{locale}/admin/users")).into_response()),
        Err(AdminUsersError::Forbidden) => Err(PageError::Home(locale)),
        Err(error) => {
            let message = error.to_string();
            detail_with_error(&pool, &actor, &locale, &id, message).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use sqlx::postgres::PgPoolOptions;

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

    #[tokio::test]
    async fn unauthenticated_pages_redirect_home_before_any_query() {
        // Lazy pool: identity() rejects the missing cookie before any query,
        // so this runs without a database.
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();

        let response = dashboard_page(State(pool.clone()), HeaderMap::new(), Path("en".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en");

        let response = update_maintenance_settings(
            State(pool.clone()),
            same_origin_headers(),
            Path("pt-BR".into()),
            Form(MaintenanceSettingsForm {
                intent: Some("toggle".into()),
                maintenance_message: None,
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR");

        let response = suspend_user_page(
            State(pool.clone()),
            same_origin_headers(),
            Path(("es".into(), "user-1".into())),
            Form(SuspendForm {
                suspended: Some("true".into()),
                reason: None,
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/es");

        let response = users_page(
            State(pool),
            HeaderMap::new(),
            Path("en".into()),
            Query(UsersQuery::default()),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en");
    }

    #[tokio::test]
    async fn invalid_locale_is_404_before_gate() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();
        let response = dashboard_page(State(pool), HeaderMap::new(), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
