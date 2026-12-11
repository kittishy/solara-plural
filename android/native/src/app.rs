//! Rust-rendered Android UI: login, members, front and notes screens.
//!
//! Rust builds the whole view tree through JNI (`ui.rs`), owns the screen
//! state machine, performs the QA2 API calls (`api.rs`) on a Java worker
//! thread, and persists the session cookie through the AndroidKeystore
//! bridge (`session.rs`). Java contributes only the host Activity, the
//! click listener and the two threading bridges.

use crate::api::{self, FrontInfo, Member, NoteItem};
use crate::jni::*;
use crate::session;
use crate::ui;
use std::sync::{Mutex, OnceLock};

const BRIDGE_CLASS: &str = "com/solara/plural/qa2/NativeBridge";

// Click ids (RustClickListener -> nativeOnClick).
const CLICK_LOGIN: i32 = 1;
const CLICK_TAB_MEMBERS: i32 = 2;
const CLICK_TAB_FRONT: i32 = 3;
const CLICK_TAB_NOTES: i32 = 4;
const CLICK_LOGOUT: i32 = 5;
const CLICK_REFRESH: i32 = 6;
const CLICK_END_FRONT: i32 = 7;
const CLICK_NOTE_SAVE: i32 = 8;
const CLICK_SET_FRONT_BASE: i32 = 1000;

// Task codes (nativeOnClick/nativeStart -> Java runOffMain -> nativeRunTask).
const TASK_RESTORE: i32 = 1;
const TASK_LOGIN: i32 = 2;
const TASK_LOAD_MEMBERS: i32 = 3;
const TASK_LOAD_FRONT: i32 = 4;
const TASK_LOAD_NOTES: i32 = 5;
const TASK_SET_FRONT: i32 = 6;
const TASK_END_FRONT: i32 = 7;
const TASK_CREATE_NOTE: i32 = 8;
const TASK_LOGOUT: i32 = 9;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Screen {
    Loading,
    Login,
    Members,
    Front,
    Notes,
}

#[derive(Debug, Clone)]
enum Task {
    Restore,
    Login { email: String, password: String },
    LoadMembers,
    LoadFront,
    LoadNotes,
    SetFront { member_id: String },
    EndFront,
    CreateNote { content: String },
    Logout,
}

#[derive(Default)]
struct State {
    screen: Screen,
    cookie: Option<String>,
    members: Vec<Member>,
    front: Option<FrontInfo>,
    notes: Vec<NoteItem>,
    status: String,
    status_is_error: bool,
    activity: usize,
    email_edit: usize,
    password_edit: usize,
    note_edit: usize,
    pending: Option<Task>,
}

