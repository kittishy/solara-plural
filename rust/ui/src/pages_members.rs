//! SSR members pages mirroring the TS pages under `app/(dashboard)/members`
//! (`page.tsx`, `[id]/page.tsx`, `[id]/edit/page.tsx`, `new/page.tsx` backed
//! by `components/members/MemberEditor.tsx`).
//!
//! The gate is NOT here: the Rust HTTP layer (`pages_members_http`) resolves
//! the session owner before calling these renderers, exactly like
//! `preview.rs` does for notes. These functions only turn already-authorized
//! view data into HTML with the shared `document()` shell and `notes.css`
//! variables; every user-controlled string is a Leptos text/attribute
//! interpolation, which escapes it. Sheets/chips of the TS pages become
//! stacked sections and plain forms (no JavaScript), with the same actions
//! posting to the same store operations.
//!
//! The archive copy below follows the TS archive semantics this slice
//! mirrors: archived members are hidden from the default list/pickers and
//! never shared, while their data and history are kept for a later restore.

use crate::{Labels, document, labels};
use leptos::prelude::*;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

const QUERY_COMPONENT: &AsciiSet = &CONTROLS
    .add(b'/')
    .add(b'%')
    .add(b'?')
    .add(b'#')
    .add(b' ')
    .add(b'\\')
    .add(b'&')
    .add(b'=')
    .add(b'+');

fn enc(id: &str) -> String {
    utf8_percent_encode(id, crate::PATH_COMPONENT).to_string()
}

fn query_enc(value: &str) -> String {
    utf8_percent_encode(value, QUERY_COMPONENT).to_string()
}

fn members_path(lang: &str) -> String {
    format!("/{lang}/members")
}

fn member_path(lang: &str, id: &str) -> String {
    format!("{}/{}", members_path(lang), enc(id))
}

/// A back target is only honoured when it is exactly this locale's members
/// list path (optionally with a query string). Anything else — absolute
/// URLs, other locales, other paths — falls back to the plain list.
fn safe_back_href(href: Option<&str>, lang: &str) -> Option<String> {
    let href = href?;
    let base = members_path(lang);
    let query = href.strip_prefix(&base)?;
    if query.is_empty() {
        return Some(base);
    }
    query
        .strip_prefix('?')
        .filter(|q| !q.is_empty())
        .map(|q| format!("{base}?{q}"))
}

/// Only remote HTTPS images and image data URLs render as `<img>`; anything
/// else (including a hostile stored `javascript:` URL) falls back to initials.
fn safe_avatar_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("data:image/")
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "?".to_owned())
}

#[allow(dead_code)]
struct MemberLabels {
    title: &'static str,
    new_member: &'static str,
    add_member: &'static str,
    search: &'static str,
    search_placeholder: &'static str,
    clear_search: &'static str,
    active_tab: &'static str,
    archived_tab: &'static str,
    no_members: &'static str,
    no_archived: &'static str,
    no_results: &'static str,
    empty_description: &'static str,
    fronting_now: &'static str,
    add_to_front: &'static str,
    remove_from_front: &'static str,
    archived_marker: &'static str,
    edit: &'static str,
    back_to_members: &'static str,
    about: &'static str,
    details: &'static str,
    notes: &'static str,
    front_history: &'static str,
    no_front_history: &'static str,
    checkbox_yes: &'static str,
    checkbox_no: &'static str,
    archive_warning: &'static str,
    archive_action: &'static str,
    restore_warning: &'static str,
    restore_action: &'static str,
    name_label: &'static str,
    pronouns_label: &'static str,
    pronouns_placeholder: &'static str,
    role_label: &'static str,
    role_placeholder: &'static str,
    description_label: &'static str,
    color_label: &'static str,
    avatar_url_label: &'static str,
    avatar_hint: &'static str,
    tags_label: &'static str,
    tags_hint: &'static str,
    tag_placeholder: &'static str,
    custom_fields: &'static str,
    not_defined: &'static str,
    create_member: &'static str,
    save_changes: &'static str,
    delete_label: &'static str,
    confirm_delete_desc: &'static str,
    name_required: &'static str,
}

