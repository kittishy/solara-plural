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

/// Register failures render the exact messages the TS `/api/register`
/// endpoint returns (the TS page displays `json.error` verbatim).
#[derive(Clone, Copy)]
pub enum RegisterError {
    Required,
    Email,
    Password,
    Duplicate,
    RateLimited,
    Unavailable,
}

#[derive(Clone, Copy)]
pub enum ForgotError {
    SendFailed,
}

#[derive(Clone, Copy)]
pub enum ResetError {
    Invalid,
    NoToken,
    WeakPassword,
    RateLimited,
    Mismatch,
    Unavailable,
}

/// Values safe to echo back after a failed register submit. There is
/// deliberately no password field: it is never rendered into the page.
#[derive(Debug, Clone)]
pub struct RegisterDraft {
    pub name: String,
    pub email: String,
    pub account_type: String,
}

impl Default for RegisterDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            email: String::new(),
            account_type: "system".to_owned(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NoteDraft {
    pub title: String,
    pub category: String,
    pub content: String,
    pub private: bool,
    pub pinned: bool,
    pub was_pinned: bool,
    pub member_id: Option<String>,
}

impl Default for NoteDraft {
    fn default() -> Self {
        Self {
            title: String::new(),
            category: String::new(),
            content: String::new(),
            // New notes start private (NoteEditor's `useState(true)` default).
            private: true,
            pinned: false,
            was_pinned: false,
            member_id: None,
        }
    }
}

/// One own, non-archived member offered by the editor's member picker.
#[derive(Debug, Clone)]
pub struct MemberOption {
    pub id: String,
    pub name: String,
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
    member: &'static str,
    no_member: &'static str,
    pin: &'static str,
    pin_hint: &'static str,
    delete: &'static str,
    save: &'static str,
    invalid_login: &'static str,
    login_unavailable: &'static str,
    unavailable: &'static str,
    invalid: &'static str,
    login_tagline: &'static str,
    forgot_password_link: &'static str,
    new_here: &'static str,
    account_type: &'static str,
    plural_system: &'static str,
    plural_system_help: &'static str,
    singlet: &'static str,
    singlet_help: &'static str,
    system_name: &'static str,
    system_name_placeholder: &'static str,
    email_placeholder: &'static str,
    password_placeholder: &'static str,
    create_account: &'static str,
    already_have: &'static str,
    sign_in_link: &'static str,
    register_title: &'static str,
    register_tagline: &'static str,
    forgot_title: &'static str,
    forgot_helper: &'static str,
    forgot_send: &'static str,
    forgot_sent: &'static str,
    forgot_send_failed: &'static str,
    back_to_login: &'static str,
    reset_title: &'static str,
    reset_helper: &'static str,
    new_password: &'static str,
    confirm_password: &'static str,
    confirm_placeholder: &'static str,
    reset_save: &'static str,
    reset_success: &'static str,
    reset_invalid: &'static str,
    reset_no_token: &'static str,
    reset_rate_limited: &'static str,
    reset_mismatch: &'static str,
    password_short: &'static str,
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
                member: "Membro",
                no_member: "Nenhum membro",
                pin: "Fixar no Início",
                pin_hint: "Uma nota por vez. Só o título aparece no seu Início.",
                delete: "Excluir nota",
                save: "Salvar",
                invalid_login: "Esse e-mail ou senha não conferem. Tente de novo?",
                login_unavailable: "Não foi possível entrar. Verifique a conexão e tente de novo.",
                unavailable: "Serviço indisponível. Tente novamente.",
                invalid: "Confira o conteúdo e os limites dos campos.",
                login_tagline: "Seu espaço acolhedor, esperando por você",
                forgot_password_link: "Esqueceu a senha?",
                new_here: "Primeira vez por aqui?",
                account_type: "Tipo de conta",
                plural_system: "Sistema plural",
                plural_system_help: "Use membros, rastreamento de front, notas e o fluxo completo da Solara.",
                singlet: "Singlet",
                singlet_help: "Uma conta mais simples para amizades de confiança dos sistemas.",
                system_name: "Nome do sistema",
                system_name_placeholder: "Nome do seu sistema",
                email_placeholder: "seu@email.com",
                password_placeholder: "Pelo menos 8 caracteres",
                create_account: "Criar conta",
                already_have: "Já tem uma conta?",
                sign_in_link: "Entrar",
                register_title: "Crie sua conta",
                register_tagline: "Crie sua conta e se conecte com cuidado",
                forgot_title: "Redefinir sua senha",
                forgot_helper: "Digite o e-mail da conta para receber o link de redefinição.",
                forgot_send: "Criar link de redefinição",
                forgot_sent: "Link enviado! Verifique seu e-mail.",
                forgot_send_failed: "Não foi possível enviar o e-mail de redefinição agora. Tente de novo mais tarde.",
                back_to_login: "Voltar para entrar",
                reset_title: "Definir uma nova senha",
                reset_helper: "Use uma senha com pelo menos 8 caracteres.",
                new_password: "Nova senha",
                confirm_password: "Confirmar senha",
                confirm_placeholder: "A mesma senha novamente",
                reset_save: "Salvar nova senha",
                reset_success: "Senha atualizada. Você já pode entrar.",
                reset_invalid: "Esse link de redefinição é inválido ou expirou.",
                reset_no_token: "Nenhum token encontrado. Solicite um novo link de redefinição.",
                reset_rate_limited: "Muitas tentativas. Aguarde um pouco e tente novamente.",
                reset_mismatch: "As senhas não coincidem",
                password_short: "A senha precisa ter pelo menos 8 caracteres.",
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
                member: "Miembro",
                no_member: "Ningún miembro",
                pin: "Fijar en Inicio",
                pin_hint: "Una nota a la vez. Solo el título se muestra en tu Inicio.",
                delete: "Eliminar nota",
                save: "Guardar",
                invalid_login: "Ese correo o contraseña no coinciden. ¿Intentas otra vez?",
                login_unavailable: "No se pudo iniciar sesión. Comprueba tu conexión e inténtalo de nuevo.",
                unavailable: "Servicio no disponible. Vuelve a intentarlo.",
                invalid: "Revisa el contenido y los límites de los campos.",
                login_tagline: "Tu espacio cálido, esperándote",
                forgot_password_link: "¿Olvidaste tu contraseña?",
                new_here: "¿Primera vez por aquí?",
                account_type: "Tipo de cuenta",
                plural_system: "Sistema plural",
                plural_system_help: "Usa miembros, seguimiento de front, notas y todo el flujo de Solara.",
                singlet: "Singlet",
                singlet_help: "Una cuenta más simple para amistades de confianza de sistemas.",
                system_name: "Nombre del sistema",
                system_name_placeholder: "Nombre de tu sistema",
                email_placeholder: "tu@correo.com",
                password_placeholder: "Al menos 8 caracteres",
                create_account: "Crear cuenta",
                already_have: "¿Ya tienes una cuenta?",
                sign_in_link: "Entrar",
                register_title: "Crea tu cuenta",
                register_tagline: "Crea tu cuenta y conecta con cuidado",
                forgot_title: "Restablecer tu contraseña",
                forgot_helper: "Escribe el correo de tu cuenta para recibir el enlace de restablecimiento.",
                forgot_send: "Crear enlace de restablecimiento",
                forgot_sent: "¡Enlace enviado! Revisa tu correo.",
                forgot_send_failed: "No se pudo enviar el correo de restablecimiento ahora. Inténtalo más tarde.",
                back_to_login: "Volver a iniciar sesión",
                reset_title: "Define una nueva contraseña",
                reset_helper: "Usa una contraseña con al menos 8 caracteres.",
                new_password: "Nueva contraseña",
                confirm_password: "Confirmar contraseña",
                confirm_placeholder: "La misma contraseña otra vez",
                reset_save: "Guardar nueva contraseña",
                reset_success: "Contraseña actualizada. Ya puedes iniciar sesión.",
                reset_invalid: "Este enlace de restablecimiento es inválido o expiró.",
                reset_no_token: "No se encontró ningún token. Solicita un nuevo enlace de restablecimiento.",
                reset_rate_limited: "Demasiados intentos. Espera un momento e inténtalo de nuevo.",
                reset_mismatch: "Las contraseñas no coinciden",
                password_short: "La contraseña debe tener al menos 8 caracteres.",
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
                member: "Member",
                no_member: "No member",
                pin: "Pin to Home",
                pin_hint: "One note at a time. Only its title appears on your Home screen.",
                delete: "Delete note",
                save: "Save",
                invalid_login: "That email or password did not match. Try again?",
                login_unavailable: "Could not sign in. Check your connection and try again.",
                unavailable: "Service unavailable. Try again.",
                invalid: "Check the content and field limits.",
                login_tagline: "Your warm space, waiting for you",
                forgot_password_link: "Forgot your password?",
                new_here: "New here?",
                account_type: "Account type",
                plural_system: "Plural system",
                plural_system_help: "Use members, front tracking, notes, and the full Solara flow.",
                singlet: "Singlet",
                singlet_help: "A simpler account for trusted friends of systems.",
                system_name: "System name",
                system_name_placeholder: "Your system's name",
                email_placeholder: "your@email.com",
                password_placeholder: "At least 8 characters",
                create_account: "Create account",
                already_have: "Already have an account?",
                sign_in_link: "Sign in",
                register_title: "Create your account",
                register_tagline: "Create your account and connect with care",
                forgot_title: "Reset your password",
                forgot_helper: "Enter your account email to receive a reset link.",
                forgot_send: "Create reset link",
                forgot_sent: "Reset link sent! Check your email.",
                forgot_send_failed: "Could not send the reset email right now. Try again later.",
                back_to_login: "Back to sign in",
                reset_title: "Set a new password",
                reset_helper: "Use a password with at least 8 characters.",
                new_password: "New password",
                confirm_password: "Confirm password",
                confirm_placeholder: "Same password again",
                reset_save: "Save new password",
                reset_success: "Password updated. You can sign in now.",
                reset_invalid: "This reset link is invalid or expired.",
                reset_no_token: "No reset token found. Please request a new reset link.",
                reset_rate_limited: "Too many attempts. Wait a moment and try again.",
                reset_mismatch: "Passwords do not match",
                password_short: "Password must be at least 8 characters.",
            },
        }
    }
}

