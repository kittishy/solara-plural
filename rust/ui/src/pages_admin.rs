//! SSR admin pages mirroring the TS pages under `app/(admin)/admin/`.
//!
//! The gate is NOT here: `AdminShell` + `requireAdmin` in TS run in the
//! layout, and the Rust HTTP layer (`admin_pages_http`) resolves the admin
//! before calling these renderers, exactly like `preview.rs` resolves the
//! session owner before rendering notes. These functions only turn
//! already-authorized view data into HTML with the shared `document()`
//! shell and `notes.css` variables; every user-controlled string is a
//! Leptos text/attribute interpolation, which escapes it.

use crate::{Labels, document, labels};
use leptos::prelude::*;
use percent_encoding::utf8_percent_encode;

fn enc(id: &str) -> String {
    utf8_percent_encode(id, crate::PATH_COMPONENT).to_string()
}

fn admin_path(lang: &str) -> String {
    format!("/{lang}/admin")
}

fn user_path(lang: &str, id: &str) -> String {
    format!("{}/users/{}", admin_path(lang), enc(id))
}

/// Dashboard metrics, mirroring `getAdminMetrics` field-for-field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminDashboardView {
    pub total_accounts: i64,
    pub system_accounts: i64,
    pub singlet_accounts: i64,
    pub suspended_accounts: i64,
    pub admin_accounts: i64,
    pub new_accounts_7d: i64,
    pub new_accounts_30d: i64,
    pub total_members: i64,
    pub total_notes: i64,
    pub active_fronts: i64,
    pub pending_friend_requests: i64,
    pub total_friendships: i64,
    pub total_blocks: i64,
    pub signups_by_day: Vec<(String, i64)>,
    pub maintenance_enabled: bool,
}

/// One `admin_audit_log` row (latest 200), as the TS audit page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntryView {
    pub action: String,
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    pub actor_email: Option<String>,
    pub actor_system_id: Option<String>,
    pub metadata: Option<String>,
    pub created_at: String,
}

/// One published announcement on the maintenance page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnouncementView {
    pub id: String,
    pub title: String,
    pub body: String,
    pub level: String,
    pub active: bool,
    pub pushed_at: Option<String>,
    pub created_at: String,
}

/// Maintenance mode + announcements, mirroring `maintenance/page.tsx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceView {
    pub enabled: bool,
    pub message: Option<String>,
    pub announcements: Vec<AnnouncementView>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequestView {
    pub sender_name: Option<String>,
    pub receiver_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentBlockView {
    pub blocker_name: Option<String>,
    pub blocked_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuspendedAccountView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub suspended_reason: Option<String>,
}

/// Moderation & health lists, mirroring `moderation/page.tsx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModerationView {
    pub pending_requests: Vec<PendingRequestView>,
    pub recent_blocks: Vec<RecentBlockView>,
    pub suspended: Vec<SuspendedAccountView>,
    pub db_version: String,
    pub environment: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUserRowView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub account_type: String,
    pub is_admin: bool,
    pub suspended: bool,
    pub member_count: i64,
    pub created_at: String,
}

/// Accounts list state for `users/page.tsx` (search + filter preserved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUsersView {
    pub rows: Vec<AdminUserRowView>,
    pub total: i64,
    pub query: String,
    pub filter: String,
}

/// Account detail for `users/[id]/page.tsx`, plus one-shot action results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUserDetailView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub description: Option<String>,
    pub account_type: String,
    pub is_admin: bool,
    pub suspended_at: Option<String>,
    pub suspended_reason: Option<String>,
    pub deletion_scheduled_for: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub members: i64,
    pub notes: i64,
    pub fronts: i64,
    pub reset_path: Option<String>,
    pub error: Option<String>,
}