fn member_labels(copy: Labels) -> MemberLabels {
    match copy.lang {
        "pt-BR" => MemberLabels {
            title: "Membros",
            new_member: "Novo membro",
            add_member: "Adicionar membro",
            search: "Buscar",
            search_placeholder: "Buscar membro...",
            clear_search: "Limpar busca",
            active_tab: "Ativos",
            archived_tab: "Arquivados",
            no_members: "Sem membros ainda",
            no_archived: "Sem membros arquivados ainda",
            no_results: "Nenhum membro encontrado",
            empty_description: "Adicione as pessoas que compartilham o seu sistema. Cada uma ganha seu próprio espaço aqui.",
            fronting_now: "Na frente agora",
            add_to_front: "Adicionar {name} à frente",
            remove_from_front: "Remover {name} da frente",
            archived_marker: "Arquivado",
            edit: "Editar",
            back_to_members: "Voltar para membros",
            about: "Sobre",
            details: "Detalhes",
            notes: "Notas",
            front_history: "Histórico de frente",
            no_front_history: "Sem histórico de frente ainda",
            checkbox_yes: "Sim",
            checkbox_no: "Não",
            archive_warning: "Arquivar oculta este membro das suas listas e para de compartilhá-lo com amigos. O histórico e os dados são mantidos, e você pode restaurá-lo depois.",
            archive_action: "Arquivar membro",
            restore_warning: "Restaurar torna este membro visível novamente, e as configurações de compartilhamento de antes do arquivamento podem voltar a valer. Confira quem pode ver este membro depois de restaurar.",
            restore_action: "Restaurar membro",
            name_label: "Nome",
            pronouns_label: "Pronomes",
            pronouns_placeholder: "ela/dela, ele/dele, they/them...",
            role_label: "Papel/função",
            role_placeholder: "protetor, criança interna...",
            description_label: "Descrição",
            color_label: "Cor de destaque",
            avatar_url_label: "URL do avatar",
            avatar_hint: "Cole uma URL HTTPS de imagem ou um data URL de imagem. Deixe vazio para usar as iniciais.",
            tags_label: "Tags",
            tags_hint: "Separe as tags por vírgulas.",
            tag_placeholder: "Adicionar tag...",
            custom_fields: "Campos customizados",
            not_defined: "Não definido",
            create_member: "Criar membro",
            save_changes: "Salvar alterações",
            delete_label: "Excluir membro",
            confirm_delete_desc: "Isso vai excluir permanentemente {name} e todos os dados relacionados. Esta ação não pode ser desfeita.",
            name_required: "Nome é obrigatório",
        },
        "es" => MemberLabels {
            title: "Miembros",
            new_member: "Nuevo miembro",
            add_member: "Añadir miembro",
            search: "Buscar",
            search_placeholder: "Buscar miembro...",
            clear_search: "Borrar búsqueda",
            active_tab: "Activos",
            archived_tab: "Archivados",
            no_members: "Sin miembros todavía",
            no_archived: "Sin miembros archivados todavía",
            no_results: "No se encontraron miembros",
            empty_description: "Agrega a las personas que comparten tu sistema. Cada una tiene su propio espacio aquí.",
            fronting_now: "Al frente ahora",
            add_to_front: "Añadir a {name} al frente",
            remove_from_front: "Quitar a {name} del frente",
            archived_marker: "Archivado",
            edit: "Editar",
            back_to_members: "Volver a miembros",
            about: "Acerca de",
            details: "Detalles",
            notes: "Notas",
            front_history: "Historial de frente",
            no_front_history: "Sin historial de frente todavía",
            checkbox_yes: "Sí",
            checkbox_no: "No",
            archive_warning: "Archivar oculta a este miembro de tus listas y deja de compartirlo con amistades. El historial y los datos se conservan, y puedes restaurarlo después.",
            archive_action: "Archivar miembro",
            restore_warning: "Restaurar vuelve a hacer visible a este miembro, y la configuración para compartir de antes del archivado puede volver a aplicarse. Revisa quién puede ver a este miembro después de restaurarlo.",
            restore_action: "Restaurar miembro",
            name_label: "Nombre",
            pronouns_label: "Pronombres",
            pronouns_placeholder: "ella/de ella, él/de él, they/them...",
            role_label: "Rol",
            role_placeholder: "protector, niño interior...",
            description_label: "Descripción",
            color_label: "Color de acento",
            avatar_url_label: "URL del avatar",
            avatar_hint: "Pega una URL HTTPS de imagen o una URL de datos de imagen. Déjalo vacío para usar las iniciales.",
            tags_label: "Etiquetas",
            tags_hint: "Separa las etiquetas con comas.",
            tag_placeholder: "Añadir etiqueta...",
            custom_fields: "Campos personalizados",
            not_defined: "Sin definir",
            create_member: "Crear miembro",
            save_changes: "Guardar cambios",
            delete_label: "Eliminar miembro",
            confirm_delete_desc: "Esto eliminará permanentemente a {name} y todos sus datos. Esta acción no se puede deshacer.",
            name_required: "El nombre es obligatorio",
        },
        _ => MemberLabels {
            title: "Members",
            new_member: "New member",
            add_member: "Add member",
            search: "Search",
            search_placeholder: "Search member...",
            clear_search: "Clear search",
            active_tab: "Active",
            archived_tab: "Archived",
            no_members: "No members yet",
            no_archived: "No archived members yet",
            no_results: "No members found",
            empty_description: "Add the people who share your system. Each one gets their own space here.",
            fronting_now: "Fronting now",
            add_to_front: "Add {name} to front",
            remove_from_front: "Remove {name} from front",
            archived_marker: "Archived",
            edit: "Edit",
            back_to_members: "Back to members",
            about: "About",
            details: "Details",
            notes: "Notes",
            front_history: "Front history",
            no_front_history: "No front history yet",
            checkbox_yes: "Yes",
            checkbox_no: "No",
            archive_warning: "Archiving hides this member from your lists and stops sharing them with friends. Their history and data are kept, and you can restore them later.",
            archive_action: "Archive member",
            restore_warning: "Restoring makes this member visible again, and the sharing settings from before archiving may apply again. Review who can see this member after restoring.",
            restore_action: "Restore member",
            name_label: "Name",
            pronouns_label: "Pronouns",
            pronouns_placeholder: "she/her, he/him, they/them...",
            role_label: "Role",
            role_placeholder: "protector, inner child...",
            description_label: "Description",
            color_label: "Accent color",
            avatar_url_label: "Avatar URL",
            avatar_hint: "Paste an HTTPS image URL or an image data URL. Leave empty for initials.",
            tags_label: "Tags",
            tags_hint: "Separate tags with commas.",
            tag_placeholder: "Add tag...",
            custom_fields: "Custom fields",
            not_defined: "Not defined",
            create_member: "Create member",
            save_changes: "Save changes",
            delete_label: "Delete member",
            confirm_delete_desc: "This will permanently delete {name} and all related data. This action cannot be undone.",
            name_required: "Name is required",
        },
    }
}

