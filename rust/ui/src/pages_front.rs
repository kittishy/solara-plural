//! SSR front + front-history pages mirroring the TS pages under
//! `app/(dashboard)/front/page.tsx` and `app/(dashboard)/front/history/page.tsx`.
//!
//! The gate is NOT here: the Rust HTTP layer (`pages_front_http`) resolves
//! the session owner before calling these renderers, exactly like
//! `preview.rs` does for notes. These functions only turn
//! already-authorized view data into HTML with the shared `document()`
//! shell and `notes.css` variables; every user-controlled string is a
//! Leptos text/attribute interpolation, which escapes it.
//!
//! Without JavaScript the TS bottom sheets become plain stacked forms:
//! the front editor is a single form (member checkboxes + one role select
//! per member + note) carrying the CAS expectation the TS draft holds
//! (`expectedFrontId` / `expectedFrontSignature` from
//! `lib/front-draft-base.ts`) as hidden fields, and each history entry
//! carries its retroactive edit form inside a `<details>`.
//!
//! Two external 'self' scripts progressively enhance these pages without
//! changing the server contract: `/front-history-tz.js` converts the
//! history datetime-local inputs between UTC wall values (server) and the
//! browser's local wall time (TS device-local inputs), and
//! `/front-draft.js` persists the editor draft to sessionStorage on submit
//! so a draft typed before a failed/offline submit can be retried without
//! retyping. Without JavaScript both degrade to the plain SSR behaviour.

use crate::{Labels, document, labels};
use leptos::prelude::*;
use percent_encoding::utf8_percent_encode;
use std::collections::BTreeMap;

fn enc(id: &str) -> String {
    utf8_percent_encode(id, crate::PATH_COMPONENT).to_string()
}

fn front_path(lang: &str) -> String {
    format!("/{lang}/front")
}

fn history_path(lang: &str) -> String {
    format!("{}/history", front_path(lang))
}

/// TS `TIER_ORDER` (`lib/front.ts`): presentation order in the pickers.
const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];

