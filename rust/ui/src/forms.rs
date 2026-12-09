use crate::{Labels, NoteDetail, document, labels, note_path};
use leptos::prelude::*;

#[derive(Clone, Copy)]
pub enum LoginError {
    Credentials,
    Unavailable,
}

#[derive(Clone, Copy)]
pub enum EditError {
    Invalid,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct NoteDraft {
    pub title: String,
    pub category: String,
    pub content: String,
    pub private: bool,
    pub pinned: bool,
    pub was_pinned: bool,
}

impl Default for NoteDraft {
    fn default() -> Self {
        Self {
            title: String::new(),
            category: String::new(),
            content: String::new(),
            private: true,
            pinned: false,
            was_pinned: false,
        }
    }
}

struct FormLabels {
    login: &'static str,
    email: &'static str,
    password: &'static str,
    create: &'static str,
    edit: &'static str,
    title: &'static str,
    content: &'static str,
    category: &'static str,
    pin: &'static str,
    save: &'static str,
    invalid_login: &'static str,
    unavailable: &'static str,
    invalid: &'static str,
}
impl FormLabels {
    fn for_locale(copy: Labels) -> Self {
        match copy.lang {
            "pt-BR" => Self {
                login: "Entrar",
                email: "E-mail",
                password: "Senha",
                create: "Nova nota",
                edit: "Editar nota",
                title: "Título",
                content: "Conteúdo",
                category: "Categoria",
                pin: "Fixar no Início",
                save: "Salvar",
                invalid_login: "Confira o e-mail e a senha.",
                unavailable: "Serviço indisponível. Tente novamente.",
                invalid: "Confira o conteúdo e os limites dos campos.",
            },
            "es" => Self {
                login: "Iniciar sesión",
                email: "Correo electrónico",
                password: "Contraseña",
                create: "Nueva nota",
                edit: "Editar nota",
                title: "Título",
                content: "Contenido",
                category: "Categoría",
                pin: "Fijar en Inicio",
                save: "Guardar",
                invalid_login: "Revisa el correo y la contraseña.",
                unavailable: "Servicio no disponible. Vuelve a intentarlo.",
                invalid: "Revisa el contenido y los límites de los campos.",
            },
            _ => Self {
                login: "Sign in",
                email: "Email",
                password: "Password",
                create: "New note",
                edit: "Edit note",
                title: "Title",
                content: "Content",
                category: "Category",
                pin: "Pin to Home",
                save: "Save",
                invalid_login: "Check your email and password.",
                unavailable: "Service unavailable. Try again.",
                invalid: "Check the content and field limits.",
            },
        }
    }
}

pub fn render_login_page(locale: &str, email: String, error: Option<LoginError>) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let message = error.map(|v| match v {
        LoginError::Credentials => f.invalid_login,
        LoginError::Unavailable => f.unavailable,
    });
    document(
        copy,
        f.login,
        view! {
            <h1>{f.login}</h1>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form method="post" action=format!("/{}/login",copy.lang) class="editor">
                <label for="email">{f.email}</label>
                <input id="email" type="email" name="email" required autocomplete="username" value=email/>
                <label for="password">{f.password}</label>
                <input id="password" type="password" name="password" required autocomplete="current-password"/>
                <button type="submit">{f.login}</button>
            </form>
        },
    )
}

pub fn render_editor_page(
    locale: &str,
    id: Option<&str>,
    draft: NoteDraft,
    error: Option<EditError>,
) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let page_title = if id.is_some() { f.edit } else { f.create };
    let path = match id {
        Some(id) => format!("{}/edit", note_path(copy.lang, id)),
        None => format!("/{}/notes/new", copy.lang),
    };
    let message = error.map(|v| match v {
        EditError::Unavailable => f.unavailable,
        EditError::Invalid => f.invalid,
    });
    document(
        copy,
        page_title,
        view! {
            <a href=format!("/{}/notes",copy.lang)>{copy.back}</a>
            <h1>{page_title}</h1>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form class="editor" method="post" action=path>
                <input type="hidden" name="was_pinned" value=draft.was_pinned.to_string()/>
                <label for="note-title">{f.title}</label>
                <input id="note-title" name="title" maxlength="200" value=draft.title/>
                <label for="note-category">{f.category}</label>
                <input id="note-category" name="category" maxlength="50" value=draft.category/>
                <label for="note-content">{f.content}</label>
                <textarea id="note-content" name="content" rows="8" maxlength="20000" required>{draft.content}</textarea>
                <label class="toggle"><input type="checkbox" name="private" value="true" checked=draft.private/>{copy.private}</label>
                <label class="toggle"><input type="checkbox" name="pinned" value="true" checked=draft.pinned/>{f.pin}</label>
                <button type="submit">{f.save}</button>
            </form>
        },
    )
}

pub fn render_editable_note_page(locale: &str, note: NoteDetail) -> String {
    super::detail(locale, note, true)
}

pub(super) fn edit_label(copy: Labels) -> &'static str {
    FormLabels::for_locale(copy).edit
}
pub(super) fn create_label(copy: Labels) -> &'static str {
    FormLabels::for_locale(copy).create
}