fn tab_href(lang: &str, query: &str, archived: bool) -> String {
    let base = members_path(lang);
    let mut href = base;
    let mut params: Vec<String> = Vec::new();
    if !query.is_empty() {
        params.push(format!("q={}", query_enc(query)));
    }
    if archived {
        params.push("archived=1".to_owned());
    }
    if !params.is_empty() {
        href.push('?');
        href.push_str(&params.join("&"));
    }
    href
}

// ---------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRowView {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub role: Option<String>,
    pub tags: Vec<String>,
    pub color: Option<String>,
    pub avatar_url: Option<String>,
    pub is_archived: bool,
    pub is_fronting: bool,
}

/// Already filtered by the caller (archived tab + accent-insensitive search,
/// like the TS `useMemo` over the active members).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembersView {
    pub members: Vec<MemberRowView>,
    pub query: String,
    pub archived_tab: bool,
    pub error: Option<String>,
}

pub fn render_members_page(locale: &str, view: &MembersView) -> String {
    let copy = labels(locale);
    let m = member_labels(copy);
    let lang = copy.lang;
    let path = members_path(lang);
    let searching = !view.query.trim().is_empty();
    let active_href = tab_href(lang, &view.query, false);
    let archived_href = tab_href(lang, &view.query, true);
    let new_href = format!("{path}/new");

    let rows = view
        .members
        .iter()
        .map(|member| {
            let href = member_path(lang, &member.id);
            let avatar = match member.avatar_url.as_deref().filter(|u| safe_avatar_url(u)) {
                Some(url) => view! { <img src=url.to_owned() alt=member.name.clone() width="44" height="44"/> }.into_any(),
                None => view! { <span>{initial(&member.name)}</span> }.into_any(),
            };
            let metadata = {
                let pronouns = member.pronouns.clone().filter(|v| !v.trim().is_empty());
                let role = member.role.clone().filter(|v| !v.trim().is_empty());
                let tags = (!member.tags.is_empty()).then(|| {
                    view! { <span>{member.tags.join(", ")}</span> }
                });
                view! {
                    <span class="metadata">
                        {pronouns.map(|v| view! { <span>{v}</span> })}
                        {role.map(|v| view! { <span>{v}</span> })}
                        {tags}
                        {member.is_archived.then(|| view! { <span>{m.archived_marker}</span> })}
                        {member.is_fronting.then(|| view! { <span>{m.fronting_now}</span> })}
                    </span>
                }
            };
            // Archived members are excluded from pickers/list default and
            // get no front toggle (mirrors the active-only toggle in TS).
            let front_form = (!member.is_archived).then(|| {
                let action = format!("{}/front-toggle", member_path(lang, &member.id));
                let label = if member.is_fronting {
                    m.remove_from_front.replace("{name}", &member.name)
                } else {
                    m.add_to_front.replace("{name}", &member.name)
                };
                let symbol = if member.is_fronting { "−" } else { "+" };
                let query_field = searching.then(|| {
                    view! { <input type="hidden" name="q" value=view.query.clone()/> }
                });
                view! {
                    <form method="post" action=action>
                        {query_field}
                        <button type="submit" aria-label=label>{symbol}</button>
                    </form>
                }
            });
            view! {
                <li>
                    <a class="note-link" href=href>
                        <strong>{member.name.clone()}</strong>
                        {avatar}
                        {metadata}
                    </a>
                    {front_form}
                </li>
            }
        })
        .collect_view();

    let empty_text = if searching {
        m.no_results
    } else if view.archived_tab {
        m.no_archived
    } else {
        m.no_members
    };
    let empty_description = (!searching && !view.archived_tab).then(|| {
        view! { <p class="metadata"><span>{m.empty_description}</span></p> }
    });
    let reset = searching.then(|| {
        let href = tab_href(lang, "", view.archived_tab);
        view! { <p><a href=href>{m.clear_search}</a></p> }
    });

    document(
        copy,
        m.title,
        view! {
            <header>
                <h1>{m.title}</h1>
                <a href=new_href>{m.add_member}</a>
            </header>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <p>
                <a href=active_href aria-current=if view.archived_tab { None } else { Some("true") }>{m.active_tab}</a>
                {" · "}
                <a href=archived_href aria-current=if view.archived_tab { Some("true") } else { None }>{m.archived_tab}</a>
            </p>
            <form role="search" action=path.clone() method="get">
                <label for="member-search">{m.search_placeholder}</label>
                <div class="search-row">
                    <input id="member-search" name="q" type="search" value=view.query.clone() autocomplete="off"/>
                    {view.archived_tab.then(|| view! { <input type="hidden" name="archived" value="1"/> })}
                    <button type="submit">{m.search}</button>
                </div>
            </form>
            {reset}
            {if view.members.is_empty() {
                view! { <p class="empty">{empty_text}</p> }.into_any()
            } else {
                view! { <ul>{rows}</ul> }.into_any()
            }}
            {empty_description}
        },
    )
}