pub fn render_login_page(locale: &str, email: String, error: Option<LoginError>) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let message = error.map(|v| match v {
        LoginError::Credentials => f.invalid_login,
        LoginError::Unavailable => f.login_unavailable,
    });
    document(
        copy,
        f.login,
        view! {
            <h1>{f.login}</h1>
            <p>{f.login_tagline}</p>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form method="post" action=format!("/{}/login",copy.lang) class="editor">
                <label for="email">{f.email}</label>
                <input id="email" type="email" name="email" required autocomplete="username" value=email/>
                <label for="password">{f.password}</label>
                <input id="password" type="password" name="password" required autocomplete="current-password"/>
                <button type="submit">{f.login}</button>
            </form>
            <p><a href=format!("/{}/forgot-password",copy.lang)>{f.forgot_password_link}</a></p>
            <p>{f.new_here} <a href=format!("/{}/register",copy.lang)>{f.create_account}</a></p>
        },
    )
}

fn register_error_message(error: RegisterError) -> &'static str {
    match error {
        RegisterError::Required => "Name, email, and password are required",
        RegisterError::Email => "Please enter a valid email address",
        RegisterError::Password => "Password must be at least 8 characters",
        RegisterError::Duplicate => "An account with that email already exists",
        RegisterError::RateLimited => "Too many sign-up attempts. Please try again later.",
        RegisterError::Unavailable => "Registration unavailable",
    }
}

