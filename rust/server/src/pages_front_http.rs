//! SSR front + front-history pages under `/{locale}/front` and
//! `/{locale}/front/history`, mirroring the TS pages of the same names.
//! Rendering lives in `solara_ui::pages_front`; this module owns the
//! session gate, the same-origin POST check (both copied from
//! `preview.rs`), form parsing and the store calls (`FrontStore` /
//! `FrontHistoryStore`, the same stores behind `/api/front` and
//! `/api/front/history`).
//!
//! Wiring (orchestrator): declare `mod pages_front_http;` and merge
//! [`routes()`] like the sibling modules.
//!
//! Deliberate deviations, all forced by the absence of JavaScript:
//! - The TS bottom sheet becomes one stacked editor form; the role
//!   picker modal becomes the per-member role `<select>` the TS sheet
//!   itself renders for selected members. Quick toggle/remove/role
//!   actions are covered by the same form (a save with the new
//!   selection/roles), still CAS-checked against the hidden
//!   `expected_front_id` / `expected_front_signature` captured when the
//!   page loaded, exactly like `captureFrontDraftBase` in TS.
//! - The TS member search box is omitted: without JS there is no live
//!   filtering, and a server-filtered list would silently drop selected
//!   members outside the filter on save. All members are listed.
//! - A CAS conflict re-renders the refreshed page with the submitted
//!   draft preserved and the TS `front.draftConflict` copy, plus a
//!   "load latest" link that reloads the draft from the server (the
//!   TS `loadLatestFrontDraft` action). Successes redirect back to the
//!   page (no toast without JS).
//! - Datetime-local inputs carry minutes only, like the TS inputs. For
//!   edits, hidden `original_*` fields keep the exact stored instant
//!   when the truncated value was not changed (mirroring the TS
//!   `resolveFormDate`), so seconds are not lost on a no-op edit.
//! - The create form defaults both times to the current UTC minute
//!   (the TS defaults to device-local now); entries are stored as UTC.

use axum::{
    Form, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use solara_domain::front::FrontFields;
use solara_domain::trim_js;
use solara_store::front::StoreError as FrontStoreError;
use solara_store::front::{FrontEntry, FrontStore};
use solara_store::front_history::{
    FrontHistoryEntry, FrontHistoryStore, HistoryFields, StoreError as HistoryStoreError,
    parse_datetime_local_value,
};
use solara_ui::pages_front::{
    FrontCurrentView, FrontErrorKind, FrontHistoryEntryView, FrontHistoryErrorKind,
    FrontHistoryPageView, FrontMemberView, FrontPageView, HistoryDraft, render_front_history_page,
    render_front_page,
};
use sqlx::PgPool;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];
const FRONT_NOTE_MAX: usize = 2_000;
const HISTORY_PAGE_LIMIT: i64 = 50;
const FRONT_PREVIEW_LIMIT: i64 = 8;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/front", get(front_page).post(save_front))
        .route("/{locale}/front/end", post(end_front))
        .route(
            "/{locale}/front/history",
            get(history_page).post(create_history_entry),
        )
        .route("/{locale}/front/history/{id}", post(update_history_entry))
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
    match crate::auth_http::identity(pool, headers).await {
        Ok(identity) => Ok(identity.system_id),
        Err(StatusCode::UNAUTHORIZED) => Err(PageError::Login(locale.to_owned())),
        Err(status) => Err(status.into()),
    }
}