// ---------------------------------------------------------------------------
// Shared custom-field views
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldOptionView {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub field_type: String,
    pub options: Vec<CustomFieldOptionView>,
}

fn custom_value<'a>(values: &'a [(String, String)], field_id: &str) -> Option<&'a str> {
    values
        .iter()
        .find(|(id, _)| id == field_id)
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
}

// ---------------------------------------------------------------------------
// Detail
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberHistoryView {
    pub started_label: String,
    pub ended_label: Option<String>,
    pub duration_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberDetailView {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    pub is_archived: bool,
    pub is_fronting: bool,
    /// Server-computed members-list URL that preserves the search/archived
    /// filter the user came from (validated same-origin by the handler,
    /// mirroring the TS `BackLink` history behaviour). `None` (or a value
    /// that is not a members-list path for this locale) falls back to the
    /// plain members path.
    pub back_href: Option<String>,
    pub custom_fields: Vec<CustomFieldView>,
    pub custom_values: Vec<(String, String)>,
    pub history: Vec<MemberHistoryView>,
    pub error: Option<String>,
}

pub fn render_member_detail_page(locale: &str, view: &MemberDetailView) -> String {
    let copy = labels(locale);
    let m = member_labels(copy);
    let lang = copy.lang;
    let list_href = safe_back_href(view.back_href.as_deref(), lang)
        .unwrap_or_else(|| members_path(lang).to_owned());
    let edit_href = format!("{}/edit", member_path(lang, &view.id));
    let avatar = match view.avatar_url.as_deref().filter(|u| safe_avatar_url(u)) {
        Some(url) => {
            view! { <img src=url.to_owned() alt=view.name.clone() width="112" height="112"/> }
                .into_any()
        }
        None => view! { <span>{initial(&view.name)}</span> }.into_any(),
    };
    let pronouns = view
        .pronouns
        .clone()
        .filter(|v| !v.trim().is_empty())
        .map(|v| view! { <p class="metadata"><span>{v}</span></p> });
    let fronting = view
        .is_fronting
        .then(|| view! { <p><span>{m.fronting_now}</span></p> });
    let archived_marker = view
        .is_archived
        .then(|| view! { <p><span>{m.archived_marker}</span></p> });
    let role = view
        .role
        .clone()
        .filter(|v| !v.trim().is_empty())
        .map(|v| view! { <p class="metadata"><span>{v}</span></p> });
    let tags = (!view.tags.is_empty()).then(|| {
        let items = view
            .tags
            .iter()
            .map(|tag| view! { <span>{tag.clone()}</span> })
            .collect_view();
        view! { <p class="metadata">{items}</p> }
    });
    let description = view
        .description
        .clone()
        .filter(|v| !v.trim().is_empty())
        .map(|text| {
            view! {
                <h2>{m.about}</h2>
                <p class="content">{text}</p>
            }
        });

    let detail_rows = view
        .custom_fields
        .iter()
        .filter_map(|field| {
            let raw = custom_value(&view.custom_values, &field.id)?;
            let display = match field.field_type.as_str() {
                "checkbox" => {
                    if raw == "true" {
                        m.checkbox_yes
                    } else {
                        m.checkbox_no
                    }
                }
                "select" => field
                    .options
                    .iter()
                    .find(|o| o.value == raw)
                    .map(|o| o.label.as_str())
                    .unwrap_or(raw),
                _ => raw,
            };
            Some(view! {
                <li>
                    <strong>{field.name.clone()}</strong>
                    <span class="metadata"><span>{display.to_owned()}</span></span>
                </li>
            })
        })
        .collect_view();
    let has_details = view
        .custom_fields
        .iter()
        .any(|f| custom_value(&view.custom_values, &f.id).is_some());
    let details = has_details.then(|| {
        view! {
            <h2>{m.details}</h2>
            <ul>{detail_rows}</ul>
        }
    });

    let notes = view
        .notes
        .clone()
        .filter(|v| !v.trim().is_empty())
        .map(|text| {
            view! {
                <h2>{m.notes}</h2>
                <p class="content">{text}</p>
            }
        });

    let history_rows = view
        .history
        .iter()
        .map(|entry| {
            let range = match &entry.ended_label {
                Some(ended) => format!("{} → {}", entry.started_label, ended),
                None => entry.started_label.clone(),
            };
            let duration = entry
                .duration_label
                .clone()
                .map(|d| view! { <span class="metadata"><span>{d}</span></span> });
            view! {
                <li>
                    <span>{range}</span>
                    {duration}
                </li>
            }
        })
        .collect_view();
    let history = if view.history.is_empty() {
        view! { <p class="empty">{m.no_front_history}</p> }.into_any()
    } else {
        view! { <ul>{history_rows}</ul> }.into_any()
    };

    let (warning, action_label) = if view.is_archived {
        (m.restore_warning, m.restore_action)
    } else {
        (m.archive_warning, m.archive_action)
    };
    let archive_action = if view.is_archived {
        format!("{}/unarchive", member_path(lang, &view.id))
    } else {
        format!("{}/archive", member_path(lang, &view.id))
    };

    document(
        copy,
        m.title,
        view! {
            <p><a href=list_href>{m.back_to_members}</a></p>
            <p><a href=edit_href>{m.edit}</a></p>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <article>
                <p>{avatar}</p>
                <h1>{view.name.clone()}</h1>
                {pronouns}
                {fronting}
                {archived_marker}
                {role}
                {tags}
                {description}
                {details}
                {notes}
                <h2>{m.front_history}</h2>
                {history}
                <section>
                    <p>{warning}</p>
                    <form method="post" action=archive_action>
                        <button type="submit">{action_label}</button>
                    </form>
                </section>
            </article>
        },
    )
}

// ---------------------------------------------------------------------------
// Editor (new + edit share `MemberEditor` in TS)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberEditorView {
    pub member_id: Option<String>,
    pub name: String,
    pub pronouns: String,
    pub description: String,
    pub role: String,
    pub color: String,
    pub avatar_url: String,
    /// Comma-separated tags, as submitted by the SSR form (TS uses chips).
    pub tags_text: String,
    pub custom_fields: Vec<CustomFieldView>,
    pub custom_values: Vec<(String, String)>,
    pub error: Option<String>,
}

