//! QA2 homologation API client (Rust server, branch solara/rust-web).
//! Session is the `__Host-solara_session` cookie issued by
//! `POST /api/auth/login` (204 + Set-Cookie); the caller owns storing it
//! securely (see `session.rs`). Parsing is tolerant about the camelCase /
//! snake_case field spellings the server emits across endpoints.

use serde_json::{json, Value};
use std::time::Duration;

pub const BASE_URL: &str = "https://solara-rust-db-qa2.vercel.app";
pub const COOKIE_NAME: &str = "__Host-solara_session";

#[derive(Debug, Clone, Default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub pronouns: String,
    pub role: String,
}

#[derive(Debug, Clone, Default)]
pub struct FrontInfo {
    pub member_ids: Vec<String>,
    pub note: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct NoteItem {
    pub id: String,
    pub title: String,
    pub content: String,
    pub category: String,
    pub created_at: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent()
}

fn err_text(err: &ureq::Error) -> String {
    match err {
        ureq::Error::StatusCode(401) => "Sessão expirada — entre novamente (401).".to_string(),
        ureq::Error::StatusCode(code) => format!("O servidor respondeu {code}."),
        other => format!("Falha de rede: {other}"),
    }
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
pub fn login(email: &str, password: &str) -> Result<String, String> {
    let response = agent()
        .post(format!("{BASE_URL}/api/auth/login"))
        .content_type("application/json")
        .send_json(json!({ "email": email, "password": password }))
        .map_err(|e| match e {
            ureq::Error::StatusCode(401) => "Credenciais inválidas (401).".to_string(),
            other => err_text(&other),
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
        Err("O servidor não devolveu a sessão esperada.".to_string())
    }
}

fn get_json(cookie: &str, path: &str) -> Result<Value, String> {
    let mut response = agent()
        .get(format!("{BASE_URL}{path}"))
        .header("Cookie", cookie)
        .call()
        .map_err(|e| err_text(&e))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Falha ao ler a resposta: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("Resposta inválida do servidor: {e}"))
}

fn send_json(
    cookie: &str,
    method: &str,
    path: &str,
    body: Value,
) -> Result<Value, String> {
    if method == "DELETE" {
        // The server's DELETE /api/front handler reads no body.
        let mut response = agent()
            .delete(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .call()
            .map_err(|e| err_text(&e))?;
        let _ = response.body_mut().read_to_string();
        return Ok(Value::Null);
    }
    let mut response = if method == "POST" {
        agent()
            .post(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .content_type("application/json")
            .send_json(body)
            .map_err(|e| err_text(&e))?
    } else {
        // Only POST (and DELETE above) are used; GETs go through get_json.
        let _ = body;
        agent()
            .get(format!("{BASE_URL}{path}"))
            .header("Cookie", cookie)
            .call()
            .map_err(|e| err_text(&e))?
    };
    let text = response
        .body_mut()
        .read_to_string()
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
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
            })
        })
        .collect()
}

pub fn members(cookie: &str) -> Result<Vec<Member>, String> {
    let body = get_json(cookie, "/api/members?limit=100")?;
    Ok(parse_members(&body))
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
    Some(FrontInfo {
        member_ids: ids,
        note: str_field(data, "note", "note"),
        started_at: str_field(data, "startedAt", "started_at"),
    })
}

pub fn current_front(cookie: &str) -> Result<Option<FrontInfo>, String> {
    let body = get_json(cookie, "/api/front")?;
    Ok(parse_front(&body))
}

pub fn set_front(cookie: &str, member_id: &str) -> Result<FrontInfo, String> {
    let body = send_json(
        cookie,
        "POST",
        "/api/front",
        json!({
            "memberIds": [member_id],
            "memberTiers": { member_id: "primary" },
        }),
    )?;
    parse_front(&body).ok_or_else(|| "O servidor não devolveu a frente criada.".to_string())
}

pub fn end_front(cookie: &str) -> Result<(), String> {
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
        })
        .collect()
}

pub fn notes(cookie: &str) -> Result<Vec<NoteItem>, String> {
    let body = get_json(cookie, "/api/notes?limit=100")?;
    Ok(parse_notes(&body))
}

pub fn create_note(cookie: &str, content: &str) -> Result<(), String> {
    send_json(cookie, "POST", "/api/notes", json!({ "content": content }))?;
    Ok(())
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
                    {"id": "m1", "name": "Alpha", "pronouns": "she/her", "role": "host"},
                    {"id": "", "name": "skip-me"}
                ],
                "total": 1
            }
        });
        let members = parse_members(&body);
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].name, "Alpha");
        assert_eq!(members[0].pronouns, "she/her");
    }

    #[test]
    fn parses_front_camel_and_snake() {
        let camel = json!({"data": {"id": "f1", "memberIds": ["m1"], "note": "hi", "startedAt": "2026-01-01T00:00:00Z"}});
        let front = parse_front(&camel).expect("front");
        assert_eq!(front.member_ids, vec!["m1".to_string()]);
        assert_eq!(front.note, "hi");

        let empty = json!({"success": true, "data": null});
        assert!(parse_front(&empty).is_none());
    }

    #[test]
    fn parses_notes_list() {
        let body = json!({"data": [{"id": "n1", "title": "T", "content": "hello", "category": "qa", "createdAt": "2026-01-01"}]});
        let notes = parse_notes(&body);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].content, "hello");
    }
}
