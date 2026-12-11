//! SSR social + settings pages mirroring the TS pages under
//! `app/(dashboard)/friends`, `app/(dashboard)/notifications` and
//! `app/(dashboard)/settings/**`.
//!
//! The gate is NOT here: the Rust HTTP layer (`pages_social_http`) resolves
//! the session owner before calling these renderers, exactly like
//! `preview.rs` does for notes. These functions only turn already-authorized
//! view data into HTML with the shared `document()` shell and `notes.css`
//! variables; every user-controlled string is a Leptos text/attribute
//! interpolation, which escapes it. Tabs/sheets of the TS pages become
//! stacked sections and plain forms (no JavaScript), with the same actions
//! posting to the same store operations.

use crate::{Labels, document, labels};
use leptos::prelude::*;
use percent_encoding::utf8_percent_encode;

fn enc(id: &str) -> String {
    utf8_percent_encode(id, crate::PATH_COMPONENT).to_string()
}

fn friends_path(lang: &str) -> String {
    format!("/{lang}/friends")
}

fn notifications_path(lang: &str) -> String {
    format!("/{lang}/notifications")
}

fn settings_path(lang: &str) -> String {
    format!("/{lang}/settings")
}

/// TS `EMOJI_OPTIONS` (`settings/profile/page.tsx:16`).
const EMOJI_OPTIONS: [&str; 12] = [
    "☀️", "🌙", "⭐", "✨", "🌸", "🌈", "🦋", "🌊", "🔥", "💎", "🌷", "🍃",
];

/// TS `FIELD_TYPES` values (`settings/custom-fields/page.tsx:34-41`).
const FIELD_TYPES: [&str; 6] = ["text", "long_text", "number", "date", "checkbox", "select"];

// A few TS dictionary entries are carried for parity even where the SSR
// layout does not surface them yet (confirm-sheet copy, unused statuses).
#[allow(dead_code)]
struct SocialLabels {
    cancel: &'static str,
    save: &'static str,
    delete_label: &'static str,
    confirm_btn: &'static str,
    save_error: &'static str,
    optional: &'static str,
    friends_title: &'static str,
    friends_tab: &'static str,
    received: &'static str,
    sent: &'static str,
    blocked: &'static str,
    add_friend: &'static str,
    invite_title: &'static str,
    email_label: &'static str,
    email_placeholder: &'static str,
    message_label: &'static str,
    message_placeholder: &'static str,
    send_request: &'static str,
    no_friends: &'static str,
    empty_description: &'static str,
    accept: &'static str,
    reject: &'static str,
    unblock: &'static str,
    no_received: &'static str,
    no_sent: &'static str,
    no_blocked: &'static str,
    waiting_reply: &'static str,
    remove_friend: &'static str,
    remove_confirm_title: &'static str,
    remove_confirm_message: &'static str,
    remove_confirm_action: &'static str,
    current_front: &'static str,
    sharing_title: &'static str,
    sharing_subtitle: &'static str,
    sharing_hidden: &'static str,
    sharing_profile: &'static str,
    sharing_full: &'static str,
    sharing_hidden_desc: &'static str,
    sharing_profile_desc: &'static str,
    sharing_full_desc: &'static str,
    current_marker: &'static str,
    notifications_title: &'static str,
    settings_link: &'static str,
    mark_all_read: &'static str,
    mark_read_for: &'static str,
    mark_failed: &'static str,
    notif_empty: &'static str,
    unread_label: &'static str,
    settings_title: &'static str,
    profile: &'static str,
    appearance: &'static str,
    language: &'static str,
    customization: &'static str,
    custom_fields: &'static str,
    integrations: &'static str,
    account: &'static str,
    notifications_set: &'static str,
    privacy: &'static str,
    account_type: &'static str,
    singlet: &'static str,
    system_label: &'static str,
    data_section: &'static str,
    export_data: &'static str,
    import_data: &'static str,
    delete_account: &'static str,
    sign_out: &'static str,
    admin_section: &'static str,
    admin_panel: &'static str,
    switch_desc: &'static str,
    upgrade_desc: &'static str,
    theme_colors: &'static str,
    profile_system_name: &'static str,
    members_description: &'static str,
    members_name: &'static str,
    emoji_mode: &'static str,
    image_mode: &'static str,
    avatar_url_label: &'static str,
    avatar_emoji_label: &'static str,
    save_profile: &'static str,
    name_required: &'static str,
    image_error: &'static str,
    privacy_private: &'static str,
    privacy_private_desc: &'static str,
    privacy_controls: &'static str,
    member_visibility: &'static str,
    per_friend: &'static str,
    who_can_add: &'static str,
    by_email: &'static str,
    sharing_hint: &'static str,
    hide_previews_title: &'static str,
    hide_previews_desc: &'static str,
    push_disabled: &'static str,
    push_disabled_desc: &'static str,
    push_enabled: &'static str,
    push_enabled_desc: &'static str,
    push_blocked: &'static str,
    push_blocked_desc: &'static str,
    denied_how_to: &'static str,
    needs_sync: &'static str,
    needs_sync_desc: &'static str,
    push_unsupported: &'static str,
    push_unsupported_desc: &'static str,
    push_not_configured: &'static str,
    push_not_configured_desc: &'static str,
    enable_push: &'static str,
    enabling: &'static str,
    resync: &'static str,
    send_test: &'static str,
    sending_test: &'static str,
    test_sent: &'static str,
    test_failed: &'static str,
    test_rate_limited: &'static str,
    test_no_subs: &'static str,
    err_unsupported: &'static str,
    err_push_unsupported: &'static str,
    err_denied: &'static str,
    err_not_configured: &'static str,
    err_save_failed: &'static str,
    err_unknown: &'static str,
    notif_types: &'static str,
    front_changes: &'static str,
    friend_requests: &'static str,
    active_label: &'static str,
    all_sent_when_active: &'static str,
    theme_appearance: &'static str,
    theme_mode: &'static str,
    light: &'static str,
    dark: &'static str,
    system_mode: &'static str,
    system_colors: &'static str,
    color_bg: &'static str,
    color_surface: &'static str,
    color_primary: &'static str,
    color_front: &'static str,
    color_text: &'static str,
    color_border: &'static str,
    custom_overrides: &'static str,
    wallpaper: &'static str,
    wallpaper_url: &'static str,
    wallpaper_url_hint: &'static str,
    dim: &'static str,
    blur: &'static str,
    theme_options: &'static str,
    reduce_textures: &'static str,
    high_contrast: &'static str,
    high_contrast_hint: &'static str,
    adapt_wallpaper: &'static str,
    theme_preview: &'static str,
    primary_button: &'static str,
    primary_color: &'static str,
    prefs_device: &'static str,
    theme_device_note: &'static str,
    integ_title: &'static str,
    import_pk: &'static str,
    export_pk: &'static str,
    connected_pk: &'static str,
    not_connected: &'static str,
    disconnect: &'static str,
    token_header: &'static str,
    token_help: &'static str,
    save_token: &'static str,
    token_saved: &'static str,
    cf_desc: &'static str,
    cf_none: &'static str,
    cf_new: &'static str,
    cf_name_placeholder: &'static str,
    cf_type: &'static str,
    cf_short: &'static str,
    cf_long: &'static str,
    cf_number: &'static str,
    cf_date: &'static str,
    cf_checkbox: &'static str,
    cf_select: &'static str,
    cf_options: &'static str,
    cf_options_count: &'static str,
    cf_create: &'static str,
    cf_edit: &'static str,
    import_title: &'static str,
    import_desc: &'static str,
    import_merge: &'static str,
    import_json_label: &'static str,
    import_button: &'static str,
    import_success: &'static str,
    invalid_json: &'static str,
    imported: &'static str,
    updated: &'static str,
    skipped: &'static str,
    delete_warning: &'static str,
    delete_desc: &'static str,
    delete_recovery: &'static str,
    confirm_email_label: &'static str,
    confirm_word_label: &'static str,
    confirm_word: &'static str,
    acknowledge_label: &'static str,
    schedule_delete: &'static str,
    cancel_deletion: &'static str,
    scheduled_msg: &'static str,
    already_scheduled_msg: &'static str,
}