fn front_store_status(error: &FrontStoreError) -> StatusCode {
    match error {
        FrontStoreError::NotFound => StatusCode::NOT_FOUND,
        FrontStoreError::InvalidMember => StatusCode::BAD_REQUEST,
        FrontStoreError::Conflict | FrontStoreError::EndConflict => StatusCode::CONFLICT,
        FrontStoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
        FrontStoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn history_store_status(error: &HistoryStoreError) -> StatusCode {
    match error {
        HistoryStoreError::NotFound => StatusCode::NOT_FOUND,
        HistoryStoreError::InvalidMember => StatusCode::BAD_REQUEST,
        HistoryStoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
        HistoryStoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// A failed editor save that should re-render the page (not a bare
/// status): CAS conflicts keep the TS draft-conflict copy, invalid
/// members read as the generic TS save error.
fn save_front_failure(error: &FrontStoreError) -> Option<(StatusCode, FrontErrorKind)> {
    match error {
        FrontStoreError::Conflict | FrontStoreError::EndConflict => {
            Some((StatusCode::CONFLICT, FrontErrorKind::DraftConflict))
        }
        FrontStoreError::InvalidMember => {
            Some((StatusCode::BAD_REQUEST, FrontErrorKind::SaveError))
        }
        _ => None,
    }
}

/// A failed end-front that should re-render: same copy family as the TS
/// quick-action path (`front.editConflict` / `front.endError`).
fn end_front_failure(error: &FrontStoreError) -> Option<(StatusCode, FrontErrorKind)> {
    match error {
        FrontStoreError::EndConflict | FrontStoreError::Conflict => {
            Some((StatusCode::CONFLICT, FrontErrorKind::EditConflict))
        }
        FrontStoreError::NotFound => Some((StatusCode::NOT_FOUND, FrontErrorKind::EndError)),
        _ => None,
    }
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Dedupe keeping first occurrence (the TS draft holds a set of ids;
/// the domain normalizer dedupes the same way).
fn dedupe(ids: &[String]) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for id in ids {
        let id = trim_js(id);
        if !id.is_empty() && !seen.contains(&id) {
            seen.push(id);
            out.push(id.to_owned());
        }
    }
    out
}

/// Zip the parallel `member_order` / `member_tier` form fields back into
/// a tier map for the selected members only. `None` when a selected
/// member carries a non-empty value outside the tier list.
fn resolve_tiers(
    order: &[String],
    tier_values: &[String],
    selected: &[String],
) -> Option<BTreeMap<String, String>> {
    let mut tiers = BTreeMap::new();
    for (index, member_id) in order.iter().enumerate() {
        if !selected.iter().any(|id| id == member_id) {
            continue;
        }
        let value = tier_values.get(index).map(|v| trim_js(v)).unwrap_or("");
        if value.is_empty() {
            continue;
        }
        if !TIERS.contains(&value) {
            return None;
        }
        tiers.insert(member_id.clone(), value.to_owned());
    }
    Some(tiers)
}

fn clean_expected(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(trim_js)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Mirror TS `resolveFormDate`: when the submitted minute-precision
/// value still equals the original instant truncated to minutes, keep
/// the exact original instant (with its seconds). Generic over the
/// store's datetime type so this crate needs no direct `chrono` dep.
fn resolve_form_date<T>(
    parse: fn(&str) -> Option<T>,
    submitted: &str,
    original: Option<&str>,
) -> Option<T> {
    if let Some(original) = original.filter(|text| !text.is_empty())
        && submitted == original.chars().take(16).collect::<String>()
        && let Some(parsed) = parse(original)
    {
        return Some(parsed);
    }
    parse(submitted)
}

/// Days from civil date inverse (Howard Hinnant's `civil_from_days`),
/// for the create form's "now" defaults.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}

fn datetime_local_from_epoch(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}",
        day_seconds / 3_600,
        (day_seconds % 3_600) / 60
    )
}

fn now_datetime_local() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    datetime_local_from_epoch(seconds)
}

/// `YYYY-MM-DD HH:MM` slice of a stored ISO instant, for display.
fn datetime_label(iso: &str) -> String {
    let valid = iso.is_ascii() && iso.len() >= 16;
    if valid {
        format!("{} {}", &iso[..10], &iso[11..16])
    } else {
        iso.to_owned()
    }
}

/// `HH:MM` slice of a stored ISO instant, for display.
fn time_label(iso: &str) -> String {
    if iso.is_ascii() && iso.len() >= 16 {
        iso[11..16].to_owned()
    } else {
        iso.to_owned()
    }
}

/// Epoch seconds for an ISO instant rendered by the store
/// (`YYYY-MM-DDTHH:MM:SS.mmmZ`); positional parsing, like
/// `pages_social_http::iso_epoch_seconds`.
fn iso_epoch_seconds(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |range: std::ops::Range<usize>| value.get(range)?.parse::<i64>().ok();
    let year = num(0..4)?;
    let month = num(5..7)?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let day = num(8..10)?;
    if bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' {
        return None;
    }
    let hour = num(11..13)?;
    let minute = num(14..16)?;
    let second = num(17..19)?;
    // civil_from_days inverse for the date part.
    let mut y = year;
    if month <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// TS `formatDuration` (`lib/front.ts`): `45m`, `2h`, or `2h 5m`.
fn duration_label(started_at: &str, ended_at: &str) -> Option<String> {
    let start = iso_epoch_seconds(started_at)?;
    let end = iso_epoch_seconds(ended_at)?;
    let mins = ((end - start).max(0)) / 60;
    if mins < 60 {
        Some(format!("{mins}m"))
    } else {
        let hours = mins / 60;
        let rem = mins % 60;
        if rem > 0 {
            Some(format!("{hours}h {rem}m"))
        } else {
            Some(format!("{hours}h"))
        }
    }
}

fn redirect_to(path: String) -> Result<Response, PageError> {
    Ok(Redirect::to(&path).into_response())
}

// ---------------------------------------------------------------------------
// Loading view data
// ---------------------------------------------------------------------------

type MemberRow = (String, String, Option<String>, i32);

struct LoadedMembers {
    all: Vec<FrontMemberView>,
    active: Vec<FrontMemberView>,
}

async fn load_members(pool: &PgPool, owner: &str) -> Result<LoadedMembers, PageError> {
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT id, name, pronouns, is_archived FROM members
         WHERE system_id = $1 ORDER BY name, id",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    let mut all = Vec::with_capacity(rows.len());
    let mut active = Vec::new();
    for (id, name, pronouns, is_archived) in rows {
        let member = FrontMemberView { id, name, pronouns };
        if is_archived == 0 {
            active.push(member.clone());
        }
        all.push(member);
    }
    Ok(LoadedMembers { all, active })
}

fn resolve_members(ids: &[String], all: &[FrontMemberView]) -> Vec<FrontMemberView> {
    ids.iter()
        .filter_map(|id| all.iter().find(|member| &member.id == id).cloned())
        .collect()
}

fn current_view(entry: Option<FrontEntry>, all: &[FrontMemberView]) -> Option<FrontCurrentView> {
    entry.map(|entry| FrontCurrentView {
        members: resolve_members(&entry.member_ids, all),
        signature: entry.signature(),
        id: entry.id,
        member_ids: entry.member_ids,
        member_tiers: entry.member_tiers,
        note: entry.note,
        started_label: time_label(&entry.started_at),
        started_at: entry.started_at,
    })
}

fn history_entry_view(entry: FrontHistoryEntry, all: &[FrontMemberView]) -> FrontHistoryEntryView {
    let duration_label = entry
        .ended_at
        .as_deref()
        .and_then(|ended| duration_label(&entry.started_at, ended));
    FrontHistoryEntryView {
        members: resolve_members(&entry.member_ids, all),
        id: entry.id,
        member_ids: entry.member_ids,
        member_tiers: entry.member_tiers,
        started_label: datetime_label(&entry.started_at),
        ended_label: entry.ended_at.as_deref().map(datetime_label),
        started_at: entry.started_at,
        ended_at: entry.ended_at,
        duration_label,
        note: entry.note,
    }
}

struct DraftParts {
    member_ids: Vec<String>,
    member_tiers: BTreeMap<String, String>,
    note: String,
    expected_front_id: Option<String>,
    expected_front_signature: Option<String>,
}

async fn load_front_view(
    pool: &PgPool,
    owner: &str,
    draft: Option<DraftParts>,
    error: Option<FrontErrorKind>,
) -> Result<FrontPageView, PageError> {
    let members = load_members(pool, owner).await?;
    let current_entry = FrontStore::new(pool.clone())
        .current(owner)
        .await
        .map_err(|error| PageError::Status(front_store_status(&error)))?;
    let current = current_view(current_entry, &members.all);
    let history = FrontHistoryStore::new(pool.clone())
        .list(owner, FRONT_PREVIEW_LIMIT, 0)
        .await
        .map_err(|error| PageError::Status(history_store_status(&error)))?;
    let history_preview = history
        .into_iter()
        .map(|entry| history_entry_view(entry, &members.all))
        .collect();

    let draft = draft.unwrap_or_else(|| match &current {
        Some(current) => DraftParts {
            member_ids: current.member_ids.clone(),
            member_tiers: current.member_tiers.clone(),
            note: current.note.clone().unwrap_or_default(),
            expected_front_id: Some(current.id.clone()),
            expected_front_signature: Some(current.signature.clone()),
        },
        None => DraftParts {
            member_ids: Vec::new(),
            member_tiers: BTreeMap::new(),
            note: String::new(),
            expected_front_id: None,
            expected_front_signature: None,
        },
    });

    Ok(FrontPageView {
        members: members.active,
        current,
        history_preview,
        draft_member_ids: draft.member_ids,
        draft_tiers: draft.member_tiers,
        draft_note: draft.note,
        expected_front_id: draft.expected_front_id,
        expected_front_signature: draft.expected_front_signature,
        error,
        // Binds /front-draft.js sessionStorage to this account (system ids
        // are identifiers, not secrets — they appear in friend URLs).
        draft_scope: owner.to_owned(),
    })
}

async fn load_history_view(
    pool: &PgPool,
    owner: &str,
    error: Option<FrontHistoryErrorKind>,
    create_draft: HistoryDraft,
    edit_draft: Option<HistoryDraft>,
) -> Result<FrontHistoryPageView, PageError> {
    let members = load_members(pool, owner).await?;
    let entries = FrontHistoryStore::new(pool.clone())
        .list(owner, HISTORY_PAGE_LIMIT, 0)
        .await
        .map_err(|error| PageError::Status(history_store_status(&error)))?;
    Ok(FrontHistoryPageView {
        entries: entries
            .into_iter()
            .map(|entry| history_entry_view(entry, &members.all))
            .collect(),
        members: members.active,
        error,
        create_draft,
        edit_draft,
    })
}

fn default_create_draft() -> HistoryDraft {
    let now = now_datetime_local();
    HistoryDraft {
        started_at_local: now.clone(),
        ended_at_local: now,
        ..HistoryDraft::default()
    }
}

// ---------------------------------------------------------------------------
// Front page: current front editor + end-front
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FrontForm {
    member_id: Vec<String>,
    member_order: Vec<String>,
    member_tier: Vec<String>,
    note: Option<String>,
    expected_front_id: Option<String>,
    expected_front_signature: Option<String>,
}

async fn front_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_front_view(&pool, &owner, None, None).await?;
    Ok(Html(render_front_page(&locale, &view)))
}

fn submitted_draft(
    form: &FrontForm,
    member_ids: Vec<String>,
    tiers: BTreeMap<String, String>,
) -> DraftParts {
    DraftParts {
        member_ids,
        member_tiers: tiers,
        note: form.note.clone().unwrap_or_default(),
        expected_front_id: clean_expected(&form.expected_front_id),
        expected_front_signature: clean_expected(&form.expected_front_signature),
    }
}

async fn save_front(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    body: Bytes,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let form = parse_front_form(&body);
    let back = format!("/{locale}/front");

    let member_ids = dedupe(&form.member_id);
    let tiers = resolve_tiers(&form.member_order, &form.member_tier, &member_ids);
    let note_trimmed = form.note.as_deref().map(trim_js).unwrap_or("");
    let note_too_long = utf16_len(note_trimmed) > FRONT_NOTE_MAX;

    let failure = if member_ids.is_empty() {
        Some((StatusCode::BAD_REQUEST, FrontErrorKind::NoMember))
    } else if tiers.is_none() || note_too_long {
        Some((StatusCode::BAD_REQUEST, FrontErrorKind::SaveError))
    } else {
        None
    };
    if let Some((status, kind)) = failure {
        let draft = submitted_draft(&form, member_ids, tiers.unwrap_or_default());
        let view = load_front_view(&pool, &owner, Some(draft), Some(kind)).await?;
        return Ok((status, Html(render_front_page(&locale, &view))).into_response());
    }

    let tiers = tiers.unwrap_or_default();
    let note = (!note_trimmed.is_empty()).then(|| note_trimmed.to_owned());
    // The form always posts the note field (possibly empty), like the TS
    // draft payload; an absent field omits the expectation entirely.
    let note_field = form.note.as_ref().map(|_| note);
    let fields = FrontFields {
        member_ids: member_ids.clone(),
        member_tiers: Some(tiers.clone()),
        note: note_field,
        // Always sent, explicit null when there was no current front,
        // mirroring `createFrontDraftMutationPayload`.
        expected_front_id: Some(clean_expected(&form.expected_front_id)),
        expected_front_signature: Some(clean_expected(&form.expected_front_signature)),
    };

    match FrontStore::new(pool.clone()).start(&owner, &fields).await {
        Ok(_) => redirect_to(back),
        Err(error) => match save_front_failure(&error) {
            Some((status, kind)) => {
                let draft = submitted_draft(&form, member_ids, tiers);
                let view = load_front_view(&pool, &owner, Some(draft), Some(kind)).await?;
                Ok((status, Html(render_front_page(&locale, &view))).into_response())
            }
            None => Err(PageError::Status(front_store_status(&error))),
        },
    }
}

#[derive(Deserialize, Default)]
struct EndForm {
    #[serde(default)]
    expected_front_signature: Option<String>,
}

async fn end_front(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<EndForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let back = format!("/{locale}/front");
    let signature = clean_expected(&form.expected_front_signature);
    match FrontStore::new(pool.clone())
        .end(&owner, signature.as_deref())
        .await
    {
        Ok(_) => redirect_to(back),
        Err(error) => match end_front_failure(&error) {
            Some((status, kind)) => {
                // Fresh draft from the reloaded current entry.
                let view = load_front_view(&pool, &owner, None, Some(kind)).await?;
                Ok((status, Html(render_front_page(&locale, &view))).into_response())
            }
            None => Err(PageError::Status(front_store_status(&error))),
        },
    }
}

// ---------------------------------------------------------------------------
// Front history: retroactive create + per-entry edit
// ---------------------------------------------------------------------------

#[derive(Default)]
struct HistoryForm {
    member_id: Vec<String>,
    member_order: Vec<String>,
    member_tier: Vec<String>,
    started_at: String,
    ended_at: String,
    note: Option<String>,
    original_started_at: Option<String>,
    original_ended_at: Option<String>,
}

/// Axum's `Form` extractor does not aggregate repeated keys into `Vec`
/// fields (it errors with "expected a sequence"), but browser forms submit
/// repeated keys for multi-selects. Parse the urlencoded body manually,
/// grouping repeated keys in order.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => out.push(byte),
                    Err(_) => out.push(b'%'),
                }
                i += 2;
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form_pairs(body: &Bytes) -> Vec<(String, String)> {
    String::from_utf8_lossy(body)
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

fn multi_value(pairs: &[(String, String)], key: &str) -> Vec<String> {
    pairs
        .iter()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .collect()
}

fn single_value(pairs: &[(String, String)], key: &str) -> Option<String> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn parse_front_form(body: &Bytes) -> FrontForm {
    let pairs = form_pairs(body);
    FrontForm {
        member_id: multi_value(&pairs, "member_id"),
        member_order: multi_value(&pairs, "member_order"),
        member_tier: multi_value(&pairs, "member_tier"),
        note: single_value(&pairs, "note"),
        expected_front_id: single_value(&pairs, "expected_front_id"),
        expected_front_signature: single_value(&pairs, "expected_front_signature"),
    }
}

fn parse_history_form(body: &Bytes) -> HistoryForm {
    let pairs = form_pairs(body);
    HistoryForm {
        member_id: multi_value(&pairs, "member_id"),
        member_order: multi_value(&pairs, "member_order"),
        member_tier: multi_value(&pairs, "member_tier"),
        started_at: single_value(&pairs, "started_at").unwrap_or_default(),
        ended_at: single_value(&pairs, "ended_at").unwrap_or_default(),
        note: single_value(&pairs, "note"),
        original_started_at: single_value(&pairs, "original_started_at"),
        original_ended_at: single_value(&pairs, "original_ended_at"),
    }
}

fn history_draft(form: &HistoryForm, entry_id: Option<String>) -> HistoryDraft {
    let member_ids = dedupe(&form.member_id);
    HistoryDraft {
        entry_id,
        member_tiers: resolve_tiers(&form.member_order, &form.member_tier, &member_ids)
            .unwrap_or_default(),
        member_ids,
        started_at_local: form.started_at.clone(),
        ended_at_local: form.ended_at.clone(),
        note: form.note.clone().unwrap_or_default(),
        original_started_at: form.original_started_at.clone().unwrap_or_default(),
        original_ended_at: form.original_ended_at.clone().unwrap_or_default(),
    }
}

/// Validate a create/update submission in the TS page order (members,
/// dates, end-after-start, note length, tiers). Member ownership is
/// checked by the store (`create`/`update` re-validate), as in the API.
fn validate_history_form(form: &HistoryForm) -> Result<HistoryFields, FrontHistoryErrorKind> {
    let member_ids = dedupe(&form.member_id);
    if member_ids.is_empty() {
        return Err(FrontHistoryErrorKind::NoMember);
    }
    let started_at = resolve_form_date(
        parse_datetime_local_value,
        &form.started_at,
        form.original_started_at.as_deref(),
    )
    .ok_or(FrontHistoryErrorKind::SaveError)?;
    let ended_at = resolve_form_date(
        parse_datetime_local_value,
        &form.ended_at,
        form.original_ended_at.as_deref(),
    )
    .ok_or(FrontHistoryErrorKind::SaveError)?;
    if ended_at < started_at {
        return Err(FrontHistoryErrorKind::EndBeforeStart);
    }
    let note_trimmed = form.note.as_deref().map(trim_js).unwrap_or("");
    if utf16_len(note_trimmed) > FRONT_NOTE_MAX {
        return Err(FrontHistoryErrorKind::SaveError);
    }
    let member_tiers = resolve_tiers(&form.member_order, &form.member_tier, &member_ids)
        .ok_or(FrontHistoryErrorKind::SaveError)?;
    Ok(HistoryFields {
        member_ids,
        member_tiers,
        started_at,
        ended_at,
        note: (!note_trimmed.is_empty()).then(|| note_trimmed.to_owned()),
    })
}

async fn history_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_history_view(&pool, &owner, None, default_create_draft(), None).await?;
    Ok(Html(render_front_history_page(&locale, &view)))
}

async fn create_history_entry(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    body: Bytes,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let form = parse_history_form(&body);
    let back = format!("/{locale}/front/history");

    let fields = match validate_history_form(&form) {
        Ok(fields) => fields,
        Err(kind) => {
            let view =
                load_history_view(&pool, &owner, Some(kind), history_draft(&form, None), None)
                    .await?;
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_front_history_page(&locale, &view)),
            )
                .into_response());
        }
    };

    match FrontHistoryStore::new(pool.clone())
        .create(&owner, &fields)
        .await
    {
        Ok(_) => redirect_to(back),
        Err(error) => match error {
            HistoryStoreError::InvalidMember => {
                let view = load_history_view(
                    &pool,
                    &owner,
                    Some(FrontHistoryErrorKind::SaveError),
                    history_draft(&form, None),
                    None,
                )
                .await?;
                Ok((
                    StatusCode::BAD_REQUEST,
                    Html(render_front_history_page(&locale, &view)),
                )
                    .into_response())
            }
            other => Err(PageError::Status(history_store_status(&other))),
        },
    }
}

