use axum::{Form, extract::Path, http::StatusCode, response::Html};
use serde::Deserialize;
use solara_ui::{NoteDetail, NoteSummary, render_note_page, render_notes_page};

// Only synthetic content is served by the loopback preview.
fn fixture() -> NoteDetail {
    NoteDetail {
        summary: NoteSummary {
            id: "demo".into(),
            title: "Solara".into(),
            category: None,
            is_private: true,
        },
        content: "✦".into(),
    }
}

fn locale_supported(locale: &str) -> Result<(), StatusCode> {
    if matches!(locale, "en" | "pt-BR" | "es") {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

fn list(locale: String, q: &str) -> Result<Html<String>, StatusCode> {
    locale_supported(&locale)?;
    let note = fixture();
    let query = solara_domain::search::normalize(q);
    let matches = solara_domain::search::normalize(&note.summary.title).contains(&query)
        || solara_domain::search::normalize(&note.content).contains(&query);
    Ok(Html(render_notes_page(
        &locale,
        matches.then_some(note.summary).into_iter().collect(),
        q,
    )))
}

pub async fn notes(Path(locale): Path<String>) -> Result<Html<String>, StatusCode> {
    list(locale, "")
}

#[derive(Deserialize)]
pub struct Query {
    q: String,
}

pub async fn search(
    Path(locale): Path<String>,
    Form(form): Form<Query>,
) -> Result<Html<String>, StatusCode> {
    list(locale, &form.q)
}

pub async fn detail(
    Path((locale, id)): Path<(String, String)>,
) -> Result<Html<String>, StatusCode> {
    locale_supported(&locale)?;
    let note = fixture();
    if note.summary.id != id {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Html(render_note_page(&locale, note)))
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn note_form_ignores_an_unchanged_pin() {
        let form = EditorForm { title: "Updated".into(), content: "text".into(), category: "".into(),
            private: Some(true), pinned: Some(true), was_pinned: Some(true) };
        assert_eq!(form.fields(Mode::Update).unwrap().is_pinned, None);
    }

    #[test]
    fn same_origin_post_is_required() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("localhost:39180"));
        assert!(check_origin(&headers).is_err());
        headers.insert(header::ORIGIN, HeaderValue::from_static("http://localhost:39180"));
        assert!(check_origin(&headers).is_ok());
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://other.example"));
        assert!(check_origin(&headers).is_err());
    }
}
