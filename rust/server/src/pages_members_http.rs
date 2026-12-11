//! SSR members pages under `/{locale}/members`, `/{locale}/members/new`,
//! `/{locale}/members/{id}` and `/{locale}/members/{id}/edit`, mirroring
//! the TS pages of the same names. Rendering lives in
//! `solara_ui::pages_members`; this module owns the session gate, the
//! same-origin POST check (both copied from `preview.rs`), form parsing
//! and the store calls.
//!
//! Wiring (orchestrator): declare `mod pages_members_http;` and merge
//! [`routes()`] like the sibling modules.
//!
//! Deliberate deviations, all forced by the absence of JavaScript or by
//! what already exists in the store:
//! - TS member search is live client-side; here it is a GET form filtered
//!   server-side with the domain search normalization (accent-insensitive)
//!   over name, pronouns, role and tags, exactly like the TS `useMemo`.
//! - The TS archive control does not exist in this worktree, so archive /
//!   unarchive are plain owner-scoped `is_archived` updates (the column and
//!   the archived-excluded list filters already exist in the store/API).
//!   Archiving keeps front history untouched; the detail page warns that
//!   restoring may re-apply the sharing settings from before archiving.
//! - The front toggle per active member reuses `FrontStore` with the same
//!   expected-id/signature context the TS list page sends; a conflict
//!   re-renders the list with the TS conflict copy (409), not a toast.
//! - Tag chips and the avatar upload become a comma-separated text field
//!   and an avatar URL text field (validated with the same rules as the
//!   JSON API). The editor has no notes input, like `MemberEditor`, so the
//!   update always passes `notes_present` from the submitted keys and the
//!   stored notes survive an edit that does not send them.
//! - The delete confirm dialog becomes visible copy above a submit-is-the-
//!   confirmation form.

use crate::account_profile::is_valid_avatar_url;
use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use solara_domain::{search, trim_js};
use solara_store::{
    custom_fields::{CustomField, list as list_custom_fields},
    front::{FrontStore, StoreError as FrontStoreError},
    members::{
        NewMember, create as store_create, delete as store_delete, get as store_get,
        read_custom_values, save_custom_values, update as store_update,
    },
};
use solara_ui::pages_members::{
    CustomFieldOptionView, CustomFieldView, MemberDetailView, MemberEditorView, MemberHistoryView,
    MemberRowView, MembersView, render_member_detail_page, render_member_editor_page,
    render_members_page,
};
use sqlx::PgPool;
use std::collections::{BTreeMap, HashMap};

const DEFAULT_COLOR: &str = "#8B5CF6";
const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/members", get(members_page))
        .route(
            "/{locale}/members/new",
            get(new_member_page).post(create_member),
        )
        .route("/{locale}/members/{id}", get(member_detail_page))
        .route(
            "/{locale}/members/{id}/edit",
            get(edit_member_page).post(update_member),
        )
        .route("/{locale}/members/{id}/front-toggle", post(toggle_front))
        .route("/{locale}/members/{id}/archive", post(archive_member))
        .route("/{locale}/members/{id}/unarchive", post(unarchive_member))
        .route("/{locale}/members/{id}/delete", post(delete_member))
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

