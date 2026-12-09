//! SSR home page at `/{locale}`, mirroring the TS dashboard
//! (`app/(dashboard)/page.tsx` + `HomeContent.tsx`). Rendering lives in
//! `solara_ui::pages_home`; this module owns the session gate (the TS
//! `requireSystemId` dashboard gate: unauthenticated redirects to
//! `/{locale}/login`), the same-origin POST check (both copied from
//! `preview.rs`), form parsing and the store calls.
//!
//! Wiring (orchestrator): declare `mod pages_home_http;` and merge
//! [`routes()`] like the sibling modules. The handler is intentionally
//! unwired until then.
//!
//! Deliberate deviations, all forced by the absence of JavaScript:
//! - The TS optimistic SWR toggles become plain POST forms:
//!   `/{locale}/front/end` runs the same `FrontStore::end` as the JSON
//!   `DELETE /api/front`, and `/{locale}/front/remove-member` runs the
//!   same store write as the TS `toggleMember` (`FrontStore::end` when
//!   the last fronter is removed, `FrontStore::start` with the remaining
//!   ids/tiers/note and the expected id/signature otherwise). Conflict
//!   and save failures re-render the home page with the TS toast copy;
//!   there is no optimistic rollback or toast.
//! - The front start time/duration are formatted in UTC on the server
//!   (TS formats in the browser's locale/timezone); the duration math
//!   (`{h}h {m}m` / `{m}m` / `< 1m`) is identical.
//! - Recent notes (title/category/privacy only, no excerpt) are shown in
//!   addition to the TS recent-members list and pinned-note shortcut, as
//!   requested for the SSR home; the pinned shortcut stays title-only.

use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use solara_domain::{front::FrontFields, members::stored_tags};
use solara_store::{
    front::{FrontEntry, FrontStore, StoreError as FrontStoreError},
    notes::{NotesStore, StoreError as NotesStoreError},
};
use solara_ui::pages_home::{
    HomeFrontView, HomeMemberView, HomeView, PinnedHomeNoteView, RecentNoteView, render_home_page,
};
use sqlx::PgPool;
use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

const HIDE_PREVIEWS_COOKIE: &str = "solara.hide-previews";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}", get(home_page))
        .route("/{locale}/front/end", post(end_front))
        .route("/{locale}/front/remove-member", post(remove_member))
}

