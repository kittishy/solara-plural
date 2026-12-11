//! SSR friend profile, privacy policy and maintenance pages:
//! `/{locale}/systems/{id}`, `/{locale}/privacy` and `/{locale}/maintenance`,
//! mirroring `app/(dashboard)/systems/[systemId]/page.tsx`,
//! `app/privacy/page.tsx` and `app/maintenance/page.tsx`. Rendering lives in
//! `solara_ui::pages_friend`; this module owns the session gate (friend
//! profile only), the locale check and the store calls.
//!
//! Wiring (orchestrator): declare `mod pages_friend_http;` and merge
//! [`routes()`] like the sibling modules.
//!
//! Refusals for the friend profile are mapped exactly like the store/TS API
//! (`friends_http::detail` / `app/api/friends/[friendSystemId]/route.ts`):
//! empty id and self-view are 400 before any query, a block between the two
//! accounts is 403 (`This profile is unavailable.`), a missing system or a
//! missing friendship is 404, and a database failure is 503. The TS client
//! page shows a generic retry-able error state for API errors; the SSR page
//! renders the localized refusal message at the same status code with a
//! plain back link instead of the JS retry. Field visibility and the
//! visible-members/current-front computation are the store's
//! `get_friend` logic, reused verbatim — nothing is re-filtered here.
//!
//! Privacy and maintenance are public in TS (no auth anywhere near them):
//! no session is resolved here. Invalid locales are 404 on all three routes,
//! like every sibling SSR page.
//!
//! Maintenance state: TS `app/maintenance/page.tsx` calls the unauthenticated
//! `getMaintenanceState()` (`lib/admin/settings.ts`) and renders the stored
//! message (or its fallback) regardless of the `enabled` flag — the gate
//! lives in the dashboard layout. The store's public
//! `admin_content::maintenance_state` requires an admin actor
//! (`require_admin`), so it cannot serve this public page; the private
//! `read_maintenance_state` behind it is the store mirror of
//! `getMaintenanceState`. [`read_public_maintenance`] repeats exactly those
//! two `app_settings` lookups unauthenticated (same keys, same `'true'`
//! comparison, same nullable-message handling), the same way
//! `admin_pages_http` runs direct SELECTs where no store read exists.

use crate::auth_http::identity;
use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use solara_store::admin_content::MaintenanceState;
use solara_store::friends::{FriendDetail, FriendDetailError, get_friend};
use solara_ui::pages_friend::{
    FriendFrontMemberView, FriendFrontView, FriendProfileView, FriendRefusal,
    FriendSharedMemberView, MaintenancePageView, render_friend_profile_page,
    render_friend_refusal_page, render_maintenance_page, render_privacy_policy_page,
};
use sqlx::PgPool;

const MAINTENANCE_MODE_KEY: &str = "maintenance_mode";
const MAINTENANCE_MESSAGE_KEY: &str = "maintenance_message";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/systems/{id}", get(friend_page))
        .route("/{locale}/privacy", get(privacy_page))
        .route("/{locale}/maintenance", get(maintenance_page))
}

enum PageError {
    Status(StatusCode),
    Login(String),
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            // A bare status has no Content-Type/body, so a browser navigating
            // straight to it starts a download instead of showing the error.
            // Mirror `preview.rs`: carry the canonical reason as plain text.
            Self::Status(status) => {
                (status, status.canonical_reason().unwrap_or("Error")).into_response()
            }
            Self::Login(locale) => {
                axum::response::Redirect::to(&format!("/{locale}/login")).into_response()
            }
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

fn valid_locale(locale: &str) -> Result<(), StatusCode> {
    if matches!(locale, "en" | "pt-BR" | "es") {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

/// Session gate copied from `pages_social_http::owner`: locale first, then
/// identity, so a missing cookie redirects to login without touching the
/// database and an invalid locale is 404 before anything else.
async fn owner(pool: &PgPool, headers: &HeaderMap, locale: &str) -> Result<String, PageError> {
    valid_locale(locale)?;
    match identity(pool, headers).await {
        Ok(identity) => Ok(identity.system_id),
        Err(StatusCode::UNAUTHORIZED) => Err(PageError::Login(locale.to_owned())),
        Err(status) => Err(status.into()),
    }
}

/// Pre-query refusals, in TS/friends_http order: a missing id and viewing
/// your own system are both 400. Runs before `get_friend`, which itself
/// checks profile existence, then block, then friendship.
fn precheck(owner: &str, target: &str) -> Option<(StatusCode, FriendRefusal)> {
    if target.is_empty() {
        Some((StatusCode::BAD_REQUEST, FriendRefusal::Required))
    } else if target == owner {
        Some((StatusCode::BAD_REQUEST, FriendRefusal::SelfProfile))
    } else {
        None
    }
}

/// Store refusals mapped to the TS API statuses (`detail_error` in
/// `friends_http.rs`). `None` for a database failure, which the handler
/// answers as a plain 503 like every sibling page.
fn refusal_for(error: &FriendDetailError) -> Option<(StatusCode, FriendRefusal)> {
    match error {
        FriendDetailError::SystemNotFound => {
            Some((StatusCode::NOT_FOUND, FriendRefusal::SystemNotFound))
        }
        FriendDetailError::FriendshipNotFound => {
            Some((StatusCode::NOT_FOUND, FriendRefusal::FriendshipNotFound))
        }
        FriendDetailError::Blocked => Some((StatusCode::FORBIDDEN, FriendRefusal::Blocked)),
        FriendDetailError::Database(_) => None,
    }
}

fn profile_view(detail: FriendDetail) -> FriendProfileView {
    FriendProfileView {
        id: detail.id,
        name: detail.name,
        description: detail.description,
        avatar_mode: detail.avatar_mode,
        avatar_emoji: detail.avatar_emoji,
        avatar_url: detail.avatar_url,
        shared_members: detail
            .shared_members
            .into_iter()
            .map(|member| FriendSharedMemberView {
                id: member.id,
                name: member.name,
                pronouns: member.pronouns,
                avatar_url: member.avatar_url,
                color: member.color,
            })
            .collect(),
        current_front: detail.current_front.map(|front| FriendFrontView {
            members: front
                .members
                .into_iter()
                .map(|member| FriendFrontMemberView {
                    id: member.id,
                    name: member.name,
                    avatar_url: member.avatar_url,
                    color: member.color,
                })
                .collect(),
        }),
    }
}

async fn friend_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, system_id)): Path<(String, String)>,
) -> Result<Response, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    if let Some((status, refusal)) = precheck(&owner, &system_id) {
        return Ok((status, Html(render_friend_refusal_page(&locale, refusal))).into_response());
    }
    match get_friend(&pool, &owner, &system_id).await {
        Ok(detail) => {
            Ok(Html(render_friend_profile_page(&locale, &profile_view(detail))).into_response())
        }
        Err(error) => match refusal_for(&error) {
            Some((status, refusal)) => {
                Ok((status, Html(render_friend_refusal_page(&locale, refusal))).into_response())
            }
            None => Err(StatusCode::SERVICE_UNAVAILABLE.into()),
        },
    }
}