fn front_status(error: &FrontStoreError) -> StatusCode {
    match error {
        FrontStoreError::NotFound => StatusCode::NOT_FOUND,
        FrontStoreError::InvalidMember => StatusCode::BAD_REQUEST,
        FrontStoreError::Conflict | FrontStoreError::EndConflict => StatusCode::CONFLICT,
        FrontStoreError::InvalidStoredData => StatusCode::INTERNAL_SERVER_ERROR,
        FrontStoreError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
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

fn redirect_to(path: String) -> Result<Response, PageError> {
    Ok(Redirect::to(&path).into_response())
}

fn encode_query_value(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn list_path(locale: &str, query: &str, archived_tab: bool) -> String {
    let mut path = format!("/{locale}/members");
    let mut params: Vec<String> = Vec::new();
    if !query.is_empty() {
        params.push(format!("q={}", encode_query_value(query)));
    }
    if archived_tab {
        params.push("archived=1".to_owned());
    }
    if !params.is_empty() {
        path.push('?');
        path.push_str(&params.join("&"));
    }
    path
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                let hex = value.get(i + 1..i + 3)?;
                let byte = u8::from_str_radix(hex, 16).ok()?;
                out.push(byte);
                i += 3;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Members-list path (with the visitor's search/archived filter) derived
/// from a validated same-origin `Referer`, for the detail page back link.
/// Mirrors the TS `BackLink` behaviour (history back preserves the list
/// filter): only an exact `/{locale}/members` referer on this host counts,
/// and only the `q`/`search`/`archived` params are carried over (re-encoded
/// via [`list_path`]). Anything else returns `None` and the plain list path
/// is used.
fn member_list_back(locale: &str, headers: &HeaderMap) -> Option<String> {
    let referer = headers.get(header::REFERER)?.to_str().ok()?;
    if let Some(path) = referer.strip_prefix('/') {
        if path.starts_with('/') {
            return None;
        }
        return member_list_back_from_path(locale, referer);
    }
    let (_scheme, rest) = referer.split_once("://")?;
    let (authority, path) = rest.split_once('/')?;
    let host = headers.get(header::HOST)?.to_str().ok()?;
    if authority != host {
        return None;
    }
    member_list_back_from_path(locale, &format!("/{path}"))
}

fn member_list_back_from_path(locale: &str, target: &str) -> Option<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != format!("/{locale}/members") {
        return None;
    }
    let mut first_q: Option<String> = None;
    let mut first_search: Option<String> = None;
    let mut archived = false;
    let mut seen_archived = false;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, raw) = pair.split_once('=').unwrap_or((pair, ""));
        let value = percent_decode(raw)?;
        match key {
            "q" if first_q.is_none() => first_q = Some(value),
            "search" if first_search.is_none() => first_search = Some(value),
            "archived" if !seen_archived => {
                seen_archived = true;
                archived = matches!(value.as_str(), "1" | "true");
            }
            _ => {}
        }
    }
    let query = first_q.or(first_search).unwrap_or_default();
    if query.chars().count() > 200 {
        return None;
    }
    Some(list_path(locale, &query, archived))
}

fn name_required_msg(locale: &str) -> &'static str {
    match locale {
        "pt-BR" => "Nome é obrigatório",
        "es" => "El nombre es obligatorio",
        _ => "Name is required",
    }
}

fn front_conflict_msg(locale: &str) -> &'static str {
    match locale {
        "pt-BR" => {
            "O front mudou em outro dispositivo. A versão mais recente foi carregada; confira e tente de novo."
        }
        "es" => {
            "El front cambió en otro dispositivo. Se cargó la versión más reciente; revísala e intenta otra vez."
        }
        _ => {
            "Front changed on another device. The latest version was loaded; review it and try again."
        }
    }
}

// ---------------------------------------------------------------------------
// List (search + archived tab + front toggle)
// ---------------------------------------------------------------------------

type MemberListRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    i32,
);

/// Accent-insensitive match over the same fields as the TS list filter
/// (`normalizeSearchText` over name/pronouns/role/tags). `needle` must
/// already be normalized with [`search::normalize`].
fn matches_search(
    name: &str,
    pronouns: Option<&str>,
    role: Option<&str>,
    tags: &[String],
    needle: &str,
) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut values: Vec<&str> = vec![name, pronouns.unwrap_or(""), role.unwrap_or("")];
    values.extend(tags.iter().map(String::as_str));
    values
        .iter()
        .any(|value| search::normalize(value).contains(needle))
}

async fn load_members_view(
    pool: &PgPool,
    owner: &str,
    query: &str,
    archived_tab: bool,
    error: Option<String>,
) -> Result<MembersView, PageError> {
    let rows: Vec<MemberListRow> = sqlx::query_as(
        "SELECT id, name, pronouns, role, tags, color, avatar_url, is_archived
         FROM members WHERE system_id = $1 AND is_archived = $2 ORDER BY name, id",
    )
    .bind(owner)
    .bind(if archived_tab { 1 } else { 0 })
    .fetch_all(pool)
    .await?;
    let current = FrontStore::new(pool.clone())
        .current(owner)
        .await
        .map_err(|error| PageError::Status(front_status(&error)))?;
    let fronting: std::collections::HashSet<&str> = current
        .as_ref()
        .map(|entry| entry.member_ids.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let needle = search::normalize(query);
    let members = rows
        .into_iter()
        .filter_map(
            |(id, name, pronouns, role, tags_raw, color, avatar_url, is_archived)| {
                let tags = solara_domain::members::stored_tags(tags_raw.as_deref());
                if !matches_search(&name, pronouns.as_deref(), role.as_deref(), &tags, &needle) {
                    return None;
                }
                Some(MemberRowView {
                    is_fronting: fronting.contains(id.as_str()),
                    id,
                    name,
                    pronouns,
                    role,
                    tags,
                    color,
                    avatar_url,
                    is_archived: is_archived != 0,
                })
            },
        )
        .collect();
    Ok(MembersView {
        members,
        query: query.to_owned(),
        archived_tab,
        error,
    })
}

#[derive(Deserialize)]
struct MembersQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    archived: Option<String>,
}