struct A {
    dashboard: &'static str,
    accounts: &'static str,
    maintenance: &'static str,
    moderation: &'static str,
    audit: &'static str,
    back_to_app: &'static str,
    overview: &'static str,
    maintenance_active: &'static str,
    maintenance_blocked_note: &'static str,
    total_accounts: &'static str,
    new_7d: &'static str,
    suspended: &'static str,
    administrators: &'static str,
    systems: &'static str,
    singlets: &'static str,
    members_alters: &'static str,
    active_fronts: &'static str,
    notes: &'static str,
    friendships: &'static str,
    pending_requests: &'static str,
    blocks: &'static str,
    database: &'static str,
    signups_30d: &'static str,
    in_last_30d: &'static str,
    audit_subtitle: &'static str,
    no_actions: &'static str,
    by: &'static str,
    maint_title: &'static str,
    maint_subtitle: &'static str,
    maintenance_mode: &'static str,
    active: &'static str,
    disabled: &'static str,
    app_blocked: &'static str,
    maint_only_admins: &'static str,
    enable: &'static str,
    disable: &'static str,
    save_message: &'static str,
    message_label: &'static str,
    message_placeholder: &'static str,
    new_announcement: &'static str,
    title: &'static str,
    body: &'static str,
    level: &'static str,
    info: &'static str,
    warning: &'static str,
    critical: &'static str,
    push_everyone: &'static str,
    publish: &'static str,
    published: &'static str,
    no_announcements: &'static str,
    activate: &'static str,
    deactivate: &'static str,
    delete: &'static str,
    confirm_delete: &'static str,
    push_sent: &'static str,
    inactive: &'static str,
    mod_title: &'static str,
    mod_subtitle: &'static str,
    recent_blocks: &'static str,
    suspended_accounts: &'static str,
    no_suspended: &'static str,
    no_pending: &'static str,
    no_blocks: &'static str,
    blocked_verb: &'static str,
    system_health: &'static str,
    environment: &'static str,
    ok: &'static str,
    accounts_total: &'static str,
    search_ph: &'static str,
    search_accounts: &'static str,
    all: &'static str,
    filter_suspended: &'static str,
    admins: &'static str,
    back_accounts: &'static str,
    not_found: &'static str,
    admin_badge: &'static str,
    suspended_badge: &'static str,
    singlet: &'static str,
    system: &'static str,
    members_count: &'static str,
    email: &'static str,
    description: &'static str,
    created: &'static str,
    updated: &'static str,
    suspended_at: &'static str,
    reason: &'static str,
    deletion_scheduled: &'static str,
    members: &'static str,
    fronts: &'static str,
    actions: &'static str,
    suspend: &'static str,
    unsuspend: &'static str,
    suspension_reason: &'static str,
    reset_password: &'static str,
    reset_link_note: &'static str,
    reset_link_valid: &'static str,
    delete_account: &'static str,
    unknown: &'static str,
    dash_word: &'static str,
}

