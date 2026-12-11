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
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
const CLICK_MEMBER_CREATE: i32 = 9;
const CLICK_MEMBER_EDIT_SAVE: i32 = 10;
const CLICK_MEMBER_EDIT_CANCEL: i32 = 11;
const CLICK_SEARCH_APPLY: i32 = 12;
const CLICK_SEARCH_CLEAR: i32 = 13;
const CLICK_FRONT_SAVE: i32 = 14;
const CLICK_NOTE_EDIT_SAVE: i32 = 15;
const CLICK_NOTE_EDIT_CANCEL: i32 = 16;
const CLICK_LOAD_MORE_MEMBERS: i32 = 17;
const CLICK_LOAD_MORE_NOTES: i32 = 18;
/// List page size for the incremental "Carregar mais" loading (the server
/// supports real limit/offset on both lists; see api.rs).
const PAGE_SIZE: usize = 25;
// Indexed ranges: CLICK_*_BASE + index into State::members / State::notes.
// Bases are spaced 1000 apart (loaded pages stay well below that).
const CLICK_FRONT_SELECT_BASE: i32 = 1000;
const CLICK_FRONT_TIER_BASE: i32 = 2000;
const CLICK_MEMBER_EDIT_BASE: i32 = 3000;
const CLICK_MEMBER_DELETE_BASE: i32 = 4000;
const CLICK_NOTE_EDIT_BASE: i32 = 5000;
const CLICK_NOTE_PIN_BASE: i32 = 6000;
const CLICK_NOTE_DELETE_BASE: i32 = 7000;
/// Tier cycle order, mirroring the server's accepted tier values.
const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];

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
const TASK_CREATE_MEMBER: i32 = 10;
const TASK_UPDATE_MEMBER: i32 = 11;
const TASK_DELETE_MEMBER: i32 = 12;
const TASK_UPDATE_NOTE: i32 = 13;
const TASK_DELETE_NOTE: i32 = 14;
const TASK_LOAD_MORE_MEMBERS: i32 = 15;
const TASK_LOAD_MORE_NOTES: i32 = 16;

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
    SetFrontDetailed {
        member_ids: Vec<String>,
        tiers: BTreeMap<String, String>,
        note: String,
    },
    EndFront,
    CreateNote { content: String },
    CreateMember { name: String },
    UpdateMember {
        id: String,
        name: String,
        tags: Vec<String>,
        pronouns: String,
        role: String,
        color: String,
        avatar_url: String,
    },
    LoadMoreMembers { offset: usize },
    LoadMoreNotes { offset: usize },
    DeleteMember { id: String },
    UpdateNote {
        id: String,
        content: String,
        title: Option<String>,
        category: Option<String>,
        is_pinned: Option<bool>,
    },
    DeleteNote { id: String },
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
    // Applied local search text (client-side filter over `members`).
    search_query: String,
    search_just_cleared: bool,
    pinned_note_id: Option<String>,
    editing_member_id: Option<String>,
    editing_note_id: Option<String>,
    pending_delete_member: Option<String>,
    front_draft_selected: Vec<String>,
    front_draft_tiers: BTreeMap<String, String>,
    // Offline snapshot currently on screen (set from the encrypted cache).
    offline: bool,
    snapshot_at: String,
    // Pagination cursors (items fetched so far + server-reported totals).
    members_offset: usize,
    members_total: usize,
    notes_offset: usize,
    notes_has_more: bool,
    clear_new_member: bool,
    clear_note_create: bool,
    email_edit: usize,
    password_edit: usize,
    note_edit: usize,
    new_member_edit: usize,
    member_edit_name: usize,
    member_edit_tags: usize,
    member_edit_pronouns: usize,
    member_edit_role: usize,
    search_edit: usize,
    front_note_edit: usize,
    note_content_edit: usize,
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

fn clear_global(env: JniEnv, slot: &mut usize) {
    if *slot != 0 {
        delete_global_ref(env, as_obj(*slot));
        *slot = 0;
    }
}

/// Draft selection/tiers default to the current front whenever it (re)loads.
fn reset_front_draft(st: &mut State) {
    match &st.front {
        Some(front) => {
            st.front_draft_selected = front.member_ids.clone();
            st.front_draft_tiers = front.tiers.clone();
        }
        None => {
            st.front_draft_selected.clear();
            st.front_draft_tiers.clear();
        }
    }
}

fn draft_tier(st: &State, member_id: &str) -> String {
    st.front_draft_tiers
        .get(member_id)
        .cloned()
        .unwrap_or_else(|| "primary".to_string())
}

fn next_tier(current: &str) -> String {
    let idx = TIERS.iter().position(|t| *t == current).unwrap_or(0);
    TIERS[(idx + 1) % TIERS.len()].to_string()
}

fn note_is_pinned(st: &State, note: &NoteItem) -> bool {
    note.is_pinned || st.pinned_note_id.as_deref() == Some(note.id.as_str())
}

/// Client-side member filter: case-insensitive contains over name, pronouns,
/// role and tags of the already-loaded list (no extra API call).
fn matches_query(member: &Member, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    member.name.to_lowercase().contains(&q)
        || member.pronouns.to_lowercase().contains(&q)
        || member.role.to_lowercase().contains(&q)
        || member.tags.iter().any(|t| t.to_lowercase().contains(&q))
}