pub fn render_register_page(
    locale: &str,
    draft: RegisterDraft,
    error: Option<RegisterError>,
) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let message = error.map(register_error_message);
    let is_system = draft.account_type != "singlet";
    document(
        copy,
        f.register_title,
        view! {
            <h1>{f.register_title}</h1>
            <p>{f.register_tagline}</p>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form method="post" action=format!("/{}/register",copy.lang) class="editor">
                <fieldset>
                    <legend>{f.account_type}</legend>
                    <label class="toggle">
                        <input type="radio" name="accountType" value="system" checked=is_system/>
                        {f.plural_system} <span>{f.plural_system_help}</span>
                    </label>
                    <label class="toggle">
                        <input type="radio" name="accountType" value="singlet" checked=!is_system/>
                        {f.singlet} <span>{f.singlet_help}</span>
                    </label>
                </fieldset>
                <label for="name">{f.system_name}</label>
                <input id="name" type="text" name="name" required autocomplete="name" placeholder=f.system_name_placeholder value=draft.name/>
                <label for="email">{f.email}</label>
                <input id="email" type="email" name="email" required autocomplete="email" placeholder=f.email_placeholder value=draft.email/>
                <label for="password">{f.password}</label>
                <input id="password" type="password" name="password" required minlength="8" autocomplete="new-password" placeholder=f.password_placeholder/>
                <button type="submit">{f.create_account}</button>
            </form>
            <p>{f.already_have} <a href=format!("/{}/login",copy.lang)>{f.sign_in_link}</a></p>
        },
    )
}