struct FrontLabels {
    title: &'static str,
    now: &'static str,
    no_one_fronting: &'static str,
    start_front_cta: &'static str,
    end_all: &'static str,
    edit_front: &'static str,
    start_front: &'static str,
    save_changes: &'static str,
    members: &'static str,
    no_members: &'static str,
    create_member_first: &'static str,
    selected: &'static str,
    selected_plural: &'static str,
    note: &'static str,
    note_placeholder: &'static str,
    no_role: &'static str,
    role_for: &'static str,
    fronting: &'static str,
    since_time: &'static str,
    set_role: &'static str,
    history: &'static str,
    see_all: &'static str,
    no_history: &'static str,
    history_empty_desc: &'static str,
    add_entry: &'static str,
    edit_entry: &'static str,
    start_time: &'static str,
    end_time: &'static str,
    save: &'static str,
    load_latest: &'static str,
    no_member_selected: &'static str,
    draft_conflict: &'static str,
    edit_conflict: &'static str,
    save_error: &'static str,
    end_error: &'static str,
    end_before_start: &'static str,
    entry_not_found: &'static str,
    tiers: [&'static str; 5],
    back_to_front: &'static str,
}

fn front_labels(copy: Labels) -> FrontLabels {
    match copy.lang {
        "pt-BR" => FrontLabels {
            title: "Frente",
            now: "Agora",
            no_one_fronting: "Ninguém na frente agora",
            start_front_cta: "Iniciar frente",
            end_all: "Encerrar tudo",
            edit_front: "Editar frente",
            start_front: "Iniciar front",
            save_changes: "Salvar alterações",
            members: "Membros",
            no_members: "Sem membros ainda",
            create_member_first: "Crie um membro primeiro",
            selected: "{n} membro selecionado",
            selected_plural: "{n} membros selecionados",
            note: "Anotação",
            note_placeholder: "Adicione contexto para esta sessão de front...",
            no_role: "Sem função",
            role_for: "Função — {name}",
            fronting: "Em frente",
            since_time: "desde {time}",
            set_role: "Definir função",
            history: "Histórico",
            see_all: "Ver tudo",
            no_history: "Sem histórico ainda",
            history_empty_desc: "Suas sessões de front anteriores vão aparecer aqui. Adicione uma para preencher as lacunas.",
            add_entry: "Adicionar entrada",
            edit_entry: "Editar entrada",
            start_time: "Início",
            end_time: "Fim",
            save: "Salvar",
            load_latest: "Carregar frente atual",
            no_member_selected: "Selecione pelo menos um membro.",
            draft_conflict: "A frente mudou em outro dispositivo. Seu rascunho continua aqui. Carregar a frente atual substitui este rascunho.",
            edit_conflict: "O front mudou em outro dispositivo. A versão mais recente foi carregada; confira e tente de novo.",
            save_error: "Não foi possível salvar a sessão de front. Tente de novo.",
            end_error: "Não foi possível encerrar o front. Tente de novo.",
            end_before_start: "O horário de término deve ser após o início.",
            entry_not_found: "Entrada de front não encontrada",
            tiers: [
                "Primário",
                "Co-front",
                "Co-consciente",
                "Em segundo plano",
                "Convidado",
            ],
            back_to_front: "Voltar para a frente",
        },
        "es" => FrontLabels {
            title: "Frente",
            now: "Ahora",
            no_one_fronting: "Nadie al frente ahora",
            start_front_cta: "Iniciar frente",
            end_all: "Terminar todo",
            edit_front: "Editar front",
            start_front: "Iniciar front",
            save_changes: "Guardar cambios",
            members: "Miembros",
            no_members: "Sin miembros todavía",
            create_member_first: "Crea un miembro primero",
            selected: "{n} miembro seleccionado",
            selected_plural: "{n} miembros seleccionados",
            note: "Nota",
            note_placeholder: "Añade contexto para esta sesión de front...",
            no_role: "Sin rol",
            role_for: "Rol — {name}",
            fronting: "Al frente",
            since_time: "desde {time}",
            set_role: "Definir rol",
            history: "Historial",
            see_all: "Ver todo",
            no_history: "Sin historial todavía",
            history_empty_desc: "Tus sesiones de front anteriores aparecerán aquí. Agrega una para llenar los huecos.",
            add_entry: "Agregar entrada",
            edit_entry: "Editar entrada",
            start_time: "Inicio",
            end_time: "Fin",
            save: "Guardar",
            load_latest: "Cargar el front actual",
            no_member_selected: "Selecciona al menos un miembro.",
            draft_conflict: "El front cambió en otro dispositivo. Tu borrador sigue aquí. Cargar el front actual reemplaza este borrador.",
            edit_conflict: "El front cambió en otro dispositivo. Se cargó la versión más reciente; revísala e intenta otra vez.",
            save_error: "No se pudo guardar la sesión de front. Intenta otra vez.",
            end_error: "No se pudo terminar el front. Intenta otra vez.",
            end_before_start: "La hora de fin debe ser posterior al inicio.",
            entry_not_found: "Entrada de front no encontrada",
            tiers: [
                "Primario",
                "Co-front",
                "Co-consciente",
                "En segundo plano",
                "Invitado",
            ],
            back_to_front: "Volver al frente",
        },
        _ => FrontLabels {
            title: "Front",
            now: "Now",
            no_one_fronting: "No one fronting right now",
            start_front_cta: "Start front",
            end_all: "End all",
            edit_front: "Edit front",
            start_front: "Start front",
            save_changes: "Save changes",
            members: "Members",
            no_members: "No members yet",
            create_member_first: "Create a member first",
            selected: "{n} member selected",
            selected_plural: "{n} members selected",
            note: "Note",
            note_placeholder: "Add context for this front session...",
            no_role: "No role",
            role_for: "Role — {name}",
            fronting: "Fronting",
            since_time: "since {time}",
            set_role: "Set role",
            history: "History",
            see_all: "See all",
            no_history: "No history yet",
            history_empty_desc: "Your past front sessions will show up here. Add one to fill in the gaps.",
            add_entry: "Add entry",
            edit_entry: "Edit entry",
            start_time: "Start time",
            end_time: "End time",
            save: "Save",
            load_latest: "Load latest Front",
            no_member_selected: "Select at least one member.",
            draft_conflict: "Front changed on another device. Your draft is still here. Loading the latest Front replaces this draft.",
            edit_conflict: "Front changed on another device. The latest version was loaded; review it and try again.",
            save_error: "Could not save front session. Try again.",
            end_error: "Could not end front. Try again.",
            end_before_start: "End time must be after start time.",
            entry_not_found: "Front entry not found",
            tiers: ["Primary", "Co-front", "Co-conscious", "Background", "Guest"],
            back_to_front: "Back to front",
        },
    }
}

/// Leptos does not escape `<textarea>` children, so a stored
/// `</textarea>` would break out of the field. Escape every `<` as an
/// entity; the browser decodes it back to the typed text inside the
/// field, so the round-tripped value is unchanged.
fn textarea_safe(value: &str) -> String {
    value.replace('<', "&lt;")
}

fn tier_label(s: &FrontLabels, tier: &str) -> Option<&'static str> {
    TIERS
        .iter()
        .position(|value| *value == tier)
        .map(|index| s.tiers[index])
}

