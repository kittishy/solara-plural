mod forms;
pub use forms::{
    EditError, ForgotError, LoginError, MemberOption, NoteDraft, RegisterDraft, RegisterError,
    ResetError, render_editable_note_page, render_editable_note_page_with_actions,
    render_editor_page, render_editor_page_with_members, render_forgot_password_page,
    render_login_page, render_register_page, render_reset_password_page, render_reset_success_page,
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
pub mod pages_members;
pub use pages_members::{
    CustomFieldOptionView, CustomFieldView, MemberDetailView, MemberEditorView, MemberHistoryView,
    MemberRowView, MembersView, render_member_detail_page, render_member_editor_page,
    render_members_page,
};
pub mod pages_friend;
pub use pages_friend::{
    FriendFrontMemberView, FriendFrontView, FriendProfileView, FriendRefusal,
    FriendSharedMemberView, MaintenancePageView, render_friend_profile_page,
    render_friend_refusal_page, render_maintenance_page, render_privacy_policy_page,
};
pub mod pages_front;
pub mod pages_home;
pub use pages_home::{
    HomeFrontView, HomeMemberView, HomeView, PinnedHomeNoteView, RecentNoteView, render_home_page,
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

/// List row with the excerpt the TS page shows when previews are not hidden
/// (`app/(dashboard)/notes/page.tsx`). Callers honoring the hide-previews
/// preference pass `preview: None` so the body never reaches the HTML;
/// opening the title (the detail page) is the tap-to-reveal equivalent.
/// `NoteSummary` stays unchanged so existing constructors keep compiling.
#[derive(Debug, Clone)]
pub struct NoteListItem {
    pub summary: NoteSummary,
    pub preview: Option<String>,
}

impl From<NoteSummary> for NoteListItem {
    fn from(summary: NoteSummary) -> Self {
        Self {
            summary,
            preview: None,
        }
    }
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
    pin_action: &'static str,
    unpin_action: &'static str,
    delete: &'static str,
    pinned: &'static str,
}

fn labels(locale: &str) -> Labels {
    match locale {
        "pt-BR" => Labels {
            lang: "pt-BR",
            notes: "Notas",
            search: "Buscar notas",
            clear: "Limpar busca",
            empty: "Sem notas ainda",
            no_results: "Nenhuma nota corresponde a",
            untitled: "Sem título",
            private: "Privada",
            system: "Visível ao sistema",
            back: "Voltar para notas",
            pin_action: "Fixar no Início",
            unpin_action: "Desafixar do Início",
            delete: "Excluir nota",
            pinned: "Nota fixada",
        },
        "es" => Labels {
            lang: "es",
            notes: "Notas",
            search: "Buscar notas",
            clear: "Limpiar búsqueda",
            empty: "Aún no hay notas",
            no_results: "Ninguna nota coincide con",
            untitled: "Sin título",
            private: "Privada",
            system: "Visible para el sistema",
            back: "Volver a notas",
            pin_action: "Fijar en Inicio",
            unpin_action: "Desfijar de Inicio",
            delete: "Eliminar nota",
            pinned: "Nota fijada",
        },
        _ => Labels {
            lang: "en",
            notes: "Notes",
            search: "Search notes",
            clear: "Clear search",
            empty: "No notes yet",
            no_results: "No notes match",
            untitled: "Untitled",
            private: "Private",
            system: "Visible to system",
            back: "Back to notes",
            pin_action: "Pin to Home",
            unpin_action: "Unpin from Home",
            delete: "Delete note",
            pinned: "Pinned note",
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
                <meta name="referrer" content="same-origin"/>
                <link rel="manifest" href="/manifest.json"/>
                <link rel="apple-touch-icon" href="/icons/apple-touch-icon.png"/>
                <script defer src="/pwa-register.js"></script>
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
    list(
        locale,
        notes.into_iter().map(NoteListItem::from).collect(),
        query,
        false,
        true,
    )
}

pub fn render_editable_notes_page(locale: &str, notes: Vec<NoteSummary>, query: &str) -> String {
    list(
        locale,
        notes.into_iter().map(NoteListItem::from).collect(),
        query,
        true,
        true,
    )
}

/// Editable list with excerpts. When `hide_previews` is true the excerpt is
/// dropped before rendering (titles only), mirroring the TS list keeping
/// previews off; the title link to the detail page reveals the body.
pub fn render_editable_notes_page_with_previews(
    locale: &str,
    notes: Vec<NoteListItem>,
    query: &str,
    hide_previews: bool,
) -> String {
    list(locale, notes, query, true, hide_previews)
}

fn note_path(locale: &str, id: &str) -> String {
    format!(
        "/{locale}/notes/{}",
        utf8_percent_encode(id, PATH_COMPONENT)
    )
}

fn list(
    locale: &str,
    notes: Vec<NoteListItem>,
    query: &str,
    editable: bool,
    hide_previews: bool,
) -> String {
    let copy = labels(locale);
    let path = format!("/{}/notes", copy.lang);
    let searching = !query.trim().is_empty();
    let empty = notes.is_empty();
    let rows = notes
        .into_iter()
        .map(|item| {
            let note = item.summary;
            let href = note_path(copy.lang, &note.id);
            let category = note.category.filter(|v| !v.trim().is_empty());
            // Hidden previews never reach the HTML: only the excerpt the
            // caller kept (and the preference allows) is rendered.
            let preview = if hide_previews {
                None
            } else {
                item.preview.filter(|text| !text.trim().is_empty())
            };
            view! {
                <li>
                    <a class="note-link" href=href>
                        <strong>{title_or_fallback(note.title, copy)}</strong>
                        <span class="metadata">
                            {category.map(|name| view! { <span>{name}</span> })}
                            <span>{if note.is_private { copy.private } else { copy.system }}</span>
                        </span>
                        {preview.map(|text| view! { <p class="preview">{text}</p> })}
                    </a>
                </li>
            }
        })
        .collect_view();
    // With results the clear link stays a quiet reset; on no-results it
    // becomes the primary action of the empty state (TS EmptyState action).
    let reset = (searching && !empty).then(|| view! { <a href=path.clone()>{copy.clear}</a> });
    let empty_message = if searching {
        format!(r#"{} "{}""#, copy.no_results, query.trim())
    } else {
        copy.empty.to_owned()
    };
    let new_path = format!("/{}/notes/new", copy.lang);
    document(
        copy,
        copy.notes,
        view! {
            <header>
              <h1>{copy.notes}</h1>
              {editable.then(|| view! { <a href=new_path.clone()>{forms::create_label(copy)}</a> })}
            </header>
            {(!empty || searching).then(|| view! {
                <form role="search" action=path.clone() method="post">
                    <label for="note-search">{copy.search}</label>
                    <div class="search-row">
                        <input id="note-search" name="q" type="search" value=query.to_owned() autocomplete="off"/>
                        <button>{copy.search}</button>
                    </div>
                </form>
            })}
            {reset}
            {empty.then(|| view! {
                <p class="empty">{empty_message.clone()}</p>
                {searching.then(|| view! { <p><a class="clear-search" href=path.clone()>{copy.clear}</a></p> })}
                {(!searching && editable).then(|| view! { <p><a class="create-first" href=new_path.clone()>{forms::create_label(copy)}</a></p> })}
            })}
            {(!empty).then(|| view! { <ul>{rows}</ul> })}
        },
    )
}

pub fn render_note_page(locale: &str, note: NoteDetail) -> String {
    detail(locale, note, false, None)
}

fn detail(locale: &str, note: NoteDetail, editable: bool, pinned: Option<bool>) -> String {
    let copy = labels(locale);
    let summary = note.summary;
    let base = note_path(copy.lang, &summary.id);
    let is_pinned = pinned.unwrap_or(false);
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
                    {is_pinned.then(|| view! { <span>{copy.pinned}</span> })}
                </p>
                <p class="content">{note.content}</p>
                {editable.then(|| view! { <a href=format!("{base}/edit")>{forms::edit_label(copy)}</a> })}
                {pinned.map(|current| view! {
                    <div class="actions">
                        <form method="post" action=format!("{base}/pin")>
                            <input type="hidden" name="pinned" value={(!current).to_string()}/>
                            <button type="submit">{if current {copy.unpin_action} else {copy.pin_action}}</button>
                        </form>
                        <form method="post" action=format!("{base}/delete")>
                            <button type="submit">{copy.delete}</button>
                        </form>
                    </div>
                })}
            </article>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(preview: Option<&str>) -> NoteListItem {
        NoteListItem {
            summary: NoteSummary {
                id: "n1".into(),
                title: "Júlia".into(),
                category: Some("Hoje".into()),
                is_private: true,
            },
            preview: preview.map(str::to_owned),
        }
    }

    #[test]
    fn hidden_previews_render_titles_only_without_leaking_the_body() {
        let html = render_editable_notes_page_with_previews(
            "pt-BR",
            vec![item(Some("sentinel-body-text"))],
            "",
            true,
        );
        assert!(html.contains("Júlia"), "{html}");
        assert!(html.contains("href=\"/pt-BR/notes/n1\""), "{html}");
        assert!(!html.contains("sentinel-body-text"), "{html}");
    }

    #[test]
    fn shown_previews_escape_the_excerpt_as_text() {
        let html = render_editable_notes_page_with_previews(
            "pt-BR",
            vec![item(Some("<b>trecho</b>"))],
            "",
            false,
        );
        assert!(html.contains("&lt;b&gt;trecho&lt;/b&gt;"), "{html}");
        assert!(!html.contains("<b>trecho</b>"), "{html}");
    }

    #[test]
    fn no_results_make_clear_search_the_primary_action_and_quote_the_query() {
        let html = render_editable_notes_page_with_previews("pt-BR", vec![], "consulta", true);
        assert!(
            html.contains(r#"Nenhuma nota corresponde a "consulta""#),
            "{html}"
        );
        assert!(html.contains("class=\"clear-search\""), "{html}");
        assert!(html.contains("href=\"/pt-BR/notes\""), "{html}");
        assert!(!html.contains("?q="), "{html}");
    }

    #[test]
    fn editable_detail_offers_edit_pin_unpin_delete_and_labels() {
        let detail = NoteDetail {
            summary: NoteSummary {
                id: "n1".into(),
                title: "Título".into(),
                category: Some("Hoje".into()),
                is_private: false,
            },
            content: "corpo".into(),
        };
        let html =
            crate::forms::render_editable_note_page_with_actions("pt-BR", detail.clone(), true);
        assert!(html.contains("href=\"/pt-BR/notes/n1/edit\""), "{html}");
        assert!(html.contains("Editar nota"), "{html}");
        assert!(html.contains("action=\"/pt-BR/notes/n1/pin\""), "{html}");
        assert!(html.contains("name=\"pinned\" value=\"false\""), "{html}");
        assert!(html.contains("Desafixar do Início"), "{html}");
        assert!(html.contains("Nota fixada"), "{html}");
        assert!(html.contains("action=\"/pt-BR/notes/n1/delete\""), "{html}");
        assert!(html.contains("Excluir nota"), "{html}");
        assert!(html.contains("Visível ao sistema"), "{html}");

        let unpinned = crate::forms::render_editable_note_page_with_actions("en", detail, false);
        assert!(unpinned.contains("Pin to Home"), "{unpinned}");
        assert!(
            unpinned.contains("name=\"pinned\" value=\"true\""),
            "{unpinned}"
        );
        assert!(!unpinned.contains("Pinned note"), "{unpinned}");
    }
}