impl Default for Screen {
    fn default() -> Self {
        Screen::Loading
    }
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn as_obj(value: usize) -> JObj {
    value as *mut std::ffi::c_void
}

fn as_usize(obj: JObj) -> usize {
    obj as usize
}

fn run_off_main(env: JniEnv, task_code: i32) {
    if let Some(class) = find_class(env, BRIDGE_CLASS) {
        if let Some(id) = get_static_method_id(env, class, "runOffMain", "(I)V") {
            call_static_void_int(env, class, id, task_code);
        }
    }
}

fn post_to_ui(env: JniEnv) {
    if let Some(class) = find_class(env, BRIDGE_CLASS) {
        if let Some(id) = get_static_method_id(env, class, "postToUi", "()V") {
            call_static_void_0(env, class, id);
        }
    }
}

fn set_status(st: &mut State, msg: impl Into<String>, is_error: bool) {
    st.status = msg.into();
    st.status_is_error = is_error;
}

// ---------------------------------------------------------------------------
// Rendering (main thread only)
// ---------------------------------------------------------------------------

fn replace_global(env: JniEnv, slot: &mut usize, obj: JObj) {
    if *slot != 0 {
        delete_global_ref(env, as_obj(*slot));
    }
    *slot = if obj.is_null() {
        0
    } else {
        as_usize(global_ref(env, obj))
    };
}

fn add_text(env: JniEnv, parent: JObj, ctx: JObj, text: &str, size: f32, color: i32) {
    if let Some(view) = ui::text_view(env, ctx, text, size, color) {
        ui::set_padding(env, view, 0, 6, 0, 6);
        ui::add_view(env, parent, view);
    }
}

fn render(env: JniEnv) {
    let mut st = state().lock().expect("state poisoned");
    let activity = as_obj(st.activity);
    if activity.is_null() {
        return;
    }
    let ctx = activity;

    let Some(root) = ui::linear_layout(env, ctx) else {
        return;
    };
    ui::set_orientation_vertical(env, root);
    ui::set_background_color(env, root, ui::BG);
    ui::set_padding(env, root, 48, 36, 48, 36);

    add_text(env, root, ctx, "Solara Plural — QA2", 24.0, ui::TEXT);

    let status_text = if st.status.is_empty() {
        format!("Rust nativo · {}", crate::health_string())
    } else {
        st.status.clone()
    };
    let status_color = if st.status_is_error { ui::ERROR } else { ui::MUTED };
    add_text(env, root, ctx, &status_text, 14.0, status_color);

    // Body lives in a scrollable container so lists work on small phones.
    let Some(scroll) = ui::scroll_view(env, ctx) else {
        return;
    };
    let Some(body) = ui::linear_layout(env, ctx) else {
        return;
    };
    ui::set_orientation_vertical(env, body);

    // Reset per-render field globals; render_* re-registers what it creates.
    // Typed text is preserved across rebuilds (a worker finishing can
    // re-render while the user is mid-typing).
    let old_email = std::mem::take(&mut st.email_edit);
    let old_password = std::mem::take(&mut st.password_edit);
    let old_note = std::mem::take(&mut st.note_edit);
    let email_preset = if old_email != 0 {
        ui::get_edit_text(env, as_obj(old_email))
    } else {
        String::new()
    };
    let password_preset = if old_password != 0 {
        ui::get_edit_text(env, as_obj(old_password))
    } else {
        String::new()
    };
    let note_preset = if old_note != 0 {
        ui::get_edit_text(env, as_obj(old_note))
    } else {
        String::new()
    };
    if old_email != 0 {
        delete_global_ref(env, as_obj(old_email));
    }
    if old_password != 0 {
        delete_global_ref(env, as_obj(old_password));
    }
    if old_note != 0 {
        delete_global_ref(env, as_obj(old_note));
    }

    match st.screen {
        Screen::Loading => {
            add_text(env, body, ctx, "Carregando…", 16.0, ui::TEXT);
        }
        Screen::Login => render_login(env, &mut st, body, ctx, &email_preset, &password_preset),
        Screen::Members => render_members(env, &mut st, body, ctx),
        Screen::Front => render_front(env, &mut st, body, ctx),
        Screen::Notes => render_notes(env, &mut st, body, ctx, &note_preset),
    }

    ui::add_view(env, scroll, body);

    // Child order matters for MATCH_PARENT: the tab bar (wrap height) is
    // measured before the scroll area, which then fills the remaining
    // space. Weighted children are avoided (they measured zero here).
    if st.cookie.is_some() && st.screen != Screen::Login {
        render_tab_bar(env, root, ctx);
    }
    ui::set_layout_params(env, scroll, ui::MATCH_PARENT, ui::MATCH_PARENT);
    ui::add_view(env, root, scroll);

    ui::set_content_view(env, activity, root);
}

fn render_login(
    env: JniEnv,
    st: &mut State,
    body: JObj,
    ctx: JObj,
    email_preset: &str,
    password_preset: &str,
) {
    add_text(env, body, ctx, "Entrar na homologação", 18.0, ui::TEXT);
    add_text(
        env,
        body,
        ctx,
        "Conta sintética do ambiente QA2 (sem dados de produção).",
        13.0,
        ui::MUTED,
    );
    if let Some(edit) = ui::edit_text(env, ctx, "E-mail", ui::INPUT_EMAIL) {
        if !email_preset.is_empty() {
            ui::set_text(env, edit, email_preset);
        }
        let slot = &mut st.email_edit;
        replace_global(env, slot, edit);
        ui::add_view(env, body, edit);
    }
    if let Some(edit) = ui::edit_text(env, ctx, "Senha", ui::INPUT_PASSWORD) {
        if !password_preset.is_empty() {
            ui::set_text(env, edit, password_preset);
        }
        let slot = &mut st.password_edit;
        replace_global(env, slot, edit);
        ui::add_view(env, body, edit);
    }
    if let Some(btn) = ui::button(env, ctx, "Entrar", CLICK_LOGIN) {
        ui::add_view(env, body, btn);
    }
}

fn members_header(env: JniEnv, body: JObj, ctx: JObj, title: &str) {
    if let Some(row) = ui::linear_layout(env, ctx) {
        ui::set_orientation_horizontal(env, row);
        if let Some(label) = ui::text_view(env, ctx, title, 18.0, ui::TEXT) {
            ui::set_padding(env, label, 0, 0, 24, 0);
            ui::add_view(env, row, label);
        }
        if let Some(btn) = ui::button(env, ctx, "Atualizar", CLICK_REFRESH) {
            ui::add_view(env, row, btn);
        }
        ui::add_view(env, body, row);
    }
}

fn render_members(env: JniEnv, st: &mut State, body: JObj, ctx: JObj) {
    members_header(env, body, ctx, &format!("Membros ({})", st.members.len()));
    if st.members.is_empty() {
        add_text(env, body, ctx, "Nenhum membro encontrado no QA2.", 14.0, ui::MUTED);
        return;
    }
    for member in st.members.clone() {
        if let Some(card) = ui::linear_layout(env, ctx) {
            ui::set_orientation_vertical(env, card);
            ui::set_padding(env, card, 0, 10, 0, 10);
            add_text(env, card, ctx, &member.name, 17.0, ui::TEXT);
            let mut sub = String::new();
            if !member.pronouns.is_empty() {
                sub.push_str(&member.pronouns);
            }
            if !member.role.is_empty() {
                if !sub.is_empty() {
                    sub.push_str(" · ");
                }
                sub.push_str(&member.role);
            }
            if sub.is_empty() {
                sub = format!("id {}", member.id);
            }
            add_text(env, card, ctx, &sub, 13.0, ui::MUTED);
            ui::add_view(env, body, card);
        }
    }
}

fn member_name(st: &State, id: &str) -> String {
    st.members
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.name.clone())
        .unwrap_or_else(|| id.to_string())
}