fn a_labels(copy: Labels) -> A {
    match copy.lang {
        "pt-BR" => A {
            dashboard: "Painel",
            accounts: "Contas",
            maintenance: "Manutenção e avisos",
            moderation: "Moderação e saúde",
            audit: "Registro de auditoria",
            back_to_app: "Voltar ao app",
            overview: "Visão geral da Solara",
            maintenance_active: "Modo de manutenção ativo.",
            maintenance_blocked_note: "O app principal está bloqueado para usuários comuns.",
            total_accounts: "Total de contas",
            new_7d: "Novas (7 dias)",
            suspended: "Suspensas",
            administrators: "Administradores",
            systems: "Sistemas",
            singlets: "Singlets",
            members_alters: "Membros (alters)",
            active_fronts: "Frentes ativas",
            notes: "Notas",
            friendships: "Amizades",
            pending_requests: "Solicitações pendentes",
            blocks: "Bloqueios",
            database: "Banco de dados",
            signups_30d: "Cadastros (últimos 30 dias)",
            in_last_30d: "nos últimos 30 dias",
            audit_subtitle: "Registro de ações administrativas (últimos 200)",
            no_actions: "Nenhuma ação registrada ainda.",
            by: "por",
            maint_title: "Manutenção e avisos",
            maint_subtitle: "Controle o app principal e alcance seus usuários",
            maintenance_mode: "Modo de manutenção",
            active: "Ativo",
            disabled: "Desativado",
            app_blocked: "app bloqueado",
            maint_only_admins: "Quando ativo, apenas administradores acessam o app principal.",
            enable: "Ativar",
            disable: "Desativar",
            save_message: "Salvar mensagem",
            message_label: "Mensagem exibida aos usuários",
            message_placeholder: "Ex.: voltamos em alguns minutos 💛",
            new_announcement: "Novo aviso",
            title: "Título",
            body: "Mensagem",
            level: "Nível",
            info: "Info",
            warning: "Aviso",
            critical: "Crítico",
            push_everyone: "Enviar push para todos",
            publish: "Publicar aviso",
            published: "Avisos publicados",
            no_announcements: "Nenhum aviso publicado ainda.",
            activate: "Ativar",
            deactivate: "Desativar",
            delete: "Excluir",
            confirm_delete: "Confirmo a exclusão",
            push_sent: "push enviado",
            inactive: "inativo",
            mod_title: "Moderação e saúde",
            mod_subtitle: "Solicitações, bloqueios, suspensões e status do sistema",
            recent_blocks: "Bloqueios recentes",
            suspended_accounts: "Contas suspensas",
            no_suspended: "Nenhuma conta suspensa.",
            no_pending: "Nenhuma solicitação pendente.",
            no_blocks: "Nenhum bloqueio registrado.",
            blocked_verb: "bloqueou",
            system_health: "Saúde do sistema",
            environment: "Ambiente",
            ok: "OK",
            accounts_total: "contas no total",
            search_ph: "Buscar por nome ou e-mail…",
            search_accounts: "Buscar contas",
            all: "Todas",
            filter_suspended: "Suspensas",
            admins: "Admins",
            back_accounts: "Voltar para contas",
            not_found: "Conta não encontrada.",
            admin_badge: "admin",
            suspended_badge: "suspensa",
            singlet: "Singlet",
            system: "Sistema",
            members_count: "membros",
            email: "E-mail",
            description: "Descrição",
            created: "Criada em",
            updated: "Atualizada em",
            suspended_at: "Suspensa em",
            reason: "Motivo",
            deletion_scheduled: "Exclusão agendada",
            members: "Membros",
            fronts: "Frentes",
            actions: "Ações",
            suspend: "Suspender",
            unsuspend: "Remover suspensão",
            suspension_reason: "Motivo da suspensão (opcional)",
            reset_password: "Redefinir senha",
            reset_link_note: "Compartilhe este link com segurança. Ele é exibido apenas uma vez.",
            reset_link_valid: "Link de redefinição de senha (válido por 30 min):",
            delete_account: "Excluir conta",
            unknown: "?",
            dash_word: "—",
        },
        "es" => A {
            dashboard: "Panel",
            accounts: "Cuentas",
            maintenance: "Mantenimiento y avisos",
            moderation: "Moderación y salud",
            audit: "Registro de auditoría",
            back_to_app: "Volver a la app",
            overview: "Resumen de Solara",
            maintenance_active: "Modo de mantenimiento activo.",
            maintenance_blocked_note: "La app principal está bloqueada para usuarios comunes.",
            total_accounts: "Total de cuentas",
            new_7d: "Nuevas (7 días)",
            suspended: "Suspendidas",
            administrators: "Administradores",
            systems: "Sistemas",
            singlets: "Singlets",
            members_alters: "Miembros (alters)",
            active_fronts: "Frentes activos",
            notes: "Notas",
            friendships: "Amistades",
            pending_requests: "Solicitudes pendientes",
            blocks: "Bloqueos",
            database: "Base de datos",
            signups_30d: "Registros (últimos 30 días)",
            in_last_30d: "en los últimos 30 días",
            audit_subtitle: "Registro de acciones administrativas (últimos 200)",
            no_actions: "Aún no hay acciones registradas.",
            by: "por",
            maint_title: "Mantenimiento y avisos",
            maint_subtitle: "Controla la app principal y llega a tus usuarios",
            maintenance_mode: "Modo de mantenimiento",
            active: "Activo",
            disabled: "Desactivado",
            app_blocked: "app bloqueada",
            maint_only_admins: "Cuando está activo, solo los administradores acceden a la app principal.",
            enable: "Activar",
            disable: "Desactivar",
            save_message: "Guardar mensaje",
            message_label: "Mensaje mostrado a los usuarios",
            message_placeholder: "Ej.: volvemos en unos minutos 💛",
            new_announcement: "Nuevo aviso",
            title: "Título",
            body: "Mensaje",
            level: "Nivel",
            info: "Info",
            warning: "Advertencia",
            critical: "Crítico",
            push_everyone: "Enviar push a todos",
            publish: "Publicar aviso",
            published: "Avisos publicados",
            no_announcements: "Aún no hay avisos publicados.",
            activate: "Activar",
            deactivate: "Desactivar",
            delete: "Eliminar",
            confirm_delete: "Confirmo la eliminación",
            push_sent: "push enviado",
            inactive: "inactivo",
            mod_title: "Moderación y salud",
            mod_subtitle: "Solicitudes, bloqueos, suspensiones y estado del sistema",
            recent_blocks: "Bloqueos recientes",
            suspended_accounts: "Cuentas suspendidas",
            no_suspended: "No hay cuentas suspendidas.",
            no_pending: "No hay solicitudes pendientes.",
            no_blocks: "No hay bloqueos registrados.",
            blocked_verb: "bloqueó a",
            system_health: "Salud del sistema",
            environment: "Entorno",
            ok: "OK",
            accounts_total: "cuentas en total",
            search_ph: "Buscar por nombre o correo…",
            search_accounts: "Buscar cuentas",
            all: "Todas",
            filter_suspended: "Suspendidas",
            admins: "Admin",
            back_accounts: "Volver a cuentas",
            not_found: "Cuenta no encontrada.",
            admin_badge: "admin",
            suspended_badge: "suspendida",
            singlet: "Singlet",
            system: "Sistema",
            members_count: "miembros",
            email: "Correo electrónico",
            description: "Descripción",
            created: "Creada",
            updated: "Actualizada",
            suspended_at: "Suspendida en",
            reason: "Motivo",
            deletion_scheduled: "Eliminación programada",
            members: "Miembros",
            fronts: "Frentes",
            actions: "Acciones",
            suspend: "Suspender",
            unsuspend: "Quitar suspensión",
            suspension_reason: "Motivo de la suspensión (opcional)",
            reset_password: "Restablecer contraseña",
            reset_link_note: "Comparte este enlace de forma segura. Se muestra solo una vez.",
            reset_link_valid: "Enlace de restablecimiento (válido 30 min):",
            delete_account: "Eliminar cuenta",
            unknown: "?",
            dash_word: "—",
        },
        _ => A {
            dashboard: "Dashboard",
            accounts: "Accounts",
            maintenance: "Maintenance & Announcements",
            moderation: "Moderation & Health",
            audit: "Audit log",
            back_to_app: "Back to app",
            overview: "Solara overview",
            maintenance_active: "Maintenance mode active.",
            maintenance_blocked_note: "The main app is blocked for regular users.",
            total_accounts: "Total accounts",
            new_7d: "New (7 days)",
            suspended: "Suspended",
            administrators: "Administrators",
            systems: "Systems",
            singlets: "Singlets",
            members_alters: "Members (alters)",
            active_fronts: "Active fronts",
            notes: "Notes",
            friendships: "Friendships",
            pending_requests: "Pending requests",
            blocks: "Blocks",
            database: "Database",
            signups_30d: "Signups (last 30 days)",
            in_last_30d: "in the last 30 days",
            audit_subtitle: "Administrative action log (latest 200)",
            no_actions: "No actions recorded yet.",
            by: "by",
            maint_title: "Maintenance & Announcements",
            maint_subtitle: "Control the main app and reach your users",
            maintenance_mode: "Maintenance mode",
            active: "Active",
            disabled: "Disabled",
            app_blocked: "app blocked",
            maint_only_admins: "When active, only administrators can access the main app.",
            enable: "Enable",
            disable: "Disable",
            save_message: "Save message",
            message_label: "Message shown to users",
            message_placeholder: "e.g. We'll be back in a few minutes 💛",
            new_announcement: "New announcement",
            title: "Title",
            body: "Message",
            level: "Level",
            info: "Info",
            warning: "Warning",
            critical: "Critical",
            push_everyone: "Send push notification to everyone",
            publish: "Publish announcement",
            published: "Published announcements",
            no_announcements: "No announcements published yet.",
            activate: "Activate",
            deactivate: "Deactivate",
            delete: "Delete",
            confirm_delete: "I confirm the deletion",
            push_sent: "push sent",
            inactive: "inactive",
            mod_title: "Moderation & Health",
            mod_subtitle: "Requests, blocks, suspensions, and system status",
            recent_blocks: "Recent blocks",
            suspended_accounts: "Suspended accounts",
            no_suspended: "No suspended accounts.",
            no_pending: "No pending requests.",
            no_blocks: "No blocks recorded.",
            blocked_verb: "blocked",
            system_health: "System health",
            environment: "Environment",
            ok: "OK",
            accounts_total: "accounts in total",
            search_ph: "Search by name or email…",
            search_accounts: "Search accounts",
            all: "All",
            filter_suspended: "Suspended",
            admins: "Admins",
            back_accounts: "Back to accounts",
            not_found: "Account not found.",
            admin_badge: "admin",
            suspended_badge: "suspended",
            singlet: "Singlet",
            system: "System",
            members_count: "members",
            email: "Email",
            description: "Description",
            created: "Created",
            updated: "Updated",
            suspended_at: "Suspended at",
            reason: "Reason",
            deletion_scheduled: "Deletion scheduled",
            members: "Members",
            fronts: "Fronts",
            actions: "Actions",
            suspend: "Suspend",
            unsuspend: "Remove suspension",
            suspension_reason: "Suspension reason (optional)",
            reset_password: "Reset password",
            reset_link_note: "Share this link with the user securely. It is shown only once.",
            reset_link_valid: "Password reset link (valid for 30 min):",
            delete_account: "Delete account",
            unknown: "?",
            dash_word: "—",
        },
    }
}