impl MembersQuery {
    fn text(&self) -> String {
        self.q
            .clone()
            .or_else(|| self.search.clone())
            .unwrap_or_default()
    }
    fn archived_tab(&self) -> bool {
        matches!(self.archived.as_deref(), Some("1") | Some("true"))
    }
}

async fn members_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Query(query): Query<MembersQuery>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let view = load_members_view(&pool, &owner, &query.text(), query.archived_tab(), None).await?;
    Ok(Html(render_members_page(&locale, &view)))
}

#[derive(Deserialize)]
struct FrontToggleForm {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    archived: Option<String>,
}

#[derive(Deserialize)]
struct EmptyForm {}

async fn toggle_front(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<FrontToggleForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let query = form.q.clone().unwrap_or_default();
    let archived_tab = matches!(form.archived.as_deref(), Some("1") | Some("true"));
    let back = list_path(&locale, &query, archived_tab);

    let Some(member) = store_get(&pool, &owner, &id).await? else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    // The toggle exists only for active members (TS pickers/list default).
    if member.is_archived != 0 {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let store = FrontStore::new(pool.clone());
    let current = store
        .current(&owner)
        .await
        .map_err(|error| PageError::Status(front_status(&error)))?;
    let was_fronting = current
        .as_ref()
        .is_some_and(|entry| entry.member_ids.contains(&id));
    let mut next_ids: Vec<String> = current
        .as_ref()
        .map(|entry| entry.member_ids.clone())
        .unwrap_or_default();
    if was_fronting {
        next_ids.retain(|existing| existing != &id);
    } else {
        next_ids.push(id.clone());
    }

    let conflict_view =
        |pool: PgPool, owner: String, locale: String, query: String, archived_tab: bool| {
            let message = front_conflict_msg(&locale).to_owned();
            async move {
                let view =
                    load_members_view(&pool, &owner, &query, archived_tab, Some(message)).await;
                view.map(|v| {
                    (StatusCode::CONFLICT, Html(render_members_page(&locale, &v))).into_response()
                })
            }
        };

    let result = if next_ids.is_empty() {
        let signature = current.as_ref().map(|entry| entry.signature());
        store.end(&owner, signature.as_deref()).await.map(|_| ())
    } else {
        let tiers: BTreeMap<String, String> = current
            .as_ref()
            .map(|entry| {
                entry
                    .member_tiers
                    .iter()
                    .filter(|(member_id, _)| next_ids.contains(member_id))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let fields = solara_domain::front::FrontFields {
            member_ids: next_ids,
            member_tiers: Some(tiers),
            note: Some(current.as_ref().and_then(|entry| entry.note.clone())),
            expected_front_id: Some(current.as_ref().map(|entry| entry.id.clone())),
            expected_front_signature: Some(current.as_ref().map(|entry| entry.signature())),
        };
        store.start(&owner, &fields).await.map(|_| ())
    };
    match result {
        Ok(()) => redirect_to(back),
        Err(error @ (FrontStoreError::Conflict | FrontStoreError::EndConflict)) => {
            let _ = error;
            conflict_view(pool, owner, locale, query, archived_tab).await
        }
        Err(error) => Err(PageError::Status(front_status(&error))),
    }
}

// ---------------------------------------------------------------------------
// Custom fields + editor form parsing
// ---------------------------------------------------------------------------

fn custom_field_views(fields: &[CustomField]) -> Vec<CustomFieldView> {
    fields
        .iter()
        .map(|field| CustomFieldView {
            id: field.id.clone(),
            name: field.name.clone(),
            description: field.description.clone(),
            field_type: field.field_type.clone(),
            options: field
                .options
                .iter()
                .map(|option| CustomFieldOptionView {
                    label: option.label.clone(),
                    value: option.value.clone(),
                })
                .collect(),
        })
        .collect()
}

fn trimmed_opt(form: &HashMap<String, String>, key: &str) -> Option<String> {
    let raw = form.get(key)?;
    let trimmed = trim_js(raw);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

struct ParsedMember {
    new_member: NewMember,
    custom_values: Map<String, Value>,
    notes_present: bool,
}

/// Shared create/update parsing, in the JSON API's validation order:
/// trimmed required name, tag caps and field caps, then avatar validity.
/// Custom values are read per defined field from `custom_<id>` keys; an
/// absent checkbox key means "false" (an unchecked box submits nothing),
/// mirroring the TS editor state which always sends true/false.
fn parse_member_form(
    form: &HashMap<String, String>,
    definitions: &[CustomField],
    locale: &str,
) -> Result<ParsedMember, String> {
    let name_raw = form.get("name").cloned().unwrap_or_default();
    let name = trim_js(&name_raw).to_owned();
    if name.is_empty() {
        return Err(name_required_msg(locale).to_owned());
    }
    let tags_text = form.get("tags").cloned().unwrap_or_default();
    let tags: Vec<String> = tags_text
        .split([',', '\n'])
        .map(trim_js)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect();

    let object = json!({
        "name": name_raw,
        "pronouns": form.get("pronouns").cloned(),
        "role": form.get("role").cloned(),
        "color": form.get("color").cloned(),
        "description": form.get("description").cloned(),
        "notes": form.get("notes").cloned(),
    });
    let record = object.as_object().cloned().unwrap_or_default();
    let cap_error = solara_domain::members::first_cap_violation(&[
        ("Name", record.get("name"), 100),
        ("Pronouns", record.get("pronouns"), 100),
        ("Role", record.get("role"), 100),
        ("Color", record.get("color"), 32),
        ("Description", record.get("description"), 5_000),
        ("Notes", record.get("notes"), 10_000),
    ])
    .or_else(|| solara_domain::members::tags_cap_violation(&tags));
    if let Some(error) = cap_error {
        return Err(error);
    }

    let avatar_url = trimmed_opt(form, "avatarUrl");
    if let Some(avatar) = &avatar_url
        && !is_valid_avatar_url(avatar)
    {
        return Err(
            "Avatar must be an https:// URL or an image data URL within the size limit".to_owned(),
        );
    }

    let mut custom_values = Map::new();
    for field in definitions {
        let key = format!("custom_{}", field.id);
        match form.get(&key) {
            Some(value) => {
                custom_values.insert(field.id.clone(), Value::String(value.clone()));
            }
            None if field.field_type == "checkbox" => {
                custom_values.insert(field.id.clone(), Value::String("false".to_owned()));
            }
            None => {}
        }
    }

    let notes_present = form.contains_key("notes");
    Ok(ParsedMember {
        new_member: NewMember {
            name,
            pronouns: trimmed_opt(form, "pronouns"),
            avatar_url,
            description: trimmed_opt(form, "description"),
            color: trimmed_opt(form, "color"),
            role: trimmed_opt(form, "role"),
            tags_json: (!tags.is_empty()).then(|| serde_json::to_string(&tags).unwrap_or_default()),
            notes: form.get("notes").cloned(),
        },
        custom_values,
        notes_present,
    })
}

fn editor_view_from_form(
    member_id: Option<String>,
    form: &HashMap<String, String>,
    definitions: &[CustomField],
    error: Option<String>,
) -> MemberEditorView {
    let custom_values = definitions
        .iter()
        .filter_map(|field| {
            let key = format!("custom_{}", field.id);
            match form.get(&key) {
                Some(value) => Some((field.id.clone(), value.clone())),
                None if field.field_type == "checkbox" => {
                    Some((field.id.clone(), "false".to_owned()))
                }
                None => None,
            }
        })
        .collect();
    MemberEditorView {
        member_id,
        name: form.get("name").cloned().unwrap_or_default(),
        pronouns: form.get("pronouns").cloned().unwrap_or_default(),
        description: form.get("description").cloned().unwrap_or_default(),
        role: form.get("role").cloned().unwrap_or_default(),
        color: trimmed_opt(form, "color").unwrap_or_else(|| DEFAULT_COLOR.to_owned()),
        avatar_url: form.get("avatarUrl").cloned().unwrap_or_default(),
        tags_text: form.get("tags").cloned().unwrap_or_default(),
        custom_fields: custom_field_views(definitions),
        custom_values,
        error,
    }
}

fn editor_view_from_member(
    member: &solara_store::members::FullMember,
    definitions: &[CustomField],
    custom_values: Vec<(String, String)>,
) -> MemberEditorView {
    MemberEditorView {
        member_id: Some(member.id.clone()),
        name: member.name.clone(),
        pronouns: member.pronouns.clone().unwrap_or_default(),
        description: member.description.clone().unwrap_or_default(),
        role: member.role.clone().unwrap_or_default(),
        color: member
            .color
            .clone()
            .filter(|v| !trim_js(v).is_empty())
            .unwrap_or_else(|| DEFAULT_COLOR.to_owned()),
        avatar_url: member.avatar_url.clone().unwrap_or_default(),
        tags_text: solara_domain::members::stored_tags(member.tags.as_deref()).join(", "),
        custom_fields: custom_field_views(definitions),
        custom_values,
        error: None,
    }
}

// ---------------------------------------------------------------------------
// New / create
// ---------------------------------------------------------------------------

async fn new_member_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let definitions = list_custom_fields(&pool, &owner).await?;
    Ok(Html(render_member_editor_page(
        &locale,
        &MemberEditorView {
            custom_fields: custom_field_views(&definitions),
            ..MemberEditorView::default()
        },
    )))
}

async fn create_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let definitions = list_custom_fields(&pool, &owner).await?;
    let parsed = match parse_member_form(&form, &definitions, &locale) {
        Ok(parsed) => parsed,
        Err(message) => {
            let view = editor_view_from_form(None, &form, &definitions, Some(message));
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_member_editor_page(&locale, &view)),
            )
                .into_response());
        }
    };
    let member = store_create(&pool, &owner, &parsed.new_member).await?;
    save_custom_values(&pool, &owner, &member.id, Some(&parsed.custom_values)).await?;
    redirect_to(format!("/{locale}/members"))
}