fn render_front(env: JniEnv, st: &mut State, body: JObj, ctx: JObj) {
    members_header(env, body, ctx, "Frente atual");
    match &st.front {
        Some(front) => {
            let names: Vec<String> = front
                .member_ids
                .iter()
                .map(|id| member_name(st, id))
                .collect();
            add_text(env, body, ctx, &names.join(", "), 18.0, ui::ACCENT);
            if !front.note.is_empty() {
                add_text(env, body, ctx, &front.note, 14.0, ui::TEXT);
            }
            if !front.started_at.is_empty() {
                add_text(
                    env,
                    body,
                    ctx,
                    &format!("desde {}", front.started_at),
                    12.0,
                    ui::MUTED,
                );
            }
            if let Some(btn) = ui::button(env, ctx, "Encerrar frente", CLICK_END_FRONT) {
                ui::add_view(env, body, btn);
            }
        }
        None => {
            add_text(env, body, ctx, "Nenhuma frente ativa.", 14.0, ui::MUTED);
        }
    }
    add_text(env, body, ctx, "Definir frente (primário):", 16.0, ui::TEXT);
    for (idx, member) in st.members.clone().iter().enumerate() {
        if let Some(row) = ui::linear_layout(env, ctx) {
            ui::set_orientation_horizontal(env, row);
            ui::set_padding(env, row, 0, 8, 0, 8);
            if let Some(label) = ui::text_view(env, ctx, &member.name, 15.0, ui::TEXT) {
                ui::set_padding(env, label, 0, 0, 24, 0);
                ui::add_view(env, row, label);
            }
            if let Some(btn) = ui::button(
                env,
                ctx,
                "Frente",
                CLICK_SET_FRONT_BASE + idx as i32,
            ) {
                ui::add_view(env, row, btn);
            }
            ui::add_view(env, body, row);
        }
    }
}