/// One member available in the editor / history forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMemberView {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
}

/// The active front entry, with its CAS signature (`FrontEntry::signature()`
/// in the store, the TS `createFrontSnapshotSignature`) already computed by
/// the HTTP layer for the hidden end-front field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontCurrentView {
    pub id: String,
    /// Resolved members in entry order (unknown ids are dropped, like the
    /// TS `memberById.get(id)` rendering).
    pub members: Vec<FrontMemberView>,
    pub member_ids: Vec<String>,
    pub member_tiers: BTreeMap<String, String>,
    pub note: Option<String>,
    /// `HH:MM` slice of the stored ISO start instant.
    pub started_label: String,
    /// Stored ISO start instant, for the tz script's local-time label.
    pub started_at: String,
    pub signature: String,
}

/// One ended entry, for the front-page preview and the history list. The
/// `*_label` strings and duration are formatted by the HTTP layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontHistoryEntryView {
    pub id: String,
    pub member_ids: Vec<String>,
    /// Resolved members in entry order (unknown ids are dropped).
    pub members: Vec<FrontMemberView>,
    pub member_tiers: BTreeMap<String, String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub started_label: String,
    pub ended_label: Option<String>,
    pub duration_label: Option<String>,
    pub note: Option<String>,
}

/// Front-page failure surfaced like the TS sheet/toast copy (`front.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontErrorKind {
    NoMember,
    /// TS `front.draftConflict`: the saved draft no longer matches the
    /// server snapshot; the draft stays on screen with a reload path.
    DraftConflict,
    /// TS `front.editConflict`: a quick action lost the CAS race and the
    /// latest version was loaded instead.
    EditConflict,
    SaveError,
    EndError,
}

fn front_error_text(s: &FrontLabels, error: FrontErrorKind) -> &'static str {
    match error {
        FrontErrorKind::NoMember => s.no_member_selected,
        FrontErrorKind::DraftConflict => s.draft_conflict,
        FrontErrorKind::EditConflict => s.edit_conflict,
        FrontErrorKind::SaveError => s.save_error,
        FrontErrorKind::EndError => s.end_error,
    }
}

/// Front page view model. On a plain GET the draft mirrors the current
/// entry (or starts empty with explicit-null CAS expectations, like
/// `captureFrontDraftBase(null)`); on a failed POST the HTTP layer fills
/// the draft with the submitted values and the submitted expectations so
/// the form re-renders exactly what the user typed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontPageView {
    /// Non-archived members for the editor, in display order.
    pub members: Vec<FrontMemberView>,
    pub current: Option<FrontCurrentView>,
    /// Most recent ended entries (TS shows the first 8).
    pub history_preview: Vec<FrontHistoryEntryView>,
    pub draft_member_ids: Vec<String>,
    pub draft_tiers: BTreeMap<String, String>,
    pub draft_note: String,
    pub expected_front_id: Option<String>,
    pub expected_front_signature: Option<String>,
    pub error: Option<FrontErrorKind>,
    /// Session owner's system id, rendered as the hidden `draft_scope` so
    /// `/front-draft.js` binds its sessionStorage key to this account: a
    /// draft typed by account A must never restore into account B's editor
    /// when the same tab changes hands (logout/login). Empty fails closed
    /// (the script persists/restores nothing).
    pub draft_scope: String,
}

