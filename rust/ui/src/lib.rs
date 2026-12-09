mod forms;
pub use forms::{
    EditError, ForgotError, LoginError, NoteDraft, RegisterDraft, RegisterError, ResetError,
    render_editable_note_page, render_editor_page, render_forgot_password_page, render_login_page,
    render_register_page, render_reset_password_page, render_reset_success_page,
};
pub mod pages_admin;
use leptos::prelude::*;
pub use pages_admin::{
    AdminDashboardView, AdminUserDetailView, AdminUserRowView, AdminUsersView, AnnouncementView,
    AuditEntryView, MaintenanceView, ModerationView, PendingRequestView, RecentBlockView,
    SuspendedAccountView, render_admin_audit_page, render_admin_dashboard_page,
    render_admin_maintenance_page, render_admin_moderation_page, render_admin_user_detail_page,
    render_admin_users_page,
};
pub mod pages_social;
pub use pages_social::{
    BlockRowView, CustomFieldRowView, CustomFieldsView, DeleteAccountView, FriendRequestView,
    FriendRowView, FriendsView, ImportErrorKind, ImportView, IntegrationsView, NotificationRowView,
    NotificationsView, PrivacyView, ProfileView, SettingsIndexView, SharingView,
    render_custom_fields_page, render_delete_account_page, render_friends_page, render_import_page,
    render_integrations_page, render_notification_settings_page, render_notifications_page,
    render_privacy_page, render_profile_page, render_settings_page, render_sharing_page,
    render_theme_page,
};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

const PATH_COMPONENT: &AsciiSet = &CONTROLS
    .add(b'/')
    .add(b'%')
    .add(b'?')
    .add(b'#')
    .add(b' ')
    .add(b'\\');

#[derive(Debug, Clone)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub struct NoteDetail {
    pub summary: NoteSummary,
    pub content: String,
}

#[derive(Clone, Copy)]
struct Labels {
    lang: &'static str,
    notes: &'static str,
    search: &'static str,
    clear: &'static str,
    empty: &'static str,
    no_results: &'static str,
    untitled: &'static str,
    private: &'static str,
    system: &'static str,
    back: &'static str,
}

fn labels(locale: &str) -> Labels {
    match locale {
        "pt-BR" => Labels {
            lang: "pt-BR",
            notes: "Notas",
            search: "Buscar notas",
            clear: "Limpar busca",
            empty: "Sem notas ainda",
            no_results: "Nenhuma nota encontrada",
            untitled: "Sem título",
            private: "Privada",
            system: "Visível ao sistema",
            back: "Voltar para notas",
        },
        "es" => Labels {
            lang: "es",
            notes: "Notas",
            search: "Buscar notas",
            clear: "Limpiar búsqueda",
            empty: "Aún no hay notas",
            no_results: "No se encontraron notas",
            untitled: "Sin título",
            private: "Privada",
            system: "Visible para el sistema",
            back: "Volver a notas",
        },
        _ => Labels {
            lang: "en",
            notes: "Notes",
            search: "Search notes",
            clear: "Clear search",
            empty: "No notes yet",
            no_results: "No matching notes",
            untitled: "Untitled",
            private: "Private",
            system: "Visible to system",
            back: "Back to notes",
        },
    }
}

fn title_or_fallback(title: String, copy: Labels) -> String {
    if title.trim().is_empty() {
        copy.untitled.to_owned()
    } else {
        title
    }
}

fn document(copy: Labels, title: &str, body: impl IntoView) -> String {
    let page = view! {
        <html lang=copy.lang>
            <head>
                <meta charset="utf-8"/>
                <meta name="viewport" content="width=device-width, initial-scale=1"/>
                <meta name="referrer" content="no-referrer"/>
                <title>{format!("{} · Solara Plural", title)}</title>
                <style>{include_str!("notes.css")}</style>
            </head>
            <body><main>{body}</main></body>
        </html>
    };
    format!("<!doctype html>{}", page.to_html())
}

/// Render results already filtered by the caller. A summary cannot contain a note body.
pub fn render_notes_page(locale: &str, notes: Vec<NoteSummary>, query: &str) -> String {
    list(locale, notes, query, false)
}

pub fn render_editable_notes_page(locale: &str, notes: Vec<NoteSummary>, query: &str) -> String {
    list(locale, notes, query, true)
}

fn note_path(locale: &str, id: &str) -> String {
    format!(
        "/{locale}/notes/{}",
        utf8_percent_encode(id, PATH_COMPONENT)
    )
}

fn list(locale: &str, notes: Vec<NoteSummary>, query: &str, editable: bool) -> String {
    let copy = labels(locale);
    let path = format!("/{}/notes", copy.lang);
    let searching = !query.trim().is_empty();
    let empty = notes.is_empty();
    let rows = notes
        .into_iter()
        .map(|note| {
            let href = note_path(copy.lang, &note.id);
            let category = note.category.filter(|v| !v.trim().is_empty());
            view! {
                <li>
                    <a class="note-link" href=href>
                        <strong>{title_or_fallback(note.title, copy)}</strong>
                        <span class="metadata">
                            {category.map(|name| view! { <span>{name}</span> })}
                            <span>{if note.is_private { copy.private } else { copy.system }}</span>
                        </span>
                    </a>
                </li>
            }
        })
        .collect_view();
    let reset = searching.then(|| view! { <a href=path.clone()>{copy.clear}</a> });
    document(
        copy,
        copy.notes,
        view! {
            <header>
              <h1>{copy.notes}</h1>
              {editable.then(|| view! { <a href=format!("/{}/notes/new",copy.lang)>{forms::create_label(copy)}</a> })}
            </header>
            {(!empty || searching).then(|| view! {
                <form role="search" action=path method="post">
                    <label for="note-search">{copy.search}</label>
                    <div class="search-row">
                        <input id="note-search" name="q" type="search" value=query.to_owned() autocomplete="off"/>
                        <button>{copy.search}</button>
                    </div>
                </form>
            })}
            {reset}
            {empty.then(|| view! { <p class="empty">{if searching { copy.no_results } else { copy.empty }}</p> })}
            {(!empty).then(|| view! { <ul>{rows}</ul> })}
        },
    )
}

pub fn render_note_page(locale: &str, note: NoteDetail) -> String {
    detail(locale, note, false)
}

fn detail(locale: &str, note: NoteDetail, editable: bool) -> String {
    let copy = labels(locale);
    let summary = note.summary;
    document(
        copy,
        copy.notes,
        view! {
            <a href=format!("/{}/notes", copy.lang)>{copy.back}</a>
            <article>
                <h1>{title_or_fallback(summary.title, copy)}</h1>
                <p class="metadata">
                    {summary.category.filter(|v| !v.trim().is_empty()).map(|name| view! { <span>{name}</span> })}
                    <span>{if summary.is_private {copy.private} else {copy.system}}</span>
                </p>
                <p class="content">{note.content}</p>
                {editable.then(|| view! { <a href=format!("{}/edit",note_path(copy.lang,&summary.id))>{forms::edit_label(copy)}</a> })}
            </article>
        },
    )
}