fn render_notes(env: JniEnv, st: &mut State, body: JObj, ctx: JObj, note_preset: &str) {
    members_header(env, body, ctx, &format!("Notas ({})", st.notes.len()));
    if let Some(edit) = ui::edit_text(env, ctx, "Escreva uma nota…", ui::INPUT_TEXT_MULTILINE) {
        ui::edit_set_min_lines(env, edit, 3);
        if !note_preset.is_empty() {
            ui::set_text(env, edit, note_preset);
        }
        let slot = &mut st.note_edit;
        replace_global(env, slot, edit);
        ui::add_view(env, body, edit);
    }
    if let Some(btn) = ui::button(env, ctx, "Salvar nota", CLICK_NOTE_SAVE) {
        ui::add_view(env, body, btn);
    }
    if st.notes.is_empty() {
        add_text(env, body, ctx, "Nenhuma nota no QA2.", 14.0, ui::MUTED);
        return;
    }
    for note in st.notes.clone() {
        if let Some(card) = ui::linear_layout(env, ctx) {
            ui::set_orientation_vertical(env, card);
            ui::set_padding(env, card, 0, 10, 0, 10);
            let heading = if !note.title.is_empty() {
                note.title.clone()
            } else {
                let mut snippet: String = note.content.chars().take(120).collect();
                if note.content.chars().count() > 120 {
                    snippet.push('…');
                }
                snippet
            };
            add_text(env, card, ctx, &heading, 15.0, ui::TEXT);
            if !note.category.is_empty() || !note.created_at.is_empty() {
                let sub = format!("{} {}", note.category, note.created_at).trim().to_string();
                add_text(env, card, ctx, &sub, 12.0, ui::MUTED);
            }
            ui::add_view(env, body, card);
        }
    }
}

fn render_tab_bar(env: JniEnv, root: JObj, ctx: JObj) {
    if let Some(bar) = ui::linear_layout(env, ctx) {
        ui::set_orientation_horizontal(env, bar);
        ui::set_padding(env, bar, 0, 12, 0, 0);
        for (label, id) in [
            ("Membros", CLICK_TAB_MEMBERS),
            ("Frente", CLICK_TAB_FRONT),
            ("Notas", CLICK_TAB_NOTES),
            ("Sair", CLICK_LOGOUT),
        ] {
            if let Some(btn) = ui::button(env, ctx, label, id) {
                ui::add_view(env, bar, btn);
            }
        }
        ui::add_view(env, root, bar);
    }
}

// ---------------------------------------------------------------------------
// JNI entry points (called from Java)
// ---------------------------------------------------------------------------

/// `NativeBridge.nativeStart(Activity)` — Rust takes over the window.
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeStart(
    env: JniEnv,
    _class: JObj,
    activity: JObj,
) {
    {
        let mut st = state().lock().expect("state poisoned");
        st.activity = as_usize(global_ref(env, activity));
        st.screen = Screen::Loading;
        set_status(&mut st, "Restaurando sessão…", false);
        st.pending = Some(Task::Restore);
    }
    render(env);
    run_off_main(env, TASK_RESTORE);
}