/// One checkbox + role-select row per member. The hidden `member_order`
/// field repeats each member id in row order so the HTTP layer can zip
/// the parallel `member_tier` selects back to members deterministically;
/// `member_id` repeats only for checked rows.
fn member_rows(
    members: &[FrontMemberView],
    selected: &[String],
    tiers: &BTreeMap<String, String>,
    s: &FrontLabels,
    id_prefix: &str,
) -> AnyView {
    members
        .iter()
        .enumerate()
        .map(|(index, member)| {
            let is_selected = selected.iter().any(|id| id == &member.id);
            let current_tier = tiers.get(&member.id);
            let role_label = s.role_for.replace("{name}", &member.name);
            let checkbox_id = format!("{id_prefix}-member-{index}");
            let select_id = format!("{id_prefix}-tier-{index}");
            let pronouns = member
                .pronouns
                .clone()
                .filter(|value| !value.trim().is_empty())
                .map(|text| view! { <span class="metadata"><span>{text}</span></span> });
            let option_rows = TIERS
                .iter()
                .zip(s.tiers.iter())
                .map(|(value, label)| {
                    let is_current = current_tier.is_some_and(|tier| tier == value);
                    view! { <option value=*value selected=is_current>{*label}</option> }
                })
                .collect_view();
            let no_role_option = {
                let is_current = current_tier.is_none();
                view! { <option value="" selected=is_current>{s.no_role}</option> }.into_any()
            };
            view! {
                <li>
                    <label class="toggle" for=checkbox_id.clone()>
                        <input type="checkbox" id=checkbox_id.clone() name="member_id" value=member.id.clone() checked=is_selected/>
                        <span>
                            <strong>{member.name.clone()}</strong>
                            {pronouns}
                        </span>
                    </label>
                    <input type="hidden" name="member_order" value=member.id.clone()/>
                    <label for=select_id.clone()>{role_label.clone()}</label>
                    <select id=select_id.clone() name="member_tier" aria-label=role_label>
                        {no_role_option}
                        {option_rows}
                    </select>
                </li>
            }
            .into_any()
        })
        .collect_view()
        .into_any()
}

/// Started→ended labels for one history entry, each carrying its stored
/// ISO instant in `data-utc-instant` so `/front-history-tz.js` can format
/// it in the browser's local timezone (TS `toLocaleString`). Server text
/// (UTC slices) stays as the no-JavaScript fallback.
fn entry_when_view(entry: &FrontHistoryEntryView) -> AnyView {
    let started = view! {
        <span data-utc-instant=entry.started_at.clone() data-instant-format="datetime">{entry.started_label.clone()}</span>
    };
    match (&entry.ended_at, &entry.ended_label) {
        (Some(ended_at), Some(ended_label)) => {
            let ended = view! {
                <span data-utc-instant=ended_at.clone() data-instant-format="datetime">{ended_label.clone()}</span>
            };
            view! { <>{started}{" → "}{ended}</> }.into_any()
        }
        _ => started.into_any(),
    }
}