// ---------------------------------------------------------------------------
// Detail
// ---------------------------------------------------------------------------

fn iso_label(iso: &str) -> String {
    iso.get(..16)
        .map(|head| head.replace('T', " "))
        .unwrap_or_else(|| iso.to_owned())
}

/// TS `formatDuration` over epoch seconds.
fn format_duration(start: i64, end: i64) -> String {
    let total_min = ((end - start) * 1000 / 60_000).max(0);
    if total_min < 1 {
        "< 1m".to_owned()
    } else if total_min / 60 > 0 && total_min % 60 > 0 {
        format!("{}h {}m", total_min / 60, total_min % 60)
    } else if total_min / 60 > 0 {
        format!("{}h", total_min / 60)
    } else {
        format!("{total_min}m")
    }
}

type HistoryRow = (String, String, Option<String>, i64, Option<i64>);

async fn load_history(
    pool: &PgPool,
    owner: &str,
    member_id: &str,
) -> Result<Vec<MemberHistoryView>, PageError> {
    let rows: Vec<HistoryRow> = sqlx::query_as(&format!(
        "SELECT member_ids,
                to_char(started_at AT TIME ZONE 'UTC', {ISO_UTC}),
                to_char(ended_at AT TIME ZONE 'UTC', {ISO_UTC}),
                floor(extract(epoch FROM started_at AT TIME ZONE 'UTC'))::bigint,
                CASE WHEN ended_at IS NULL THEN NULL
                     ELSE floor(extract(epoch FROM ended_at AT TIME ZONE 'UTC'))::bigint END
         FROM front_entries WHERE system_id = $1 ORDER BY started_at DESC, id ASC LIMIT 50"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    let mut history = Vec::new();
    for (raw_ids, started, ended, started_at, ended_at) in rows {
        let Ok(parsed) = serde_json::from_str::<Value>(&raw_ids) else {
            continue;
        };
        let Some(ids) = parsed.as_array() else {
            continue;
        };
        if !ids.iter().any(|v| v.as_str() == Some(member_id)) {
            continue;
        }
        history.push(MemberHistoryView {
            started_label: iso_label(&started),
            ended_label: ended.as_deref().map(iso_label),
            duration_label: ended_at.map(|end| format_duration(started_at, end)),
        });
        if history.len() >= 20 {
            break;
        }
    }
    Ok(history)
}

async fn load_detail_view(
    pool: &PgPool,
    owner: &str,
    id: &str,
    back_href: Option<String>,
) -> Result<MemberDetailView, PageError> {
    let Some(member) = store_get(pool, owner, id).await? else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    let definitions = list_custom_fields(pool, owner).await?;
    let custom_values = read_custom_values(pool, owner, id).await?;
    let current = FrontStore::new(pool.clone())
        .current(owner)
        .await
        .map_err(|error| PageError::Status(front_status(&error)))?;
    let history = load_history(pool, owner, id).await?;
    Ok(MemberDetailView {
        is_fronting: current
            .as_ref()
            .is_some_and(|entry| entry.member_ids.contains(&id.to_owned())),
        id: member.id.clone(),
        name: member.name.clone(),
        pronouns: member.pronouns.clone(),
        avatar_url: member.avatar_url.clone(),
        description: member.description.clone(),
        color: member.color.clone(),
        role: member.role.clone(),
        tags: solara_domain::members::stored_tags(member.tags.as_deref()),
        notes: member.notes.clone(),
        is_archived: member.is_archived != 0,
        back_href,
        custom_fields: custom_field_views(&definitions),
        custom_values,
        history,
        error: None,
    })
}

async fn member_detail_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let back_href = member_list_back(&locale, &headers);
    let view = load_detail_view(&pool, &owner, &id, back_href).await?;
    Ok(Html(render_member_detail_page(&locale, &view)))
}

// ---------------------------------------------------------------------------
// Edit / update / delete / archive
// ---------------------------------------------------------------------------

async fn edit_member_page(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let Some(member) = store_get(&pool, &owner, &id).await? else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    let definitions = list_custom_fields(&pool, &owner).await?;
    let custom_values = read_custom_values(&pool, &owner, &id).await?;
    let view = editor_view_from_member(&member, &definitions, custom_values);
    Ok(Html(render_member_editor_page(&locale, &view)))
}

async fn update_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    let definitions = list_custom_fields(&pool, &owner).await?;
    let parsed = match parse_member_form(&form, &definitions, &locale) {
        Ok(parsed) => parsed,
        Err(message) => {
            let view = editor_view_from_form(Some(id.clone()), &form, &definitions, Some(message));
            return Ok((
                StatusCode::BAD_REQUEST,
                Html(render_member_editor_page(&locale, &view)),
            )
                .into_response());
        }
    };
    // Absent `notes` key preserves the stored value (the SSR editor renders
    // no notes input, like TS `MemberEditor`); a present key overwrites it.
    let Some(_member) =
        store_update(&pool, &owner, &id, &parsed.new_member, parsed.notes_present).await?
    else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    save_custom_values(&pool, &owner, &id, Some(&parsed.custom_values)).await?;
    redirect_to(format!("/{locale}/members/{id}"))
}