/// `NativeBridge.nativeOnClick(int)` — main thread.
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeOnClick(
    env: JniEnv,
    _class: JObj,
    click_id: i32,
) {
    let mut st = state().lock().expect("state poisoned");
    let (task, code): (Task, i32) = match click_id {
        CLICK_LOGIN => {
            let email = ui::get_edit_text(env, as_obj(st.email_edit)).trim().to_string();
            let password = ui::get_edit_text(env, as_obj(st.password_edit));
            if email.is_empty() || password.is_empty() {
                set_status(&mut st, "Informe e-mail e senha.", true);
                drop(st);
                render(env);
                return;
            }
            set_status(&mut st, "Entrando…", false);
            (Task::Login { email, password }, TASK_LOGIN)
        }
        CLICK_TAB_MEMBERS => {
            set_status(&mut st, "Atualizando membros…", false);
            (Task::LoadMembers, TASK_LOAD_MEMBERS)
        }
        CLICK_TAB_FRONT => {
            set_status(&mut st, "Atualizando frente…", false);
            (Task::LoadFront, TASK_LOAD_FRONT)
        }
        CLICK_TAB_NOTES => {
            set_status(&mut st, "Atualizando notas…", false);
            (Task::LoadNotes, TASK_LOAD_NOTES)
        }
        CLICK_REFRESH => {
            set_status(&mut st, "Atualizando…", false);
            match st.screen {
                Screen::Front => (Task::LoadFront, TASK_LOAD_FRONT),
                Screen::Notes => (Task::LoadNotes, TASK_LOAD_NOTES),
                _ => (Task::LoadMembers, TASK_LOAD_MEMBERS),
            }
        }
        CLICK_LOGOUT => {
            set_status(&mut st, "Saindo…", false);
            (Task::Logout, TASK_LOGOUT)
        }
        CLICK_END_FRONT => {
            set_status(&mut st, "Encerrando frente…", false);
            (Task::EndFront, TASK_END_FRONT)
        }
        CLICK_NOTE_SAVE => {
            let content = ui::get_edit_text(env, as_obj(st.note_edit)).trim().to_string();
            if content.is_empty() {
                set_status(&mut st, "Escreva o conteúdo da nota.", true);
                drop(st);
                render(env);
                return;
            }
            set_status(&mut st, "Salvando nota…", false);
            (Task::CreateNote { content }, TASK_CREATE_NOTE)
        }
        id if id >= CLICK_SET_FRONT_BASE => {
            let idx = (id - CLICK_SET_FRONT_BASE) as usize;
            match st.members.get(idx) {
                Some(member) => {
                    let member_id = member.id.clone();
                    set_status(&mut st, "Definindo frente…", false);
                    (Task::SetFront { member_id }, TASK_SET_FRONT)
                }
                None => return,
            }
        }
        _ => return,
    };
    st.pending = Some(task);
    drop(st);
    render(env);
    run_off_main(env, code);
}