/// TS `ACTION_LABELS` from `audit/page.tsx`; unknown actions show raw.
fn action_label<'a>(action: &'a str, a: &A) -> &'a str {
    let _ = a;
    match action {
        "user.update" => "Account updated",
        "user.delete" => "Account deleted",
        "user.reset_password" => "Password reset",
        "settings.update" => "Settings updated",
        "announcement.create" => "Announcement created",
        "announcement.update" => "Announcement updated",
        "announcement.delete" => "Announcement deleted",
        other => other,
    }
}

fn nav(copy: Labels, a: &A) -> impl IntoView {
    let base = admin_path(copy.lang);
    view! {
        <nav aria-label="Admin">
            <ul>
                <li><a href=base.clone()>{a.dashboard}</a></li>
                <li><a href=format!("{base}/users")>{a.accounts}</a></li>
                <li><a href=format!("{base}/maintenance")>{a.maintenance}</a></li>
                <li><a href=format!("{base}/moderation")>{a.moderation}</a></li>
                <li><a href=format!("{base}/audit")>{a.audit}</a></li>
                <li><a href=format!("/{}", copy.lang)>{a.back_to_app}</a></li>
            </ul>
        </nav>
    }
}

fn stat_row(label: &'static str, value: i64) -> impl IntoView {
    view! { <li><strong>{label}</strong> <span>{value}</span></li> }
}

