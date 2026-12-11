//! QA2 homologation API client (Rust server, branch solara/rust-web).
//! Session is the `__Host-solara_session` cookie issued by
//! `POST /api/auth/login` (204 + Set-Cookie); the caller owns storing it
//! securely (see `session.rs`). Parsing is tolerant about the camelCase /
//! snake_case field spellings the server emits across endpoints.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

/// Hard cap on any response body: list/detail payloads are far below this,
/// and an unbounded read could OOM the process (release uses panic=abort).
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

pub const BASE_URL: &str = "https://solara-rust-db-qa2.vercel.app";
pub const COOKIE_NAME: &str = "__Host-solara_session";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub pronouns: String,
    pub role: String,
    pub tags: Vec<String>,
    pub color: String,
    pub avatar_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrontInfo {
    pub member_ids: Vec<String>,
    pub tiers: BTreeMap<String, String>,
    pub note: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteItem {
    pub id: String,
    pub title: String,
    pub content: String,
    pub category: String,
    pub created_at: String,
    pub updated_at: String,
    pub is_pinned: bool,
}

/// Typed failure kind. Routing decisions (session cleanup vs. offline
/// display vs. plain error) must never be guessed from localized message
/// text: 401 means the session is dead, 403 is an authorization refusal
/// that leaves the session valid, transport failures may show the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiErrorKind {
    Unauthorized,
    Forbidden,
    Network,
    Http(u16),
    Parse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub kind: ApiErrorKind,
    pub message: String,
}