/// `NativeBridge.nativeRunTask(int)` — Java worker thread; API + session work.
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeRunTask(
    env: JniEnv,
    _class: JObj,
    _task_code: i32,
) {
    let task = {
        let mut st = state().lock().expect("state poisoned");
        st.pending.take()
    };
    let Some(task) = task else {
        post_to_ui(env);
        return;
    };

    let activity = {
        let st = state().lock().expect("state poisoned");
        as_obj(st.activity)
    };

    match task {
        Task::Restore => {
            let saved = session::load(env, activity);
            match saved.and_then(|cookie| match api::members(&cookie) {
                Ok(members) => {
                    let front = api::current_front(&cookie).ok().flatten();
                    let notes = api::notes(&cookie).unwrap_or_default();
                    Some((cookie, members, front, notes))
                }
                Err(_) => None,
            }) {
                Some((cookie, members, front, notes)) => {
                    let mut st = state().lock().expect("state poisoned");
                    st.cookie = Some(cookie);
                    st.members = members;
                    st.front = front;
                    st.notes = notes;
                    st.screen = Screen::Members;
                    set_status(&mut st, "Sessão restaurada.", false);
                }
                None => {
                    session::clear(env, activity);
                    let mut st = state().lock().expect("state poisoned");
                    st.cookie = None;
                    st.screen = Screen::Login;
                    set_status(&mut st, "Entre com sua conta de homologação.", false);
                }
            }
        }
        Task::Login { email, password } => {
            match api::login(&email, &password) {
                Ok(cookie) => {
                    session::save(env, activity, &cookie);
                    let members = api::members(&cookie).unwrap_or_default();
                    let front = api::current_front(&cookie).ok().flatten();
                    let notes = api::notes(&cookie).unwrap_or_default();
                    let mut st = state().lock().expect("state poisoned");
                    st.cookie = Some(cookie);
                    st.members = members;
                    st.front = front;
                    st.notes = notes;
                    st.screen = Screen::Members;
                    set_status(&mut st, "Bem-vindo(a) ao QA2!", false);
                }
                Err(msg) => {
                    let mut st = state().lock().expect("state poisoned");
                    st.screen = Screen::Login;
                    set_status(&mut st, msg, true);
                }
            }
        }
        Task::LoadMembers => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::members(&cookie) {
                    Ok(members) => {
                        let mut st = state().lock().expect("state poisoned");
                        st.members = members;
                        st.screen = Screen::Members;
                        set_status(&mut st, "Membros atualizados.", false);
                    }
                    Err(msg) => fail_to_login(&mut state().lock().expect("state poisoned"), msg),
                }
            }
        }
        Task::LoadFront => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::current_front(&cookie) {
                    Ok(front) => {
                        let mut st = state().lock().expect("state poisoned");
                        st.front = front;
                        st.screen = Screen::Front;
                        set_status(&mut st, "Frente atualizada.", false);
                    }
                    Err(msg) => fail_to_login(&mut state().lock().expect("state poisoned"), msg),
                }
            }
        }
        Task::LoadNotes => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::notes(&cookie) {
                    Ok(notes) => {
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.screen = Screen::Notes;
                        set_status(&mut st, "Notas atualizadas.", false);
                    }
                    Err(msg) => fail_to_login(&mut state().lock().expect("state poisoned"), msg),
                }
            }
        }
        Task::SetFront { member_id } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::set_front(&cookie, &member_id) {
                    Ok(front) => {
                        let name = {
                            let st = state().lock().expect("state poisoned");
                            member_name(&st, &member_id)
                        };
                        let mut st = state().lock().expect("state poisoned");
                        st.front = Some(front);
                        st.screen = Screen::Front;
                        set_status(&mut st, format!("Frente definida: {name}"), false);
                    }
                    Err(msg) => fail_show(&mut state().lock().expect("state poisoned"), Screen::Front, msg),
                }
            }
        }
        Task::EndFront => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::end_front(&cookie) {
                    Ok(()) => {
                        let front = api::current_front(&cookie).ok().flatten();
                        let mut st = state().lock().expect("state poisoned");
                        st.front = front;
                        st.screen = Screen::Front;
                        set_status(&mut st, "Frente encerrada.", false);
                    }
                    Err(msg) => fail_show(&mut state().lock().expect("state poisoned"), Screen::Front, msg),
                }
            }
        }
        Task::CreateNote { content } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::create_note(&cookie, &content) {
                    Ok(()) => {
                        let notes = api::notes(&cookie).unwrap_or_default();
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.screen = Screen::Notes;
                        set_status(&mut st, "Nota salva.", false);
                    }
                    Err(msg) => fail_show(&mut state().lock().expect("state poisoned"), Screen::Notes, msg),
                }
            }
        }
        Task::Logout => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                api::logout(&cookie);
            }
            session::clear(env, activity);
            let mut st = state().lock().expect("state poisoned");
            st.cookie = None;
            st.members.clear();
            st.front = None;
            st.notes.clear();
            st.screen = Screen::Login;
            set_status(&mut st, "Você saiu.", false);
        }
    }

    post_to_ui(env);
}

fn fail_to_login(st: &mut State, msg: String) {
    if msg.contains("401") || msg.contains("expirada") {
        st.cookie = None;
    }
    st.screen = Screen::Login;
    set_status(st, msg, true);
}

fn fail_show(st: &mut State, screen: Screen, msg: String) {
    if msg.contains("401") || msg.contains("expirada") {
        st.screen = Screen::Login;
        st.cookie = None;
    } else {
        st.screen = screen;
    }
    set_status(st, msg, true);
}

/// `NativeBridge.nativeOnUiResult()` — main thread; re-render from state.
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeOnUiResult(
    env: JniEnv,
    _class: JObj,
) {
    render(env);
}