pub fn render_forgot_password_page(
    locale: &str,
    email: String,
    error: Option<ForgotError>,
    sent: bool,
) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    if sent {
        return document(
            copy,
            f.forgot_title,
            view! {
                <h1>{f.forgot_title}</h1>
                <p>{f.forgot_helper}</p>
                <p role="status">{f.forgot_sent}</p>
                <p><a href=format!("/{}/login",copy.lang)>{f.back_to_login}</a></p>
            },
        );
    }
    let message = error.map(|_| f.forgot_send_failed);
    document(
        copy,
        f.forgot_title,
        view! {
            <h1>{f.forgot_title}</h1>
            <p>{f.forgot_helper}</p>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form method="post" action=format!("/{}/forgot-password",copy.lang) class="editor">
                <label for="email">{f.email}</label>
                <input id="email" type="email" name="email" required autocomplete="email" placeholder=f.email_placeholder value=email/>
                <button type="submit">{f.forgot_send}</button>
            </form>
            <p><a href=format!("/{}/login",copy.lang)>{f.back_to_login}</a></p>
        },
    )
}

fn reset_error_message(f: &FormLabels, error: ResetError) -> &'static str {
    match error {
        ResetError::Invalid => f.reset_invalid,
        ResetError::NoToken => f.reset_no_token,
        ResetError::WeakPassword => f.password_short,
        ResetError::RateLimited => f.reset_rate_limited,
        ResetError::Mismatch => f.reset_mismatch,
        ResetError::Unavailable => f.login_unavailable,
    }
}

pub fn render_reset_password_page(
    locale: &str,
    token: String,
    error: Option<ResetError>,
) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let message = error.map(|v| reset_error_message(&f, v));
    document(
        copy,
        f.reset_title,
        view! {
            <h1>{f.reset_title}</h1>
            <p>{f.reset_helper}</p>
            {message.map(|text| view! { <p role="alert">{text}</p> })}
            <form method="post" action=format!("/{}/reset-password",copy.lang) class="editor">
                <input type="hidden" name="token" value=token/>
                <label for="password">{f.new_password}</label>
                <input id="password" type="password" name="password" required minlength="8" autocomplete="new-password" placeholder=f.password_placeholder/>
                <label for="confirm">{f.confirm_password}</label>
                <input id="confirm" type="password" name="confirm" required minlength="8" autocomplete="new-password" placeholder=f.confirm_placeholder/>
                <button type="submit">{f.reset_save}</button>
            </form>
        },
    )
}

pub fn render_reset_success_page(locale: &str) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    document(
        copy,
        f.reset_title,
        view! {
            <h1>{f.reset_title}</h1>
            <p role="status">{f.reset_success}</p>
            <p><a href=format!("/{}/login",copy.lang)>{f.sign_in_link}</a></p>
        },
    )
}

pub fn render_editor_page(
    locale: &str,
    id: Option<&str>,
    draft: NoteDraft,
    error: Option<EditError>,
) -> String {
    render_editor_page_with_members(locale, id, draft, &[], error)
}

/// Editor with the member picker populated (the server passes the signed-in
/// system's own non-archived members). The field name `memberId` matches the
/// JSON API / domain contract.
pub fn render_editor_page_with_members(
    locale: &str,
    id: Option<&str>,
    draft: NoteDraft,
    members: &[MemberOption],
    error: Option<EditError>,
) -> String {
    let copy = labels(locale);
    let f = FormLabels::for_locale(copy);
    let page_title = if id.is_some() { f.edit } else { f.create };
    let path = match id {
        Some(id) => format!("{}/edit", note_path(copy.lang, id)),
        None => format!("/{}/notes/new", copy.lang),
    };
    let delete_path = id.map(|id| format!("{}/delete", note_path(copy.lang, id)));
    let message = error.map(|v| match v {
        EditError::Unavailable => f.unavailable,
        EditError::Invalid => f.invalid,
    });
    let selected_member = draft.member_id.clone();
    let member_options = members
        .iter()
        .map(|member| {
            let member_id = member.id.clone();
            let selected = selected_member.as_deref() == Some(member.id.as_str());
            let name = member.name.clone();
            view! { <option value=member_id selected=selected>{name}</option> }
        })
        .collect_view();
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
                <input id="note-title" name="title" maxlength="200" value=draft.title.clone()/>
                <label for="note-category">{f.category}</label>
                <input id="note-category" name="category" maxlength="50" value=draft.category.clone()/>
                <label for="note-member">{f.member}</label>
                <select id="note-member" name="memberId">
                    <option value="" selected=selected_member.is_none()>{f.no_member}</option>
                    {member_options}
                </select>
                <label for="note-content">{f.content}</label>
                <textarea id="note-content" name="content" rows="8" maxlength="20000" required>{draft.content.clone()}</textarea>
                <label class="toggle"><input type="checkbox" name="private" value="true" checked=draft.private/>{copy.private}</label>
                <label class="toggle"><input type="checkbox" name="pinned" value="true" checked=draft.pinned/>{f.pin}</label>
                <p class="metadata">{f.pin_hint}</p>
                <button type="submit">{f.save}</button>
            </form>
            {delete_path.map(|action| view! {
                <form method="post" action=action>
                    <button type="submit">{f.delete}</button>
                </form>
            })}
        },
    )
}