pub fn render_admin_dashboard_page(locale: &str, view: &AdminDashboardView) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let stats = [
        stat_row(a.total_accounts, view.total_accounts),
        stat_row(a.new_7d, view.new_accounts_7d),
        stat_row(a.suspended, view.suspended_accounts),
        stat_row(a.administrators, view.admin_accounts),
        stat_row(a.systems, view.system_accounts),
        stat_row(a.singlets, view.singlet_accounts),
        stat_row(a.members_alters, view.total_members),
        stat_row(a.active_fronts, view.active_fronts),
        stat_row(a.notes, view.total_notes),
        stat_row(a.friendships, view.total_friendships),
        stat_row(a.pending_requests, view.pending_friend_requests),
        stat_row(a.blocks, view.total_blocks),
    ]
    .into_iter()
    .collect_view();
    let days = if view.signups_by_day.is_empty() {
        view! { <p class="empty">{a.no_actions}</p> }.into_any()
    } else {
        view! {
            <ul>
                {view
                    .signups_by_day
                    .iter()
                    .map(|(date, count)| {
                        view! { <li><span>{date.clone()}</span> <strong>{*count}</strong></li> }
                    })
                    .collect_view()}
            </ul>
        }
        .into_any()
    };
    document(
        copy,
        a.dashboard,
        view! {
            {nav(copy, &a)}
            <h1>{a.dashboard}</h1>
            <p class="metadata">{a.overview}</p>
            {view.maintenance_enabled.then(|| {
                view! { <p role="alert"><strong>{a.maintenance_active}</strong> {a.maintenance_blocked_note}</p> }
            })}
            <ul>
                {stats}
                <li><span>{a.new_7d}</span> <span class="metadata">{view.new_accounts_30d} {a.in_last_30d}</span></li>
            </ul>
            <h2>{a.signups_30d}</h2>
            {days}
        },
    )
}

pub fn render_admin_audit_page(locale: &str, entries: &[AuditEntryView]) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let rows = entries
        .iter()
        .map(|e| {
            let label = action_label(&e.action, &a).to_owned();
            let target = match (&e.target_type, &e.target_id) {
                (Some(t), Some(id)) => Some(format!("{t}: {id}")),
                (Some(t), None) => Some(t.clone()),
                _ => None,
            };
            let actor = e
                .actor_email
                .clone()
                .or_else(|| e.actor_system_id.clone())
                .unwrap_or_else(|| a.unknown.to_owned());
            view! {
                <li>
                    <strong>{label}</strong>
                    {target.map(|t| view! { <span class="metadata">{t}</span> })}
                    <span class="metadata">{e.created_at.clone()}</span>
                    <p class="metadata">{a.by} {actor}</p>
                    {e.metadata.clone().map(|m| view! { <p class="content">{m}</p> })}
                </li>
            }
        })
        .collect_view();
    let empty = entries.is_empty();
    document(
        copy,
        a.audit,
        view! {
            {nav(copy, &a)}
            <h1>{a.audit}</h1>
            <p class="metadata">{a.audit_subtitle}</p>
            {empty.then(|| view! { <p class="empty">{a.no_actions}</p> })}
            {(!empty).then(|| view! { <ul>{rows}</ul> })}
        },
    )
}

pub fn render_admin_maintenance_page(locale: &str, view: &MaintenanceView) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let base = admin_path(copy.lang);
    let settings_action = format!("{base}/maintenance/settings");
    let create_action = format!("{base}/maintenance/announcements");
    let state_text = if view.enabled { a.active } else { a.disabled };
    let toggle_label = if view.enabled { a.disable } else { a.enable };
    let message_value = view.message.clone().unwrap_or_default();
    let announcements = view
        .announcements
        .iter()
        .map(|ann| {
            let toggle_action = format!("{create_action}/{}/toggle", enc(&ann.id));
            let delete_action = format!("{create_action}/{}/delete", enc(&ann.id));
            let toggle_label = if ann.active { a.deactivate } else { a.activate };
            let active_text = if ann.active { a.active } else { a.inactive };
            let next_active = (!ann.active).to_string();
            view! {
                <li>
                    <p><strong>{ann.title.clone()}</strong> <span class="metadata">{ann.level.clone()} {"·"} {active_text}</span>
                    {ann.pushed_at.as_ref().map(|_| view! { <span class="metadata">{a.push_sent}</span> })}</p>
                    <p>{ann.body.clone()}</p>
                    <p class="metadata">{ann.created_at.clone()}</p>
                    <form method="post" action=toggle_action>
                        <input type="hidden" name="active" value=next_active/>
                        <button type="submit">{toggle_label}</button>
                    </form>
                    <form method="post" action=delete_action>
                        <label class="toggle"><input type="checkbox" name="confirm" value="true" required/>{a.confirm_delete}</label>
                        <button type="submit">{a.delete}</button>
                    </form>
                </li>
            }
        })
        .collect_view();
    let no_ann = view.announcements.is_empty();
    document(
        copy,
        a.maint_title,
        view! {
            {nav(copy, &a)}
            <h1>{a.maint_title}</h1>
            <p class="metadata">{a.maint_subtitle}</p>
            {view.error.clone().map(|e| view! { <p role="alert">{e}</p> })}
            <h2>{a.maintenance_mode}</h2>
            <p><strong>{state_text}</strong> {view.enabled.then(|| view! { <span>{format!("({})", a.app_blocked)}</span> })}</p>
            <p class="metadata">{a.maint_only_admins}</p>
            <form method="post" action=settings_action>
                <label for="maint-message">{a.message_label}</label>
                <input id="maint-message" name="maintenance_message" value=message_value placeholder=a.message_placeholder/>
                <div>
                    <button type="submit" name="intent" value="toggle">{toggle_label}</button>
                    <button type="submit" name="intent" value="save">{a.save_message}</button>
                </div>
            </form>
            <h2>{a.new_announcement}</h2>
            <form class="editor" method="post" action=create_action>
                <label for="ann-title">{a.title}</label>
                <input id="ann-title" name="title" required/>
                <label for="ann-body">{a.body}</label>
                <textarea id="ann-body" name="body" rows="3" required></textarea>
                <label for="ann-level">{a.level}</label>
                <select id="ann-level" name="level">
                    <option value="info">{a.info}</option>
                    <option value="warning">{a.warning}</option>
                    <option value="critical">{a.critical}</option>
                </select>
                <label class="toggle"><input type="checkbox" name="push" value="true"/>{a.push_everyone}</label>
                <button type="submit">{a.publish}</button>
            </form>
            <h2>{a.published}</h2>
            {no_ann.then(|| view! { <p class="empty">{a.no_announcements}</p> })}
            {(!no_ann).then(|| view! { <ul>{announcements}</ul> })}
        },
    )
}

