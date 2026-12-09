use crate::auth_http::identity;
use axum::{
    Form, Router,
    extract::{ConnectInfo, Path, State},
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
    EditError, LoginError, NoteDetail, NoteDraft, NoteSummary, render_editable_note_page,
    render_editable_notes_page, render_editor_page, render_login_page,
};
use sqlx::PgPool;
use std::net::SocketAddr;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/{locale}/login", get(login_page).post(login))
        .route("/{locale}/notes", get(notes).post(search_notes))
        .route("/{locale}/notes/new", get(new_note).post(create_note))
        .route("/{locale}/notes/{id}", get(detail))
        .route("/{locale}/notes/{id}/edit", get(editor).post(update_note))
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
    match (host, origin) {
        (Some("localhost:39180"), Some("http://localhost:39180"))
        | (Some("127.0.0.1:39180"), Some("http://127.0.0.1:39180")) => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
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
            Ok(Some(token)) => {
                let mut response = Redirect::to(&format!("/{locale}/notes")).into_response();
                let cookie = HeaderValue::from_str(&token.set_cookie())
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                response.headers_mut().insert(header::SET_COOKIE, cookie);
                return Ok(response);
            }
            Ok(None) => (StatusCode::UNAUTHORIZED, LoginError::Credentials),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, LoginError::Unavailable),
        };
    Ok((
        status,
        Html(render_login_page(&locale, form.email, Some(error))),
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
                summaries.push(NoteSummary {
                    id: note.id,
                    title,
                    category: note.category,
                    is_private: note.is_private != 0,
                });
            }
        }
        if size < 200 {
            break;
        }
        offset += size as i64;
    }
    Ok(Html(render_editable_notes_page(&locale, summaries, query)))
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
    let note = NoteDetail {
        summary: NoteSummary {
            id: row.id,
            title: row.title.unwrap_or_default(),
            category: row.category,
            is_private: row.is_private != 0,
        },
        content: row.content,
    };
    Ok(Html(render_editable_note_page(&locale, note)))
}

fn draft(row: Note) -> NoteDraft {
    NoteDraft {
        title: row.title.unwrap_or_default(),
        content: row.content,
        category: row.category.unwrap_or_default(),
        private: row.is_private != 0,
        pinned: row.is_pinned,
        was_pinned: row.is_pinned,
    }
}

async fn editor(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, PageError> {
    let owner = owner(&pool, &headers, &locale).await?;
    let note = NotesStore::new(pool).get(&owner, &id).await?;
    Ok(Html(render_editor_page(
        &locale,
        Some(&id),
        draft(note),
        None,
    )))
}

async fn new_note(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(locale): Path<String>,
) -> Result<Html<String>, PageError> {
    owner(&pool, &headers, &locale).await?;
    Ok(Html(render_editor_page(
        &locale,
        None,
        NoteDraft::default(),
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
    private: Option<bool>,
    pinned: Option<bool>,
    was_pinned: Option<bool>,
}

impl EditorForm {
    fn fields(&self, mode: Mode) -> Result<NoteFields, String> {
        let pinned = self.pinned.unwrap_or(false);
        let mut values = json!({ "title": self.title, "content": self.content, "category": self.category,
            "isPrivate": self.private.unwrap_or(false) });
        if mode == Mode::Create || self.was_pinned != Some(pinned) {
            values["isPinned"] = json!(pinned);
        }
        normalize(&values, mode)
    }
    fn into_draft(self) -> NoteDraft {
        NoteDraft {
            title: self.title,
            content: self.content,
            category: self.category,
            private: self.private.unwrap_or(false),
            pinned: self.pinned.unwrap_or(false),
            was_pinned: self.was_pinned.unwrap_or(false),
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
    let store = NotesStore::new(pool);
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
    Ok((
        status,
        Html(render_editor_page(
            &locale,
            id.as_deref(),
            form.into_draft(),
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
            private: Some(true),
            pinned: Some(true),
            was_pinned: Some(true),
        };
        assert_eq!(form.fields(Mode::Update).unwrap().is_pinned, None);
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
}