pub fn render_editable_note_page(locale: &str, note: NoteDetail) -> String {
    super::detail(locale, note, true, None)
}

/// Editable detail with edit/pin-unpin/delete actions; `is_pinned` is the
/// note's current pin state on the signed-in system.
pub fn render_editable_note_page_with_actions(
    locale: &str,
    note: NoteDetail,
    is_pinned: bool,
) -> String {
    super::detail(locale, note, true, Some(is_pinned))
}

pub(super) fn edit_label(copy: Labels) -> &'static str {
    FormLabels::for_locale(copy).edit
}
pub(super) fn create_label(copy: Labels) -> &'static str {
    FormLabels::for_locale(copy).create
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_page_is_localized_and_echoes_draft_without_password() {
        let draft = RegisterDraft {
            name: "My system".into(),
            email: "a@example.test".into(),
            account_type: "singlet".into(),
        };
        let html = render_register_page("pt-BR", draft, Some(RegisterError::Duplicate));
        assert!(html.contains("Crie sua conta"), "{html}");
        assert!(html.contains("Sistema plural"), "{html}");
        assert!(html.contains("Uma conta mais simples"), "{html}");
        assert!(html.contains("Tipo de conta"), "{html}");
        assert!(
            html.contains("An account with that email already exists"),
            "{html}"
        );
        assert!(html.contains("My system"), "{html}");
        assert!(html.contains("a@example.test"), "{html}");
        // The singlet radio is the checked one; no password value is ever rendered.
        assert!(html.contains("value=\"singlet\" checked"), "{html}");
        assert!(html.contains("name=\"password\""), "{html}");
        assert!(!html.contains("value=\"system\" checked"), "{html}");

        let en = render_register_page("en", RegisterDraft::default(), None);
        assert!(en.contains("Create your account"), "{en}");
        assert!(en.contains("Create account"), "{en}");
        assert!(en.contains("value=\"system\" checked"), "{en}");

        let es = render_register_page("es", RegisterDraft::default(), None);
        assert!(es.contains("Crea tu cuenta"), "{es}");
        assert!(es.contains("Crear cuenta"), "{es}");
    }

    #[test]
    fn register_errors_carry_ts_api_messages() {
        for (error, message) in [
            (
                RegisterError::Required,
                "Name, email, and password are required",
            ),
            (RegisterError::Email, "Please enter a valid email address"),
            (
                RegisterError::Password,
                "Password must be at least 8 characters",
            ),
            (
                RegisterError::RateLimited,
                "Too many sign-up attempts. Please try again later.",
            ),
            (RegisterError::Unavailable, "Registration unavailable"),
        ] {
            let html = render_register_page("pt-BR", RegisterDraft::default(), Some(error));
            assert!(html.contains(message), "{message} missing in {html}");
        }
    }

    #[test]
    fn forgot_page_form_and_sent_views_are_localized() {
        let form = render_forgot_password_page("pt-BR", "a@example.test".into(), None, false);
        assert!(form.contains("Redefinir sua senha"), "{form}");
        assert!(form.contains("Digite o e-mail da conta"), "{form}");
        assert!(form.contains("Criar link de redefinição"), "{form}");
        assert!(form.contains("a@example.test"), "{form}");
        assert!(form.contains("/pt-BR/forgot-password"), "{form}");

        let failed =
            render_forgot_password_page("en", String::new(), Some(ForgotError::SendFailed), false);
        assert!(
            failed.contains("Could not send the reset email right now. Try again later."),
            "{failed}"
        );

        let sent = render_forgot_password_page("es", String::new(), None, true);
        assert!(
            sent.contains("¡Enlace enviado! Revisa tu correo."),
            "{sent}"
        );
        assert!(sent.contains("Volver a iniciar sesión"), "{sent}");
        assert!(!sent.contains("name=\"email\""), "{sent}");
    }

    #[test]
    fn reset_page_carries_token_and_localized_errors_without_password_values() {
        let html =
            render_reset_password_page("pt-BR", "tok-123".into(), Some(ResetError::Mismatch));
        assert!(html.contains("Definir uma nova senha"), "{html}");
        assert!(html.contains("Nova senha"), "{html}");
        assert!(html.contains("Confirmar senha"), "{html}");
        assert!(html.contains("As senhas não coincidem"), "{html}");
        assert!(html.contains("name=\"token\" value=\"tok-123\""), "{html}");
        assert!(html.contains("name=\"password\""), "{html}");
        assert!(html.contains("name=\"confirm\""), "{html}");

        let no_token = render_reset_password_page("en", String::new(), Some(ResetError::NoToken));
        assert!(no_token.contains("No reset token found."), "{no_token}");
        let weak = render_reset_password_page("es", "t".into(), Some(ResetError::WeakPassword));
        assert!(
            weak.contains("La contraseña debe tener al menos 8 caracteres."),
            "{weak}"
        );
        let limited = render_reset_password_page("en", "t".into(), Some(ResetError::RateLimited));
        assert!(limited.contains("Too many attempts."), "{limited}");

        let done = render_reset_success_page("pt-BR");
        assert!(
            done.contains("Senha atualizada. Você já pode entrar."),
            "{done}"
        );
        assert!(done.contains("/pt-BR/login"), "{done}");
    }

    #[test]
    fn login_errors_match_ts_messages() {
        let pt = render_login_page(
            "pt-BR",
            "a@example.test".into(),
            Some(LoginError::Credentials),
        );
        assert!(
            pt.contains("Esse e-mail ou senha não conferem. Tente de novo?"),
            "{pt}"
        );
        assert!(pt.contains("Esqueceu a senha?"), "{pt}");
        assert!(pt.contains("/pt-BR/forgot-password"), "{pt}");
        assert!(pt.contains("/pt-BR/register"), "{pt}");

        let en = render_login_page("en", String::new(), Some(LoginError::Unavailable));
        assert!(
            en.contains("Could not sign in. Check your connection and try again."),
            "{en}"
        );
        let es = render_login_page("es", String::new(), Some(LoginError::Credentials));
        assert!(es.contains("Ese correo o contraseña no coinciden."), "{es}");
    }

    #[test]
    fn editor_defaults_new_notes_to_private_with_pin_hint_and_category() {
        let html = render_editor_page_with_members("pt-BR", None, NoteDraft::default(), &[], None);
        assert!(html.contains("Nova nota"), "{html}");
        assert!(
            html.contains("name=\"private\" value=\"true\" checked"),
            "{html}"
        );
        assert!(
            html.contains("Uma nota por vez. Só o título aparece no seu Início."),
            "{html}"
        );
        assert!(html.contains("name=\"category\""), "{html}");
        assert!(html.contains("name=\"memberId\""), "{html}");
        assert!(html.contains("Nenhum membro"), "{html}");
    }

    #[test]
    fn editor_member_picker_selects_the_linked_member_and_escapes_names() {
        let members = vec![
            MemberOption {
                id: "m1".into(),
                name: "<script>Júlia</script>".into(),
            },
            MemberOption {
                id: "m2".into(),
                name: "Theo".into(),
            },
        ];
        let draft = NoteDraft {
            title: "T".into(),
            member_id: Some("m2".into()),
            ..NoteDraft::default()
        };
        let html = render_editor_page_with_members("en", Some("n1"), draft, &members, None);
        assert!(html.contains("name=\"memberId\""), "{html}");
        assert!(
            html.contains("&lt;script&gt;Júlia&lt;/script&gt;"),
            "{html}"
        );
        assert!(!html.contains("<script>Júlia"), "{html}");
        assert!(html.contains("value=\"m2\" selected"), "{html}");
        assert!(html.contains("value=\"m1\""), "{html}");
        assert!(!html.contains("value=\"m1\" selected"), "{html}");
        assert!(html.contains("action=\"/en/notes/n1/delete\""), "{html}");
        assert!(html.contains("Delete note"), "{html}");
    }
}