pub fn render_admin_moderation_page(locale: &str, view: &ModerationView) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let suspended = view
        .suspended
        .iter()
        .map(|s| {
            view! {
                <li>
                    <strong>{s.name.clone()}</strong> <span class="metadata">{a.suspended_badge} {"·"} {s.email.clone()}</span>
                    {s.suspended_reason.clone().map(|r| view! { <p>{r}</p> })}
                </li>
            }
        })
        .collect_view();
    let pending = view
        .pending_requests
        .iter()
        .map(|r| {
            view! {
                <li>
                    <strong>{r.sender_name.clone().unwrap_or_else(|| a.unknown.to_owned())}</strong>
                    <span>{" → "}</span>
                    <strong>{r.receiver_name.clone().unwrap_or_else(|| a.unknown.to_owned())}</strong>
                    <span class="metadata">{r.created_at.clone()}</span>
                </li>
            }
        })
        .collect_view();
    let blocks = view
        .recent_blocks
        .iter()
        .map(|b| {
            view! {
                <li>
                    <strong>{b.blocker_name.clone().unwrap_or_else(|| a.unknown.to_owned())}</strong>
                    <span>{" "}{a.blocked_verb}{" "}</span>
                    <strong>{b.blocked_name.clone().unwrap_or_else(|| a.unknown.to_owned())}</strong>
                    <span class="metadata">{b.created_at.clone()}</span>
                </li>
            }
        })
        .collect_view();
    document(
        copy,
        a.mod_title,
        view! {
            {nav(copy, &a)}
            <h1>{a.mod_title}</h1>
            <p class="metadata">{a.mod_subtitle}</p>
            <ul>
                {stat_row(a.pending_requests, view.pending_requests.len() as i64)}
                {stat_row(a.recent_blocks, view.recent_blocks.len() as i64)}
                {stat_row(a.suspended_accounts, view.suspended.len() as i64)}
                <li><strong>{a.database}</strong> <span>{a.ok}</span></li>
            </ul>
            <h2>{a.suspended_accounts}</h2>
            {view.suspended.is_empty().then(|| view! { <p class="empty">{a.no_suspended}</p> })}
            {(!view.suspended.is_empty()).then(|| view! { <ul>{suspended}</ul> })}
            <h2>{a.pending_requests}</h2>
            {view.pending_requests.is_empty().then(|| view! { <p class="empty">{a.no_pending}</p> })}
            {(!view.pending_requests.is_empty()).then(|| view! { <ul>{pending}</ul> })}
            <h2>{a.recent_blocks}</h2>
            {view.recent_blocks.is_empty().then(|| view! { <p class="empty">{a.no_blocks}</p> })}
            {(!view.recent_blocks.is_empty()).then(|| view! { <ul>{blocks}</ul> })}
            <h2>{a.system_health}</h2>
            <ul>
                <li><span>{a.database}</span> <strong>{view.db_version.clone()}</strong></li>
                <li><span>{a.environment}</span> <span>{view.environment.clone()}</span></li>
            </ul>
        },
    )
}