async fn delete_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    if !store_delete(&pool, &owner, &id).await? {
        return Err(StatusCode::NOT_FOUND.into());
    }
    redirect_to(format!("/{locale}/members"))
}

async fn set_archived(
    pool: &PgPool,
    owner: &str,
    id: &str,
    archived: bool,
) -> Result<(), PageError> {
    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE members
         SET is_archived = $3, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1 AND system_id = $2
         RETURNING id",
    )
    .bind(id)
    .bind(owner)
    .bind(if archived { 1 } else { 0 })
    .fetch_optional(pool)
    .await?;
    if updated.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    Ok(())
}

async fn archive_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    set_archived(&pool, &owner, &id, true).await?;
    redirect_to(format!("/{locale}/members/{id}"))
}

async fn unarchive_member(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
    Form(_form): Form<EmptyForm>,
) -> Result<Response, PageError> {
    check_origin(&headers)?;
    let owner = owner(&pool, &headers, &locale).await?;
    set_archived(&pool, &owner, &id, false).await?;
    redirect_to(format!("/{locale}/members/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lazy_pool() -> PgPool {
        // Never queried: every gate test below exits before the first DB call.
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap()
    }

    fn origin_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            axum::http::HeaderValue::from_static("localhost:39180"),
        );
        headers.insert(
            header::ORIGIN,
            axum::http::HeaderValue::from_static("http://localhost:39180"),
        );
        headers
    }

    fn page_outcome(result: Result<Html<String>, PageError>) -> &'static str {
        match result {
            Ok(_) => "ok",
            Err(PageError::Login(_)) => "login",
            Err(PageError::Status(StatusCode::NOT_FOUND)) => "not_found",
            Err(PageError::Status(_)) => "status",
        }
    }

    #[test]
    fn routes_construct_without_a_database() {
        let _router = routes();
    }

    fn back_headers(referer: Option<&str>) -> HeaderMap {
        let mut headers = origin_headers();
        if let Some(referer) = referer {
            headers.insert(
                header::REFERER,
                axum::http::HeaderValue::from_str(referer).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn member_list_back_preserves_filter_only_for_same_host_list_referers() {
        // Absolute same-host referer with a search filter.
        assert_eq!(
            member_list_back(
                "pt-BR",
                &back_headers(Some("http://localhost:39180/pt-BR/members?q=jose"))
            ),
            Some("/pt-BR/members?q=jose".to_owned())
        );
        // Archived tab (plus search alias) survives; unknown params drop.
        assert_eq!(
            member_list_back(
                "pt-BR",
                &back_headers(Some(
                    "http://localhost:39180/pt-BR/members?search=ana&archived=1&debug=1"
                ))
            ),
            Some("/pt-BR/members?q=ana&archived=1".to_owned())
        );
        // Path-only referer and percent/plus decoding round-trip.
        assert_eq!(
            member_list_back("es", &back_headers(Some("/es/members?q=jos%C3%A9+luis"))),
            Some("/es/members?q=jos%C3%A9%20luis".to_owned())
        );
        // Foreign host, other paths/locales, protocol-relative and missing
        // referers fall back to the plain list.
        for referer in [
            "http://evil.example/pt-BR/members?q=jose",
            "http://localhost:39180/pt-BR/notes?q=jose",
            "http://localhost:39180/en/members?q=jose",
            "//localhost:39180/pt-BR/members?q=jose",
            "javascript:alert(1)",
        ] {
            assert_eq!(
                member_list_back("pt-BR", &back_headers(Some(referer))),
                None,
                "referer {referer} must not become a back target"
            );
        }
        assert_eq!(member_list_back("pt-BR", &back_headers(None)), None);
    }

    #[tokio::test]
    async fn invalid_locale_is_404_before_identity() {
        let pool = lazy_pool();
        assert_eq!(
            page_outcome(
                members_page(
                    State(pool.clone()),
                    HeaderMap::new(),
                    Path("fr".to_owned()),
                    Query(MembersQuery {
                        q: None,
                        search: None,
                        archived: None,
                    }),
                )
                .await
            ),
            "not_found"
        );
        assert_eq!(
            page_outcome(
                member_detail_page(
                    State(pool.clone()),
                    HeaderMap::new(),
                    Path(("fr".to_owned(), "m1".to_owned())),
                )
                .await
            ),
            "not_found"
        );
        assert_eq!(
            page_outcome(
                new_member_page(State(pool), HeaderMap::new(), Path("fr".to_owned())).await
            ),
            "not_found"
        );
    }

    #[tokio::test]
    async fn unauthenticated_pages_redirect_to_login_with_lazy_pool() {
        let pool = lazy_pool();
        for locale in ["pt-BR", "en", "es"] {
            let outcome = page_outcome(
                members_page(
                    State(pool.clone()),
                    HeaderMap::new(),
                    Path(locale.to_owned()),
                    Query(MembersQuery {
                        q: None,
                        search: None,
                        archived: Some("1".to_owned()),
                    }),
                )
                .await,
            );
            assert_eq!(outcome, "login", "locale {locale}");

            match member_detail_page(
                State(pool.clone()),
                HeaderMap::new(),
                Path((locale.to_owned(), "m1".to_owned())),
            )
            .await
            {
                Err(PageError::Login(back)) => assert_eq!(back, locale),
                _ => panic!("expected login redirect for {locale}"),
            }
            match new_member_page(
                State(pool.clone()),
                HeaderMap::new(),
                Path(locale.to_owned()),
            )
            .await
            {
                Err(PageError::Login(back)) => assert_eq!(back, locale),
                _ => panic!("expected login redirect for {locale}"),
            }
            match edit_member_page(
                State(pool.clone()),
                HeaderMap::new(),
                Path((locale.to_owned(), "m1".to_owned())),
            )
            .await
            {
                Err(PageError::Login(back)) => assert_eq!(back, locale),
                _ => panic!("expected login redirect for {locale}"),
            }
        }
    }

    #[tokio::test]
    async fn unauthenticated_post_redirects_after_origin_check() {
        let pool = lazy_pool();
        // Cross-origin POSTs are rejected before identity/DB.
        let denied = archive_member(
            State(pool.clone()),
            HeaderMap::new(),
            Path(("pt-BR".to_owned(), "m1".to_owned())),
            Form(EmptyForm {}),
        )
        .await;
        assert!(matches!(
            denied,
            Err(PageError::Status(StatusCode::FORBIDDEN))
        ));

        // Same-origin but no session cookie: login redirect, no DB query.
        match archive_member(
            State(pool.clone()),
            origin_headers(),
            Path(("pt-BR".to_owned(), "m1".to_owned())),
            Form(EmptyForm {}),
        )
        .await
        {
            Err(PageError::Login(back)) => assert_eq!(back, "pt-BR"),
            _ => panic!("expected login redirect"),
        }
        match toggle_front(
            State(pool),
            origin_headers(),
            Path(("en".to_owned(), "m1".to_owned())),
            Form(FrontToggleForm {
                q: None,
                archived: None,
            }),
        )
        .await
        {
            Err(PageError::Login(back)) => assert_eq!(back, "en"),
            _ => panic!("expected login redirect"),
        }
    }

    #[test]
    fn search_is_accent_insensitive_over_name_pronouns_role_and_tags() {
        let tags = vec!["acolhimento".to_owned()];
        assert!(matches_search(
            "José",
            Some("ele/dele"),
            None,
            &tags,
            &search::normalize("jose"),
        ));
        assert!(matches_search(
            "Ana",
            None,
            Some("Protetora"),
            &tags,
            &search::normalize("protetora"),
        ));
        assert!(matches_search(
            "Ana",
            None,
            None,
            &tags,
            &search::normalize("ACOLHIMENTO"),
        ));
        assert!(!matches_search(
            "Ana",
            None,
            None,
            &tags,
            &search::normalize("xyz"),
        ));
        assert!(matches_search("Ana", None, None, &tags, ""));
    }

    fn field(field_type: &str) -> CustomField {
        CustomField {
            id: format!("f-{field_type}"),
            system_id: "owner".to_owned(),
            name: field_type.to_owned(),
            description: None,
            field_type: field_type.to_owned(),
            options: Vec::new(),
            sort_order: 0,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn form_parsing_trims_tags_splits_and_preserves_notes_when_absent() {
        let definitions = vec![field("text"), field("checkbox")];
        let mut form: HashMap<String, String> = HashMap::new();
        form.insert("name".to_owned(), "  Ana  ".to_owned());
        form.insert("pronouns".to_owned(), " she/her ".to_owned());
        form.insert("tags".to_owned(), " calm, bright\n, shared ".to_owned());
        form.insert("custom_f-text".to_owned(), "blue".to_owned());
        // checkbox key absent (unchecked box submits nothing)
        let parsed = parse_member_form(&form, &definitions, "en").unwrap();
        assert_eq!(parsed.new_member.name, "Ana");
        assert_eq!(parsed.new_member.pronouns.as_deref(), Some("she/her"));
        assert_eq!(
            parsed.new_member.tags_json.as_deref(),
            Some("[\"calm\",\"bright\",\"shared\"]")
        );
        assert!(!parsed.notes_present);
        assert_eq!(parsed.new_member.notes, None);
        assert_eq!(
            parsed.custom_values.get("f-checkbox"),
            Some(&Value::String("false".to_owned()))
        );
        assert_eq!(
            parsed.custom_values.get("f-text"),
            Some(&Value::String("blue".to_owned()))
        );

        // A present (even empty) notes key overwrites, like the JSON API.
        form.insert("notes".to_owned(), String::new());
        let parsed = parse_member_form(&form, &definitions, "en").unwrap();
        assert!(parsed.notes_present);
        assert_eq!(parsed.new_member.notes.as_deref(), Some(""));
    }

    #[test]
    fn form_parsing_rejects_blank_name_localized() {
        let form: HashMap<String, String> = [("name".to_owned(), "   ".to_owned())]
            .into_iter()
            .collect();
        assert_eq!(
            parse_member_form(&form, &[], "pt-BR").err().unwrap(),
            "Nome é obrigatório"
        );
        assert_eq!(
            parse_member_form(&form, &[], "en").err().unwrap(),
            "Name is required"
        );
    }

    #[test]
    fn duration_labels_match_ts_format() {
        assert_eq!(format_duration(0, 30), "< 1m");
        assert_eq!(format_duration(0, 45 * 60), "45m");
        assert_eq!(format_duration(0, 60 * 60), "1h");
        assert_eq!(format_duration(0, 150 * 60), "2h 30m");
        assert_eq!(iso_label("2026-01-02T03:04:05.000Z"), "2026-01-02 03:04");
    }

    #[test]
    fn list_path_preserves_search_and_archived_tab() {
        assert_eq!(list_path("pt-BR", "", false), "/pt-BR/members");
        assert_eq!(
            list_path("pt-BR", "josé a&b", true),
            "/pt-BR/members?q=jos%C3%A9%20a%26b&archived=1"
        );
    }
}