fn social_labels(copy: Labels) -> SocialLabels {
    match copy.lang {
        "pt-BR" => SocialLabels {
            cancel: "Cancelar",
            save: "Salvar",
            delete_label: "Excluir",
            confirm_btn: "Confirmar",
            save_error: "Erro ao salvar. Tente de novo?",
            optional: "Opcional",
            friends_title: "Amigos",
            friends_tab: "Amigos",
            received: "Recebidos",
            sent: "Enviados",
            blocked: "Bloqueados",
            add_friend: "Adicionar amigo",
            invite_title: "Convidar amigo",
            email_label: "E-mail do sistema",
            email_placeholder: "sistema@email.com",
            message_label: "Mensagem (opcional)",
            message_placeholder: "Oi! Quer ser meu amigo no Solara?",
            send_request: "Enviar pedido",
            no_friends: "Sem amigos ainda",
            empty_description: "Conecte-se com outros sistemas para compartilhar quem está na frente e manter contato.",
            accept: "Aceitar",
            reject: "Recusar",
            unblock: "Desbloquear",
            no_received: "Nenhum pedido recebido",
            no_sent: "Nenhum pedido enviado",
            no_blocked: "Ninguém bloqueado",
            waiting_reply: "Aguardando resposta",
            remove_friend: "Remover amizade",
            remove_confirm_title: "Remover amizade?",
            remove_confirm_message: "Você e {name} deixarão de compartilhar quem está na frente. Você pode enviar um novo pedido depois.",
            remove_confirm_action: "Remover",
            current_front: "Front atual",
            sharing_title: "Configurações de compartilhamento",
            sharing_subtitle: "Escolha quais membros {name} pode ver",
            sharing_hidden: "Oculto",
            sharing_profile: "Perfil",
            sharing_full: "Completo",
            sharing_hidden_desc: "Não visível",
            sharing_profile_desc: "Nome e informações básicas",
            sharing_full_desc: "Todos os detalhes",
            current_marker: "Atual",
            notifications_title: "Notificações",
            settings_link: "Configurações de notificações",
            mark_all_read: "Marcar {n} como lidas",
            mark_read_for: "Marcar como lida: {title}",
            mark_failed: "Não foi possível marcar as notificações como lidas. Tente de novo.",
            notif_empty: "Nada por aqui ainda",
            unread_label: "Não lida",
            settings_title: "Configurações",
            profile: "Perfil",
            appearance: "Aparência",
            language: "Idioma",
            customization: "Personalização",
            custom_fields: "Campos customizados",
            integrations: "Integrações",
            account: "Conta",
            notifications_set: "Notificações",
            privacy: "Privacidade",
            account_type: "Tipo de conta",
            singlet: "Singlet",
            system_label: "Sistema",
            data_section: "Dados",
            export_data: "Exportar dados",
            import_data: "Importar dados",
            delete_account: "Excluir conta",
            sign_out: "Sair da conta",
            admin_section: "Administração",
            admin_panel: "Painel de administração",
            switch_desc: "Mude para um perfil singlet simplificado. Membros e histórico de front são preservados.",
            upgrade_desc: "Faça upgrade para uma conta de sistema completa com gerenciamento de membros, rastreamento de front e todos os recursos.",
            theme_colors: "Tema & cores",
            profile_system_name: "Nome do sistema",
            members_description: "Descrição",
            members_name: "Nome",
            emoji_mode: "Emoji",
            image_mode: "Imagem",
            avatar_url_label: "URL da imagem",
            avatar_emoji_label: "Emoji",
            save_profile: "Salvar perfil",
            name_required: "Nome é obrigatório",
            image_error: "Erro ao processar imagem",
            privacy_private: "Seus dados são privados",
            privacy_private_desc: "Por padrão, seus membros, fronting e notas só são visíveis para você. Você pode compartilhar individualmente com amigos.",
            privacy_controls: "Controles",
            member_visibility: "Visibilidade de membros",
            per_friend: "Por amigo",
            who_can_add: "Quem pode me adicionar",
            by_email: "Por e-mail",
            sharing_hint: "Configure o compartilhamento de cada membro na página de amigos.",
            hide_previews_title: "Ocultar prévias neste aparelho",
            hide_previews_desc: "Recolhe a nota da frente no Início e os trechos na lista de Notas. Nomes e títulos continuam visíveis.",
            push_disabled: "Push desativado",
            push_disabled_desc: "Ative para receber alertas",
            push_enabled: "Push ativado",
            push_enabled_desc: "Você recebe alertas em tempo real",
            push_blocked: "Push bloqueado",
            push_blocked_desc: "Ative nas configurações do navegador",
            denied_how_to: "Para reativar: nas configurações do site no navegador, libere as notificações e recarregue.",
            needs_sync: "Sincronização pendente",
            needs_sync_desc: "As notificações estão permitidas. Sincronize este aparelho para recebê-las.",
            push_unsupported: "Não suportado",
            push_unsupported_desc: "Seu navegador não suporta notificações push",
            push_not_configured: "Push não configurado",
            push_not_configured_desc: "Push ainda não está configurado no servidor",
            enable_push: "Ativar push",
            enabling: "Ativando...",
            resync: "Resincronizar",
            send_test: "Enviar notificação de teste",
            sending_test: "Enviando...",
            test_sent: "Enviado! Deve chegar neste aparelho num instante.",
            test_failed: "Não foi possível enviar o teste a este aparelho. Sincronize o aparelho e tente de novo.",
            test_rate_limited: "Muitos testes seguidos. Aguarde alguns minutos e tente de novo.",
            test_no_subs: "Ative o push primeiro, depois envie um teste.",
            err_unsupported: "Não suportado neste navegador",
            err_push_unsupported: "Push não é suportado neste navegador",
            err_denied: "Permissão negada — ative nas configurações do navegador",
            err_not_configured: "Push ainda não está configurado no servidor",
            err_save_failed: "Falha ao salvar inscrição",
            err_unknown: "Erro desconhecido",
            notif_types: "Tipos de notificação",
            front_changes: "Mudanças de frente",
            friend_requests: "Pedidos de amizade",
            active_label: "Ativo",
            all_sent_when_active: "Todos os tipos são enviados quando push está ativo.",
            theme_appearance: "Aparência",
            theme_mode: "Modo",
            light: "Claro",
            dark: "Escuro",
            system_mode: "Sistema",
            system_colors: "Cores do sistema",
            color_bg: "Fundo",
            color_surface: "Superfície",
            color_primary: "Primária / Destaque",
            color_front: "Frente",
            color_text: "Texto",
            color_border: "Borda",
            custom_overrides: "As cores personalizadas substituem as paletas clara/escura enquanto ativas.",
            wallpaper: "Papel de parede",
            wallpaper_url: "URL da imagem",
            wallpaper_url_hint: "Cole uma URL de imagem HTTPS direta",
            dim: "Escurecimento",
            blur: "Desfoque",
            theme_options: "Opções",
            reduce_textures: "Reduzir texturas",
            high_contrast: "Alto contraste",
            high_contrast_hint: "Textos e bordas mais fortes, menos transparência",
            adapt_wallpaper: "Adaptar tema ao wallpaper",
            theme_preview: "Pré-visualização",
            primary_button: "Botão primário",
            primary_color: "Cor primária",
            prefs_device: "As preferências são salvas neste dispositivo.",
            theme_device_note: "No app, tema e cores são salvos neste dispositivo. Aqui estão os padrões da Solara.",
            integ_title: "Sincronização PluralKit",
            import_pk: "Importar do PK",
            export_pk: "Exportar para PK",
            connected_pk: "Conectado ao PluralKit",
            not_connected: "Não conectado",
            disconnect: "Desconectar",
            token_header: "Token PluralKit",
            token_help: "Seu token PluralKit é armazenado criptografado e nunca é compartilhado.",
            save_token: "Salvar token",
            token_saved: "Token salvo.",
            cf_desc: "Crie campos customizados para cada membro do sistema (cor de cabelo, hobby, etc.)",
            cf_none: "Nenhum campo ainda — adicione um",
            cf_new: "Novo campo",
            cf_name_placeholder: "Cor de cabelo, hobby...",
            cf_type: "Tipo",
            cf_short: "Texto curto",
            cf_long: "Texto longo",
            cf_number: "Número",
            cf_date: "Data",
            cf_checkbox: "Sim / Não",
            cf_select: "Seleção",
            cf_options: "Opções (uma por linha)",
            cf_options_count: "opções",
            cf_create: "Criar campo",
            cf_edit: "Editar campo",
            import_title: "Importar",
            import_desc: "Importe dados de um arquivo JSON exportado anteriormente do Solara.",
            import_merge: "Os dados serão mesclados com sua conta atual. Membros com IDs duplicados podem ser atualizados.",
            import_json_label: "JSON exportado",
            import_button: "Importar",
            import_success: "Importação concluída com sucesso!",
            invalid_json: "Arquivo não é JSON válido",
            imported: "Importados",
            updated: "Atualizados",
            skipped: "Ignorados",
            delete_warning: "Atenção",
            delete_desc: "Isso vai agendar a exclusão da sua conta, todos os membros, notas, histórico de front, amizades e qualquer dado associado.",
            delete_recovery: "Você terá 72 horas para cancelar antes da remoção permanente.",
            confirm_email_label: "Confirme seu e-mail",
            confirm_word_label: "Digite EXCLUIR para confirmar",
            confirm_word: "EXCLUIR",
            acknowledge_label: "Entendo que a conta fica em recuperação por 72 horas antes da remoção permanente.",
            schedule_delete: "Agendar exclusão da conta",
            cancel_deletion: "Cancelar exclusão",
            scheduled_msg: "Exclusão da conta agendada para {date}.",
            already_scheduled_msg: "Exclusão já agendada para {date}.",
        },
        "es" => SocialLabels {
            cancel: "Cancelar",
            save: "Guardar",
            delete_label: "Eliminar",
            confirm_btn: "Confirmar",
            save_error: "Error al guardar. ¿Lo intentas de nuevo?",
            optional: "Opcional",
            friends_title: "Amigos",
            friends_tab: "Amigos",
            received: "Recibidos",
            sent: "Enviados",
            blocked: "Bloqueados",
            add_friend: "Añadir amigo",
            invite_title: "Invitar amigo",
            email_label: "Email del sistema",
            email_placeholder: "sistema@correo.com",
            message_label: "Mensaje (opcional)",
            message_placeholder: "¡Hola! ¿Quieres ser mi amigo en Solara?",
            send_request: "Enviar solicitud",
            no_friends: "Sin amigos todavía",
            empty_description: "Conéctate con otros sistemas para compartir quién está al frente y mantener el contacto.",
            accept: "Aceptar",
            reject: "Rechazar",
            unblock: "Desbloquear",
            no_received: "Sin solicitudes pendientes",
            no_sent: "Sin solicitudes enviadas",
            no_blocked: "Nadie bloqueado",
            waiting_reply: "Esperando respuesta",
            remove_friend: "Eliminar amistad",
            remove_confirm_title: "¿Eliminar amistad?",
            remove_confirm_message: "Tú y {name} dejarán de compartir quién está al frente. Puedes enviar una nueva solicitud más tarde.",
            remove_confirm_action: "Eliminar",
            current_front: "Front actual",
            sharing_title: "Configuración de compartir",
            sharing_subtitle: "Elige qué miembros puede ver {name}",
            sharing_hidden: "Oculto",
            sharing_profile: "Perfil",
            sharing_full: "Completo",
            sharing_hidden_desc: "No visible",
            sharing_profile_desc: "Nombre e información básica",
            sharing_full_desc: "Todos los detalles",
            current_marker: "Actual",
            notifications_title: "Notificaciones",
            settings_link: "Configuración de notificaciones",
            mark_all_read: "Marcar {n} como leídas",
            mark_read_for: "Marcar como leída: {title}",
            mark_failed: "No se pudieron marcar las notificaciones como leídas. Vuelve a intentarlo.",
            notif_empty: "Nada por aquí todavía",
            unread_label: "Sin leer",
            settings_title: "Configuración",
            profile: "Perfil",
            appearance: "Apariencia",
            language: "Idioma",
            customization: "Personalización",
            custom_fields: "Campos personalizados",
            integrations: "Integraciones",
            account: "Cuenta",
            notifications_set: "Notificaciones",
            privacy: "Privacidad",
            account_type: "Tipo de cuenta",
            singlet: "Singlet",
            system_label: "Sistema",
            data_section: "Datos",
            export_data: "Exportar datos",
            import_data: "Importar datos",
            delete_account: "Eliminar cuenta",
            sign_out: "Cerrar sesión",
            admin_section: "Administración",
            admin_panel: "Panel de administración",
            switch_desc: "Cambia a un perfil singlet simplificado. Los miembros y el historial de front se conservan.",
            upgrade_desc: "Actualiza a una cuenta de sistema completa con gestión de miembros, seguimiento de front y todas las funciones.",
            theme_colors: "Tema y colores",
            profile_system_name: "Nombre del sistema",
            members_description: "Descripción",
            members_name: "Nombre",
            emoji_mode: "Emoji",
            image_mode: "Imagen",
            avatar_url_label: "URL de la imagen",
            avatar_emoji_label: "Emoji",
            save_profile: "Guardar perfil",
            name_required: "El nombre es obligatorio",
            image_error: "Error al procesar imagen",
            privacy_private: "Tus datos son privados",
            privacy_private_desc: "Por defecto, tus miembros, fronting y notas solo son visibles para ti. Puedes compartir selectivamente con amistades.",
            privacy_controls: "Controles",
            member_visibility: "Visibilidad de miembros",
            per_friend: "Por amistad",
            who_can_add: "Quién puede añadirme",
            by_email: "Por correo",
            sharing_hint: "Configura el compartir de cada miembro en la página de amistades.",
            hide_previews_title: "Ocultar vistas previas en este dispositivo",
            hide_previews_desc: "Oculta la nota del front en Inicio y los fragmentos en la lista de Notas. Los nombres y títulos siguen visibles.",
            push_disabled: "Push desactivado",
            push_disabled_desc: "Activa para recibir alertas",
            push_enabled: "Push activado",
            push_enabled_desc: "Recibes alertas en tiempo real",
            push_blocked: "Push bloqueado",
            push_blocked_desc: "Activa en la configuración del navegador",
            denied_how_to: "Para reactivar: en los ajustes del sitio en tu navegador, permite las notificaciones y recarga.",
            needs_sync: "Sincronización pendiente",
            needs_sync_desc: "Las notificaciones están permitidas. Sincroniza este dispositivo para recibirlas.",
            push_unsupported: "No compatible",
            push_unsupported_desc: "Tu navegador no admite notificaciones push",
            push_not_configured: "Push no configurado",
            push_not_configured_desc: "Push aún no está configurado en el servidor",
            enable_push: "Activar push",
            enabling: "Activando...",
            resync: "Resincronizar",
            send_test: "Enviar notificación de prueba",
            sending_test: "Enviando...",
            test_sent: "Enviado! Debería llegar a este dispositivo en un momento.",
            test_failed: "No se pudo enviar la prueba a este dispositivo. Sincronízalo y vuelve a intentarlo.",
            test_rate_limited: "Demasiadas pruebas seguidas. Espera unos minutos y vuelve a intentarlo.",
            test_no_subs: "Activa push primero, luego envía una prueba.",
            err_unsupported: "No compatible con este navegador",
            err_push_unsupported: "Push no compatible en este navegador",
            err_denied: "Permiso denegado — activa en la configuración del navegador",
            err_not_configured: "Push aún no está configurado en el servidor",
            err_save_failed: "Error al guardar suscripción",
            err_unknown: "Error desconocido",
            notif_types: "Tipos de notificación",
            front_changes: "Cambios de frente",
            friend_requests: "Solicitudes de amistad",
            active_label: "Activo",
            all_sent_when_active: "Todos los tipos se envían cuando push está activo.",
            theme_appearance: "Apariencia",
            theme_mode: "Modo",
            light: "Claro",
            dark: "Oscuro",
            system_mode: "Sistema",
            system_colors: "Colores del sistema",
            color_bg: "Fondo",
            color_surface: "Superficie",
            color_primary: "Primario / Acento",
            color_front: "Frente",
            color_text: "Texto",
            color_border: "Borde",
            custom_overrides: "Los colores personalizados reemplazan las paletas clara/oscura mientras están activos.",
            wallpaper: "Fondo de pantalla",
            wallpaper_url: "URL de la imagen",
            wallpaper_url_hint: "Pega una URL de imagen HTTPS directa",
            dim: "Oscurecimiento",
            blur: "Desenfoque",
            theme_options: "Opciones",
            reduce_textures: "Reducir texturas",
            high_contrast: "Alto contraste",
            high_contrast_hint: "Textos y bordes más fuertes, menos transparencia",
            adapt_wallpaper: "Adaptar tema al fondo de pantalla",
            theme_preview: "Vista previa",
            primary_button: "Botón primario",
            primary_color: "Color primario",
            prefs_device: "Las preferencias se guardan en este dispositivo.",
            theme_device_note: "En la app, el tema y los colores se guardan en este dispositivo. Aquí están los valores predeterminados de Solara.",
            integ_title: "Sincronización PluralKit",
            import_pk: "Importar de PK",
            export_pk: "Exportar a PK",
            connected_pk: "Conectado a PluralKit",
            not_connected: "No conectado",
            disconnect: "Desconectar",
            token_header: "Token PluralKit",
            token_help: "Tu token PluralKit se almacena cifrado y nunca se comparte.",
            save_token: "Guardar token",
            token_saved: "Token guardado.",
            cf_desc: "Crea campos personalizados para cada miembro del sistema (color de cabello, afición, etc.)",
            cf_none: "Sin campos todavía — añade uno",
            cf_new: "Nuevo campo",
            cf_name_placeholder: "Color de cabello, afición...",
            cf_type: "Tipo",
            cf_short: "Texto corto",
            cf_long: "Texto largo",
            cf_number: "Número",
            cf_date: "Fecha",
            cf_checkbox: "Sí / No",
            cf_select: "Selección",
            cf_options: "Opciones (una por línea)",
            cf_options_count: "opciones",
            cf_create: "Crear campo",
            cf_edit: "Editar campo",
            import_title: "Importar",
            import_desc: "Importa datos de un archivo JSON exportado anteriormente de Solara.",
            import_merge: "Los datos se combinarán con tu cuenta actual. Los miembros con IDs duplicados pueden ser actualizados.",
            import_json_label: "JSON exportado",
            import_button: "Importar",
            import_success: "¡Importación completada correctamente!",
            invalid_json: "El archivo no es JSON válido",
            imported: "Importados",
            updated: "Actualizados",
            skipped: "Omitidos",
            delete_warning: "Atención",
            delete_desc: "Esto agendará la eliminación de tu cuenta, todos los miembros, notas, historial de front, amistades y cualquier dato asociado.",
            delete_recovery: "Tendrás 72 horas para cancelar antes de la eliminación permanente.",
            confirm_email_label: "Confirma tu correo electrónico",
            confirm_word_label: "Escribe ELIMINAR para confirmar",
            confirm_word: "ELIMINAR",
            acknowledge_label: "Entiendo que la cuenta entra en un período de recuperación de 72 horas antes de la eliminación permanente.",
            schedule_delete: "Agendar eliminación de cuenta",
            cancel_deletion: "Cancelar eliminación",
            scheduled_msg: "Eliminación de la cuenta agendada para {date}.",
            already_scheduled_msg: "Eliminación ya agendada para {date}.",
        },
        _ => SocialLabels {
            cancel: "Cancel",
            save: "Save",
            delete_label: "Delete",
            confirm_btn: "Confirm",
            save_error: "Error saving. Try again?",
            optional: "Optional",
            friends_title: "Friends",
            friends_tab: "Friends",
            received: "Received",
            sent: "Sent",
            blocked: "Blocked",
            add_friend: "Add friend",
            invite_title: "Invite friend",
            email_label: "System email",
            email_placeholder: "system@email.com",
            message_label: "Message (optional)",
            message_placeholder: "Hi! Want to be friends on Solara?",
            send_request: "Send request",
            no_friends: "No friends yet",
            empty_description: "Connect with other systems to share who is fronting and keep in touch.",
            accept: "Accept",
            reject: "Reject",
            unblock: "Unblock",
            no_received: "No pending requests",
            no_sent: "No outgoing requests",
            no_blocked: "No one blocked",
            waiting_reply: "Waiting for reply",
            remove_friend: "Remove friend",
            remove_confirm_title: "Remove friend?",
            remove_confirm_message: "You and {name} will stop sharing who is fronting. You can always send a new request later.",
            remove_confirm_action: "Remove",
            current_front: "Current front",
            sharing_title: "Sharing settings",
            sharing_subtitle: "Choose which of your members {name} can see",
            sharing_hidden: "Hidden",
            sharing_profile: "Profile",
            sharing_full: "Full",
            sharing_hidden_desc: "Not visible",
            sharing_profile_desc: "Name and basic info",
            sharing_full_desc: "All details",
            current_marker: "Current",
            notifications_title: "Notifications",
            settings_link: "Notification settings",
            mark_all_read: "Mark {n} as read",
            mark_read_for: "Mark as read: {title}",
            mark_failed: "Couldn't mark notifications as read. Please try again.",
            notif_empty: "Nothing here yet",
            unread_label: "Unread",
            settings_title: "Settings",
            profile: "Profile",
            appearance: "Appearance",
            language: "Language",
            customization: "Customization",
            custom_fields: "Custom fields",
            integrations: "Integrations",
            account: "Account",
            notifications_set: "Notifications",
            privacy: "Privacy",
            account_type: "Account type",
            singlet: "Singlet",
            system_label: "System",
            data_section: "Data",
            export_data: "Export data",
            import_data: "Import data",
            delete_account: "Delete account",
            sign_out: "Sign out",
            admin_section: "Administration",
            admin_panel: "Admin panel",
            switch_desc: "Switch to a simplified singlet profile. Members and front history are preserved.",
            upgrade_desc: "Upgrade to a full system account with member management, front tracking, and all features.",
            theme_colors: "Theme & colors",
            profile_system_name: "System name",
            members_description: "Description",
            members_name: "Name",
            emoji_mode: "Emoji",
            image_mode: "Image",
            avatar_url_label: "Image URL",
            avatar_emoji_label: "Emoji",
            save_profile: "Save profile",
            name_required: "Name is required",
            image_error: "Error processing image",
            privacy_private: "Your data is private",
            privacy_private_desc: "By default, your members, fronting, and notes are only visible to you. You can share selectively with friends.",
            privacy_controls: "Controls",
            member_visibility: "Member visibility",
            per_friend: "Per friend",
            who_can_add: "Who can add me",
            by_email: "By email",
            sharing_hint: "Configure sharing for each member in the friends page.",
            hide_previews_title: "Hide previews on this device",
            hide_previews_desc: "Hides the front note on Home and excerpts in Notes. Names and titles stay visible.",
            push_disabled: "Push disabled",
            push_disabled_desc: "Enable to receive alerts",
            push_enabled: "Push enabled",
            push_enabled_desc: "You receive real-time alerts",
            push_blocked: "Push blocked",
            push_blocked_desc: "Enable in browser settings",
            denied_how_to: "To re-enable: in your browser/site settings, allow notifications for this site, then reload.",
            needs_sync: "Device needs to sync",
            needs_sync_desc: "Notifications are allowed. Sync this device to receive them.",
            push_unsupported: "Not supported",
            push_unsupported_desc: "Your browser does not support push notifications",
            push_not_configured: "Push not configured",
            push_not_configured_desc: "Push is not yet configured on the server",
            enable_push: "Enable push",
            enabling: "Enabling...",
            resync: "Resync",
            send_test: "Send a test notification",
            sending_test: "Sending...",
            test_sent: "Sent! It should arrive on this device in a moment.",
            test_failed: "Couldn't send the test to this device. Sync the device and try again.",
            test_rate_limited: "Too many tests. Wait a few minutes and try again.",
            test_no_subs: "Turn on push first, then send a test.",
            err_unsupported: "Not supported in this browser",
            err_push_unsupported: "Push not supported in this browser",
            err_denied: "Permission denied — enable in browser settings",
            err_not_configured: "Push is not yet configured on the server",
            err_save_failed: "Failed to save subscription",
            err_unknown: "Unknown error",
            notif_types: "Notification types",
            front_changes: "Front changes",
            friend_requests: "Friend requests",
            active_label: "Active",
            all_sent_when_active: "All types are sent when push is active.",
            theme_appearance: "Appearance",
            theme_mode: "Mode",
            light: "Light",
            dark: "Dark",
            system_mode: "System",
            system_colors: "System colors",
            color_bg: "Background",
            color_surface: "Surface",
            color_primary: "Primary / Accent",
            color_front: "Front",
            color_text: "Text",
            color_border: "Border",
            custom_overrides: "Custom colors replace the light/dark palettes while active.",
            wallpaper: "Wallpaper",
            wallpaper_url: "Image URL",
            wallpaper_url_hint: "Paste a direct HTTPS image URL",
            dim: "Dimming",
            blur: "Blur",
            theme_options: "Options",
            reduce_textures: "Reduce textures",
            high_contrast: "High contrast",
            high_contrast_hint: "Stronger text and borders, less transparency",
            adapt_wallpaper: "Adapt theme to wallpaper",
            theme_preview: "Preview",
            primary_button: "Primary button",
            primary_color: "Primary color",
            prefs_device: "Preferences are saved on this device.",
            theme_device_note: "In the app, theme and colors are saved on this device. Here are the Solara defaults.",
            integ_title: "PluralKit Sync",
            import_pk: "Import from PK",
            export_pk: "Export to PK",
            connected_pk: "Connected to PluralKit",
            not_connected: "Not connected",
            disconnect: "Disconnect",
            token_header: "PluralKit Token",
            token_help: "Your PluralKit token is stored encrypted and never shared.",
            save_token: "Save token",
            token_saved: "Token saved.",
            cf_desc: "Create custom fields for each system member (hair color, hobby, etc.)",
            cf_none: "No fields yet — add one",
            cf_new: "New field",
            cf_name_placeholder: "Hair color, hobby...",
            cf_type: "Type",
            cf_short: "Short text",
            cf_long: "Long text",
            cf_number: "Number",
            cf_date: "Date",
            cf_checkbox: "Yes / No",
            cf_select: "Selection",
            cf_options: "Options (one per line)",
            cf_options_count: "options",
            cf_create: "Create field",
            cf_edit: "Edit field",
            import_title: "Import",
            import_desc: "Import data from a JSON file previously exported from Solara.",
            import_merge: "Data will be merged with your current account. Members with duplicate IDs may be updated.",
            import_json_label: "Exported JSON",
            import_button: "Import",
            import_success: "Import completed successfully!",
            invalid_json: "File is not valid JSON",
            imported: "Imported",
            updated: "Updated",
            skipped: "Skipped",
            delete_warning: "Attention",
            delete_desc: "This will schedule the deletion of your account, all members, notes, front history, friendships, and any associated data.",
            delete_recovery: "You will have 72 hours to cancel before permanent removal.",
            confirm_email_label: "Confirm your email",
            confirm_word_label: "Type DELETE to confirm",
            confirm_word: "DELETE",
            acknowledge_label: "I understand the account enters a 72-hour recovery period before permanent removal.",
            schedule_delete: "Schedule account deletion",
            cancel_deletion: "Cancel deletion",
            scheduled_msg: "Account deletion scheduled for {date}.",
            already_scheduled_msg: "Deletion already scheduled for {date}.",
        },
    }
}