enum PageError {
    Status(StatusCode),
    Login(String),
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => status.into_response(),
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

impl From<NotesStoreError> for PageError {
    fn from(error: NotesStoreError) -> Self {
        Self::Status(match error {
            NotesStoreError::NotFound => StatusCode::NOT_FOUND,
            NotesStoreError::InvalidMember => StatusCode::BAD_REQUEST,
            NotesStoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        })
    }
}

impl From<FrontStoreError> for PageError {
    fn from(error: FrontStoreError) -> Self {
        Self::Status(match error {
            FrontStoreError::NotFound => StatusCode::NOT_FOUND,
            FrontStoreError::InvalidMember => StatusCode::BAD_REQUEST,
            FrontStoreError::Conflict | FrontStoreError::EndConflict => StatusCode::CONFLICT,
            FrontStoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
            FrontStoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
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
    match (host, origin) {
        (Some("localhost:39180"), Some("http://localhost:39180"))
        | (Some("127.0.0.1:39180"), Some("http://127.0.0.1:39180")) => Ok(()),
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

fn conflict_message(locale: &str) -> String {
    match locale {
        "pt-BR" => "O front mudou em outro dispositivo. A versão mais recente foi carregada; confira e tente de novo.".to_owned(),
        "es" => "El front cambió en otro dispositivo. Se cargó la versión más reciente; revísala e intenta otra vez.".to_owned(),
        _ => "Front changed on another device. The latest version was loaded; review it and try again.".to_owned(),
    }
}

fn save_error_message(locale: &str) -> String {
    match locale {
        "pt-BR" => "Não foi possível salvar a sessão de front. Tente de novo.".to_owned(),
        "es" => "No se pudo guardar la sesión de front. Intenta otra vez.".to_owned(),
        _ => "Could not save front session. Try again.".to_owned(),
    }
}

fn end_error_message(locale: &str) -> String {
    match locale {
        "pt-BR" => "Não foi possível encerrar o front. Tente de novo.".to_owned(),
        "es" => "No se pudo terminar el front. Intenta otra vez.".to_owned(),
        _ => "Could not end front. Try again.".to_owned(),
    }
}

// ---------------------------------------------------------------------------
// Home loading (mirrors app/(dashboard)/page.tsx reads)
// ---------------------------------------------------------------------------

type MemberRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn member_view(row: MemberRow, tier: Option<String>) -> HomeMemberView {
    let (id, name, pronouns, color, avatar_url, tags) = row;
    HomeMemberView {
        id,
        name,
        pronouns,
        color,
        avatar_url,
        tier,
        tags: stored_tags(tags.as_deref()),
    }
}

async fn members_by_ids(
    pool: &PgPool,
    owner: &str,
    ids: &[String],
    archived_only_ok: bool,
) -> Result<Vec<MemberRow>, PageError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let filter = if archived_only_ok {
        "AND id = ANY($2)"
    } else {
        "AND is_archived = 0 AND id = ANY($2)"
    };
    let rows = sqlx::query_as(&format!(
        "SELECT id, name, pronouns, color, avatar_url, tags FROM members
         WHERE system_id = $1 {filter}"
    ))
    .bind(owner)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

fn ordered_members(rows: Vec<MemberRow>, order: &[String]) -> Vec<HomeMemberView> {
    let mut by_id: std::collections::HashMap<String, HomeMemberView> = rows
        .into_iter()
        .map(|row| {
            let view = member_view(row, None);
            (view.id.clone(), view)
        })
        .collect();
    order.iter().filter_map(|id| by_id.remove(id)).collect()
}

/// TS `safeParseMemberIds`: a JSON array of strings, anything else is `[]`.
fn safe_parse_member_ids(raw: &str) -> Vec<String> {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(items) = parsed.as_array() else {
        return Vec::new();
    };
    if !items.iter().all(|item| item.is_string()) {
        return Vec::new();
    }
    items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

// Days-from-civil / ISO epoch helpers copied from `pages_social_http`
// (TS `formatFrontDuration` needs epoch seconds for the ISO timestamps
// rendered by the store).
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

fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// TS `formatStartTime` + `formatFrontDuration`, in UTC (see module docs).
fn started_label(started_at: &str, now_seconds: i64) -> Option<String> {
    let time = started_at.get(11..16)?;
    let created = iso_epoch_seconds(started_at)?;
    let seconds = (now_seconds - created).max(0);
    let total_min = seconds / 60;
    let hr = total_min / 60;
    let min = total_min % 60;
    let duration = if hr > 0 {
        format!("{hr}h {min}m")
    } else if min > 0 {
        format!("{min}m")
    } else {
        "< 1m".to_owned()
    };
    Some(format!("{time} · {duration}"))
}

fn front_view(front: &FrontEntry, members: Vec<HomeMemberView>, now: i64) -> HomeFrontView {
    HomeFrontView {
        members,
        note: front.note.clone(),
        started_label: started_label(&front.started_at, now),
        signature: Some(front.signature()),
    }
}

async fn load_home(
    pool: &PgPool,
    owner: &str,
    headers: &HeaderMap,
    error: Option<String>,
) -> Result<HomeView, PageError> {
    let system_name: Option<String> = sqlx::query_scalar("SELECT name FROM systems WHERE id = $1")
        .bind(owner)
        .fetch_optional(pool)
        .await?;

    let store = FrontStore::new(pool.clone());
    let current = store.current(owner).await?;
    let now = now_epoch_seconds();
    let front = match &current {
        Some(entry) => {
            let rows = members_by_ids(pool, owner, &entry.member_ids, true).await?;
            let mut members = ordered_members(rows, &entry.member_ids);
            for member in &mut members {
                member.tier = entry.member_tiers.get(&member.id).cloned();
            }
            front_view(entry, members, now)
        }
        None => HomeFrontView::default(),
    };

    // Recently fronted ids: last 30 entries' member lists, first-seen order,
    // capped at 5 (dashboard page.tsx). Fallback when there is no history:
    // the 5 newest non-archived members.
    let history_rows: Vec<(String,)> = sqlx::query_as(
        "SELECT member_ids FROM front_entries WHERE system_id = $1
         ORDER BY started_at DESC, id ASC LIMIT 30",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    let mut recently_ids: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for (raw,) in &history_rows {
        for id in safe_parse_member_ids(raw) {
            if seen.insert(id.clone()) {
                recently_ids.push(id);
            }
            if recently_ids.len() == 5 {
                break;
            }
        }
        if recently_ids.len() == 5 {
            break;
        }
    }
    let has_front_history = !recently_ids.is_empty();
    let recent_members = if has_front_history {
        let rows = members_by_ids(pool, owner, &recently_ids, false).await?;
        ordered_members(rows, &recently_ids)
    } else {
        let rows: Vec<MemberRow> = sqlx::query_as(
            "SELECT id, name, pronouns, color, avatar_url, tags FROM members
             WHERE system_id = $1 AND is_archived = 0
             ORDER BY created_at DESC, id ASC LIMIT 5",
        )
        .bind(owner)
        .fetch_all(pool)
        .await?;
        rows.into_iter().map(|row| member_view(row, None)).collect()
    };

    let notes = NotesStore::new(pool.clone());
    let pinned = notes.pinned(owner).await?.map(|note| PinnedHomeNoteView {
        id: note.id,
        title: note.title.unwrap_or_default(),
    });
    let recent_notes = notes
        .list(owner, 5, 0)
        .await?
        .into_iter()
        .map(|note| RecentNoteView {
            id: note.id,
            title: note.title.unwrap_or_default(),
            category: note.category,
            is_private: note.is_private != 0,
        })
        .collect();

    Ok(HomeView {
        system_name,
        front,
        pinned,
        recent_notes,
        recent_members,
        has_front_history,
        hide_previews: hide_previews_cookie(headers),
        error,
    })
}

async fn home_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_home(&pool, &owner, &headers, None).await?;
    Ok(Html(render_home_page(&locale, &view)))
}

// ---------------------------------------------------------------------------
// Front actions (TS toggleMember / endFront store operations)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct EndFrontForm {
    #[serde(default)]
    expected_signature: Option<String>,
}

#[derive(Deserialize)]
struct RemoveMemberForm {
    member_id: String,
    #[serde(default)]
    expected_signature: Option<String>,
}

/// TS `toggleMember` id list: current ids minus the removed one, deduped
/// in order (the domain front normalizer dedups the POST body the same way).
fn remaining_after_removal(member_ids: &[String], remove_id: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    member_ids
        .iter()
        .filter(|id| id.as_str() != remove_id)
        .filter(|id| seen.insert((*id).clone()))
        .cloned()
        .collect()
}

fn filtered_tiers(tiers: &BTreeMap<String, String>, keep: &[String]) -> BTreeMap<String, String> {
    let keep: HashSet<&str> = keep.iter().map(String::as_str).collect();
    tiers
        .iter()
        .filter(|(id, _)| keep.contains(id.as_str()))
        .map(|(id, tier)| (id.clone(), tier.clone()))
        .collect()
}

fn expected_signature(form: Option<&str>) -> Option<&str> {
    form.filter(|value| !value.is_empty())
}

async fn end_front(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<EndFrontForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let home = format!("/{locale}");
    match FrontStore::new(pool.clone())
        .end(
            &owner,
            expected_signature(form.expected_signature.as_deref()),
        )
        .await
    {
        Ok(_) => Ok(Redirect::to(&home).into_response()),
        // Already ended (double submit / stale page): the desired state holds.
        Err(FrontStoreError::NotFound) => Ok(Redirect::to(&home).into_response()),
        Err(FrontStoreError::Conflict | FrontStoreError::EndConflict) => {
            let view = load_home(&pool, &owner, &headers, Some(conflict_message(&locale))).await?;
            Ok((StatusCode::CONFLICT, Html(render_home_page(&locale, &view))).into_response())
        }
        Err(FrontStoreError::InvalidStoredData) => {
            let view = load_home(&pool, &owner, &headers, Some(end_error_message(&locale))).await?;
            Ok((
                StatusCode::INTERNAL_SERVER_ERROR,
                Html(render_home_page(&locale, &view)),
            )
                .into_response())
        }
        Err(FrontStoreError::InvalidMember) => Err(StatusCode::BAD_REQUEST.into()),
        Err(FrontStoreError::Database(_)) => Err(StatusCode::SERVICE_UNAVAILABLE.into()),
    }
}

async fn remove_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<RemoveMemberForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let home = format!("/{locale}");
    let front_store = FrontStore::new(pool.clone());
    let Some(current) = front_store.current(&owner).await? else {
        // No active front (already ended): the desired state holds.
        return Ok(Redirect::to(&home).into_response());
    };
    if !current.member_ids.iter().any(|id| id == &form.member_id) {
        return Ok(Redirect::to(&home).into_response());
    }
    let remaining = remaining_after_removal(&current.member_ids, &form.member_id);
    let expected = expected_signature(form.expected_signature.as_deref());
    let result = if remaining.is_empty() {
        // TS toggleMember deletes the front when the last member leaves.
        front_store.end(&owner, expected).await.map(|_| ())
    } else {
        let fields = FrontFields {
            member_ids: remaining.clone(),
            member_tiers: Some(filtered_tiers(&current.member_tiers, &remaining)),
            note: current
                .note
                .clone()
                .filter(|note| !solara_domain::trim_js(note).is_empty())
                .map(|note| Some(solara_domain::trim_js(&note).to_owned())),
            expected_front_id: Some(Some(current.id.clone())),
            expected_front_signature: Some(expected.map(str::to_owned)),
        };
        front_store.start(&owner, &fields).await.map(|_| ())
    };
    match result {
        Ok(()) => Ok(Redirect::to(&home).into_response()),
        Err(FrontStoreError::NotFound) => Ok(Redirect::to(&home).into_response()),
        Err(FrontStoreError::Conflict | FrontStoreError::EndConflict) => {
            let view = load_home(&pool, &owner, &headers, Some(conflict_message(&locale))).await?;
            Ok((StatusCode::CONFLICT, Html(render_home_page(&locale, &view))).into_response())
        }
        Err(error) => {
            let view =
                load_home(&pool, &owner, &headers, Some(save_error_message(&locale))).await?;
            let status = match error {
                FrontStoreError::InvalidMember => StatusCode::BAD_REQUEST,
                FrontStoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            Ok((status, Html(render_home_page(&locale, &view))).into_response())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn lazy_pool() -> PgPool {
        // Never queried: every test below exits before the first DB call.
        sqlx::postgres::PgPoolOptions::new()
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
    fn routes_construct_without_panic() {
        let _router = routes();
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
    fn hide_previews_cookie_parsing() {
        let mut headers = HeaderMap::new();
        assert!(!hide_previews_cookie(&headers));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; solara.hide-previews=true"),
        );
        assert!(hide_previews_cookie(&headers));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("solara.hide-previews=false"),
        );
        assert!(!hide_previews_cookie(&headers));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("solara.hide-previews=yes"),
        );
        assert!(!hide_previews_cookie(&headers));
    }

    #[test]
    fn remaining_ids_and_tiers_mirror_toggle_member() {
        let ids = vec![
            "a".to_owned(),
            "b".to_owned(),
            "a".to_owned(),
            "c".to_owned(),
        ];
        assert_eq!(
            remaining_after_removal(&ids, "b"),
            vec!["a".to_owned(), "c".to_owned()]
        );
        assert!(remaining_after_removal(&ids, "a") == vec!["b".to_owned(), "c".to_owned()]);
        let tiers: BTreeMap<String, String> = [
            ("a".to_owned(), "primary".to_owned()),
            ("b".to_owned(), "guest".to_owned()),
        ]
        .into_iter()
        .collect();
        let filtered = filtered_tiers(&tiers, &["a".to_owned(), "c".to_owned()]);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered.get("a").map(String::as_str), Some("primary"));
    }

    #[test]
    fn safe_member_ids_reject_malformed_rows() {
        assert_eq!(safe_parse_member_ids("[\"a\",\"b\"]"), vec!["a", "b"]);
        assert!(safe_parse_member_ids("not json").is_empty());
        assert!(safe_parse_member_ids("[\"a\",1]").is_empty());
        assert!(safe_parse_member_ids("{\"a\":1}").is_empty());
    }

    #[test]
    fn started_label_mirrors_ts_duration() {
        // 2026-01-02T14:32:00Z is epoch 1767364320.
        let started = "2026-01-02T14:32:00.000Z";
        let epoch = 1_767_364_320;
        assert_eq!(
            started_label(started, epoch + 30).as_deref(),
            Some("14:32 · < 1m")
        );
        assert_eq!(
            started_label(started, epoch + 45 * 60).as_deref(),
            Some("14:32 · 45m")
        );
        assert_eq!(
            started_label(started, epoch + 2 * 3_600 + 5 * 60).as_deref(),
            Some("14:32 · 2h 5m")
        );
        assert_eq!(started_label("junk", epoch), None);
    }

    #[tokio::test]
    async fn unauthenticated_home_redirects_to_login_before_any_query() {
        // Lazy pool: identity() rejects the missing cookie before any query.
        let pool = lazy_pool();
        for locale in ["en", "pt-BR", "es"] {
            let response = home_page(State(pool.clone()), HeaderMap::new(), Path(locale.into()))
                .await
                .err()
                .unwrap()
                .into_response();
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(response.headers()["location"], format!("/{locale}/login"));
        }

        let response = end_front(
            State(pool.clone()),
            same_origin_headers(),
            Path("en".into()),
            Form(EndFrontForm {
                expected_signature: Some("v1-x".into()),
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response = remove_member(
            State(pool.clone()),
            same_origin_headers(),
            Path("pt-BR".into()),
            Form(RemoveMemberForm {
                member_id: "m1".into(),
                expected_signature: None,
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR/login");
    }

    #[tokio::test]
    async fn invalid_locale_is_404_before_gate() {
        let pool = lazy_pool();
        let response = home_page(State(pool.clone()), HeaderMap::new(), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = end_front(
            State(pool.clone()),
            same_origin_headers(),
            Path("fr".into()),
            Form(EndFrontForm {
                expected_signature: None,
            }),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn front_posts_require_same_origin_before_gate() {
        let pool = lazy_pool();
        let response = end_front(
            State(pool.clone()),
            HeaderMap::new(),
            Path("en".into()),
            Form(EndFrontForm {
                expected_signature: None,
            }),
        )
        .await;
        assert!(matches!(
            response,
            Err(PageError::Status(StatusCode::FORBIDDEN))
        ));

        let response = remove_member(
            State(pool),
            HeaderMap::new(),
            Path("en".into()),
            Form(RemoveMemberForm {
                member_id: "m1".into(),
                expected_signature: None,
            }),
        )
        .await;
        assert!(matches!(
            response,
            Err(PageError::Status(StatusCode::FORBIDDEN))
        ));
    }
}