/// Public privacy policy (`app/privacy/page.tsx`): no session, no database.
async fn privacy_page(Path(locale): Path<String>) -> Result<Html<String>, StatusCode> {
    valid_locale(&locale)?;
    Ok(Html(render_privacy_policy_page(&locale)))
}

/// Unauthenticated mirror of the store's private `read_maintenance_state`
/// (itself the mirror of TS `getMaintenanceState`): `enabled` is the stored
/// `maintenance_mode` value being exactly `'true'`, `message` is the raw
/// stored `maintenance_message` value or null. See the module docs for why
/// the admin-gated `maintenance_state` cannot be used here.
async fn read_public_maintenance(pool: &PgPool) -> Result<MaintenanceState, sqlx::Error> {
    // `value` is nullable and the row may itself be absent, hence the
    // double Option: outer = row present, inner = stored value.
    let enabled: Option<Option<String>> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
            .bind(MAINTENANCE_MODE_KEY)
            .fetch_optional(pool)
            .await?;
    let message: Option<Option<String>> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
            .bind(MAINTENANCE_MESSAGE_KEY)
            .fetch_optional(pool)
            .await?;
    Ok(MaintenanceState {
        enabled: enabled.flatten().as_deref() == Some("true"),
        message: message.flatten(),
    })
}

/// Public maintenance notice (`app/maintenance/page.tsx`): renders the
/// stored message (or the fallback) regardless of `enabled`, exactly like
/// the TS page, which destructures only `message`.
async fn maintenance_page(
    State(pool): State<PgPool>,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    valid_locale(&locale)?;
    let state = read_public_maintenance(&pool).await?;
    Ok(Html(render_maintenance_page(
        &locale,
        &MaintenancePageView {
            message: state.message,
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        // Never queried: every test below exits before the first DB call
        // (locale check, missing-cookie identity, or a pure mapping).
        PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap()
    }

    #[test]
    fn routes_construct_without_panic() {
        let _router = routes();
    }

    #[test]
    fn precheck_refusals_match_ts_api() {
        assert_eq!(
            precheck("me", ""),
            Some((StatusCode::BAD_REQUEST, FriendRefusal::Required))
        );
        assert_eq!(
            precheck("me", "me"),
            Some((StatusCode::BAD_REQUEST, FriendRefusal::SelfProfile))
        );
        assert_eq!(precheck("me", "friend-1"), None);
    }

    #[test]
    fn store_refusals_map_to_ts_statuses() {
        assert_eq!(
            refusal_for(&FriendDetailError::SystemNotFound),
            Some((StatusCode::NOT_FOUND, FriendRefusal::SystemNotFound))
        );
        assert_eq!(
            refusal_for(&FriendDetailError::FriendshipNotFound),
            Some((StatusCode::NOT_FOUND, FriendRefusal::FriendshipNotFound))
        );
        assert_eq!(
            refusal_for(&FriendDetailError::Blocked),
            Some((StatusCode::FORBIDDEN, FriendRefusal::Blocked))
        );
        assert_eq!(
            refusal_for(&FriendDetailError::Database(sqlx::Error::RowNotFound)),
            None
        );
    }

    #[tokio::test]
    async fn invalid_locale_is_404_before_gate_or_db() {
        let response = friend_page(
            State(lazy_pool()),
            HeaderMap::new(),
            Path(("fr".into(), "sys-1".into())),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = maintenance_page(State(lazy_pool()), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        assert_eq!(
            privacy_page(Path("fr".into())).await.unwrap_err(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn friend_page_without_session_redirects_to_login_before_db() {
        let response = friend_page(
            State(lazy_pool()),
            HeaderMap::new(),
            Path(("pt-BR".into(), "sys-1".into())),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR/login");
    }

    #[tokio::test]
    async fn privacy_page_is_public_without_session_or_db() {
        let page = privacy_page(Path("en".into())).await.unwrap();
        assert!(page.0.contains("Privacy Policy"), "{}", page.0);
        assert!(
            page.0.contains("mailto:solara.julia.a@gmail.com"),
            "{}",
            page.0
        );

        let page = privacy_page(Path("pt-BR".into())).await.unwrap();
        assert!(page.0.contains("Política de Privacidade"), "{}", page.0);
    }
}