pub fn render_front_page(locale: &str, view: &FrontPageView) -> String {
    let copy = labels(locale);
    let s = front_labels(copy);
    let lang = copy.lang;
    let path = front_path(lang);

    let load_latest = matches!(
        view.error,
        Some(FrontErrorKind::DraftConflict | FrontErrorKind::EditConflict)
    )
    .then(|| view! { <p><a href=path.clone()>{s.load_latest}</a></p> });

    let end_form = view.current.as_ref().map(|current| {
        let action = format!("{path}/end");
        view! {
            <form method="post" action=action>
                <input type="hidden" name="expected_front_signature" value=current.signature.clone()/>
                <button type="submit">{s.end_all}</button>
            </form>
        }
        .into_any()
    });

    let current_section = match &view.current {
        Some(current) => {
            let rows = current
                .members
                .iter()
                .map(|member| {
                    let tier_text = current
                        .member_tiers
                        .get(&member.id)
                        .and_then(|tier| tier_label(&s, tier))
                        .unwrap_or(s.set_role);
                    let pronouns = member
                        .pronouns
                        .clone()
                        .filter(|value| !value.trim().is_empty())
                        .map(|text| view! { <p class="metadata"><span>{text}</span></p> });
                    view! {
                        <li>
                            <strong>{member.name.clone()}</strong>
                            {pronouns}
                            <p class="metadata"><span>{tier_text}</span><span>{s.fronting}</span></p>
                        </li>
                    }
                })
                .collect_view();
            let since = s.since_time.replace("{time}", &current.started_label);
            let note = current
                .note
                .clone()
                .filter(|value| !value.trim().is_empty())
                .map(|text| view! { <p class="content">{text}</p> });
            view! {
                <ul>{rows}</ul>
                <p class="metadata"><span data-utc-instant=current.started_at.clone() data-instant-format="time">{since}</span></p>
                {note}
            }
            .into_any()
        }
        None => view! {
            <p class="empty">{s.no_one_fronting}</p>
            <p><strong>{s.start_front_cta}</strong></p>
        }
        .into_any(),
    };

    let members_section = if view.members.is_empty() {
        let new_member = format!("/{lang}/members/new");
        view! {
            <p class="empty">{s.no_members}</p>
            <p><a href=new_member>{s.create_member_first}</a></p>
        }
        .into_any()
    } else {
        let rows = member_rows(
            &view.members,
            &view.draft_member_ids,
            &view.draft_tiers,
            &s,
            "front",
        );
        view! { <ul>{rows}</ul> }.into_any()
    };

    let selected_count = if view.draft_member_ids.len() == 1 {
        s.selected
            .replace("{n}", &view.draft_member_ids.len().to_string())
    } else {
        s.selected_plural
            .replace("{n}", &view.draft_member_ids.len().to_string())
    };
    let save_label = if view.expected_front_id.is_some() {
        s.save_changes
    } else {
        s.start_front
    };
    let expected_id = view.expected_front_id.clone().unwrap_or_default();
    let expected_signature = view.expected_front_signature.clone().unwrap_or_default();
    let heading = if view.current.is_some() {
        s.edit_front
    } else {
        s.start_front
    };

    let history_rows = view
        .history_preview
        .iter()
        .map(|entry| {
            let names = entry
                .members
                .iter()
                .map(|member| {
                    let tier = entry
                        .member_tiers
                        .get(&member.id)
                        .and_then(|tier| tier_label(&s, tier));
                    let tier_chip =
                        tier.map(|label| view! { <span>{format!(" ({label})")}</span> });
                    view! { <span>{member.name.clone()}{tier_chip}</span> }
                })
                .collect_view();
            let when = entry_when_view(entry);
            view! {
                <li>
                    <span>{names}</span>
                    <p class="metadata">{when}</p>
                </li>
            }
        })
        .collect_view();

    document(
        copy,
        s.title,
        view! {
            <h1>{s.title}</h1>
            {view.error.map(|error| view! { <p role="alert">{front_error_text(&s, error)}</p> })}
            {load_latest}
            <h2>{s.now}</h2>
            {current_section}
            {end_form}
            <h2>{heading}</h2>
            <form class="editor" method="post" action=path.clone()>
                <input type="hidden" name="draft_scope" value=view.draft_scope.clone()/>
                <input type="hidden" name="expected_front_id" value=expected_id/>
                <input type="hidden" name="expected_front_signature" value=expected_signature/>
                <fieldset>
                    <legend>{s.members} <span class="metadata"><span>{selected_count}</span></span></legend>
                    {members_section}
                </fieldset>
                <label for="front-note">{s.note}</label>
                <textarea id="front-note" name="note" rows="3" maxlength="2000" placeholder=s.note_placeholder>{textarea_safe(&view.draft_note)}</textarea>
                <button type="submit">{save_label}</button>
            </form>
            <h2>{s.history}</h2>
            <p><a href=history_path(lang)>{s.see_all}</a></p>
            {if view.history_preview.is_empty() {
                view! { <p class="empty">{s.no_history}</p> }.into_any()
            } else {
                view! { <ul>{history_rows}</ul> }.into_any()
            }}
            <script defer src="/front-draft.js"></script>
            <script defer src="/front-history-tz.js"></script>
        },
    )
}

/// History-page failure surfaced like the TS form copy (`front.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontHistoryErrorKind {
    NoMember,
    EndBeforeStart,
    SaveError,
    NotFound,
}

fn history_error_text(s: &FrontLabels, error: FrontHistoryErrorKind) -> &'static str {
    match error {
        FrontHistoryErrorKind::NoMember => s.no_member_selected,
        FrontHistoryErrorKind::EndBeforeStart => s.end_before_start,
        FrontHistoryErrorKind::SaveError => s.save_error,
        FrontHistoryErrorKind::NotFound => s.entry_not_found,
    }
}

/// Submitted values for a failed create/update, echoed back into the form
/// exactly as typed (the HTTP layer fills these only on failure).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryDraft {
    pub entry_id: Option<String>,
    pub member_ids: Vec<String>,
    pub member_tiers: BTreeMap<String, String>,
    pub started_at_local: String,
    pub ended_at_local: String,
    pub note: String,
    /// Stored instants the form was rendered from (empty for create);
    /// echoed as hidden fields so an unchanged minute-precision input
    /// keeps the exact stored instant on save.
    pub original_started_at: String,
    pub original_ended_at: String,
}