impl Default for MemberEditorView {
    fn default() -> Self {
        Self {
            member_id: None,
            name: String::new(),
            pronouns: String::new(),
            description: String::new(),
            role: String::new(),
            color: "#8B5CF6".to_owned(),
            avatar_url: String::new(),
            tags_text: String::new(),
            custom_fields: Vec::new(),
            custom_values: Vec::new(),
            error: None,
        }
    }
}

fn custom_input(field: &CustomFieldView, value: &str, m: &MemberLabels) -> AnyView {
    let input_id = format!("cf-{}", field.id);
    let input_name = format!("custom_{}", field.id);
    let description = field
        .description
        .clone()
        .filter(|v| !v.trim().is_empty())
        .map(|text| view! { <p class="metadata"><span>{text}</span></p> });
    let control = match field.field_type.as_str() {
        "long_text" => {
            view! { <textarea id=input_id.clone() name=input_name.clone() rows="4" maxlength="4000">{value.to_owned()}</textarea> }.into_any()
        }
        "number" => {
            view! { <input id=input_id.clone() type="number" step="any" name=input_name.clone() value=value.to_owned()/> }.into_any()
        }
        "date" => {
            view! { <input id=input_id.clone() type="date" name=input_name.clone() value=value.to_owned()/> }.into_any()
        }
        "checkbox" => {
            let checked = value == "true";
            let label = if checked { m.checkbox_yes } else { m.checkbox_no };
            view! {
                <label class="toggle">
                    <input id=input_id.clone() type="checkbox" name=input_name.clone() value="true" checked=checked/>
                    <span>{label}</span>
                </label>
            }
            .into_any()
        }
        "select" => {
            let empty_value = String::new();
            let mut opts = vec![
                view! { <option value=empty_value selected=value.is_empty()>{format!("— {} —", m.not_defined)}</option> },
            ];
            for option in &field.options {
                opts.push(
                    view! { <option value=option.value.clone() selected=option.value == value>{option.label.clone()}</option> },
                );
            }
            view! { <select id=input_id.clone() name=input_name.clone()>{opts}</select> }.into_any()
        }
        _ => {
            view! { <input id=input_id.clone() type="text" name=input_name.clone() value=value.to_owned() maxlength="500"/> }.into_any()
        }
    };
    view! {
        <div>
            <label for=input_id>{field.name.clone()}</label>
            {control}
            {description}
        </div>
    }
    .into_any()
}