pub fn render_admin_users_page(locale: &str, view: &AdminUsersView) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let base = format!("{}/users", admin_path(copy.lang));
    let rows = view
        .rows
        .iter()
        .map(|r| {
            let href = user_path(copy.lang, &r.id);
            let kind = if r.account_type == "singlet" {
                a.singlet
            } else {
                a.system
            };
            view! {
                <li>
                    <a class="note-link" href=href>
                        <strong>{r.name.clone()}</strong>
                        {r.is_admin.then(|| view! { <span class="metadata">{a.admin_badge}</span> })}
                        {r.suspended.then(|| view! { <span class="metadata">{a.suspended_badge}</span> })}
                        <span class="metadata">{r.email.clone()} {"·"} {kind} {"·"} {r.member_count} {a.members_count}</span>
                    </a>
                </li>
            }
        })
        .collect_view();
    let filter_options = [
        (a.all, ""),
        (a.filter_suspended, "suspended"),
        (a.admins, "admin"),
        (a.singlets, "singlet"),
    ]
    .iter()
    .map(|(label, value)| {
        let selected = view.filter == *value;
        view! { <option value=*value selected=selected>{*label}</option> }
    })
    .collect_view();
    let empty = view.rows.is_empty();
    document(
        copy,
        a.accounts,
        view! {
            {nav(copy, &a)}
            <h1>{a.accounts}</h1>
            <p class="metadata">{view.total} {a.accounts_total}</p>
            <form role="search" action=base.clone() method="get">
                <label for="admin-user-search">{a.search_accounts}</label>
                <div class="search-row">
                    <input id="admin-user-search" name="q" type="search" value=view.query.clone() placeholder=a.search_ph autocomplete="off"/>
                    <select name="filter" aria-label=a.filter_suspended>{filter_options}</select>
                    <button type="submit">{a.search_accounts}</button>
                </div>
            </form>
            {empty.then(|| view! { <p class="empty">{a.no_actions}</p> })}
            {(!empty).then(|| view! { <ul>{rows}</ul> })}
        },
    )
}