fn first_name(name: &str) -> &str {
    name.split(' ').next().unwrap_or(name)
}

fn back_link(_lang: &str, href: &str, copy: Labels) -> AnyView {
    view! { <a href=href.to_owned()>{copy.back}</a> }.into_any()
}

// ---------------------------------------------------------------------------
// Friends
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendRowView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub avatar_emoji: String,
    /// Live current-front member names (TS shows the first word only).
    pub front_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendRequestView {
    pub request_id: String,
    pub name: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockRowView {
    pub system_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FriendsView {
    pub friends: Vec<FriendRowView>,
    pub incoming: Vec<FriendRequestView>,
    pub outgoing: Vec<FriendRequestView>,
    pub blocked_by_me: Vec<BlockRowView>,
    pub error: Option<String>,
}

pub fn render_friends_page(locale: &str, view: &FriendsView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let path = friends_path(lang);

    let friend_rows = view
        .friends
        .iter()
        .map(|friend| {
            let sharing_href = format!("{}/sharing/{}", path, enc(&friend.id));
            let remove_action = format!("{}/{}/remove", path, enc(&friend.id));
            let front = (!friend.front_names.is_empty()).then(|| {
                let names = friend
                    .front_names
                    .iter()
                    .map(|name| view! { <span>{first_name(name).to_owned()}</span> })
                    .collect_view();
                view! { <p class="metadata"><span>{s.current_front}</span>{names}</p> }
            });
            let description = friend
                .description
                .clone()
                .filter(|v| !v.trim().is_empty())
                .map(|text| view! { <p class="metadata"><span>{text}</span></p> });
            view! {
                <li>
                    <strong>{friend.name.clone()}</strong>
                    <span class="metadata"><span>{friend.avatar_emoji.clone()}</span></span>
                    {front}
                    {description}
                    <div class="search-row">
                        <a href=sharing_href>{s.sharing_title}</a>
                        <form method="post" action=remove_action>
                            <input type="hidden" name="confirm" value="remove"/>
                            <button type="submit">{s.remove_confirm_action}</button>
                        </form>
                    </div>
                </li>
            }
        })
        .collect_view();

    let incoming_rows = view
        .incoming
        .iter()
        .map(|request| {
            let action = format!("{}/requests/{}", path, enc(&request.request_id));
            let message = request
                .message
                .clone()
                .filter(|v| !v.trim().is_empty())
                .map(|text| view! { <p class="content">{format!("“{text}”")}</p> });
            view! {
                <li>
                    <strong>{request.name.clone()}</strong>
                    {message}
                    <div class="search-row">
                        <form method="post" action=action.clone()>
                            <input type="hidden" name="action" value="decline"/>
                            <button type="submit">{s.reject}</button>
                        </form>
                        <form method="post" action=action>
                            <input type="hidden" name="action" value="accept"/>
                            <button type="submit">{s.accept}</button>
                        </form>
                    </div>
                </li>
            }
        })
        .collect_view();

    let outgoing_rows = view
        .outgoing
        .iter()
        .map(|request| {
            let action = format!("{}/requests/{}", path, enc(&request.request_id));
            view! {
                <li>
                    <strong>{request.name.clone()}</strong>
                    <p class="metadata"><span>{s.waiting_reply}</span></p>
                    <form method="post" action=action>
                        <input type="hidden" name="action" value="cancel"/>
                        <button type="submit">{s.cancel}</button>
                    </form>
                </li>
            }
        })
        .collect_view();

    let blocked_rows = view
        .blocked_by_me
        .iter()
        .map(|block| {
            let action = format!("{}/blocks/{}/unblock", path, enc(&block.system_id));
            view! {
                <li>
                    <strong>{block.name.clone()}</strong>
                    <form method="post" action=action>
                        <button type="submit">{s.unblock}</button>
                    </form>
                </li>
            }
        })
        .collect_view();

    let invite_action = format!("{path}/invite");
    document(
        copy,
        s.friends_title,
        view! {
            <h1>{s.friends_title}</h1>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <h2>{s.invite_title}</h2>
            <form class="editor" method="post" action=invite_action>
                <label for="invite-email">{s.email_label}</label>
                <input id="invite-email" type="email" name="email" required placeholder=s.email_placeholder autocomplete="email"/>
                <label for="invite-message">{s.message_label}</label>
                <textarea id="invite-message" name="message" rows="3" maxlength="500" placeholder=s.message_placeholder></textarea>
                <button type="submit">{s.send_request}</button>
            </form>
            <h2>{format!("{} ({})", s.friends_tab, view.friends.len())}</h2>
            {if view.friends.is_empty() {
                view! { <p class="empty">{s.no_friends}{" — "}{s.empty_description}</p> }.into_any()
            } else {
                view! { <ul>{friend_rows}</ul> }.into_any()
            }}
            <h2>{format!("{} ({})", s.received, view.incoming.len())}</h2>
            {if view.incoming.is_empty() {
                view! { <p class="empty">{s.no_received}</p> }.into_any()
            } else {
                view! { <ul>{incoming_rows}</ul> }.into_any()
            }}
            <h2>{format!("{} ({})", s.sent, view.outgoing.len())}</h2>
            {if view.outgoing.is_empty() {
                view! { <p class="empty">{s.no_sent}</p> }.into_any()
            } else {
                view! { <ul>{outgoing_rows}</ul> }.into_any()
            }}
            <h2>{format!("{} ({})", s.blocked, view.blocked_by_me.len())}</h2>
            {if view.blocked_by_me.is_empty() {
                view! { <p class="empty">{s.no_blocked}</p> }.into_any()
            } else {
                view! { <ul>{blocked_rows}</ul> }.into_any()
            }}
        },
    )
}

/// Per-friend sharing settings (`SharingSheet` in the TS friends page):
/// one form per visibility level, posting the global visibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharingView {
    pub friend_id: String,
    pub friend_name: String,
    /// `hidden` | `profile` | `full`, computed like the TS sheet.
    pub current: String,
    pub error: Option<String>,
}

pub fn render_sharing_page(locale: &str, view: &SharingView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let action = format!("{}/sharing/{}", friends_path(lang), enc(&view.friend_id));
    let subtitle = s.sharing_subtitle.replace("{name}", &view.friend_name);
    let options: [(&str, &str, &str); 3] = [
        ("hidden", s.sharing_hidden, s.sharing_hidden_desc),
        ("profile", s.sharing_profile, s.sharing_profile_desc),
        ("full", s.sharing_full, s.sharing_full_desc),
    ];
    let rows = options
        .iter()
        .map(|(value, label, desc)| {
            let is_current = view.current == *value;
            let marker = is_current.then(|| view! { <span> {format!("({})", s.current_marker)} </span> });
            view! {
                <li>
                    <form method="post" action=action.clone()>
                        <input type="hidden" name="visibility" value=*value/>
                        <button type="submit" aria-current=if is_current { Some("true") } else { None }>
                            <strong>{*label}</strong> {marker}
                        </button>
                        <p class="metadata"><span>{*desc}</span></p>
                    </form>
                </li>
            }
        })
        .collect_view();
    document(
        copy,
        s.sharing_title,
        view! {
            {back_link(lang, &friends_path(lang), copy)}
            <h1>{s.sharing_title}</h1>
            <p>{subtitle}</p>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <ul>{rows}</ul>
        },
    )
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRowView {
    pub id: String,
    pub title: String,
    pub body: String,
    pub read: bool,
    /// Relative label computed by the HTTP layer (`now`/`5min`/`2h`/`3d`).
    pub when: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationsView {
    pub items: Vec<NotificationRowView>,
    pub unread_count: i64,
    pub error: Option<String>,
}

pub fn render_notifications_page(locale: &str, view: &NotificationsView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let path = notifications_path(lang);

    let rows = view
        .items
        .iter()
        .map(|item| {
            let read_form = (!item.read).then(|| {
                let action = format!("{}/{}/read", path, enc(&item.id));
                let label = s.mark_read_for.replace("{title}", &item.title);
                view! {
                    <form method="post" action=action>
                        <button type="submit" aria-label=label>{s.confirm_btn}</button>
                    </form>
                }
            });
            let unread = (!item.read).then(|| view! { <span>{s.unread_label}</span> });
            view! {
                <li>
                    <strong>{item.title.clone()}</strong>
                    <p class="metadata"><span>{item.when.clone()}</span>{unread}</p>
                    {(!item.body.trim().is_empty())
                        .then(|| view! { <p>{item.body.clone()}</p> })}
                    {read_form}
                </li>
            }
        })
        .collect_view();

    let mark_all = (view.unread_count > 0).then(|| {
        let action = format!("{path}/read-all");
        let label = s
            .mark_all_read
            .replace("{n}", &view.unread_count.to_string());
        view! {
            <form method="post" action=action><button type="submit">{label}</button></form>
        }
    });

    document(
        copy,
        s.notifications_title,
        view! {
            <h1>{s.notifications_title}</h1>
            <p><a href=format!("{}/settings/notifications", notifications_path(lang))>{s.settings_link}</a></p>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            {mark_all}
            {if view.items.is_empty() {
                view! { <p class="empty">{s.notif_empty}</p> }.into_any()
            } else {
                view! { <ul>{rows}</ul> }.into_any()
            }}
        },
    )
}

// ---------------------------------------------------------------------------
// Settings index
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsIndexView {
    pub name: String,
    pub email: String,
    pub account_type: String,
    pub is_admin: bool,
}

fn settings_row(href: String, label: &'static str) -> AnyView {
    view! { <li><a class="note-link" href=href>{label}</a></li> }.into_any()
}

pub fn render_settings_page(locale: &str, view: &SettingsIndexView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let is_singlet = view.account_type == "singlet";
    let target_type = if is_singlet { "system" } else { "singlet" };
    let type_value = if is_singlet {
        s.singlet
    } else {
        s.system_label
    };
    let type_desc = if is_singlet {
        s.upgrade_desc
    } else {
        s.switch_desc
    };
    let logout_action = format!("/{lang}/logout");
    let account_type_action = format!("{base}/account-type");

    let admin_section = view.is_admin.then(|| {
        view! {
            <h2>{s.admin_section}</h2>
            <ul>{settings_row(format!("/{lang}/admin"), s.admin_panel)}</ul>
        }
    });

    document(
        copy,
        s.settings_title,
        view! {
            <h1>{s.settings_title}</h1>
            <p>
                <a href=format!("{base}/profile")>
                    <strong>{view.name.clone()}</strong>
                    <span class="metadata"><span>{view.email.clone()}</span></span>
                </a>
            </p>
            {admin_section}
            <h2>{s.appearance}</h2>
            <ul>
                {settings_row(format!("{base}/theme"), s.theme_colors)}
                <li class="note-link">
                    <span>{s.language}: </span>
                    <a href=format!("/en/settings")>"EN"</a>
                    <a href=format!("/pt-BR/settings")>"PT-BR"</a>
                    <a href=format!("/es/settings")>"ES"</a>
                </li>
            </ul>
            <h2>{s.customization}</h2>
            <ul>
                {settings_row(format!("{base}/custom-fields"), s.custom_fields)}
                {settings_row(format!("{base}/integrations"), s.integrations)}
            </ul>
            <h2>{s.account}</h2>
            <ul>
                {settings_row(format!("{base}/profile"), s.profile)}
                {settings_row(format!("{base}/notifications"), s.notifications_set)}
                {settings_row(format!("{base}/privacy"), s.privacy)}
                <li>
                    <p><strong>{s.account_type}</strong> <span>{type_value}</span></p>
                    <p>{type_desc}</p>
                    <form method="post" action=account_type_action>
                        <input type="hidden" name="account_type" value=target_type/>
                        <input type="hidden" name="acknowledge_data_risk" value="true"/>
                        <button type="submit">{s.confirm_btn}</button>
                    </form>
                </li>
            </ul>
            <h2>{s.data_section}</h2>
            <ul>
                <li><a class="note-link" href="/api/export">{s.export_data}</a></li>
                {settings_row(format!("{base}/import"), s.import_data)}
            </ul>
            <ul>
                {settings_row(format!("{base}/delete-account"), s.delete_account)}
            </ul>
            <form method="post" action=logout_action>
                <button type="submit">{s.sign_out}</button>
            </form>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: profile
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileView {
    pub name: String,
    pub email: String,
    pub description: String,
    pub avatar_mode: String,
    pub avatar_emoji: String,
    pub avatar_url: Option<String>,
    pub error: Option<String>,
}

pub fn render_profile_page(locale: &str, view: &ProfileView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let action = format!("{base}/profile");
    let url_mode = view.avatar_mode == "url";
    let avatar_url = view.avatar_url.clone().unwrap_or_default();

    let avatar_preview = match (url_mode, view.avatar_url.clone()) {
        (true, Some(url)) if !url.is_empty() => {
            view! { <img src=url alt=view.name.clone() width="96" height="96"/> }.into_any()
        }
        _ => view! { <p>{view.avatar_emoji.clone()}</p> }.into_any(),
    };

    let emoji_options = EMOJI_OPTIONS
        .iter()
        .map(|emoji| {
            view! {
                <option value=*emoji selected=*emoji == view.avatar_emoji.as_str()>{*emoji}</option>
            }
        })
        .collect_view();

    document(
        copy,
        s.profile,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.profile}</h1>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            {avatar_preview}
            <form class="editor" method="post" action=action>
                <label for="profile-name">{format!("{} *", s.profile_system_name)}</label>
                <input id="profile-name" name="name" maxlength="80" required value=view.name.clone()/>
                <label for="profile-description">{s.members_description}</label>
                <textarea id="profile-description" name="description" rows="4" maxlength="600">{view.description.clone()}</textarea>
                <label for="avatar-mode">{s.image_mode}</label>
                <select id="avatar-mode" name="avatar_mode">
                    <option value="emoji" selected=!url_mode>{s.emoji_mode}</option>
                    <option value="url" selected=url_mode>{s.image_mode}</option>
                </select>
                <label for="avatar-emoji">{s.avatar_emoji_label}</label>
                <select id="avatar-emoji" name="avatar_emoji">{emoji_options}</select>
                <label for="avatar-url">{s.avatar_url_label}</label>
                <input id="avatar-url" type="text" name="avatar_url" value=avatar_url autocomplete="off"/>
                <button type="submit">{s.save_profile}</button>
            </form>
            <p class="metadata"><span>{view.email.clone()}</span></p>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: privacy
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyView {
    pub hide_previews: bool,
}

pub fn render_privacy_page(locale: &str, view: &PrivacyView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let action = format!("{base}/privacy");
    document(
        copy,
        s.privacy,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.privacy}</h1>
            <h2>{s.privacy_private}</h2>
            <p>{s.privacy_private_desc}</p>
            <form method="post" action=action>
                <label class="toggle">
                    <input type="checkbox" name="hide_previews" value="true" checked=view.hide_previews/>
                    {s.hide_previews_title}
                </label>
                <p id="preview-preference-hint">{s.hide_previews_desc}</p>
                <button type="submit">{s.save}</button>
            </form>
            <h2>{s.privacy_controls}</h2>
            <ul>
                <li class="note-link"><span>{s.member_visibility}: </span><span>{s.per_friend}</span></li>
                <li class="note-link"><span>{s.who_can_add}: </span><span>{s.by_email}</span></li>
            </ul>
            <p>{s.sharing_hint}</p>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: notifications (push status)
// ---------------------------------------------------------------------------

pub fn render_notification_settings_page(locale: &str, vapid_public_key: Option<&str>) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let public_key = vapid_public_key
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_default();
    let configured = !public_key.is_empty();
    let (status_title, status_desc) = if configured {
        (s.push_disabled, s.push_disabled_desc)
    } else {
        (s.push_not_configured, s.push_not_configured_desc)
    };
    document(
        copy,
        s.notifications_title,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.notifications_title}</h1>
            <section id="push-settings"
                     data-enabled=s.push_enabled
                     data-enabled-desc=s.push_enabled_desc
                     data-blocked=s.push_blocked
                     data-blocked-desc=s.push_blocked_desc
                     data-needs-sync=s.needs_sync
                     data-needs-sync-desc=s.needs_sync_desc
                     data-unsupported=s.push_unsupported
                     data-unsupported-desc=s.push_unsupported_desc
                     data-disabled=s.push_disabled
                     data-disabled-desc=s.push_disabled_desc
                     data-not-configured=s.push_not_configured
                     data-not-configured-desc=s.push_not_configured_desc>
                <h2 id="push-status-title">{status_title}</h2>
                <p id="push-status-desc">{status_desc}</p>
                <span id="push-messages" hidden=true
                      data-error-unsupported=s.err_unsupported
                      data-error-push-unsupported=s.err_push_unsupported
                      data-error-denied=s.err_denied
                      data-error-not-configured=s.err_not_configured
                      data-error-save-failed=s.err_save_failed
                      data-error-unknown=s.err_unknown
                      data-test-sent=s.test_sent
                      data-test-failed=s.test_failed
                      data-test-rate-limited=s.test_rate_limited
                      data-test-no-subs=s.test_no_subs
                      data-enabling=s.enabling
                      data-sending-test=s.sending_test
                      data-enable-push=s.enable_push
                      data-resync=s.resync></span>
                <input id="push-vapid-key" type="hidden" value=public_key.to_owned()/>
                <input id="push-device-id" type="hidden" value=""/>
                <p>
                    <button id="push-enable" type="button" disabled=!configured>{s.enable_push}</button>
                </p>
                <p id="push-denied-hint" hidden=true>{s.denied_how_to}</p>
                <p id="push-error" role="alert"></p>
                <p>
                    <button id="push-test" type="button" hidden=true>{s.send_test}</button>
                </p>
                <p id="push-test-status" role="status"></p>
            </section>
            <script defer src="/push-subscribe.js"></script>
            <h2>{s.notif_types}</h2>
            <ul>
                <li class="note-link"><span>{s.front_changes}: </span><span>{s.active_label}</span></li>
                <li class="note-link"><span>{s.friend_requests}: </span><span>{s.active_label}</span></li>
            </ul>
            <p>{s.all_sent_when_active}</p>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: theme (display of the Solara defaults; the TS page persists
// per-device client-side — see lib/theme.ts)
// ---------------------------------------------------------------------------

/// `DEFAULT_SOLARA_COLORS` rows: (field label key handled by caller, hex).
const THEME_COLORS: [(&str, &str); 6] = [
    ("bg", "#09070f"),
    ("surface", "#100c1e"),
    ("primary", "#f472b6"),
    ("front", "#c084fc"),
    ("text", "#f2ecff"),
    ("border", "#2a2248"),
];

pub fn render_theme_page(locale: &str) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);

    let color_label = |field: &str| match field {
        "bg" => s.color_bg,
        "surface" => s.color_surface,
        "primary" => s.color_primary,
        "front" => s.color_front,
        "text" => s.color_text,
        _ => s.color_border,
    };
    let color_rows = THEME_COLORS
        .iter()
        .map(|(field, hex)| {
            let label = color_label(field);
            view! {
                <li class="note-link">
                    <span>{label}: </span><span>{*hex}</span>
                </li>
            }
        })
        .collect_view();
    let swatches = THEME_COLORS
        .iter()
        .map(|(field, hex)| view! { <span title=*field style=format!("background:{hex}")>{*field}</span> })
        .collect_view();

    document(
        copy,
        s.theme_appearance,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.theme_appearance}</h1>
            <p>{s.theme_device_note}</p>
            <h2>{s.theme_mode}</h2>
            <ul>
                <li class="note-link"><span>{s.light}</span></li>
                <li class="note-link"><span>{s.dark}</span></li>
                <li class="note-link"><span>{s.system_mode}</span></li>
            </ul>
            <h2>{s.system_colors}</h2>
            <ul>{color_rows}</ul>
            <p>{s.custom_overrides}</p>
            <h2>{s.wallpaper}</h2>
            <ul>
                <li class="note-link"><span>{s.wallpaper_url}: </span><span>{s.wallpaper_url_hint}</span></li>
                <li class="note-link"><span>{s.dim}: </span><span>"72%"</span></li>
                <li class="note-link"><span>{s.blur}: </span><span>"0px"</span></li>
            </ul>
            <h2>{s.theme_options}</h2>
            <ul>
                <li class="note-link"><span>{s.reduce_textures}</span></li>
                <li class="note-link"><span>{s.high_contrast}{" — "}{s.high_contrast_hint}</span></li>
                <li class="note-link"><span>{s.adapt_wallpaper}</span></li>
            </ul>
            <h2>{s.theme_preview}</h2>
            <p><button type="button">{s.primary_button}</button></p>
            <p>{s.primary_button} <a>{s.primary_color}</a></p>
            <p class="metadata">{swatches}</p>
            <p>{s.prefs_device}</p>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: integrations (PluralKit token status/save)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IntegrationsView {
    pub connected: bool,
    pub saved: bool,
    pub error: Option<String>,
}

pub fn render_integrations_page(locale: &str, view: &IntegrationsView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let action = format!("{base}/integrations");
    let disconnect_action = format!("{action}/disconnect");
    let status = if view.connected {
        s.connected_pk
    } else {
        s.not_connected
    };
    let saved_msg = view
        .saved
        .then(|| view! { <p role="status">{s.token_saved}</p> });
    let disconnect = view.connected.then(|| {
        view! {
            <form method="post" action=disconnect_action>
                <button type="submit">{s.disconnect}</button>
            </form>
        }
    });
    document(
        copy,
        s.integ_title,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.integ_title}</h1>
            <div class="search-row">
                <span>{s.import_pk}</span>
                <span>{s.export_pk}</span>
            </div>
            <p>{status}</p>
            {saved_msg}
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            {disconnect}
            <h2>{s.token_header}</h2>
            <form class="editor" method="post" action=action>
                <label for="pk-token">{s.token_header}</label>
                <input id="pk-token" type="password" name="token" placeholder="pk_..." autocomplete="off"/>
                <p>{s.token_help}</p>
                <button type="submit">{s.save_token}</button>
            </form>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: custom fields
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldRowView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub field_type: String,
    pub options_count: usize,
    /// Stored option labels, one per line (the TS create form's textarea).
    pub options_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CustomFieldsView {
    pub fields: Vec<CustomFieldRowView>,
    pub error: Option<String>,
}

fn field_type_label(s: &SocialLabels, field_type: &str) -> &'static str {
    match field_type {
        "long_text" => s.cf_long,
        "number" => s.cf_number,
        "date" => s.cf_date,
        "checkbox" => s.cf_checkbox,
        "select" => s.cf_select,
        _ => s.cf_short,
    }
}

fn type_options(s: &SocialLabels, current: &str) -> Vec<AnyView> {
    FIELD_TYPES
        .iter()
        .map(|value| {
            let label = field_type_label(s, value);
            view! {
                <option value=*value selected=*value == current>{label}</option>
            }
            .into_any()
        })
        .collect()
}

struct FieldFormSpec<'a> {
    action: String,
    name: &'a str,
    description: &'a str,
    field_type: &'a str,
    options_text: &'a str,
    submit: &'static str,
    name_id: &'a str,
    desc_id: &'a str,
    type_id: &'a str,
    options_id: &'a str,
}

fn field_form(s: &SocialLabels, spec: FieldFormSpec<'_>) -> AnyView {
    let options = type_options(s, spec.field_type);
    view! {
        <form class="editor" method="post" action=spec.action>
            <label for=spec.name_id.to_owned()>{format!("{} *", s.members_name)}</label>
            <input id=spec.name_id.to_owned() name="name" required maxlength="80" placeholder=s.cf_name_placeholder value=spec.name.to_owned()/>
            <label for=spec.desc_id.to_owned()>{s.members_description}</label>
            <input id=spec.desc_id.to_owned() name="description" maxlength="180" placeholder=s.optional value=spec.description.to_owned()/>
            <label for=spec.type_id.to_owned()>{s.cf_type}</label>
            <select id=spec.type_id.to_owned() name="type">{options}</select>
            <label for=spec.options_id.to_owned()>{s.cf_options}</label>
            <textarea id=spec.options_id.to_owned() name="options" rows="4">{spec.options_text.to_owned()}</textarea>
            <button type="submit">{spec.submit}</button>
        </form>
    }
    .into_any()
}

pub fn render_custom_fields_page(locale: &str, view: &CustomFieldsView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let create_action = format!("{base}/custom-fields");

    let rows = view
        .fields
        .iter()
        .map(|field| {
            let type_label = field_type_label(&s, &field.field_type);
            let options_note = (field.field_type == "select" && field.options_count > 0)
                .then(|| view! { <span>{format!(" · {} {}", field.options_count, s.cf_options_count)}</span> });
            let delete_action = format!("{}/custom-fields/{}/delete", base, enc(&field.id));
            let update_action = format!("{}/custom-fields/{}/update", base, enc(&field.id));
            let edit_form = field_form(
                &s,
                FieldFormSpec {
                    action: update_action,
                    name: &field.name,
                    description: field.description.as_deref().unwrap_or(""),
                    field_type: &field.field_type,
                    options_text: &field.options_text,
                    submit: s.cf_edit,
                    name_id: &format!("edit-name-{}", field.id),
                    desc_id: &format!("edit-desc-{}", field.id),
                    type_id: &format!("edit-type-{}", field.id),
                    options_id: &format!("edit-options-{}", field.id),
                },
            );
            view! {
                <li>
                    <strong>{field.name.clone()}</strong>
                    <p class="metadata"><span>{type_label}</span>{options_note}</p>
                    <form method="post" action=delete_action>
                        <button type="submit">{s.delete_label}</button>
                    </form>
                    {edit_form}
                </li>
            }
        })
        .collect_view();

    let create_form = field_form(
        &s,
        FieldFormSpec {
            action: create_action,
            name: "",
            description: "",
            field_type: "text",
            options_text: "",
            submit: s.cf_create,
            name_id: "field-name",
            desc_id: "field-description",
            type_id: "field-type",
            options_id: "field-options",
        },
    );

    document(
        copy,
        s.custom_fields,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.custom_fields}</h1>
            <p>{s.cf_desc}</p>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            {if view.fields.is_empty() {
                view! { <p class="empty">{s.cf_none}</p> }.into_any()
            } else {
                view! { <ul>{rows}</ul> }.into_any()
            }}
            <h2>{s.cf_new}</h2>
            {create_form}
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: import
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportErrorKind {
    InvalidJson,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportView {
    pub imported: Option<usize>,
    pub updated: Option<usize>,
    pub skipped: Option<usize>,
    pub error: Option<ImportErrorKind>,
}

pub fn render_import_page(locale: &str, view: &ImportView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let action = format!("{base}/import");

    let result = match (&view.error, view.imported) {
        (Some(ImportErrorKind::InvalidJson), _) => {
            view! { <p role="alert">{s.invalid_json}</p> }.into_any()
        }
        (Some(ImportErrorKind::Failed(message)), _) => {
            view! { <p role="alert">{message.clone()}</p> }.into_any()
        }
        (None, Some(imported)) => {
            let updated = view.updated.unwrap_or(0);
            let skipped = view.skipped.unwrap_or(0);
            view! {
                <p role="status">
                    {s.import_success}
                    <span>
                        {format!(" {}: {imported} · {}: {updated} · {}: {skipped}", s.imported, s.updated, s.skipped)}
                    </span>
                </p>
            }
            .into_any()
        }
        (None, None) => view! { <span></span> }.into_any(),
    };

    document(
        copy,
        s.import_title,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.import_title}</h1>
            <p>{s.import_desc}</p>
            <p>{s.import_merge}</p>
            {result}
            <form class="editor" method="post" action=action>
                <label for="import-json">{s.import_json_label}</label>
                <textarea id="import-json" name="json" rows="10" required></textarea>
                <button type="submit">{s.import_button}</button>
            </form>
            <p id="import-upload-status" role="status" data-success=s.import_success
               data-imported=s.imported data-updated=s.updated data-skipped=s.skipped></p>
            <script defer src="/import-upload.js"></script>
        },
    )
}

// ---------------------------------------------------------------------------
// Settings: delete account
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteAccountView {
    pub email: String,
    pub scheduled_for: Option<String>,
    /// ISO date already scheduled (TS `alreadyScheduled` path).
    pub already_scheduled: bool,
    pub error: Option<String>,
}

pub fn render_delete_account_page(locale: &str, view: &DeleteAccountView) -> String {
    let copy = labels(locale);
    let s = social_labels(copy);
    let lang = copy.lang;
    let base = settings_path(lang);
    let action = format!("{base}/delete-account");

    let body = match &view.scheduled_for {
        Some(date) => {
            let message = if view.already_scheduled {
                s.already_scheduled_msg.replace("{date}", date)
            } else {
                s.scheduled_msg.replace("{date}", date)
            };
            let cancel_action = format!("{action}/cancel");
            view! {
                <p role="status">{message}</p>
                <form method="post" action=cancel_action>
                    <button type="submit">{s.cancel_deletion}</button>
                </form>
            }
            .into_any()
        }
        None => {
            view! {
                <form class="editor" method="post" action=action.clone()>
                    <label for="confirm-email">{s.confirm_email_label}</label>
                    <input id="confirm-email" type="email" name="confirm_email" required placeholder=view.email.clone() autocomplete="email"/>
                    <label for="confirmation">{s.confirm_word_label}</label>
                    <input id="confirmation" name="confirmation" required placeholder=s.confirm_word autocomplete="off"/>
                    <label class="toggle">
                        <input type="checkbox" name="acknowledge" value="true" required/>
                        {s.acknowledge_label}
                    </label>
                    <button type="submit">{s.schedule_delete}</button>
                </form>
            }
            .into_any()
        }
    };

    document(
        copy,
        s.delete_account,
        view! {
            {back_link(lang, &base, copy)}
            <h1>{s.delete_account}</h1>
            <h2>{s.delete_warning}</h2>
            <p>
                {s.delete_desc}
                <br/>
                <strong>{s.delete_recovery}</strong>
            </p>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            {body}
            <p><a href=base.clone()>{s.cancel}</a></p>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn friends_view() -> FriendsView {
        FriendsView {
            friends: vec![FriendRowView {
                id: "sys/1".into(),
                name: "<Eve>".into(),
                description: Some("hi".into()),
                avatar_emoji: "🌙".into(),
                front_names: vec!["Ana Maria".into(), "Bo".into()],
            }],
            incoming: vec![FriendRequestView {
                request_id: "req 1".into(),
                name: "Zed".into(),
                message: Some("hello".into()),
            }],
            outgoing: vec![],
            blocked_by_me: vec![BlockRowView {
                system_id: "b1".into(),
                name: "Blocked".into(),
            }],
            error: None,
        }
    }

    #[test]
    fn friends_page_localizes_and_escapes() {
        let pt = render_friends_page("pt-BR", &friends_view());
        assert!(pt.contains("Amigos"));
        assert!(pt.contains("Convidar amigo"));
        assert!(pt.contains("Recebidos"));
        assert!(pt.contains("&lt;Eve&gt;"));
        assert!(!pt.contains("<Eve>"));
        assert!(pt.contains("/pt-BR/friends/sys%2F1/remove"));
        assert!(pt.contains("/pt-BR/friends/requests/req%201"));
        assert!(pt.contains("Ana"));

        let en = render_friends_page("en", &friends_view());
        assert!(en.contains("Invite friend"));
        assert!(en.contains("Received"));
    }

    #[test]
    fn sharing_page_marks_current_visibility() {
        let view = SharingView {
            friend_id: "f1".into(),
            friend_name: "Zed".into(),
            current: "profile".into(),
            error: None,
        };
        let html = render_sharing_page("es", &view);
        assert!(html.contains("Configuración de compartir"));
        assert!(html.contains("Perfil"));
        assert!(html.contains("(Actual)"));
        assert!(html.contains("value=\"hidden\""));
    }

    #[test]
    fn notifications_page_shows_unread_and_mark_actions() {
        let view = NotificationsView {
            items: vec![
                NotificationRowView {
                    id: "n1".into(),
                    title: "New <alert>".into(),
                    body: "body".into(),
                    read: false,
                    when: "now".into(),
                },
                NotificationRowView {
                    id: "n2".into(),
                    title: "Old".into(),
                    body: String::new(),
                    read: true,
                    when: "2h".into(),
                },
            ],
            unread_count: 1,
            error: None,
        };
        let html = render_notifications_page("pt-BR", &view);
        assert!(html.contains("Notificações"));
        assert!(html.contains("Marcar 1 como lidas"));
        assert!(html.contains("/pt-BR/notifications/n1/read"));
        assert!(html.contains("&lt;alert&gt;"));
        assert!(html.contains("Não lida"));
    }

    #[test]
    fn settings_index_shows_type_and_confirm_word() {
        let view = SettingsIndexView {
            name: "Sys".into(),
            email: "a@example.test".into(),
            account_type: "singlet".into(),
            is_admin: true,
        };
        let html = render_settings_page("pt-BR", &view);
        assert!(html.contains("Configurações"));
        assert!(html.contains("Painel de administração"));
        assert!(html.contains("Singlet"));
        assert!(html.contains("/pt-BR/settings/account-type"));
        assert!(html.contains("/api/export"));

        let delete = render_delete_account_page(
            "pt-BR",
            &DeleteAccountView {
                email: "a@example.test".into(),
                scheduled_for: None,
                already_scheduled: false,
                error: None,
            },
        );
        assert!(delete.contains("EXCLUIR"));
        assert!(delete.contains("Agendar exclusão da conta"));
    }

    #[test]
    fn custom_fields_page_labels_types() {
        let view = CustomFieldsView {
            fields: vec![CustomFieldRowView {
                id: "cf1".into(),
                name: "Hair".into(),
                description: None,
                field_type: "select".into(),
                options_count: 2,
                options_text: "Red\nBlue".into(),
            }],
            error: None,
        };
        let html = render_custom_fields_page("pt-BR", &view);
        assert!(html.contains("Campos customizados"));
        assert!(html.contains("Seleção"));
        assert!(html.contains("Texto curto"));
        assert!(html.contains("/pt-BR/settings/custom-fields/cf1/delete"));
    }

    #[test]
    fn notification_settings_render_push_controls_localized() {
        let cases = [
            (
                "pt-BR",
                "Ativar push",
                "Enviar notificação de teste",
                "Push não configurado",
                "Push desativado",
            ),
            (
                "es",
                "Activar push",
                "Enviar notificación de prueba",
                "Push no configurado",
                "Push desactivado",
            ),
            (
                "en",
                "Enable push",
                "Send a test notification",
                "Push not configured",
                "Push disabled",
            ),
        ];
        for (locale, enable, send_test, not_configured, disabled) in cases {
            let configured = render_notification_settings_page(locale, Some("BKey123-_"));
            assert!(configured.contains(enable), "{locale}: {configured}");
            assert!(configured.contains(send_test), "{locale}: {configured}");
            assert!(configured.contains("id=\"push-enable\""), "{configured}");
            assert!(configured.contains("id=\"push-test\""), "{configured}");
            assert!(configured.contains("id=\"push-error\""), "{configured}");
            assert!(
                configured.contains("id=\"push-test-status\""),
                "{configured}"
            );
            assert!(
                configured.contains("src=\"/push-subscribe.js\""),
                "{configured}"
            );
            assert!(
                configured.contains("id=\"push-vapid-key\" type=\"hidden\" value=\"BKey123-_\""),
                "{locale}: {configured}"
            );
            assert!(
                configured.contains("data-error-not-configured="),
                "{locale}: {configured}"
            );
            // The not-configured copy still rides in the data attributes
            // (JS error mapping), but the visible status is "disabled".
            assert!(
                configured.contains(&format!("id=\"push-status-title\">{disabled}")),
                "{locale}: {configured}"
            );

            for missing in [None, Some(""), Some("   ")] {
                let unconfigured = render_notification_settings_page(locale, missing);
                assert!(
                    unconfigured.contains(&format!("id=\"push-status-title\">{not_configured}")),
                    "{locale}/{missing:?}: {unconfigured}"
                );
                assert!(
                    unconfigured.contains("disabled"),
                    "{locale}/{missing:?}: {unconfigured}"
                );
                assert!(
                    unconfigured.contains("id=\"push-vapid-key\" type=\"hidden\" value=\"\""),
                    "{locale}/{missing:?}: {unconfigured}"
                );
            }
        }
    }

    #[test]
    fn notification_settings_escapes_vapid_key_attribute() {
        let html = render_notification_settings_page("en", Some("\"><script>alert(1)</script>"));
        assert!(!html.contains("\"><script>alert(1)</script>"), "{html}");
        assert!(html.contains("&quot;"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
    }

    #[test]
    fn theme_and_integrations_render_defaults() {
        let theme = render_theme_page("en");
        assert!(theme.contains("Appearance"));
        assert!(theme.contains("#09070f"));
        assert!(theme.contains("Preferences are saved on this device."));

        let integ = render_integrations_page(
            "es",
            &IntegrationsView {
                connected: true,
                saved: false,
                error: None,
            },
        );
        assert!(integ.contains("Sincronización PluralKit"));
        assert!(integ.contains("Conectado a PluralKit"));
        assert!(integ.contains("/es/settings/integrations/disconnect"));
    }
}