pub fn render_member_editor_page(locale: &str, view: &MemberEditorView) -> String {
    let copy = labels(locale);
    let m = member_labels(copy);
    let lang = copy.lang;
    let is_new = view.member_id.is_none();
    let back_href = match &view.member_id {
        Some(id) => member_path(lang, id),
        None => members_path(lang),
    };
    let action = match &view.member_id {
        Some(id) => format!("{}/edit", member_path(lang, id)),
        None => format!("{}/new", members_path(lang)),
    };
    let heading = if is_new { m.new_member } else { m.edit };
    let submit_label = if is_new {
        m.create_member
    } else {
        m.save_changes
    };

    let custom_section = (!view.custom_fields.is_empty()).then(|| {
        let inputs = view
            .custom_fields
            .iter()
            .map(|field| {
                let value = custom_value(&view.custom_values, &field.id).unwrap_or("");
                custom_input(field, value, &m)
            })
            .collect_view();
        view! {
            <h2>{m.custom_fields}</h2>
            {inputs}
        }
    });

    let delete_section = view.member_id.as_ref().map(|id| {
        let delete_action = format!("{}/delete", member_path(lang, id));
        let confirm = m.confirm_delete_desc.replace("{name}", &view.name);
        view! {
            <section>
                <p>{confirm}</p>
                <form method="post" action=delete_action>
                    <button type="submit">{m.delete_label}</button>
                </form>
            </section>
        }
    });

    document(
        copy,
        if is_new { m.new_member } else { m.edit },
        view! {
            <p><a href=back_href>{m.back_to_members}</a></p>
            <h1>{heading}</h1>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <form class="editor" method="post" action=action>
                <label for="member-name">{format!("{} *", m.name_label)}</label>
                <input id="member-name" name="name" type="text" required maxlength="80" value=view.name.clone()/>
                <label for="member-pronouns">{m.pronouns_label}</label>
                <input id="member-pronouns" name="pronouns" type="text" maxlength="60" placeholder=m.pronouns_placeholder value=view.pronouns.clone()/>
                <label for="member-role">{m.role_label}</label>
                <input id="member-role" name="role" type="text" maxlength="80" placeholder=m.role_placeholder value=view.role.clone()/>
                <label for="member-description">{m.description_label}</label>
                <textarea id="member-description" name="description" rows="4" maxlength="2000">{view.description.clone()}</textarea>
                <label for="member-color">{m.color_label}</label>
                <input id="member-color" name="color" type="text" maxlength="32" value=view.color.clone()/>
                <label for="member-avatar">{m.avatar_url_label}</label>
                <input id="member-avatar" name="avatarUrl" type="text" value=view.avatar_url.clone()/>
                <p class="metadata"><span>{m.avatar_hint}</span></p>
                <label for="member-tags">{m.tags_label}</label>
                <input id="member-tags" name="tags" type="text" placeholder=m.tag_placeholder value=view.tags_text.clone()/>
                <p class="metadata"><span>{m.tags_hint}</span></p>
                {custom_section}
                <button type="submit">{submit_label}</button>
            </form>
            {delete_section}
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, archived: bool, fronting: bool) -> MemberRowView {
        MemberRowView {
            id: format!("id-{name}"),
            name: name.to_owned(),
            pronouns: Some("she/her".to_owned()),
            role: None,
            tags: vec!["calm".to_owned()],
            color: Some("#aabbcc".to_owned()),
            avatar_url: None,
            is_archived: archived,
            is_fronting: fronting,
        }
    }

    #[test]
    fn list_renders_localized_search_tabs_and_front_toggle_only_for_active() {
        let view = MembersView {
            members: vec![row("José", false, true), row("Old", true, false)],
            query: "jose".to_owned(),
            archived_tab: false,
            error: None,
        };
        let html = render_members_page("pt-BR", &view);
        assert!(html.contains("Membros"), "{html}");
        assert!(html.contains("Buscar membro..."), "{html}");
        assert!(html.contains("Ativos"), "{html}");
        assert!(html.contains("Arquivados"), "{html}");
        assert!(html.contains("Remover José da frente"), "{html}");
        assert!(
            html.contains("/pt-BR/members/id-Jos%C3%A9/front-toggle"),
            "{html}"
        );
        // Archived rows (archived tab data) get no front toggle form.
        assert!(!html.contains("id-Old/front-toggle"), "{html}");
        assert!(html.contains("Arquivado"), "{html}");
    }

    #[test]
    fn list_escapes_member_text_and_attributes() {
        let mut member = row("<script>alert(1)</script>", false, false);
        member.pronouns = Some("\"><img src=x onerror=alert(1)>".to_owned());
        let view = MembersView {
            members: vec![member],
            query: String::new(),
            archived_tab: false,
            error: None,
        };
        let html = render_members_page("en", &view);
        assert!(!html.contains("<script>alert(1)</script>"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(!html.contains("onerror=alert(1)>"), "{html}");
    }

    #[test]
    fn list_empty_states_differ_for_search_and_archived_tab() {
        let searching = MembersView {
            members: Vec::new(),
            query: "zzz".to_owned(),
            archived_tab: false,
            error: None,
        };
        let html = render_members_page("es", &searching);
        assert!(html.contains("No se encontraron miembros"), "{html}");

        let archived = MembersView {
            archived_tab: true,
            ..searching.clone()
        };
        // archived + empty query shows the archived empty copy
        let archived = MembersView {
            query: String::new(),
            ..archived
        };
        let html = render_members_page("pt-BR", &archived);
        assert!(html.contains("Sem membros arquivados ainda"), "{html}");
    }

    fn detail(archived: bool) -> MemberDetailView {
        MemberDetailView {
            id: "m1".to_owned(),
            name: "<b>Ana</b>".to_owned(),
            pronouns: Some("she/her".to_owned()),
            avatar_url: Some("javascript:alert(1)".to_owned()),
            description: Some("About <i>me</i>".to_owned()),
            color: Some("red; background:url(x)".to_owned()),
            role: Some("host".to_owned()),
            tags: vec!["calm".to_owned()],
            notes: Some("private notes".to_owned()),
            is_archived: archived,
            is_fronting: !archived,
            back_href: None,
            custom_fields: vec![
                CustomFieldView {
                    id: "f1".to_owned(),
                    name: "Mood".to_owned(),
                    description: None,
                    field_type: "select".to_owned(),
                    options: vec![CustomFieldOptionView {
                        label: "Calm".to_owned(),
                        value: "calm".to_owned(),
                    }],
                },
                CustomFieldView {
                    id: "f2".to_owned(),
                    name: "Gifted".to_owned(),
                    description: None,
                    field_type: "checkbox".to_owned(),
                    options: Vec::new(),
                },
            ],
            custom_values: vec![
                ("f1".to_owned(), "calm".to_owned()),
                ("f2".to_owned(), "false".to_owned()),
            ],
            history: vec![MemberHistoryView {
                started_label: "2026-01-01 10:00".to_owned(),
                ended_label: Some("2026-01-01 12:30".to_owned()),
                duration_label: Some("2h 30m".to_owned()),
            }],
            error: None,
        }
    }

    #[test]
    fn detail_renders_archive_warning_custom_values_and_escapes() {
        let html = render_member_detail_page("en", &detail(false));
        assert!(html.contains("Fronting now"), "{html}");
        assert!(html.contains("&lt;b&gt;Ana&lt;/b&gt;"), "{html}");
        assert!(!html.contains("<b>Ana</b>"), "{html}");
        // Unsafe avatar URL and colour never reach src/style attributes.
        assert!(!html.contains("javascript:alert(1)"), "{html}");
        assert!(!html.contains("background:url(x)"), "{html}");
        assert!(html.contains("Calm"), "{html}");
        assert!(html.contains(">No<"), "{html}");
        assert!(html.contains("private notes"), "{html}");
        assert!(
            html.contains("2026-01-01 10:00 → 2026-01-01 12:30"),
            "{html}"
        );
        assert!(html.contains("2h 30m"), "{html}");
        assert!(html.contains("/en/members/m1/archive"), "{html}");
        assert!(html.contains("stops sharing them with friends"), "{html}");
    }

    #[test]
    fn detail_back_link_preserves_validated_filter_and_rejects_foreign_targets() {
        let mut view = detail(false);
        view.back_href = Some("/en/members?q=ana&archived=1".to_owned());
        let html = render_member_detail_page("en", &view);
        assert!(
            html.contains("href=\"/en/members?q=ana&amp;archived=1\""),
            "{html}"
        );
        // Absolute/foreign/other-locale targets never become the back href.
        for hostile in [
            "https://evil.example/en/members?q=ana",
            "javascript:alert(1)",
            "/pt-BR/members?q=ana",
            "/en/members/m1?q=ana",
            "/en/membersXYZ?q=ana",
        ] {
            view.back_href = Some(hostile.to_owned());
            let html = render_member_detail_page("en", &view);
            assert!(
                html.contains("href=\"/en/members\""),
                "hostile {hostile} must fall back to plain list: {html}"
            );
            assert!(!html.contains(hostile), "{html}");
        }
    }

    #[test]
    fn detail_archived_shows_restore_sharing_warning_in_portuguese() {
        let html = render_member_detail_page("pt-BR", &detail(true));
        assert!(html.contains("Arquivado"), "{html}");
        assert!(html.contains("/pt-BR/members/m1/unarchive"), "{html}");
        assert!(
            html.contains("configurações de compartilhamento de antes do arquivamento"),
            "{html}"
        );
        assert!(html.contains("Editar"), "{html}");
    }

    #[test]
    fn editor_renders_custom_inputs_selected_and_localized_submit() {
        let view = MemberEditorView {
            member_id: Some("m1".to_owned()),
            name: "Ana".to_owned(),
            custom_fields: vec![
                CustomFieldView {
                    id: "f1".to_owned(),
                    name: "Mood".to_owned(),
                    description: Some("How today feels".to_owned()),
                    field_type: "select".to_owned(),
                    options: vec![
                        CustomFieldOptionView {
                            label: "Calm".to_owned(),
                            value: "calm".to_owned(),
                        },
                        CustomFieldOptionView {
                            label: "Brave".to_owned(),
                            value: "brave".to_owned(),
                        },
                    ],
                },
                CustomFieldView {
                    id: "f2".to_owned(),
                    name: "Gifted".to_owned(),
                    description: None,
                    field_type: "checkbox".to_owned(),
                    options: Vec::new(),
                },
            ],
            custom_values: vec![("f1".to_owned(), "brave".to_owned())],
            ..MemberEditorView::default()
        };
        let html = render_member_editor_page("es", &view);
        assert!(html.contains("Guardar cambios"), "{html}");
        assert!(html.contains("name=\"custom_f1\""), "{html}");
        assert!(html.contains("value=\"brave\" selected"), "{html}");
        assert!(html.contains("name=\"custom_f2\""), "{html}");
        assert!(!html.contains("checked"), "{html}");
        assert!(html.contains("Eliminar miembro"), "{html}");
        // The editor never renders a notes input: absent `notes` preserves
        // the stored value on update (TS MemberEditor parity).
        assert!(!html.contains("name=\"notes\""), "{html}");
    }

    #[test]
    fn editor_new_member_defaults_and_no_delete_form() {
        let html = render_member_editor_page("pt-BR", &MemberEditorView::default());
        assert!(html.contains("Novo membro"), "{html}");
        assert!(html.contains("Criar membro"), "{html}");
        assert!(html.contains("value=\"#8B5CF6\""), "{html}");
        assert!(!html.contains("/delete"), "{html}");
    }
}