/// History page view model; `create_draft` also carries the GET defaults
/// (both times = now, like the TS `openNewForm`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontHistoryPageView {
    pub members: Vec<FrontMemberView>,
    pub entries: Vec<FrontHistoryEntryView>,
    pub error: Option<FrontHistoryErrorKind>,
    pub create_draft: HistoryDraft,
    /// Failed update values, when the error came from an edit form.
    pub edit_draft: Option<HistoryDraft>,
}

fn datetime_local_value(iso: &str) -> String {
    iso.chars().take(16).collect()
}

fn history_form(
    s: &FrontLabels,
    action: String,
    members: &[FrontMemberView],
    draft: &HistoryDraft,
    submit_label: &'static str,
    id_prefix: &str,
) -> AnyView {
    let rows = member_rows(
        members,
        &draft.member_ids,
        &draft.member_tiers,
        s,
        id_prefix,
    );
    let members_block = if members.is_empty() {
        view! { <p class="empty">{s.no_members}</p> }.into_any()
    } else {
        view! { <ul>{rows}</ul> }.into_any()
    };
    let start_id = format!("{id_prefix}-start");
    let end_id = format!("{id_prefix}-end");
    let note_id = format!("{id_prefix}-note");
    view! {
        <form class="editor" method="post" action=action>
            <input type="hidden" name="original_started_at" value=draft.original_started_at.clone()/>
            <input type="hidden" name="original_ended_at" value=draft.original_ended_at.clone()/>
            <fieldset>
                <legend>{s.members}</legend>
                {members_block}
            </fieldset>
            <label for=start_id.clone()>{s.start_time}</label>
            <input id=start_id type="datetime-local" name="started_at" value=draft.started_at_local.clone() required/>
            <label for=end_id.clone()>{s.end_time}</label>
            <input id=end_id type="datetime-local" name="ended_at" value=draft.ended_at_local.clone() required/>
            <label for=note_id.clone()>{s.note}</label>
            <input id=note_id type="text" name="note" value=draft.note.clone() maxlength="500" placeholder=s.note_placeholder/>
            <button type="submit">{submit_label}</button>
        </form>
    }
    .into_any()
}