/// Edit-form tags are a single comma-separated field.
fn parse_tags_input(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// Offline snapshot cache (encrypted by session.rs/SecureStore; JSON here)
// ---------------------------------------------------------------------------

/// 401 detection shared by the fail paths (api.rs error strings carry the
/// status code or the "expirada" wording).
fn is_auth_error(msg: &str) -> bool {
    msg.contains("401") || msg.contains("expirada")
}

/// FNV-1a fingerprint of the session cookie: binds a snapshot to its
/// owner session without storing anything credential-like in the cache.
fn cookie_fp(cookie: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in cookie.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// UTC "YYYY-MM-DD HH:MM" for a snapshot banner (civil-from-days, Hinnant).
fn format_utc(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let secs = epoch_secs % 86_400;
    let (hh, mm) = (secs / 3_600, (secs % 3_600) / 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Snapshot {
    owner_fp: String,
    captured_at: String,
    members: Vec<Member>,
    front: Option<FrontInfo>,
    notes: Vec<NoteItem>,
    pinned_note_id: Option<String>,
    members_offset: usize,
    members_total: usize,
    notes_offset: usize,
    notes_has_more: bool,
}

/// Persists the current in-memory lists as the encrypted snapshot and
/// clears the offline flag. Called only after a successful online task,
/// so the capture time never advances while merely viewing cached data.
/// No-ops without a session (nothing may be cached owner-less).
fn persist_snapshot(env: JniEnv, activity: JObj) {
    let prepared = {
        let mut st = state().lock().expect("state poisoned");
        st.offline = false;
        let Some(cookie) = st.cookie.clone() else {
            return;
        };
        let stamp = format_utc(now_epoch_secs());
        let snapshot = Snapshot {
            owner_fp: cookie_fp(&cookie),
            captured_at: stamp.clone(),
            members: st.members.clone(),
            front: st.front.clone(),
            notes: st.notes.clone(),
            pinned_note_id: st.pinned_note_id.clone(),
            members_offset: st.members_offset,
            members_total: st.members_total,
            notes_offset: st.notes_offset,
            notes_has_more: st.notes_has_more,
        };
        match serde_json::to_string(&snapshot) {
            Ok(json) => (json, stamp),
            Err(_) => return,
        }
    };
    if session::cache_save(env, activity, &prepared.0) {
        let mut st = state().lock().expect("state poisoned");
        st.snapshot_at = prepared.1;
    }
}

/// Loads the snapshot only when it belongs to this session cookie.
fn load_snapshot(env: JniEnv, activity: JObj, cookie: &str) -> Option<Snapshot> {
    let raw = session::cache_load(env, activity)?;
    let snapshot: Snapshot = serde_json::from_str(&raw).ok()?;
    if snapshot.owner_fp == cookie_fp(cookie) {
        Some(snapshot)
    } else {
        None
    }
}

fn apply_snapshot(st: &mut State, snapshot: Snapshot) {
    st.members = snapshot.members;
    st.front = snapshot.front;
    reset_front_draft(st);
    st.notes = snapshot.notes;
    st.pinned_note_id = snapshot.pinned_note_id;
    st.members_offset = snapshot.members_offset;
    st.members_total = snapshot.members_total;
    st.notes_offset = snapshot.notes_offset;
    st.notes_has_more = snapshot.notes_has_more;
    st.offline = true;
    st.snapshot_at = snapshot.captured_at;
}

// ---------------------------------------------------------------------------
// Avatar initials (colored placeholder; https images need an async bitmap
// bridge, which is not zero-cost in this JNI UI — see README)
// ---------------------------------------------------------------------------

const AVATAR_PALETTE: [i32; 8] = [
    0xFF8A_6FE8u32 as i32,
    0xFF2E_7D5Bu32 as i32,
    0xFFC2_571Bu32 as i32,
    0xFF2F_7FA8u32 as i32,
    0xFFB0_3A5Bu32 as i32,
    0xFF5B_7FA6u32 as i32,
    0xFF8A_6D3Bu32 as i32,
    0xFF3E_8E7Cu32 as i32,
];

fn initials_of(name: &str) -> String {
    let mut initials = String::new();
    for word in name.split_whitespace().take(2) {
        if let Some(first) = word.chars().next() {
            for ch in first.to_uppercase() {
                initials.push(ch);
            }
        }
    }
    if initials.is_empty() {
        "?".to_string()
    } else {
        initials
    }
}

fn parse_hex_color(text: &str) -> Option<i32> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        i64::from_str_radix(hex, 16)
            .ok()
            .map(|v| (0xFF00_0000u32 | v as u32) as i32)
    } else if hex.len() == 8 {
        i64::from_str_radix(hex, 16).ok().map(|v| v as u32 as i32)
    } else {
        None
    }
}

fn avatar_bg(member: &Member) -> i32 {
    if let Some(color) = parse_hex_color(&member.color) {
        return color;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in member.id.bytes().chain(member.name.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    AVATAR_PALETTE[(hash as usize) % AVATAR_PALETTE.len()]
}

fn avatar_fg(bg: i32) -> i32 {
    let r = ((bg >> 16) & 0xFF) as u32;
    let g = ((bg >> 8) & 0xFF) as u32;
    let b = (bg & 0xFF) as u32;
    if 299 * r + 587 * g + 114 * b > 150_000 {
        0xFF1A_1420u32 as i32
    } else {
        0xFFFF_FFFFu32 as i32
    }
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

/// Reads and releases a field global from the previous render. `None` means
/// the field did not exist (edit forms then prefill from the stored record);
/// `Some("")` means the user cleared it and that must be preserved.
fn take_edit(env: JniEnv, slot: &mut usize) -> Option<String> {
    let old = std::mem::take(slot);
    if old == 0 {
        None
    } else {
        let text = ui::get_edit_text(env, as_obj(old));
        delete_global_ref(env, as_obj(old));
        Some(text)
    }
}

/// Text preserved across rebuilds for every form field on screen.
struct FormPresets {
    email: String,
    password: String,
    note_create: String,
    search: String,
    new_member: String,
    member_name: Option<String>,
    member_tags: Option<String>,
    member_pronouns: Option<String>,
    member_role: Option<String>,
    front_note: Option<String>,
    note_content: Option<String>,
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

    if st.offline {
        let banner = if st.snapshot_at.is_empty() {
            "Modo offline · exibindo os últimos dados salvos".to_string()
        } else {
            format!("Modo offline · dados de {}", st.snapshot_at)
        };
        add_text(env, root, ctx, &banner, 13.0, ui::ERROR);
    }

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
    let presets = FormPresets {
        email: take_edit(env, &mut st.email_edit).unwrap_or_default(),
        password: take_edit(env, &mut st.password_edit).unwrap_or_default(),
        note_create: take_edit(env, &mut st.note_edit).unwrap_or_default(),
        search: take_edit(env, &mut st.search_edit).unwrap_or_default(),
        new_member: take_edit(env, &mut st.new_member_edit).unwrap_or_default(),
        member_name: take_edit(env, &mut st.member_edit_name),
        member_tags: take_edit(env, &mut st.member_edit_tags),
        member_pronouns: take_edit(env, &mut st.member_edit_pronouns),
        member_role: take_edit(env, &mut st.member_edit_role),
        front_note: take_edit(env, &mut st.front_note_edit),
        note_content: take_edit(env, &mut st.note_content_edit),
    };
    let presets = if st.search_just_cleared {
        st.search_just_cleared = false;
        FormPresets { search: String::new(), ..presets }
    } else {
        presets
    };
    let presets = if st.clear_new_member {
        st.clear_new_member = false;
        FormPresets { new_member: String::new(), ..presets }
    } else {
        presets
    };
    let presets = if st.clear_note_create {
        st.clear_note_create = false;
        FormPresets { note_create: String::new(), ..presets }
    } else {
        presets
    };

    match st.screen {
        Screen::Loading => {
            add_text(env, body, ctx, "Carregando…", 16.0, ui::TEXT);
        }
        Screen::Login => render_login(env, &mut st, body, ctx, &presets.email, &presets.password),
        Screen::Members => render_members(env, &mut st, body, ctx, &presets),
        Screen::Front => render_front(env, &mut st, body, ctx, &presets),
        Screen::Notes => render_notes(env, &mut st, body, ctx, &presets),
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

fn add_field(
    env: JniEnv,
    parent: JObj,
    ctx: JObj,
    hint: &str,
    input_type: i32,
    preset: &str,
    slot: &mut usize,
) {
    if let Some(edit) = ui::edit_text(env, ctx, hint, input_type) {
        if !preset.is_empty() {
            ui::set_text(env, edit, preset);
        }
        replace_global(env, slot, edit);
        ui::add_view(env, parent, edit);
    }
}

fn add_button_row(env: JniEnv, parent: JObj, ctx: JObj, buttons: &[(&str, i32)]) {
    if let Some(row) = ui::linear_layout(env, ctx) {
        ui::set_orientation_horizontal(env, row);
        ui::set_padding(env, row, 0, 6, 0, 6);
        for (label, id) in buttons {
            if let Some(btn) = ui::button(env, ctx, label, *id) {
                ui::add_view(env, row, btn);
            }
        }
        ui::add_view(env, parent, row);
    }
}

fn render_members(env: JniEnv, st: &mut State, body: JObj, ctx: JObj, presets: &FormPresets) {
    let query = st.search_query.clone();
    let total = st.members.len();
    let filtered_count = st
        .members
        .iter()
        .filter(|m| matches_query(m, &query))
        .count();
    let server_total = st.members_total;
    let title = if !query.trim().is_empty() {
        format!("Membros ({filtered_count} de {total} carregados)")
    } else if server_total > total {
        format!("Membros ({total} de {server_total})")
    } else {
        format!("Membros ({total})")
    };
    members_header(env, body, ctx, &title);

    // Local search: filters the already-loaded list, no API call.
    add_field(
        env,
        body,
        ctx,
        "Buscar por nome, tag ou papel…",
        ui::INPUT_TEXT_MULTILINE,
        &presets.search,
        &mut st.search_edit,
    );
    add_button_row(
        env,
        body,
        ctx,
        &[
            ("Buscar", CLICK_SEARCH_APPLY),
            ("Limpar", CLICK_SEARCH_CLEAR),
        ],
    );

    // Create (name only; the server defaults the remaining fields).
    add_field(
        env,
        body,
        ctx,
        "Nome do novo membro",
        ui::INPUT_TEXT_MULTILINE,
        &presets.new_member,
        &mut st.new_member_edit,
    );
    if let Some(btn) = ui::button(env, ctx, "Criar membro", CLICK_MEMBER_CREATE) {
        ui::add_view(env, body, btn);
    }

    // Edit form for the member chosen with "Editar".
    let editing = st
        .editing_member_id
        .as_ref()
        .and_then(|id| st.members.iter().find(|m| &m.id == id).cloned());
    if st.editing_member_id.is_some() && editing.is_none() {
        st.editing_member_id = None;
    }
    if let Some(member) = &editing {
        add_text(env, body, ctx, "Editar membro", 16.0, ui::TEXT);
        let name_preset = presets
            .member_name
            .clone()
            .unwrap_or_else(|| member.name.clone());
        let tags_preset = presets
            .member_tags
            .clone()
            .unwrap_or_else(|| member.tags.join(", "));
        let pronouns_preset = presets
            .member_pronouns
            .clone()
            .unwrap_or_else(|| member.pronouns.clone());
        let role_preset = presets
            .member_role
            .clone()
            .unwrap_or_else(|| member.role.clone());
        add_field(env, body, ctx, "Nome", ui::INPUT_TEXT_MULTILINE, &name_preset, &mut st.member_edit_name);
        add_field(env, body, ctx, "Tags (separadas por vírgula)", ui::INPUT_TEXT_MULTILINE, &tags_preset, &mut st.member_edit_tags);
        add_field(env, body, ctx, "Pronomes", ui::INPUT_TEXT_MULTILINE, &pronouns_preset, &mut st.member_edit_pronouns);
        add_field(env, body, ctx, "Papel", ui::INPUT_TEXT_MULTILINE, &role_preset, &mut st.member_edit_role);
        add_button_row(
            env,
            body,
            ctx,
            &[
                ("Salvar membro", CLICK_MEMBER_EDIT_SAVE),
                ("Cancelar", CLICK_MEMBER_EDIT_CANCEL),
            ],
        );
    }

    if total == 0 {
        add_text(env, body, ctx, "Nenhum membro encontrado no QA2.", 14.0, ui::MUTED);
        return;
    }
    if filtered_count == 0 {
        add_text(env, body, ctx, "Nenhum membro corresponde à busca.", 14.0, ui::MUTED);
        return;
    }
    for (idx, member) in st.members.clone().iter().enumerate() {
        if !matches_query(member, &query) {
            continue;
        }
        if let Some(card) = ui::linear_layout(env, ctx) {
            ui::set_orientation_vertical(env, card);
            ui::set_padding(env, card, 0, 10, 0, 10);
            if let Some(top) = ui::linear_layout(env, ctx) {
                ui::set_orientation_horizontal(env, top);
                // Colored initials avatar. An https avatar image would
                // need an async bitmap bridge (not zero-cost here), so
                // the initials are always shown — see README.
                let bg = avatar_bg(member);
                if let Some(avatar) =
                    ui::text_view(env, ctx, &initials_of(&member.name), 17.0, avatar_fg(bg))
                {
                    ui::set_background_color(env, avatar, bg);
                    ui::set_gravity_center(env, avatar);
                    ui::set_layout_params(env, avatar, 120, 120);
                    ui::add_view(env, top, avatar);
                }
                if let Some(texts) = ui::linear_layout(env, ctx) {
                    ui::set_orientation_vertical(env, texts);
                    ui::set_padding(env, texts, 16, 0, 0, 0);
                    add_text(env, texts, ctx, &member.name, 17.0, ui::TEXT);
                    let mut sub = String::new();
                    for part in [member.pronouns.as_str(), member.role.as_str()] {
                        if !part.is_empty() {
                            if !sub.is_empty() {
                                sub.push_str(" · ");
                            }
                            sub.push_str(part);
                        }
                    }
                    if !member.tags.is_empty() {
                        if !sub.is_empty() {
                            sub.push_str(" · ");
                        }
                        sub.push_str(&member.tags.join(", "));
                    }
                    if sub.is_empty() {
                        sub = format!("id {}", member.id);
                    }
                    add_text(env, texts, ctx, &sub, 13.0, ui::MUTED);
                    ui::add_view(env, top, texts);
                }
                ui::add_view(env, card, top);
            }
            let delete_label = if st.pending_delete_member.as_deref() == Some(member.id.as_str()) {
                "Confirmar exclusão"
            } else {
                "Excluir"
            };
            add_button_row(
                env,
                card,
                ctx,
                &[
                    ("Editar", CLICK_MEMBER_EDIT_BASE + idx as i32),
                    (delete_label, CLICK_MEMBER_DELETE_BASE + idx as i32),
                ],
            );
            ui::add_view(env, body, card);
        }
    }
    if st.members_total > st.members_offset {
        if let Some(btn) = ui::button(env, ctx, "Carregar mais membros", CLICK_LOAD_MORE_MEMBERS) {
            ui::add_view(env, body, btn);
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

fn render_front(env: JniEnv, st: &mut State, body: JObj, ctx: JObj, presets: &FormPresets) {
    members_header(env, body, ctx, "Frente atual");
    let front = st.front.clone();
    match &front {
        Some(front) => {
            let names: Vec<String> = front
                .member_ids
                .iter()
                .map(|id| {
                    let tier = front
                        .tiers
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| "primary".to_string());
                    format!("{} ({tier})", member_name(st, id))
                })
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

    add_text(env, body, ctx, "Nota da frente:", 16.0, ui::TEXT);
    let note_fallback = front
        .as_ref()
        .map(|f| f.note.clone())
        .unwrap_or_default();
    let note_preset = presets.front_note.clone().unwrap_or(note_fallback);
    if let Some(edit) = ui::edit_text(env, ctx, "Texto da frente (opcional)…", ui::INPUT_TEXT_MULTILINE) {
        ui::edit_set_min_lines(env, edit, 2);
        if !note_preset.is_empty() {
            ui::set_text(env, edit, &note_preset);
        }
        let slot = &mut st.front_note_edit;
        replace_global(env, slot, edit);
        ui::add_view(env, body, edit);
    }

    add_text(env, body, ctx, "Membros da frente:", 16.0, ui::TEXT);
    add_text(
        env,
        body,
        ctx,
        "Toque em ＋ Frente para incluir o membro; Tier alterna primário → cofront → coconscious → background → guest. Depois toque em Salvar frente.",
        12.0,
        ui::MUTED,
    );
    let selected = st.front_draft_selected.clone();
    let draft_tiers = st.front_draft_tiers.clone();
    for (idx, member) in st.members.clone().iter().enumerate() {
        if let Some(row) = ui::linear_layout(env, ctx) {
            ui::set_orientation_horizontal(env, row);
            ui::set_padding(env, row, 0, 8, 0, 8);
            if let Some(label) = ui::text_view(env, ctx, &member.name, 15.0, ui::TEXT) {
                ui::set_padding(env, label, 0, 0, 16, 0);
                ui::add_view(env, row, label);
            }
            let toggle_label = if selected.iter().any(|id| id == &member.id) {
                "✓ Frente"
            } else {
                "＋ Frente"
            };
            if let Some(btn) =
                ui::button(env, ctx, toggle_label, CLICK_FRONT_SELECT_BASE + idx as i32)
            {
                ui::add_view(env, row, btn);
            }
            let tier_label = format!(
                "Tier: {}",
                draft_tiers
                    .get(&member.id)
                    .map(String::as_str)
                    .unwrap_or("primary")
            );
            if let Some(btn) =
                ui::button(env, ctx, &tier_label, CLICK_FRONT_TIER_BASE + idx as i32)
            {
                ui::add_view(env, row, btn);
            }
            ui::add_view(env, body, row);
        }
    }
    if let Some(btn) = ui::button(env, ctx, "Salvar frente", CLICK_FRONT_SAVE) {
        ui::add_view(env, body, btn);
    }
}

fn render_notes(env: JniEnv, st: &mut State, body: JObj, ctx: JObj, presets: &FormPresets) {
    members_header(env, body, ctx, &format!("Notas ({})", st.notes.len()));
    if let Some(edit) = ui::edit_text(env, ctx, "Escreva uma nota…", ui::INPUT_TEXT_MULTILINE) {
        ui::edit_set_min_lines(env, edit, 3);
        if !presets.note_create.is_empty() {
            ui::set_text(env, edit, &presets.note_create);
        }
        let slot = &mut st.note_edit;
        replace_global(env, slot, edit);
        ui::add_view(env, body, edit);
    }
    if let Some(btn) = ui::button(env, ctx, "Salvar nota", CLICK_NOTE_SAVE) {
        ui::add_view(env, body, btn);
    }

    // Inline editor for the note chosen with "Editar" (content only; the
    // stored title/category are resent untouched on save).
    let editing = st
        .editing_note_id
        .as_ref()
        .and_then(|id| st.notes.iter().find(|n| &n.id == id).cloned());
    if st.editing_note_id.is_some() && editing.is_none() {
        st.editing_note_id = None;
    }
    if let Some(note) = &editing {
        add_text(env, body, ctx, "Editar nota", 16.0, ui::TEXT);
        let content_preset = presets
            .note_content
            .clone()
            .unwrap_or_else(|| note.content.clone());
        if let Some(edit) =
            ui::edit_text(env, ctx, "Conteúdo da nota…", ui::INPUT_TEXT_MULTILINE)
        {
            ui::edit_set_min_lines(env, edit, 3);
            if !content_preset.is_empty() {
                ui::set_text(env, edit, &content_preset);
            }
            let slot = &mut st.note_content_edit;
            replace_global(env, slot, edit);
            ui::add_view(env, body, edit);
        }
        add_button_row(
            env,
            body,
            ctx,
            &[
                ("Salvar edição", CLICK_NOTE_EDIT_SAVE),
                ("Cancelar", CLICK_NOTE_EDIT_CANCEL),
            ],
        );
    }

    if st.notes.is_empty() {
        add_text(env, body, ctx, "Nenhuma nota no QA2.", 14.0, ui::MUTED);
        return;
    }
    for (idx, note) in st.notes.clone().iter().enumerate() {
        if let Some(card) = ui::linear_layout(env, ctx) {
            ui::set_orientation_vertical(env, card);
            ui::set_padding(env, card, 0, 10, 0, 10);
            let pinned = note_is_pinned(st, note);
            let heading = if !note.title.is_empty() {
                note.title.clone()
            } else {
                let mut snippet: String = note.content.chars().take(120).collect();
                if note.content.chars().count() > 120 {
                    snippet.push('…');
                }
                snippet
            };
            let heading = if pinned {
                format!("Fixada · {heading}")
            } else {
                heading
            };
            add_text(env, card, ctx, &heading, 15.0, ui::TEXT);
            let date = if !note.updated_at.is_empty() {
                &note.updated_at
            } else {
                &note.created_at
            };
            if !note.category.is_empty() || !date.is_empty() {
                let sub = format!("{} {}", note.category, date).trim().to_string();
                add_text(env, card, ctx, &sub, 12.0, ui::MUTED);
            }
            add_button_row(
                env,
                card,
                ctx,
                &[
                    ("Editar", CLICK_NOTE_EDIT_BASE + idx as i32),
                    (
                        if pinned { "Desafixar" } else { "Fixar" },
                        CLICK_NOTE_PIN_BASE + idx as i32,
                    ),
                    ("Excluir", CLICK_NOTE_DELETE_BASE + idx as i32),
                ],
            );
            ui::add_view(env, body, card);
        }
    }
    if st.notes_has_more {
        if let Some(btn) = ui::button(env, ctx, "Carregar mais notas", CLICK_LOAD_MORE_NOTES) {
            ui::add_view(env, body, btn);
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
        CLICK_MEMBER_CREATE => {
            let name = ui::get_edit_text(env, as_obj(st.new_member_edit)).trim().to_string();
            if name.is_empty() {
                set_status(&mut st, "Informe o nome do novo membro.", true);
                drop(st);
                render(env);
                return;
            }
            set_status(&mut st, "Criando membro…", false);
            (Task::CreateMember { name }, TASK_CREATE_MEMBER)
        }
        CLICK_MEMBER_EDIT_SAVE => {
            let Some(id) = st.editing_member_id.clone() else {
                return;
            };
            let name = ui::get_edit_text(env, as_obj(st.member_edit_name)).trim().to_string();
            if name.is_empty() {
                set_status(&mut st, "Informe o nome do membro.", true);
                drop(st);
                render(env);
                return;
            }
            let tags = parse_tags_input(&ui::get_edit_text(env, as_obj(st.member_edit_tags)));
            let pronouns = ui::get_edit_text(env, as_obj(st.member_edit_pronouns)).trim().to_string();
            let role = ui::get_edit_text(env, as_obj(st.member_edit_role)).trim().to_string();
            let (color, avatar_url) = st
                .members
                .iter()
                .find(|m| m.id == id)
                .map(|m| (m.color.clone(), m.avatar_url.clone()))
                .unwrap_or_default();
            set_status(&mut st, "Salvando membro…", false);
            (
                Task::UpdateMember { id, name, tags, pronouns, role, color, avatar_url },
                TASK_UPDATE_MEMBER,
            )
        }
        CLICK_MEMBER_EDIT_CANCEL => {
            st.editing_member_id = None;
            clear_global(env, &mut st.member_edit_name);
            clear_global(env, &mut st.member_edit_tags);
            clear_global(env, &mut st.member_edit_pronouns);
            clear_global(env, &mut st.member_edit_role);
            set_status(&mut st, "Edição cancelada.", false);
            drop(st);
            render(env);
            return;
        }
        CLICK_SEARCH_APPLY => {
            st.search_query = ui::get_edit_text(env, as_obj(st.search_edit)).trim().to_string();
            drop(st);
            render(env);
            return;
        }
        CLICK_SEARCH_CLEAR => {
            st.search_query = String::new();
            st.search_just_cleared = true;
            drop(st);
            render(env);
            return;
        }
        CLICK_FRONT_SAVE => {
            if st.front_draft_selected.is_empty() {
                set_status(&mut st, "Selecione ao menos um membro para a frente.", true);
                drop(st);
                render(env);
                return;
            }
            let member_ids = st.front_draft_selected.clone();
            let tiers: BTreeMap<String, String> = member_ids
                .iter()
                .map(|id| (id.clone(), draft_tier(&st, id)))
                .collect();
            let note = ui::get_edit_text(env, as_obj(st.front_note_edit));
            set_status(&mut st, "Salvando frente…", false);
            (
                Task::SetFrontDetailed { member_ids, tiers, note },
                TASK_SET_FRONT,
            )
        }
        CLICK_NOTE_EDIT_SAVE => {
            let Some(id) = st.editing_note_id.clone() else {
                return;
            };
            let content = ui::get_edit_text(env, as_obj(st.note_content_edit)).trim().to_string();
            if content.is_empty() {
                set_status(&mut st, "Escreva o conteúdo da nota.", true);
                drop(st);
                render(env);
                return;
            }
            let (title, category) = st
                .notes
                .iter()
                .find(|n| n.id == id)
                .map(|n| {
                    (
                        if n.title.is_empty() { None } else { Some(n.title.clone()) },
                        if n.category.is_empty() { None } else { Some(n.category.clone()) },
                    )
                })
                .unwrap_or((None, None));
            set_status(&mut st, "Salvando nota…", false);
            (
                Task::UpdateNote { id, content, title, category, is_pinned: None },
                TASK_UPDATE_NOTE,
            )
        }
        CLICK_NOTE_EDIT_CANCEL => {
            st.editing_note_id = None;
            clear_global(env, &mut st.note_content_edit);
            set_status(&mut st, "Edição cancelada.", false);
            drop(st);
            render(env);
            return;
        }
        CLICK_LOAD_MORE_MEMBERS => {
            set_status(&mut st, "Carregando mais membros…", false);
            (
                Task::LoadMoreMembers { offset: st.members_offset },
                TASK_LOAD_MORE_MEMBERS,
            )
        }
        CLICK_LOAD_MORE_NOTES => {
            set_status(&mut st, "Carregando mais notas…", false);
            (
                Task::LoadMoreNotes { offset: st.notes_offset },
                TASK_LOAD_MORE_NOTES,
            )
        }
        id if id >= CLICK_FRONT_SELECT_BASE && id < CLICK_FRONT_TIER_BASE => {
            let idx = (id - CLICK_FRONT_SELECT_BASE) as usize;
            let Some(member) = st.members.get(idx) else {
                return;
            };
            let member_id = member.id.clone();
            if let Some(pos) = st.front_draft_selected.iter().position(|m| m == &member_id) {
                st.front_draft_selected.remove(pos);
                st.front_draft_tiers.remove(&member_id);
            } else {
                // First pick leads as primary; later co-fronters start as cofront.
                let tier = if st.front_draft_selected.is_empty() {
                    "primary"
                } else {
                    "cofront"
                };
                st.front_draft_selected.push(member_id.clone());
                st.front_draft_tiers.insert(member_id, tier.to_string());
            }
            drop(st);
            render(env);
            return;
        }
        id if id >= CLICK_FRONT_TIER_BASE && id < CLICK_MEMBER_EDIT_BASE => {
            let idx = (id - CLICK_FRONT_TIER_BASE) as usize;
            let Some(member) = st.members.get(idx) else {
                return;
            };
            let member_id = member.id.clone();
            let current = draft_tier(&st, &member_id);
            st.front_draft_tiers.insert(member_id, next_tier(&current));
            drop(st);
            render(env);
            return;
        }
        id if id >= CLICK_MEMBER_EDIT_BASE && id < CLICK_MEMBER_DELETE_BASE => {
            let idx = (id - CLICK_MEMBER_EDIT_BASE) as usize;
            let Some((member_id, name)) = st
                .members
                .get(idx)
                .map(|m| (m.id.clone(), m.name.clone()))
            else {
                return;
            };
            st.editing_member_id = Some(member_id);
            clear_global(env, &mut st.member_edit_name);
            clear_global(env, &mut st.member_edit_tags);
            clear_global(env, &mut st.member_edit_pronouns);
            clear_global(env, &mut st.member_edit_role);
            set_status(&mut st, format!("Editando {name}."), false);
            drop(st);
            render(env);
            return;
        }
        id if id >= CLICK_MEMBER_DELETE_BASE && id < CLICK_NOTE_EDIT_BASE => {
            let idx = (id - CLICK_MEMBER_DELETE_BASE) as usize;
            let Some((member_id, name)) = st
                .members
                .get(idx)
                .map(|m| (m.id.clone(), m.name.clone()))
            else {
                return;
            };
            if st.pending_delete_member.as_deref() == Some(member_id.as_str()) {
                st.pending_delete_member = None;
                set_status(&mut st, "Excluindo membro…", false);
                (Task::DeleteMember { id: member_id }, TASK_DELETE_MEMBER)
            } else {
                st.pending_delete_member = Some(member_id);
                set_status(
                    &mut st,
                    format!("Toque de novo em Confirmar exclusão para apagar {name}."),
                    false,
                );
                drop(st);
                render(env);
                return;
            }
        }
        id if id >= CLICK_NOTE_EDIT_BASE && id < CLICK_NOTE_PIN_BASE => {
            let idx = (id - CLICK_NOTE_EDIT_BASE) as usize;
            let Some(note) = st.notes.get(idx) else {
                return;
            };
            st.editing_note_id = Some(note.id.clone());
            clear_global(env, &mut st.note_content_edit);
            set_status(&mut st, "Editando nota.", false);
            drop(st);
            render(env);
            return;
        }
        id if id >= CLICK_NOTE_PIN_BASE && id < CLICK_NOTE_DELETE_BASE => {
            let idx = (id - CLICK_NOTE_PIN_BASE) as usize;
            let Some(note) = st.notes.get(idx).cloned() else {
                return;
            };
            let pinned = note_is_pinned(&st, &note);
            set_status(
                &mut st,
                if pinned { "Desafixando nota…" } else { "Fixando nota…" },
                false,
            );
            (
                Task::UpdateNote {
                    id: note.id.clone(),
                    content: note.content.clone(),
                    title: if note.title.is_empty() {
                        None
                    } else {
                        Some(note.title.clone())
                    },
                    category: if note.category.is_empty() {
                        None
                    } else {
                        Some(note.category.clone())
                    },
                    is_pinned: Some(!pinned),
                },
                TASK_UPDATE_NOTE,
            )
        }
        id if id >= CLICK_NOTE_DELETE_BASE => {
            let idx = (id - CLICK_NOTE_DELETE_BASE) as usize;
            let Some(note) = st.notes.get(idx) else {
                return;
            };
            let note_id = note.id.clone();
            set_status(&mut st, "Excluindo nota…", false);
            (Task::DeleteNote { id: note_id }, TASK_DELETE_NOTE)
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

    // Set by arms that completed a successful online call; drives the
    // encrypted snapshot refresh right before the UI re-render.
    let mut online_success = false;

    match task {
        Task::Restore => {
            match session::load(env, activity) {
                None => {
                    let mut st = state().lock().expect("state poisoned");
                    st.cookie = None;
                    st.screen = Screen::Login;
                    set_status(&mut st, "Entre com sua conta de homologação.", false);
                }
                Some(cookie) => match api::members_page(&cookie, PAGE_SIZE, 0) {
                    Ok((members, total)) => {
                        let front = api::current_front(&cookie).ok().flatten();
                        let (notes, pinned) = load_notes_pinned(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.cookie = Some(cookie);
                        st.members_offset = members.len();
                        st.members_total = total;
                        st.members = members;
                        st.front = front;
                        reset_front_draft(&mut st);
                        st.notes = notes;
                        st.notes_offset = st.notes.len();
                        st.notes_has_more = st.notes_offset == PAGE_SIZE;
                        st.pinned_note_id = pinned;
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, "Sessão restaurada.", false);
                    }
                    Err(msg) if is_auth_error(&msg) => {
                        session::clear(env, activity);
                        session::cache_clear(env, activity);
                        let mut st = state().lock().expect("state poisoned");
                        st.cookie = None;
                        st.offline = false;
                        st.snapshot_at = String::new();
                        st.screen = Screen::Login;
                        set_status(&mut st, msg, true);
                    }
                    Err(msg) => {
                        // Network/other failure: keep the session and show
                        // this owner's encrypted snapshot when there is one.
                        match load_snapshot(env, activity, &cookie) {
                            Some(snapshot) => {
                                let mut st = state().lock().expect("state poisoned");
                                st.cookie = Some(cookie);
                                apply_snapshot(&mut st, snapshot);
                                st.screen = Screen::Members;
                                set_status(
                                    &mut st,
                                    "Você está offline — exibindo os dados salvos.",
                                    false,
                                );
                            }
                            None => {
                                let mut st = state().lock().expect("state poisoned");
                                st.cookie = Some(cookie);
                                st.screen = Screen::Login;
                                set_status(&mut st, msg, true);
                            }
                        }
                    }
                },
            }
        }
        Task::Login { email, password } => {
            match api::login(&email, &password) {
                Ok(cookie) => {
                    session::save(env, activity, &cookie);
                    // A new session never inherits the previous owner's
                    // cached snapshot (also enforced by the fingerprint).
                    session::cache_clear(env, activity);
                    let (members, total) = members_first_page(&cookie);
                    let front = api::current_front(&cookie).ok().flatten();
                    let (notes, pinned) = load_notes_pinned(&cookie);
                    let mut st = state().lock().expect("state poisoned");
                    st.cookie = Some(cookie);
                    st.members_offset = members.len();
                    st.members_total = total;
                    st.members = members;
                    st.front = front;
                    reset_front_draft(&mut st);
                    st.notes = notes;
                    st.notes_offset = st.notes.len();
                    st.notes_has_more = st.notes_offset == PAGE_SIZE;
                    st.pinned_note_id = pinned;
                    st.screen = Screen::Members;
                    online_success = true;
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
                match api::members_page(&cookie, PAGE_SIZE, 0) {
                    Ok((members, total)) => {
                        let mut st = state().lock().expect("state poisoned");
                        st.members_offset = members.len();
                        st.members_total = total;
                        st.members = members;
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, "Membros atualizados.", false);
                    }
                    Err(msg) => fail_load(env, activity, Screen::Members, msg),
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
                        reset_front_draft(&mut st);
                        st.screen = Screen::Front;
                        online_success = true;
                        set_status(&mut st, "Frente atualizada.", false);
                    }
                    Err(msg) => fail_load(env, activity, Screen::Front, msg),
                }
            }
        }
        Task::LoadNotes => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::notes_page(&cookie, PAGE_SIZE, 0) {
                    Ok(notes) => {
                        let pinned = api::pinned_note_id(&cookie).ok().flatten();
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.notes_offset = st.notes.len();
                        st.notes_has_more = st.notes_offset == PAGE_SIZE;
                        st.pinned_note_id = pinned;
                        st.screen = Screen::Notes;
                        online_success = true;
                        set_status(&mut st, "Notas atualizadas.", false);
                    }
                    Err(msg) => fail_load(env, activity, Screen::Notes, msg),
                }
            }
        }
        Task::SetFrontDetailed { member_ids, tiers, note } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::set_front_detailed(&cookie, &member_ids, &tiers, &note) {
                    Ok(front) => {
                        let names: Vec<String> = {
                            let st = state().lock().expect("state poisoned");
                            member_ids.iter().map(|id| member_name(&st, id)).collect()
                        };
                        let mut st = state().lock().expect("state poisoned");
                        st.front = Some(front);
                        reset_front_draft(&mut st);
                        st.screen = Screen::Front;
                        online_success = true;
                        set_status(&mut st, format!("Frente salva: {}", names.join(", ")), false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Front, msg),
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
                        reset_front_draft(&mut st);
                        st.screen = Screen::Front;
                        online_success = true;
                        set_status(&mut st, "Frente encerrada.", false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Front, msg),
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
                        let (notes, pinned) = load_notes_pinned(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.notes_offset = st.notes.len();
                        st.notes_has_more = st.notes_offset == PAGE_SIZE;
                        st.pinned_note_id = pinned;
                        st.clear_note_create = true;
                        st.screen = Screen::Notes;
                        online_success = true;
                        set_status(&mut st, "Nota salva.", false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Notes, msg),
                }
            }
        }
        Task::CreateMember { name } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::create_member(&cookie, &name) {
                    Ok(()) => {
                        let (members, total) = members_first_page(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.members_offset = members.len();
                        st.members_total = total;
                        st.members = members;
                        st.clear_new_member = true;
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, format!("Membro criado: {name}"), false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Members, msg),
                }
            }
        }
        Task::UpdateMember { id, name, tags, pronouns, role, color, avatar_url } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::update_member(&cookie, &id, &name, &tags, &pronouns, &role, &color, &avatar_url) {
                    Ok(()) => {
                        let (members, total) = members_first_page(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.members_offset = members.len();
                        st.members_total = total;
                        st.members = members;
                        st.editing_member_id = None;
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, format!("Membro atualizado: {name}"), false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Members, msg),
                }
            }
        }
        Task::DeleteMember { id } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                let name = {
                    let st = state().lock().expect("state poisoned");
                    member_name(&st, &id)
                };
                match api::delete_member(&cookie, &id) {
                    Ok(()) => {
                        let (members, total) = members_first_page(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.members_offset = members.len();
                        st.members_total = total;
                        st.members = members;
                        st.pending_delete_member = None;
                        if st.editing_member_id.as_deref() == Some(id.as_str()) {
                            st.editing_member_id = None;
                        }
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, format!("Membro excluído: {name}"), false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Members, msg),
                }
            }
        }
        Task::UpdateNote { id, content, title, category, is_pinned } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::update_note(
                    &cookie,
                    &id,
                    &content,
                    title.as_deref(),
                    category.as_deref(),
                    is_pinned,
                ) {
                    Ok(()) => {
                        let (notes, pinned) = load_notes_pinned(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.notes_offset = st.notes.len();
                        st.notes_has_more = st.notes_offset == PAGE_SIZE;
                        st.pinned_note_id = pinned;
                        if st.editing_note_id.as_deref() == Some(id.as_str()) {
                            st.editing_note_id = None;
                        }
                        st.screen = Screen::Notes;
                        let msg = match is_pinned {
                            Some(true) => "Nota fixada.",
                            Some(false) => "Nota desafixada.",
                            None => "Nota atualizada.",
                        };
                        online_success = true;
                        set_status(&mut st, msg, false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Notes, msg),
                }
            }
        }
        Task::DeleteNote { id } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::delete_note(&cookie, &id) {
                    Ok(()) => {
                        let (notes, pinned) = load_notes_pinned(&cookie);
                        let mut st = state().lock().expect("state poisoned");
                        st.notes = notes;
                        st.notes_offset = st.notes.len();
                        st.notes_has_more = st.notes_offset == PAGE_SIZE;
                        st.pinned_note_id = pinned;
                        if st.editing_note_id.as_deref() == Some(id.as_str()) {
                            st.editing_note_id = None;
                        }
                        st.screen = Screen::Notes;
                        online_success = true;
                        set_status(&mut st, "Nota excluída.", false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Notes, msg),
                }
            }
        }
        Task::LoadMoreMembers { offset } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::members_page(&cookie, PAGE_SIZE, offset) {
                    Ok((page, total)) => {
                        let fetched = page.len();
                        let mut st = state().lock().expect("state poisoned");
                        for member in page {
                            if !st.members.iter().any(|m| m.id == member.id) {
                                st.members.push(member);
                            }
                        }
                        st.members_offset = offset + fetched;
                        st.members_total = total;
                        st.screen = Screen::Members;
                        online_success = true;
                        set_status(&mut st, "Membros atualizados.", false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Members, msg),
                }
            }
        }
        Task::LoadMoreNotes { offset } => {
            let cookie = {
                let st = state().lock().expect("state poisoned");
                st.cookie.clone()
            };
            if let Some(cookie) = cookie {
                match api::notes_page(&cookie, PAGE_SIZE, offset) {
                    Ok(page) => {
                        let fetched = page.len();
                        let mut st = state().lock().expect("state poisoned");
                        for note in page {
                            if !st.notes.iter().any(|n| n.id == note.id) {
                                st.notes.push(note);
                            }
                        }
                        st.notes_offset = offset + fetched;
                        st.notes_has_more = fetched == PAGE_SIZE;
                        st.screen = Screen::Notes;
                        online_success = true;
                        set_status(&mut st, "Notas atualizadas.", false);
                    }
                    Err(msg) => fail_show(env, activity, &mut state().lock().expect("state poisoned"), Screen::Notes, msg),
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
            session::cache_clear(env, activity);
            let mut st = state().lock().expect("state poisoned");
            st.cookie = None;
            st.members.clear();
            st.front = None;
            reset_front_draft(&mut st);
            st.notes.clear();
            st.pinned_note_id = None;
            st.offline = false;
            st.snapshot_at = String::new();
            st.members_offset = 0;
            st.members_total = 0;
            st.notes_offset = 0;
            st.notes_has_more = false;
            st.search_query = String::new();
            st.editing_member_id = None;
            st.editing_note_id = None;
            st.pending_delete_member = None;
            st.screen = Screen::Login;
            set_status(&mut st, "Você saiu.", false);
        }
    }

    if online_success {
        persist_snapshot(env, activity);
    }

    post_to_ui(env);
}

fn members_first_page(cookie: &str) -> (Vec<Member>, usize) {
    api::members_page(cookie, PAGE_SIZE, 0).unwrap_or_default()
}

fn load_notes_pinned(cookie: &str) -> (Vec<NoteItem>, Option<String>) {
    let notes = api::notes_page(cookie, PAGE_SIZE, 0).unwrap_or_default();
    let pinned = api::pinned_note_id(cookie).ok().flatten();
    (notes, pinned)
}

fn fail_show(env: JniEnv, activity: JObj, st: &mut State, screen: Screen, msg: String) {
    if is_auth_error(&msg) {
        st.screen = Screen::Login;
        st.cookie = None;
        st.offline = false;
        st.snapshot_at = String::new();
        session::clear(env, activity);
        session::cache_clear(env, activity);
    } else {
        st.screen = screen;
        st.offline = true;
    }
    set_status(st, msg, true);
}

/// A failed tab load: auth errors still drop the session, but a network
/// failure keeps the user on the target screen with whatever is already
/// in memory (the cached snapshot when restored offline).
fn fail_load(env: JniEnv, activity: JObj, screen: Screen, msg: String) {
    let mut st = state().lock().expect("state poisoned");
    if is_auth_error(&msg) {
        st.cookie = None;
        st.offline = false;
        st.snapshot_at = String::new();
        session::clear(env, activity);
        session::cache_clear(env, activity);
        st.screen = Screen::Login;
    } else {
        st.screen = screen;
        st.offline = true;
    }
    set_status(&mut st, msg, true);
}

/// `NativeBridge.nativeOnUiResult()` — main thread; re-render from state.
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeOnUiResult(
    env: JniEnv,
    _class: JObj,
) {
    render(env);
}