async fn update_history_entry(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let form = parse_history_form(&body);
    let back = format!("/{locale}/front/history");
    let store = FrontHistoryStore::new(pool.clone());

    // TS resolves the existing entry (404) before parsing the body.
    let exists = store
        .exists(&owner, &id)
        .await
        .map_err(|error| PageError::Status(history_store_status(&error)))?;
    if !exists {
        let view = load_history_view(
            &pool,
            &owner,
            Some(FrontHistoryErrorKind::NotFound),
            default_create_draft(),
            Some(history_draft(&form, Some(id.clone()))),
        )
        .await?;
        return Ok((
            StatusCode::NOT_FOUND,
            Html(render_front_history_page(&locale, &view)),
        )
            .into_response());
    }

    let fields = match validate_history_form(&form) {
        Ok(fields) => fields,
        Err(kind) => {
            let view = load_history_view(
                &pool,
                &owner,
                Some(kind),
                default_create_draft(),
                Some(history_draft(&form, Some(id.clone()))),
            )
            .await?;
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_front_history_page(&locale, &view)),
            )
                .into_response());
        }
    };

    match store.update(&owner, &id, &fields).await {
        Ok(_) => redirect_to(back),
        Err(error) => match error {
            HistoryStoreError::InvalidMember => {
                let view = load_history_view(
                    &pool,
                    &owner,
                    Some(FrontHistoryErrorKind::SaveError),
                    default_create_draft(),
                    Some(history_draft(&form, Some(id.clone()))),
                )
                .await?;
                Ok((
                    StatusCode::BAD_REQUEST,
                    Html(render_front_history_page(&locale, &view)),
                )
                    .into_response())
            }
            HistoryStoreError::NotFound => {
                let view = load_history_view(
                    &pool,
                    &owner,
                    Some(FrontHistoryErrorKind::NotFound),
                    default_create_draft(),
                    Some(history_draft(&form, Some(id.clone()))),
                )
                .await?;
                Ok((
                    StatusCode::NOT_FOUND,
                    Html(render_front_history_page(&locale, &view)),
                )
                    .into_response())
            }
            other => Err(PageError::Status(history_store_status(&other))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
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
    fn cas_conflicts_map_to_ts_copy_kinds() {
        assert_eq!(
            save_front_failure(&FrontStoreError::Conflict),
            Some((StatusCode::CONFLICT, FrontErrorKind::DraftConflict))
        );
        assert_eq!(
            end_front_failure(&FrontStoreError::EndConflict),
            Some((StatusCode::CONFLICT, FrontErrorKind::EditConflict))
        );
        assert_eq!(
            save_front_failure(&FrontStoreError::InvalidMember),
            Some((StatusCode::BAD_REQUEST, FrontErrorKind::SaveError))
        );
        assert_eq!(save_front_failure(&FrontStoreError::NotFound), None);
    }

    #[test]
    fn resolve_tiers_zips_parallel_fields_for_selected_only() {
        let order = vec!["m1".to_owned(), "m2".to_owned(), "m3".to_owned()];
        let values = vec!["primary".to_owned(), "cofront".to_owned(), "".to_owned()];
        let selected = vec!["m1".to_owned(), "m3".to_owned()];
        let tiers = resolve_tiers(&order, &values, &selected).expect("valid tiers");
        assert_eq!(
            tiers,
            BTreeMap::from([("m1".to_owned(), "primary".to_owned())])
        );

        let bogus = vec!["bogus".to_owned(), "".to_owned(), "".to_owned()];
        assert_eq!(resolve_tiers(&order, &bogus, &selected), None);
        // An invalid value on an unselected member is ignored.
        let unselected_bogus = vec!["".to_owned(), "bogus".to_owned(), "".to_owned()];
        assert_eq!(
            resolve_tiers(&order, &unselected_bogus, &selected),
            Some(BTreeMap::new())
        );
    }

    #[test]
    fn resolve_form_date_preserves_seconds_when_unchanged() {
        let original = "2026-01-02T03:04:05.000Z";
        let kept = resolve_form_date(
            parse_datetime_local_value,
            "2026-01-02T03:04",
            Some(original),
        )
        .expect("unchanged value parses");
        assert_eq!(kept.to_string(), "2026-01-02 03:04:05");

        let changed = resolve_form_date(
            parse_datetime_local_value,
            "2026-01-02T03:05",
            Some(original),
        )
        .expect("changed value parses");
        assert_eq!(changed.to_string(), "2026-01-02 03:05:00");

        assert_eq!(
            resolve_form_date(parse_datetime_local_value, "", Some(original)),
            None
        );
    }

    #[test]
    fn datetime_local_from_epoch_matches_known_instant() {
        // 2026-01-02T00:00:00Z is epoch 1767312000.
        assert_eq!(datetime_local_from_epoch(1_767_312_000), "2026-01-02T00:00");
        assert_eq!(
            datetime_local_from_epoch(1_767_312_000 + 3_900),
            "2026-01-02T01:05"
        );
    }

    #[test]
    fn duration_labels_match_ts_format() {
        assert_eq!(
            duration_label("2026-01-02T03:04:00.000Z", "2026-01-02T03:49:00.000Z"),
            Some("45m".to_owned())
        );
        assert_eq!(
            duration_label("2026-01-02T03:04:00.000Z", "2026-01-02T05:04:00.000Z"),
            Some("2h".to_owned())
        );
        assert_eq!(
            duration_label("2026-01-02T03:04:00.000Z", "2026-01-02T05:06:00.000Z"),
            Some("2h 2m".to_owned())
        );
        assert_eq!(duration_label("junk", "2026-01-02T05:06:00.000Z"), None);
    }

    #[test]
    fn browser_repeated_keys_parse_into_vectors() {
        // Exactly what a browser submits for the front editor form.
        let body = Bytes::from_static(
            b"member_id=m1&member_id=m2&member_order=m1&member_order=m2&\
              member_tier=primary&member_tier=cofront&note=hello+world&\
              expected_front_id=&expected_front_signature=v1-x",
        );
        let form = parse_front_form(&body);
        assert_eq!(form.member_id, vec!["m1", "m2"]);
        assert_eq!(form.member_order, vec!["m1", "m2"]);
        assert_eq!(form.member_tier, vec!["primary", "cofront"]);
        assert_eq!(form.note.as_deref(), Some("hello world"));
        assert_eq!(form.expected_front_signature.as_deref(), Some("v1-x"));

        let history = parse_history_form(&body);
        assert_eq!(history.member_id, vec!["m1", "m2"]);
        assert_eq!(history.member_tier, vec!["primary", "cofront"]);
    }

    #[tokio::test]
    async fn unauthenticated_pages_redirect_to_login_before_any_query() {
        // Lazy pool: identity() rejects the missing cookie before any query.
        let pool = lazy_pool();

        let response = front_page(State(pool.clone()), HeaderMap::new(), Path("en".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response = history_page(State(pool.clone()), HeaderMap::new(), Path("pt-BR".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/pt-BR/login");

        let response = save_front(
            State(pool.clone()),
            same_origin_headers(),
            Path("en".into()),
            Bytes::new(),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response = end_front(
            State(pool.clone()),
            same_origin_headers(),
            Path("es".into()),
            Form(EndForm::default()),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/es/login");

        let response = create_history_entry(
            State(pool.clone()),
            same_origin_headers(),
            Path("en".into()),
            Bytes::new(),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/en/login");

        let response = update_history_entry(
            State(pool),
            same_origin_headers(),
            Path(("pt-BR".into(), "hist1".into())),
            Bytes::new(),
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
        let response = front_page(State(pool.clone()), HeaderMap::new(), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = history_page(State(pool), HeaderMap::new(), Path("fr".into()))
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