pub fn render_admin_user_detail_page(locale: &str, detail: Option<&AdminUserDetailView>) -> String {
    let copy = labels(locale);
    let a = a_labels(copy);
    let base = format!("{}/users", admin_path(copy.lang));
    let Some(d) = detail else {
        return document(
            copy,
            a.accounts,
            view! {
                {nav(copy, &a)}
                <a href=base.clone()>{a.back_accounts}</a>
                <p class="empty">{a.not_found}</p>
            },
        );
    };
    let back = format!("{}/users", admin_path(copy.lang));
    let id = enc(&d.id);
    let suspend_action = format!("{back}/{id}/suspend");
    let reset_action = format!("{back}/{id}/reset-password");
    let delete_action = format!("{back}/{id}/delete");
    let kind = if d.account_type == "singlet" {
        a.singlet
    } else {
        a.system
    };
    let suspend_label = if d.suspended_at.is_some() {
        a.unsuspend
    } else {
        a.suspend
    };
    let next_suspended = if d.suspended_at.is_some() {
        "false"
    } else {
        "true"
    };
    document(
        copy,
        a.accounts,
        view! {
            {nav(copy, &a)}
            <a href=back.clone()>{a.back_accounts}</a>
            <h1>{d.name.clone()}</h1>
            <p class="metadata">
                <span>{kind}</span>
                {d.is_admin.then(|| view! { <span>{a.admin_badge}</span> })}
                {d.suspended_at.is_some().then(|| view! { <span>{a.suspended_badge}</span> })}
            </p>
            {d.error.clone().map(|e| view! { <p role="alert">{e}</p> })}
            <ul>
                <li><span>{a.email}</span> <strong>{d.email.clone()}</strong></li>
                <li><span>{a.description}</span> <span>{d.description.clone().unwrap_or_else(|| a.dash_word.to_owned())}</span></li>
                <li><span>{a.created}</span> <span>{d.created_at.clone()}</span></li>
                <li><span>{a.updated}</span> <span>{d.updated_at.clone()}</span></li>
                {d.suspended_at.clone().map(|v| view! { <li><span>{a.suspended_at}</span> <span>{v}</span></li> })}
                {d.suspended_reason.clone().map(|v| view! { <li><span>{a.reason}</span> <span>{v}</span></li> })}
                {d.deletion_scheduled_for.clone().map(|v| view! { <li><span>{a.deletion_scheduled}</span> <span>{v}</span></li> })}
            </ul>
            <ul>
                {stat_row(a.members, d.members)}
                {stat_row(a.notes, d.notes)}
                {stat_row(a.fronts, d.fronts)}
            </ul>
            {d.reset_path.clone().map(|path| view! {
                <div>
                    <p><strong>{a.reset_link_valid}</strong></p>
                    <p class="content">{path}</p>
                    <p class="metadata">{a.reset_link_note}</p>
                </div>
            })}
            <h2>{a.actions}</h2>
            <form class="editor" method="post" action=suspend_action>
                <input type="hidden" name="suspended" value=next_suspended/>
                {d.suspended_at.is_none().then(|| view! {
                    <>
                        <label for="suspend-reason">{a.suspension_reason}</label>
                        <input id="suspend-reason" name="reason"/>
                    </>
                })}
                <button type="submit">{suspend_label}</button>
            </form>
            <form method="post" action=reset_action>
                <button type="submit">{a.reset_password}</button>
            </form>
            <form method="post" action=delete_action>
                <label class="toggle"><input type="checkbox" name="confirm" value="true" required/>{a.confirm_delete}</label>
                <button type="submit">{a.delete_account}</button>
            </form>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dashboard() -> AdminDashboardView {
        AdminDashboardView {
            total_accounts: 3,
            system_accounts: 2,
            singlet_accounts: 1,
            suspended_accounts: 0,
            admin_accounts: 1,
            new_accounts_7d: 1,
            new_accounts_30d: 2,
            total_members: 4,
            total_notes: 5,
            active_fronts: 1,
            pending_friend_requests: 0,
            total_friendships: 0,
            total_blocks: 0,
            signups_by_day: vec![("2026-01-01".into(), 2)],
            maintenance_enabled: true,
        }
    }

    #[test]
    fn dashboard_localizes_and_escapes() {
        let html = render_admin_dashboard_page("pt-BR", &dashboard());
        assert!(html.contains("lang=\"pt-BR\""));
        assert!(html.contains("Painel"));
        assert!(html.contains("Modo de manutenção ativo."));
        assert!(html.contains("/pt-BR/admin/users"));
        assert_eq!(html.matches("<script").count(), 1);
        assert!(html.contains("src=\"/pwa-register.js\"></script>"));
    }

    #[test]
    fn maintenance_toggle_reflects_state_and_escapes_message() {
        let view = MaintenanceView {
            enabled: false,
            message: Some("<script>x</script>".into()),
            announcements: vec![AnnouncementView {
                id: "a/1".into(),
                title: "<b>Hi</b>".into(),
                body: "Body <i>x</i>".into(),
                level: "warning".into(),
                active: true,
                pushed_at: None,
                created_at: "2026-01-01".into(),
            }],
            error: None,
        };
        let html = render_admin_maintenance_page("es", &view);
        assert!(html.contains("Mantenimiento y avisos"));
        assert!(html.contains("&lt;script&gt;x&lt;/script&gt;"));
        assert!(html.contains("&lt;b&gt;Hi&lt;/b&gt;"));
        assert!(html.contains("a%2F1"));
        assert!(html.contains("name=\"intent\" value=\"toggle\""));
        assert!(!html.contains("<script>x"));
        let enabled = MaintenanceView {
            enabled: true,
            ..view.clone()
        };
        let html2 = render_admin_maintenance_page("en", &enabled);
        assert!(html2.contains("app blocked"));
    }

    #[test]
    fn users_list_encodes_ids_and_keeps_filter() {
        let view = AdminUsersView {
            rows: vec![AdminUserRowView {
                id: "u/1".into(),
                name: "<Eve>".into(),
                email: "eve@example.test".into(),
                account_type: "singlet".into(),
                is_admin: false,
                suspended: true,
                member_count: 1,
                created_at: "2026-01-01".into(),
            }],
            total: 1,
            query: "eve".into(),
            filter: "suspended".into(),
        };
        let html = render_admin_users_page("en", &view);
        assert!(html.contains("/en/admin/users/u%2F1"));
        assert!(html.contains("&lt;Eve&gt;"));
        assert!(html.contains("selected"));
        assert!(html.contains("value=\"eve\""));
    }

    #[test]
    fn user_detail_shows_reset_path_once_and_actions() {
        let detail = AdminUserDetailView {
            id: "u1".into(),
            name: "Al".into(),
            email: "al@example.test".into(),
            description: None,
            account_type: "system".into(),
            is_admin: false,
            suspended_at: None,
            suspended_reason: None,
            deletion_scheduled_for: None,
            created_at: "2026-01-01".into(),
            updated_at: "2026-01-02".into(),
            members: 1,
            notes: 2,
            fronts: 0,
            reset_path: Some("/reset-password?token=abc".into()),
            error: None,
        };
        let html = render_admin_user_detail_page("pt-BR", Some(&detail));
        assert!(html.contains("/reset-password?token=abc"));
        assert!(html.contains("Redefinir senha"));
        assert!(html.contains("/pt-BR/admin/users/u1/suspend"));
        let missing = render_admin_user_detail_page("en", None);
        assert!(missing.contains("Account not found."));
    }

    #[test]
    fn audit_labels_fallback_to_raw_action() {
        let a = a_labels(labels("en"));
        assert_eq!(action_label("user.delete", &a), "Account deleted");
        assert_eq!(action_label("custom.thing", &a), "custom.thing");
        let html = render_admin_audit_page(
            "en",
            &[AuditEntryView {
                action: "user.update".into(),
                target_type: Some("system".into()),
                target_id: Some("u1".into()),
                actor_email: Some("a@example.test".into()),
                actor_system_id: None,
                metadata: Some("{\"x\":1}".into()),
                created_at: "2026-01-01".into(),
            }],
        );
        assert!(html.contains("Account updated"));
        assert!(html.contains("system: u1"));
    }
}