impl ApiError {
    pub fn new(kind: ApiErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    pub fn is_unauthorized(&self) -> bool {
        self.kind == ApiErrorKind::Unauthorized
    }

    pub fn is_forbidden(&self) -> bool {
        self.kind == ApiErrorKind::Forbidden
    }

    pub fn is_network(&self) -> bool {
        self.kind == ApiErrorKind::Network
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// Maps a ureq transport/status failure onto the typed kind, preserving
/// the user-facing (pt-BR) message shapes the UI already shows.
fn from_ureq(err: &ureq::Error) -> ApiError {
    match err {
        ureq::Error::StatusCode(401) => ApiError::new(
            ApiErrorKind::Unauthorized,
            "Sessão expirada — entre novamente (401).",
        ),
        ureq::Error::StatusCode(403) => {
            ApiError::new(ApiErrorKind::Forbidden, "O servidor respondeu 403.")
        }
        ureq::Error::StatusCode(code) => {
            ApiError::new(ApiErrorKind::Http(*code), format!("O servidor respondeu {code}."))
        }
        other => ApiError::new(ApiErrorKind::Network, format!("Falha de rede: {other}")),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        // No legitimate plaintext endpoint exists; never follow a redirect
        // from the HTTPS API down to cleartext.
        .https_only(true)
        .build()
        .new_agent()
}

/// Reads at most `MAX_RESPONSE_BYTES` from a response body reader
/// (`Body::as_reader()`; ureq's own `read_to_string` is unbounded).
fn read_capped<R: Read>(reader: R) -> ApiResult<String> {
    let mut buf = String::new();
    let mut limited = reader.take(MAX_RESPONSE_BYTES);
    limited.read_to_string(&mut buf).map_err(|e| {
        ApiError::new(
            ApiErrorKind::Network,
            format!("Falha ao ler a resposta: {e}"),
        )
    })?;
    Ok(buf)
}

fn str_field(obj: &Value, camel: &str, snake: &str) -> String {
    obj.get(camel)
        .or_else(|| obj.get(snake))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Login against QA2; on success returns the `name=value` cookie pair to
/// persist (without attributes) and send back as the `Cookie` header.
pub fn login(email: &str, password: &str) -> ApiResult<String> {
    let response = agent()
        .post(format!("{BASE_URL}/api/auth/login"))
        .content_type("application/json")
        .send_json(json!({ "email": email, "password": password }))
        .map_err(|e| match e {
            ureq::Error::StatusCode(401) => ApiError::new(
                ApiErrorKind::Unauthorized,
                "Credenciais inválidas (401).",
            ),
            ref other => from_ureq(other),
        })?;
    let set_cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let pair = set_cookie
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if pair.starts_with(COOKIE_NAME) && pair.len() > COOKIE_NAME.len() + 1 {
        Ok(pair)
    } else {
        Err(ApiError::new(
            ApiErrorKind::Parse,
            "O servidor não devolveu a sessão esperada.",
        ))
    }
}

fn get_json(cookie: &str, path: &str) -> ApiResult<Value> {
    let mut response = agent()
        .get(format!("{BASE_URL}{path}"))
        .header("Cookie", cookie)
        .call()
        .map_err(|e| from_ureq(&e))?;
    let text = read_capped(response.body_mut().as_reader())?;
    serde_json::from_str(&text).map_err(|e| {
        ApiError::new(
            ApiErrorKind::Parse,
            format!("Resposta inválida do servidor: {e}"),
        )
    })
}

fn send_json(
    cookie: &str,
    method: &str,
    path: &str,
    body: Value,
) -> ApiResult<Value> {
    if method == "DELETE" {
        // The server's DELETE /api/front handler reads no body.
        let mut response = agent()
            .delete(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .call()
            .map_err(|e| from_ureq(&e))?;
        let _ = read_capped(response.body_mut().as_reader());
        return Ok(Value::Null);
    }
    let mut response = if method == "POST" {
        agent()
            .post(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .content_type("application/json")
            .send_json(body)
            .map_err(|e| from_ureq(&e))?
    } else if method == "PUT" {
        agent()
            .put(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .content_type("application/json")
            .send_json(body)
            .map_err(|e| from_ureq(&e))?
    } else {
        // Only POST/PUT (and DELETE above) are used; GETs go through get_json.
        let _ = body;
        agent()
            .get(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .call()
            .map_err(|e| from_ureq(&e))?
    };
    let text = read_capped(response.body_mut().as_reader()).unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// Member tags arrive as a JSON array (list/detail serializers), but the
/// stored column is JSON text — tolerate both spellings.
fn parse_tags(item: &Value) -> Vec<String> {
    match item.get("tags") {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(text)) => serde_json::from_str::<Vec<Value>>(text)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn parse_members(body: &Value) -> Vec<Member> {
    let data = body.get("data").unwrap_or(body);
    let items = data
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| data.as_array())
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let id = str_field(item, "id", "id");
            let name = str_field(item, "name", "name");
            if id.is_empty() || name.is_empty() {
                return None;
            }
            Some(Member {
                id,
                name,
                pronouns: str_field(item, "pronouns", "pronouns"),
                role: str_field(item, "role", "role"),
                tags: parse_tags(item),
                color: str_field(item, "color", "color"),
                avatar_url: str_field(item, "avatarUrl", "avatar_url"),
            })
        })
        .collect()
}

/// Total from the members page envelope (`data.total`); 0 when absent.
pub fn parse_members_total(body: &Value) -> usize {
    let data = body.get("data").unwrap_or(body);
    data.get("total")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize
}

/// `GET /api/members?limit&offset` — the server supports real pagination
/// (default 500, clamped 1..=500; stable order by name,id) and reports
/// the total in the envelope, verified against the deployed QA2 API.
pub fn members_page(cookie: &str, limit: usize, offset: usize) -> ApiResult<(Vec<Member>, usize)> {
    let body = get_json(cookie, &format!("/api/members?limit={limit}&offset={offset}"))?;
    Ok((parse_members(&body), parse_members_total(&body)))
}

pub fn members(cookie: &str) -> ApiResult<Vec<Member>> {
    Ok(members_page(cookie, 100, 0)?.0)
}

fn member_payload(
    name: &str,
    tags: &[String],
    pronouns: &str,
    role: &str,
    color: &str,
    avatar_url: &str,
) -> Value {
    let mut payload = Map::new();
    payload.insert("name".to_string(), Value::String(name.to_string()));
    payload.insert(
        "tags".to_string(),
        Value::Array(tags.iter().map(|t| Value::String(t.clone())).collect()),
    );
    payload.insert(
        "pronouns".to_string(),
        Value::String(pronouns.to_string()),
    );
    payload.insert("role".to_string(), Value::String(role.to_string()));
    // Resend stored color/avatar when present: the server's PUT clears
    // fields that are absent from the payload.
    if !color.is_empty() {
        payload.insert("color".to_string(), Value::String(color.to_string()));
    }
    if !avatar_url.is_empty() {
        payload.insert(
            "avatarUrl".to_string(),
            Value::String(avatar_url.to_string()),
        );
    }
    Value::Object(payload)
}

/// `POST /api/members` — minimal create (name required by the server).
pub fn create_member(cookie: &str, name: &str) -> ApiResult<()> {
    send_json(
        cookie,
        "POST",
        "/api/members",
        json!({ "name": name, "tags": [] }),
    )?;
    Ok(())
}

/// `PUT /api/members/{id}` — the server validates the full record, so the
/// caller sends pronouns/role/tags/color/avatar it already holds to avoid
/// clearing them.
pub fn update_member(
    cookie: &str,
    id: &str,
    name: &str,
    tags: &[String],
    pronouns: &str,
    role: &str,
    color: &str,
    avatar_url: &str,
) -> ApiResult<()> {
    send_json(
        cookie,
        "PUT",
        &format!("/api/members/{id}"),
        member_payload(name, tags, pronouns, role, color, avatar_url),
    )?;
    Ok(())
}

/// `DELETE /api/members/{id}`.
pub fn delete_member(cookie: &str, id: &str) -> ApiResult<()> {
    send_json(cookie, "DELETE", &format!("/api/members/{id}"), json!({}))?;
    Ok(())
}

pub fn parse_front(body: &Value) -> Option<FrontInfo> {
    let data = body.get("data").unwrap_or(body);
    if data.is_null() {
        return None;
    }
    let ids = data
        .get("memberIds")
        .or_else(|| data.get("member_ids"))?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let tiers = data
        .get("memberTiers")
        .or_else(|| data.get("member_tiers"))
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(id, tier)| tier.as_str().map(|t| (id.clone(), t.to_string())))
                .collect::<BTreeMap<String, String>>()
        })
        .unwrap_or_default();
    Some(FrontInfo {
        member_ids: ids,
        tiers,
        note: str_field(data, "note", "note"),
        started_at: str_field(data, "startedAt", "started_at"),
    })
}

pub fn current_front(cookie: &str) -> ApiResult<Option<FrontInfo>> {
    let body = get_json(cookie, "/api/front")?;
    Ok(parse_front(&body))
}

pub fn set_front(cookie: &str, member_id: &str) -> ApiResult<FrontInfo> {
    let mut tiers = BTreeMap::new();
    tiers.insert(member_id.to_string(), "primary".to_string());
    set_front_detailed(cookie, &[member_id.to_string()], &tiers, "")
}

/// `POST /api/front` with explicit members, tiers and note. The note is
/// always sent: present-but-empty clears it on the server, text sets it.
pub fn set_front_detailed(
    cookie: &str,
    member_ids: &[String],
    tiers: &BTreeMap<String, String>,
    note: &str,
) -> ApiResult<FrontInfo> {
    let body = send_json(
        cookie,
        "POST",
        "/api/front",
        json!({
            "memberIds": member_ids,
            "memberTiers": tiers,
            "note": note,
        }),
    )?;
    parse_front(&body).ok_or_else(|| {
        ApiError::new(
            ApiErrorKind::Parse,
            "O servidor não devolveu a frente criada.",
        )
    })
}

pub fn end_front(cookie: &str) -> ApiResult<()> {
    send_json(cookie, "DELETE", "/api/front", json!({}))?;
    Ok(())
}

pub fn parse_notes(body: &Value) -> Vec<NoteItem> {
    let data = body.get("data").unwrap_or(body);
    let items = data.as_array().cloned().unwrap_or_default();
    items
        .iter()
        .map(|item| NoteItem {
            id: str_field(item, "id", "id"),
            title: str_field(item, "title", "title"),
            content: str_field(item, "content", "content"),
            category: str_field(item, "category", "category"),
            created_at: str_field(item, "createdAt", "created_at"),
            updated_at: str_field(item, "updatedAt", "updated_at"),
            is_pinned: item
                .get("isPinned")
                .or_else(|| item.get("is_pinned"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

/// `GET /api/notes?limit&offset` — real server pagination (default 200,
/// clamped 1..=500 for nonzero, offset >= 0; order updated_at DESC, id),
/// but the response is a bare array with no total, verified against the
/// deployed QA2 API. Callers infer "more pages" from a full page.
pub fn notes_page(cookie: &str, limit: usize, offset: usize) -> ApiResult<Vec<NoteItem>> {
    let body = get_json(cookie, &format!("/api/notes?limit={limit}&offset={offset}"))?;
    Ok(parse_notes(&body))
}

pub fn notes(cookie: &str) -> ApiResult<Vec<NoteItem>> {
    notes_page(cookie, 100, 0)
}

pub fn create_note(cookie: &str, content: &str) -> ApiResult<()> {
    send_json(cookie, "POST", "/api/notes", json!({ "content": content }))?;
    Ok(())
}

/// `PUT /api/notes/{id}` — content is required by the server; title/category
/// are overwritten from the payload, so the caller resends the stored values
/// to preserve them. `is_pinned: None` leaves the pin untouched.
pub fn update_note(
    cookie: &str,
    id: &str,
    content: &str,
    title: Option<&str>,
    category: Option<&str>,
    is_pinned: Option<bool>,
) -> ApiResult<()> {
    let mut payload = Map::new();
    payload.insert("content".to_string(), Value::String(content.to_string()));
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        payload.insert("title".to_string(), Value::String(title.to_string()));
    }
    if let Some(category) = category {
        payload.insert(
            "category".to_string(),
            Value::String(category.to_string()),
        );
    }
    if let Some(pinned) = is_pinned {
        payload.insert("isPinned".to_string(), Value::Bool(pinned));
    }
    send_json(cookie, "PUT", &format!("/api/notes/{id}"), Value::Object(payload))?;
    Ok(())
}

/// `DELETE /api/notes/{id}`.
pub fn delete_note(cookie: &str, id: &str) -> ApiResult<()> {
    send_json(cookie, "DELETE", &format!("/api/notes/{id}"), json!({}))?;
    Ok(())
}

/// `GET /api/notes/pinned` — the list payload carries no pin flag, so the
/// single pinned note id comes from here (`data: {id, title} | null`).
pub fn pinned_note_id(cookie: &str) -> ApiResult<Option<String>> {
    let body = get_json(cookie, "/api/notes/pinned")?;
    let data = body.get("data").unwrap_or(&body);
    if data.is_null() {
        return Ok(None);
    }
    let id = str_field(data, "id", "id");
    Ok(if id.is_empty() { None } else { Some(id) })
}

pub fn logout(cookie: &str) {
    let _ = agent()
        .post(format!("{BASE_URL}/api/auth/logout"))
        .header("Cookie", cookie)
        .content_type("application/json")
        .send_json(json!({}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_members_page_envelope() {
        let body = json!({
            "success": true,
            "data": {
                "data": [
                    {"id": "m1", "name": "Alpha", "pronouns": "she/her", "role": "host", "tags": ["calm", "bright"], "color": "#7C5CBF", "avatarUrl": "https://example.test/a.png"},
                    {"id": "m2", "name": "Beta", "tags": "[\"stored\"]", "color": null, "avatarUrl": null},
                    {"id": "", "name": "skip-me"}
                ],
                "total": 2
            }
        });
        let members = parse_members(&body);
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].name, "Alpha");
        assert_eq!(members[0].pronouns, "she/her");
        assert_eq!(members[0].tags, vec!["calm".to_string(), "bright".to_string()]);
        assert_eq!(members[0].color, "#7C5CBF");
        assert_eq!(members[0].avatar_url, "https://example.test/a.png");
        assert_eq!(members[1].tags, vec!["stored".to_string()]);
        assert_eq!(members[1].color, "");
        assert_eq!(parse_members_total(&body), 2);
    }

    #[test]
    fn member_and_front_survive_snapshot_roundtrip() {
        // The offline snapshot serializes these types as-is (JSON owned by
        // the Rust side, encrypted by the Java bridge).
        let member = Member {
            id: "m1".to_string(),
            name: "Al".to_string(),
            pronouns: "she/her".to_string(),
            role: "host".to_string(),
            tags: vec!["calm".to_string()],
            color: "#112233".to_string(),
            avatar_url: "https://example.test/a.png".to_string(),
        };
        let json = serde_json::to_string(&member).expect("member serializes");
        let back: Member = serde_json::from_str(&json).expect("member deserializes");
        assert_eq!(back.id, "m1");
        assert_eq!(back.tags, vec!["calm".to_string()]);
        assert_eq!(back.avatar_url, "https://example.test/a.png");

        let front = FrontInfo {
            member_ids: vec!["m1".to_string()],
            tiers: BTreeMap::from([("m1".to_string(), "cofront".to_string())]),
            note: "hi".to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
        };
        let json = serde_json::to_string(&front).expect("front serializes");
        let back: FrontInfo = serde_json::from_str(&json).expect("front deserializes");
        assert_eq!(back.tiers.get("m1").map(String::as_str), Some("cofront"));
    }

    #[test]
    fn parses_front_camel_and_snake() {
        let camel = json!({"data": {"id": "f1", "memberIds": ["m1", "m2"], "memberTiers": {"m1": "primary", "m2": "cofront"}, "note": "hi", "startedAt": "2026-01-01T00:00:00Z"}});
        let front = parse_front(&camel).expect("front");
        assert_eq!(front.member_ids, vec!["m1".to_string(), "m2".to_string()]);
        assert_eq!(front.tiers.get("m1").map(String::as_str), Some("primary"));
        assert_eq!(front.tiers.get("m2").map(String::as_str), Some("cofront"));
        assert_eq!(front.note, "hi");

        let empty = json!({"success": true, "data": null});
        assert!(parse_front(&empty).is_none());
    }

    #[test]
    fn classifies_ureq_status_codes() {
        // Error routing (session cleanup vs. offline vs. plain error) is
        // decided from this kind, never from the localized message text.
        assert_eq!(
            from_ureq(&ureq::Error::StatusCode(401)).kind,
            ApiErrorKind::Unauthorized
        );
        assert!(from_ureq(&ureq::Error::StatusCode(401)).is_unauthorized());
        assert_eq!(
            from_ureq(&ureq::Error::StatusCode(403)).kind,
            ApiErrorKind::Forbidden
        );
        assert_eq!(
            from_ureq(&ureq::Error::StatusCode(500)).kind,
            ApiErrorKind::Http(500)
        );
        assert_eq!(
            from_ureq(&ureq::Error::StatusCode(404)).kind,
            ApiErrorKind::Http(404)
        );
    }

    #[test]
    fn parses_notes_list() {
        let body = json!({"data": [{"id": "n1", "title": "T", "content": "hello", "category": "qa", "createdAt": "2026-01-01", "isPinned": true}]});
        let notes = parse_notes(&body);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].content, "hello");
        assert!(notes[0].is_pinned);
    }
}