pub fn render_front_history_page(locale: &str, view: &FrontHistoryPageView) -> String {
    let copy = labels(locale);
    let s = front_labels(copy);
    let lang = copy.lang;
    let path = history_path(lang);

    let create_form = history_form(
        &s,
        path.clone(),
        &view.members,
        &view.create_draft,
        s.add_entry,
        "history-new",
    );

    let entry_blocks = view
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let chips = entry
                .members
                .iter()
                .map(|member| {
                    let tier = entry
                        .member_tiers
                        .get(&member.id)
                        .and_then(|tier| tier_label(&s, tier));
                    let tier_chip =
                        tier.map(|label| view! { <span>{format!(" ({label})")}</span> });
                    view! { <span>{member.name.clone()}{tier_chip}</span> }
                })
                .collect_view();
            let when = entry_when_view(entry);
            let duration = entry
                .duration_label
                .clone()
                .map(|label| view! { <span>{format!(" · {label}")}</span> });
            let note = entry
                .note
                .clone()
                .filter(|value| !value.trim().is_empty())
                .map(|text| view! { <p>{text}</p> });

            let (draft, is_editing) = match view.edit_draft.as_ref() {
                Some(draft) if draft.entry_id.as_deref() == Some(entry.id.as_str()) => {
                    (draft.clone(), true)
                }
                _ => (
                    HistoryDraft {
                        entry_id: Some(entry.id.clone()),
                        member_ids: entry.member_ids.clone(),
                        member_tiers: entry.member_tiers.clone(),
                        started_at_local: datetime_local_value(&entry.started_at),
                        ended_at_local: entry
                            .ended_at
                            .as_deref()
                            .map(datetime_local_value)
                            .unwrap_or_default(),
                        note: entry.note.clone().unwrap_or_default(),
                        original_started_at: entry.started_at.clone(),
                        original_ended_at: entry.ended_at.clone().unwrap_or_default(),
                    },
                    false,
                ),
            };
            let edit_action = format!("{}/{}", path, enc(&entry.id));
            let prefix = format!("history-entry-{index}");
            let edit_form = history_form(&s, edit_action, &view.members, &draft, s.save, &prefix);
            view! {
                <li>
                    <p><span>{chips}</span></p>
                    <p class="metadata">{when}{duration}</p>
                    {note}
                    <details open=is_editing>
                        <summary>{s.edit_entry}</summary>
                        {edit_form}
                    </details>
                </li>
            }
        })
        .collect_view();

    document(
        copy,
        s.history,
        view! {
            <p><a href=front_path(lang)>{s.back_to_front}</a></p>
            <h1>{s.history}</h1>
            {view.error.map(|error| view! { <p role="alert">{history_error_text(&s, error)}</p> })}
            <h2>{s.add_entry}</h2>
            {create_form}
            <h2>{s.history}</h2>
            {if view.entries.is_empty() {
                view! {
                    <p class="empty">{s.no_history}</p>
                    <p>{s.history_empty_desc}</p>
                }.into_any()
            } else {
                view! { <ul>{entry_blocks}</ul> }.into_any()
            }}
            <script defer src="/front-history-tz.js"></script>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> FrontMemberView {
        FrontMemberView {
            id: id.to_owned(),
            name: name.to_owned(),
            pronouns: None,
        }
    }

    fn current() -> FrontCurrentView {
        FrontCurrentView {
            id: "front1".to_owned(),
            member_ids: vec!["m1".to_owned()],
            members: vec![member("m1", "Ada")],
            member_tiers: BTreeMap::from([("m1".to_owned(), "primary".to_owned())]),
            note: Some("loud day".to_owned()),
            started_label: "09:30".to_owned(),
            started_at: "2026-01-02T09:30:00.000Z".to_owned(),
            signature: "v1-0123456789abcdef0123456789abcdef".to_owned(),
        }
    }

    #[test]
    fn front_page_renders_current_editor_and_cas_fields() {
        let view = FrontPageView {
            members: vec![member("m1", "Ada"), member("m2", "Ben")],
            current: Some(current()),
            history_preview: Vec::new(),
            draft_member_ids: vec!["m1".to_owned()],
            draft_tiers: BTreeMap::from([("m1".to_owned(), "primary".to_owned())]),
            draft_note: "loud day".to_owned(),
            expected_front_id: Some("front1".to_owned()),
            expected_front_signature: Some("v1-0123456789abcdef0123456789abcdef".to_owned()),
            error: None,
            draft_scope: "owner-1".to_owned(),
        };
        let html = render_front_page("en", &view);
        assert!(html.contains("Ada"), "{html}");
        assert!(html.contains("Primary"), "{html}");
        assert!(html.contains("Save changes"), "{html}");
        assert!(html.contains("name=\"expected_front_id\""), "{html}");
        assert!(html.contains("value=\"front1\""), "{html}");
        assert!(
            html.contains("value=\"v1-0123456789abcdef0123456789abcdef\""),
            "{html}"
        );
        assert!(html.contains("/en/front/end"), "{html}");
        assert!(
            html.contains("<script defer src=\"/front-draft.js\">"),
            "{html}"
        );
        assert!(
            html.contains("<script defer src=\"/front-history-tz.js\">"),
            "{html}"
        );
        // Draft storage is bound to the session owner (see draft_scope).
        assert!(
            html.contains("name=\"draft_scope\" value=\"owner-1\""),
            "{html}"
        );
        assert!(
            html.contains("data-utc-instant=\"2026-01-02T09:30:00.000Z\""),
            "{html}"
        );
        assert!(html.contains("checked"), "{html}");
        assert!(html.contains("No history yet"), "{html}");
    }

    #[test]
    fn front_page_escapes_member_and_note_text() {
        let evil_name = "<script>alert(1)</script>";
        let mut view = FrontPageView {
            members: vec![member("m1", evil_name)],
            current: None,
            history_preview: Vec::new(),
            draft_member_ids: Vec::new(),
            draft_tiers: BTreeMap::new(),
            draft_note: "</textarea><script>alert(2)</script>".to_owned(),
            expected_front_id: None,
            expected_front_signature: None,
            error: None,
            draft_scope: "owner-1".to_owned(),
        };
        view.members[0].pronouns = Some("</label><script>alert(3)</script>".to_owned());
        let html = render_front_page("en", &view);
        assert!(!html.contains("<script>alert"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        // The textarea breakout is neutralized: the stored end tag must
        // not appear raw (the real `</textarea>` closer is the only one).
        assert!(!html.contains("</textarea><script>"), "{html}");
        assert!(html.contains("&lt;/textarea>"), "{html}");
        assert!(html.contains("Start front"), "{html}");
    }

    #[test]
    fn front_page_localizes_and_shows_conflict_like_ts() {
        let view = FrontPageView {
            members: vec![member("m1", "Ada")],
            current: Some(current()),
            history_preview: Vec::new(),
            draft_member_ids: vec!["m1".to_owned()],
            draft_tiers: BTreeMap::new(),
            draft_note: String::new(),
            expected_front_id: Some("front1".to_owned()),
            expected_front_signature: Some("stale".to_owned()),
            error: Some(FrontErrorKind::DraftConflict),
            draft_scope: "owner-1".to_owned(),
        };
        let pt = render_front_page("pt-BR", &view);
        assert!(pt.contains("Frente"), "{pt}");
        assert!(pt.contains("mudou em outro dispositivo"), "{pt}");
        assert!(pt.contains("Carregar frente atual"), "{pt}");
        assert!(pt.contains("Primário"), "{pt}");

        let es = render_front_page("es", &view);
        assert!(es.contains("cambió en otro dispositivo"), "{es}");
        assert!(es.contains("Guardar cambios"), "{es}");

        let en = render_front_page("en", &view);
        assert!(en.contains("Your draft is still here"), "{en}");

        // Unknown locales fall back to the English labels, like `labels()`.
        let fallback = render_front_page("fr", &view);
        assert!(fallback.contains("<html lang=\"en\">"), "{fallback}");
    }

    #[test]
    fn history_page_renders_entries_create_and_edit_forms() {
        let view = FrontHistoryPageView {
            members: vec![member("m1", "Ada"), member("m2", "Ben")],
            entries: vec![FrontHistoryEntryView {
                id: "hist1".to_owned(),
                member_ids: vec!["m1".to_owned()],
                members: vec![member("m1", "Ada")],
                member_tiers: BTreeMap::from([("m1".to_owned(), "cofront".to_owned())]),
                started_at: "2026-01-02T03:04:05.000Z".to_owned(),
                ended_at: Some("2026-01-02T05:06:00.000Z".to_owned()),
                started_label: "2026-01-02 03:04".to_owned(),
                ended_label: Some("2026-01-02 05:06".to_owned()),
                duration_label: Some("2h 2m".to_owned()),
                note: Some("<b>later</b>".to_owned()),
            }],
            error: None,
            create_draft: HistoryDraft {
                started_at_local: "2026-01-03T10:00".to_owned(),
                ended_at_local: "2026-01-03T11:00".to_owned(),
                ..HistoryDraft::default()
            },
            edit_draft: None,
        };
        let html = render_front_history_page("en", &view);
        assert!(html.contains("Ada"), "{html}");
        assert!(html.contains("Co-front"), "{html}");
        assert!(html.contains("2h 2m"), "{html}");
        assert!(!html.contains("<b>later</b>"), "{html}");
        assert!(html.contains("&lt;b&gt;later&lt;/b&gt;"), "{html}");
        assert!(html.contains("action=\"/en/front/history\""), "{html}");
        assert!(
            html.contains("action=\"/en/front/history/hist1\""),
            "{html}"
        );
        assert!(html.contains("value=\"2026-01-02T03:04\""), "{html}");
        assert!(
            html.contains("value=\"2026-01-02T03:04:05.000Z\""),
            "{html}"
        );
        assert!(html.contains("<details"), "{html}");
        assert!(
            html.contains("<script defer src=\"/front-history-tz.js\">"),
            "{html}"
        );
        // List labels carry the stored instants for local-time formatting.
        assert!(
            html.contains("data-utc-instant=\"2026-01-02T03:04:05.000Z\""),
            "{html}"
        );
        assert!(
            html.contains("data-utc-instant=\"2026-01-02T05:06:00.000Z\""),
            "{html}"
        );
    }

    #[test]
    fn history_page_empty_state_and_localized_error() {
        let view = FrontHistoryPageView {
            members: Vec::new(),
            entries: Vec::new(),
            error: Some(FrontHistoryErrorKind::EndBeforeStart),
            create_draft: HistoryDraft::default(),
            edit_draft: None,
        };
        let pt = render_front_history_page("pt-BR", &view);
        assert!(pt.contains("Histórico"), "{pt}");
        assert!(pt.contains("Sem histórico ainda"), "{pt}");
        assert!(pt.contains("deve ser após o início"), "{pt}");
        assert!(pt.contains("Adicionar entrada"), "{pt}");
    }
}
