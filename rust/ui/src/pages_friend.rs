//! SSR public + friend pages mirroring the TS pages `app/privacy/page.tsx`,
//! `app/maintenance/page.tsx` and `app/(dashboard)/systems/[systemId]/page.tsx`.
//!
//! The gate is NOT here: the Rust HTTP layer (`pages_friend_http`) resolves
//! the session owner before calling the friend-profile renderer, exactly
//! like `preview.rs`/`pages_social_http.rs` do for their pages. The privacy
//! policy and maintenance notice are public, exactly like TS. These
//! functions only turn view data into HTML with the shared `document()`
//! shell and `notes.css` variables; every user-controlled string is a
//! Leptos text/attribute interpolation, which escapes it.
//!
//! Field visibility is NOT applied here: `solara_store::friends::get_friend`
//! already returns only the members/fields the friend chose to share with
//! the viewer (hidden/archived members dropped, per-member field visibility
//! applied), and the HTTP layer maps that shape onto these views verbatim.
//! The TS client page renders the same three sections (system header,
//! current front, shared members) in the same order.

use crate::{Labels, document, labels};
use leptos::prelude::*;

const CONTACT_EMAIL: &str = "solara.julia.a@gmail.com";
const LAST_UPDATED_PT: &str = "28 de maio de 2026";

// ---------------------------------------------------------------------------
// Friend system profile: app/(dashboard)/systems/[systemId]/page.tsx
// ---------------------------------------------------------------------------

/// One shared member row, mirroring `DetailSharedMember` in the store
/// (field visibility already applied there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendSharedMemberView {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub color: Option<String>,
}

/// One current-front member row, mirroring `DetailFrontMember`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendFrontMemberView {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub color: Option<String>,
}

/// The friend's visible current front, mirroring `DetailCurrentFront`.
/// The store only builds this when at least one front member is visible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendFrontView {
    pub members: Vec<FriendFrontMemberView>,
}

/// Friend system profile, mirroring `FriendDetail` field-for-field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendProfileView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub avatar_mode: String,
    pub avatar_emoji: String,
    pub avatar_url: Option<String>,
    pub shared_members: Vec<FriendSharedMemberView>,
    pub current_front: Option<FriendFrontView>,
}

/// Why a friend profile was refused. Status codes are assigned by the HTTP
/// layer exactly like the store/TS API (`Friends_http`/`route.ts`): self and
/// required-id are 400, blocked is 403, missing system/friendship is 404.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendRefusal {
    Required,
    SelfProfile,
    Blocked,
    SystemNotFound,
    FriendshipNotFound,
}

struct FriendLabels {
    back: &'static str,
    currently_fronting: &'static str,
    shared_members: &'static str,
    required: &'static str,
    self_profile: &'static str,
    blocked: &'static str,
    system_not_found: &'static str,
    friendship_not_found: &'static str,
}

fn friend_labels(copy: Labels) -> FriendLabels {
    match copy.lang {
        "pt-BR" => FriendLabels {
            back: "Voltar",
            currently_fronting: "No front agora",
            shared_members: "Membros compartilhados",
            required: "O ID do sistema amigo é obrigatório.",
            self_profile: "Você não pode ver seu próprio sistema aqui.",
            blocked: "Este perfil não está disponível.",
            system_not_found: "Sistema não encontrado",
            friendship_not_found: "Amizade não encontrada.",
        },
        "es" => FriendLabels {
            back: "Volver",
            currently_fronting: "En front ahora",
            shared_members: "Miembros compartidos",
            required: "Se requiere el ID del sistema amigo.",
            self_profile: "No puedes ver tu propio sistema aquí.",
            blocked: "Este perfil no está disponible.",
            system_not_found: "Sistema no encontrado",
            friendship_not_found: "Amistad no encontrada.",
        },
        _ => FriendLabels {
            back: "Back",
            currently_fronting: "Currently fronting",
            shared_members: "Shared members",
            required: "Friend system ID is required.",
            self_profile: "Cannot view your own system here.",
            blocked: "This profile is unavailable.",
            system_not_found: "System not found",
            friendship_not_found: "Friendship not found.",
        },
    }
}

fn refusal_message(refusal: FriendRefusal, f: &FriendLabels) -> &'static str {
    match refusal {
        FriendRefusal::Required => f.required,
        FriendRefusal::SelfProfile => f.self_profile,
        FriendRefusal::Blocked => f.blocked,
        FriendRefusal::SystemNotFound => f.system_not_found,
        FriendRefusal::FriendshipNotFound => f.friendship_not_found,
    }
}

/// Only a plain `#rgb`/`#rrggbb` value may reach the `style` attribute (the
/// member color the TS page splats into its avatar circle). Anything else
/// falls back to the uncolored initial instead of emitting user-controlled
/// CSS.
fn safe_color(color: Option<&str>) -> Option<String> {
    let value = color?;
    let valid = matches!(value.len(), 4 | 7)
        && value.starts_with('#')
        && value[1..].bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| value.to_owned())
}

fn member_avatar(avatar_url: Option<&str>, name: &str, color: Option<&str>) -> AnyView {
    if let Some(url) = avatar_url.filter(|value| !value.is_empty()) {
        return view! { <img src=url.to_owned() alt=name.to_owned() width="40" height="40"/> }
            .into_any();
    }
    let initial = name
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_owned());
    match safe_color(color) {
        Some(color) => {
            view! { <span aria-hidden="true" style=format!("color: {color}")>{initial}</span> }
                .into_any()
        }
        None => view! { <span aria-hidden="true">{initial}</span> }.into_any(),
    }
}

fn system_avatar(view: &FriendProfileView) -> AnyView {
    let url = (view.avatar_mode == "url")
        .then(|| view.avatar_url.as_deref().filter(|value| !value.is_empty()))
        .flatten();
    if let Some(url) = url {
        return view! { <img src=url.to_owned() alt=view.name.clone() width="112" height="112"/> }
            .into_any();
    }
    // TS: `data.avatarEmoji || "☀️"` — an empty string falls back.
    let emoji = if view.avatar_emoji.is_empty() {
        "☀️".to_owned()
    } else {
        view.avatar_emoji.clone()
    };
    view! { <span aria-hidden="true">{emoji}</span> }.into_any()
}

fn friends_back_link(lang: &str, label: &'static str) -> AnyView {
    view! { <a href=format!("/{lang}/friends")>{label}</a> }.into_any()
}

pub fn render_friend_profile_page(locale: &str, view: &FriendProfileView) -> String {
    let copy = labels(locale);
    let f = friend_labels(copy);
    let lang = copy.lang;

    let avatar = system_avatar(view);
    let description = view
        .description
        .clone()
        .filter(|text| !text.is_empty())
        .map(|text| view! { <p class="metadata"><span>{text}</span></p> }.into_any());

    let front_section = view
        .current_front
        .as_ref()
        .filter(|front| !front.members.is_empty())
        .map(|front| {
            let rows = front
                .members
                .iter()
                .map(|member| {
                    let avatar = member_avatar(
                        member.avatar_url.as_deref(),
                        &member.name,
                        member.color.as_deref(),
                    );
                    view! {
                        <li>
                            {avatar}
                            <strong>{member.name.clone()}</strong>
                        </li>
                    }
                    .into_any()
                })
                .collect_view();
            view! {
                <section>
                    <h2>{f.currently_fronting}</h2>
                    <ul>{rows}</ul>
                </section>
            }
            .into_any()
        });

    let shared_section = (!view.shared_members.is_empty()).then(|| {
        let rows = view
            .shared_members
            .iter()
            .map(|member| {
                let avatar = member_avatar(
                    member.avatar_url.as_deref(),
                    &member.name,
                    member.color.as_deref(),
                );
                let pronouns = member
                    .pronouns
                    .clone()
                    .filter(|text| !text.is_empty())
                    .map(|text| view! { <p class="metadata"><span>{text}</span></p> }.into_any());
                view! {
                    <li>
                        {avatar}
                        <strong>{member.name.clone()}</strong>
                        {pronouns}
                    </li>
                }
                .into_any()
            })
            .collect_view();
        view! {
            <section>
                <h2>{f.shared_members}</h2>
                <ul>{rows}</ul>
            </section>
        }
        .into_any()
    });

    document(
        copy,
        &view.name,
        view! {
            {friends_back_link(lang, f.back)}
            <div>
                {avatar}
                <h1>{view.name.clone()}</h1>
                {description}
            </div>
            {front_section}
            {shared_section}
        },
    )
}

/// Refusal page for a friend profile the viewer may not see. The TS client
/// shows its generic `ErrorState` (with a JS retry) for API errors and the
/// `systems.notFound` text when there is no data; the SSR equivalent keeps
/// the store/TS status code (assigned by the HTTP layer) and renders the
/// localized refusal message with a plain back link instead of the retry.
pub fn render_friend_refusal_page(locale: &str, refusal: FriendRefusal) -> String {
    let copy = labels(locale);
    let f = friend_labels(copy);
    let message = refusal_message(refusal, &f);
    document(
        copy,
        message,
        view! {
            {friends_back_link(copy.lang, f.back)}
            <p class="empty">{message}</p>
        },
    )
}

// ---------------------------------------------------------------------------
// Privacy policy: app/privacy/page.tsx (public, no auth)
// ---------------------------------------------------------------------------

/// The TS page is a single hardcoded Portuguese document (the locale prefix
/// only rewrites to it in `middleware.ts`); the en/es copies below are
/// faithful translations of that same text, with `LAST_UPDATED`/contact
/// identical in every locale. `lib/i18n.ts` carries no policy copy (its
/// `privacy` section is the settings page), so this copy lives here.
struct PrivacyCopy {
    title: &'static str,
    updated: &'static str,
    intro_before: &'static str,
    intro_after: &'static str,
    s1_heading: &'static str,
    s1_items: [(&'static str, &'static str); 4],
    s2_heading: &'static str,
    s2_items: [&'static str; 4],
    s3_heading: &'static str,
    s3_before: &'static str,
    s3_first: &'static str,
    s3_middle: &'static str,
    s3_second: &'static str,
    s3_after: &'static str,
    s4_heading: &'static str,
    s4_body: &'static str,
    s5_heading: &'static str,
    s5_body: &'static str,
    s6_heading: &'static str,
    s6_body: &'static str,
    s7_heading: &'static str,
    s7_body: &'static str,
    s8_heading: &'static str,
    s8_before: &'static str,
}

fn privacy_labels(copy: Labels) -> PrivacyCopy {
    match copy.lang {
        "pt-BR" => PrivacyCopy {
            title: "Política de Privacidade",
            updated: concat!("Solara Plural · Última atualização: ", "28 de maio de 2026"),
            intro_before: "Esta Política de Privacidade descreve como o aplicativo ",
            intro_after: " (\"aplicativo\", \"nós\") coleta, usa e protege as informações de quem utiliza o serviço (\"você\"). O Solara Plural é um aplicativo voltado a sistemas plurais para acompanhamento do dia a dia. Levamos sua privacidade a sério e coletamos apenas o necessário para o funcionamento do app.",
            s1_heading: "1. Informações que coletamos",
            s1_items: [
                (
                    "Dados de conta:",
                    " endereço de e-mail e senha (armazenada de forma criptografada) usados para autenticação e acesso à sua conta.",
                ),
                (
                    "Conteúdo criado por você:",
                    " informações de perfil do sistema, registros, anotações e demais conteúdos que você opta por inserir no aplicativo.",
                ),
                (
                    "Preferências do app:",
                    " idioma, tema e configurações de notificação.",
                ),
                (
                    "Dados técnicos mínimos:",
                    " informações necessárias para entrega de notificações push e para manter sua sessão ativa.",
                ),
            ],
            s2_heading: "2. Como usamos suas informações",
            s2_items: [
                "Fornecer, manter e melhorar o funcionamento do aplicativo.",
                "Autenticar seu acesso e manter sua conta segura.",
                "Enviar notificações que você tenha ativado.",
                "Salvar e sincronizar o conteúdo que você cria.",
            ],
            s3_heading: "3. Compartilhamento de dados",
            s3_before: "Nós ",
            s3_first: "não vendemos",
            s3_middle: " seus dados pessoais e ",
            s3_second: "não compartilhamos",
            s3_after: " seu conteúdo com terceiros para fins de publicidade. Os dados podem ser processados por provedores de infraestrutura que hospedam o aplicativo, estritamente para a operação do serviço e sob obrigações de confidencialidade.",
            s4_heading: "4. Armazenamento e segurança",
            s4_body: "Adotamos medidas técnicas razoáveis para proteger suas informações, incluindo conexões criptografadas (HTTPS) e armazenamento seguro de credenciais. Mantemos seus dados enquanto sua conta estiver ativa.",
            s5_heading: "5. Seus direitos",
            s5_body: "Você pode acessar, corrigir ou excluir suas informações a qualquer momento dentro do aplicativo. Para solicitar a exclusão completa da sua conta e dos dados associados, entre em contato pelo e-mail abaixo.",
            s6_heading: "6. Privacidade de crianças",
            s6_body: "O Solara Plural não é direcionado a menores de 13 anos e não coletamos intencionalmente dados de crianças nessa faixa etária.",
            s7_heading: "7. Alterações nesta política",
            s7_body: "Podemos atualizar esta Política de Privacidade periodicamente. A data de \"última atualização\" no topo desta página indica a versão vigente.",
            s8_heading: "8. Contato",
            s8_before: "Em caso de dúvidas sobre esta Política de Privacidade ou sobre o tratamento dos seus dados, entre em contato pelo e-mail: ",
        },
        "es" => PrivacyCopy {
            title: "Política de Privacidad",
            updated: "Solara Plural · Última actualización: 28 de mayo de 2026",
            intro_before: "Esta Política de Privacidad describe cómo la aplicación ",
            intro_after: " (\"aplicación\", \"nosotros\") recopila, utiliza y protege la información de quienes utilizan el servicio (\"usted\"). Solara Plural es una aplicación para sistemas plurales de acompañamiento diario. Nos tomamos su privacidad en serio y recopilamos solo lo necesario para que la aplicación funcione.",
            s1_heading: "1. Información que recopilamos",
            s1_items: [
                (
                    "Datos de la cuenta:",
                    " dirección de correo electrónico y contraseña (almacenada de forma cifrada) utilizados para la autenticación y el acceso a su cuenta.",
                ),
                (
                    "Contenido creado por usted:",
                    " información del perfil del sistema, registros, notas y demás contenidos que usted elija incorporar a la aplicación.",
                ),
                (
                    "Preferencias de la aplicación:",
                    " idioma, tema y configuración de notificaciones.",
                ),
                (
                    "Datos técnicos mínimos:",
                    " información necesaria para entregar notificaciones push y mantener su sesión activa.",
                ),
            ],
            s2_heading: "2. Cómo utilizamos su información",
            s2_items: [
                "Prestar, mantener y mejorar el funcionamiento de la aplicación.",
                "Autenticar su acceso y mantener su cuenta segura.",
                "Enviar notificaciones que usted haya activado.",
                "Guardar y sincronizar el contenido que usted crea.",
            ],
            s3_heading: "3. Compartir datos",
            s3_before: "Nosotros ",
            s3_first: "no vendemos",
            s3_middle: " sus datos personales y ",
            s3_second: "no compartimos",
            s3_after: " su contenido con terceros con fines publicitarios. Los datos pueden ser procesados por proveedores de infraestructura que hospedan la aplicación, estrictamente para la operación del servicio y bajo obligaciones de confidencialidad.",
            s4_heading: "4. Almacenamiento y seguridad",
            s4_body: "Adoptamos medidas técnicas razonables para proteger su información, incluyendo conexiones cifradas (HTTPS) y almacenamiento seguro de credenciales. Mantenemos sus datos mientras su cuenta esté activa.",
            s5_heading: "5. Sus derechos",
            s5_body: "Puede acceder, corregir o eliminar su información en cualquier momento dentro de la aplicación. Para solicitar la eliminación completa de su cuenta y de los datos asociados, póngase en contacto a través del correo electrónico indicado a continuación.",
            s6_heading: "6. Privacidad de los niños",
            s6_body: "Solara Plural no está dirigido a menores de 13 años y no recopilamos intencionalmente datos de niños en ese rango de edad.",
            s7_heading: "7. Cambios en esta política",
            s7_body: "Podemos actualizar esta Política de Privacidad periódicamente. La fecha de \"última actualización\" en la parte superior de esta página indica la versión vigente.",
            s8_heading: "8. Contacto",
            s8_before: "Si tiene preguntas sobre esta Política de Privacidad o sobre el tratamiento de sus datos, contáctenos en el correo electrónico: ",
        },
        _ => PrivacyCopy {
            title: "Privacy Policy",
            updated: "Solara Plural · Last updated: May 28, 2026",
            intro_before: "This Privacy Policy describes how the ",
            intro_after: " app (\"app\", \"we\") collects, uses, and protects the information of people who use the service (\"you\"). Solara Plural is an app for plural systems, for everyday support. We take your privacy seriously and collect only what is necessary for the app to work.",
            s1_heading: "1. Information we collect",
            s1_items: [
                (
                    "Account data:",
                    " email address and password (stored encrypted) used to authenticate you and access your account.",
                ),
                (
                    "Content you create:",
                    " system profile information, records, notes, and any other content you choose to add to the app.",
                ),
                (
                    "App preferences:",
                    " language, theme, and notification settings.",
                ),
                (
                    "Minimal technical data:",
                    " information needed to deliver push notifications and keep your session active.",
                ),
            ],
            s2_heading: "2. How we use your information",
            s2_items: [
                "Provide, maintain, and improve how the app works.",
                "Authenticate your access and keep your account secure.",
                "Send notifications you have turned on.",
                "Save and sync the content you create.",
            ],
            s3_heading: "3. Sharing of data",
            s3_before: "We ",
            s3_first: "do not sell",
            s3_middle: " your personal data and ",
            s3_second: "do not share",
            s3_after: " your content with third parties for advertising purposes. Data may be processed by the infrastructure providers that host the app, strictly to operate the service and under confidentiality obligations.",
            s4_heading: "4. Storage and security",
            s4_body: "We adopt reasonable technical measures to protect your information, including encrypted connections (HTTPS) and secure credential storage. We keep your data while your account is active.",
            s5_heading: "5. Your rights",
            s5_body: "You can access, correct, or delete your information at any time inside the app. To request complete deletion of your account and associated data, contact us at the email below.",
            s6_heading: "6. Children's privacy",
            s6_body: "Solara Plural is not directed at children under 13, and we do not intentionally collect data from children in that age group.",
            s7_heading: "7. Changes to this policy",
            s7_body: "We may update this Privacy Policy periodically. The \"last updated\" date at the top of this page indicates the current version.",
            s8_heading: "8. Contact",
            s8_before: "If you have questions about this Privacy Policy or how your data is handled, contact us at: ",
        },
    }
}

pub fn render_privacy_policy_page(locale: &str) -> String {
    let copy = labels(locale);
    let p = privacy_labels(copy);
    // The PT updated line must carry the exact TS date constant.
    let updated = if copy.lang == "pt-BR" {
        format!("Solara Plural · Última atualização: {LAST_UPDATED_PT}")
    } else {
        p.updated.to_owned()
    };
    let s1_rows = p
        .s1_items
        .iter()
        .map(|(lead, rest)| view! { <li><strong>{*lead}</strong>{*rest}</li> })
        .collect_view();
    let s2_rows = p
        .s2_items
        .iter()
        .map(|item| view! { <li>{*item}</li> })
        .collect_view();
    document(
        copy,
        p.title,
        view! {
            <h1>{p.title}</h1>
            <p class="metadata">{updated}</p>
            <p>{p.intro_before}<strong>Solara Plural</strong>{p.intro_after}</p>
            <h2>{p.s1_heading}</h2>
            <ul>{s1_rows}</ul>
            <h2>{p.s2_heading}</h2>
            <ul>{s2_rows}</ul>
            <h2>{p.s3_heading}</h2>
            <p>{p.s3_before}<strong>{p.s3_first}</strong>{p.s3_middle}<strong>{p.s3_second}</strong>{p.s3_after}</p>
            <h2>{p.s4_heading}</h2>
            <p>{p.s4_body}</p>
            <h2>{p.s5_heading}</h2>
            <p>{p.s5_body}</p>
            <h2>{p.s6_heading}</h2>
            <p>{p.s6_body}</p>
            <h2>{p.s7_heading}</h2>
            <p>{p.s7_body}</p>
            <h2>{p.s8_heading}</h2>
            <p>{p.s8_before}<a href=format!("mailto:{CONTACT_EMAIL}")>{CONTACT_EMAIL}</a>{"."}</p>
        },
    )
}

// ---------------------------------------------------------------------------
// Maintenance notice: app/maintenance/page.tsx (public, no auth)
// ---------------------------------------------------------------------------

/// Maintenance notice state. The TS page destructures only `message` from
/// `getMaintenanceState()`; the `enabled` gate lives in the dashboard
/// layout, so this view carries just the stored message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenancePageView {
    pub message: Option<String>,
}

struct MaintenanceLabels {
    heading: &'static str,
    fallback: &'static str,
}

fn maintenance_labels(copy: Labels) -> MaintenanceLabels {
    match copy.lang {
        "pt-BR" => MaintenanceLabels {
            heading: "Em manutenção",
            fallback: "Estamos fazendo alguns ajustes no Solara. Voltamos em breve 💛",
        },
        "es" => MaintenanceLabels {
            heading: "En mantenimiento",
            fallback: "Estamos haciendo algunos ajustes en Solara. Volvemos pronto 💛",
        },
        _ => MaintenanceLabels {
            heading: "Under maintenance",
            fallback: "We're making some adjustments to Solara. We'll be back soon 💛",
        },
    }
}

pub fn render_maintenance_page(locale: &str, view: &MaintenancePageView) -> String {
    let copy = labels(locale);
    let m = maintenance_labels(copy);
    // TS: `message || "Estamos..."` — null and "" both fall back.
    let message = view
        .message
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(m.fallback);
    document(
        copy,
        m.heading,
        view! {
            <h1>{m.heading}</h1>
            <p>{message.to_owned()}</p>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> FriendProfileView {
        FriendProfileView {
            id: "sys-1".into(),
            name: "<script>Al</script>".into(),
            description: Some("Oi <b>lá</b>".into()),
            avatar_mode: "url".into(),
            avatar_emoji: "🌙".into(),
            avatar_url: Some("https://img.example/a.png".into()),
            shared_members: vec![FriendSharedMemberView {
                id: "m1".into(),
                name: "Bee".into(),
                pronouns: Some("she/her".into()),
                avatar_url: None,
                color: Some("#6635ac".into()),
            }],
            current_front: Some(FriendFrontView {
                members: vec![FriendFrontMemberView {
                    id: "m1".into(),
                    name: "Bee".into(),
                    avatar_url: Some("https://img.example/bee.png".into()),
                    color: Some("#6635ac".into()),
                }],
            }),
        }
    }

    #[test]
    fn friend_profile_localizes_escapes_and_shows_front_and_shared() {
        let html = render_friend_profile_page("pt-BR", &profile());
        assert!(html.contains("lang=\"pt-BR\""), "{html}");
        assert!(html.contains("&lt;script&gt;Al&lt;/script&gt;"), "{html}");
        assert!(!html.contains("<script>Al"), "{html}");
        assert!(html.contains("Oi &lt;b&gt;lá&lt;/b&gt;"), "{html}");
        assert!(html.contains("/pt-BR/friends"), "{html}");
        assert!(html.contains("Voltar"), "{html}");
        assert!(html.contains("https://img.example/a.png"), "{html}");
        assert!(html.contains("No front agora"), "{html}");
        assert!(html.contains("Membros compartilhados"), "{html}");
        assert!(html.contains("Bee"), "{html}");
        assert!(html.contains("she/her"), "{html}");
        assert!(html.contains("https://img.example/bee.png"), "{html}");
        // Valid hex color reaches the initial-letter fallback style only.
        assert!(html.contains("color: #6635ac"), "{html}");
    }

    #[test]
    fn friend_profile_falls_back_to_emoji_and_initial_avatar() {
        let mut view = profile();
        view.avatar_mode = "emoji".into();
        view.avatar_url = None;
        view.avatar_emoji = String::new();
        view.shared_members[0].pronouns = Some(String::new());
        view.shared_members[0].color = Some("red; background:url(x)".into());
        let html = render_friend_profile_page("en", &view);
        assert!(html.contains("☀️"), "{html}");
        assert!(html.contains("Currently fronting"), "{html}");
        assert!(html.contains("Shared members"), "{html}");
        // Unsafe color never reaches a style attribute; empty pronouns hide.
        assert!(!html.contains("background:url"), "{html}");
        assert!(!html.contains("color: red"), "{html}");
    }

    #[test]
    fn friend_refusals_localize_per_kind() {
        let blocked = render_friend_refusal_page("en", FriendRefusal::Blocked);
        assert!(
            blocked.contains("This profile is unavailable."),
            "{blocked}"
        );
        assert!(blocked.contains("/en/friends"), "{blocked}");

        let not_found = render_friend_refusal_page("pt-BR", FriendRefusal::SystemNotFound);
        assert!(not_found.contains("Sistema não encontrado"), "{not_found}");

        let not_friend = render_friend_refusal_page("es", FriendRefusal::FriendshipNotFound);
        assert!(
            not_friend.contains("Amistad no encontrada."),
            "{not_friend}"
        );

        let self_profile = render_friend_refusal_page("pt-BR", FriendRefusal::SelfProfile);
        assert!(
            self_profile.contains("Você não pode ver seu próprio sistema aqui."),
            "{self_profile}"
        );

        let required = render_friend_refusal_page("en", FriendRefusal::Required);
        assert!(
            required.contains("Friend system ID is required."),
            "{required}"
        );
    }

    #[test]
    fn privacy_policy_pt_matches_ts_and_localizes() {
        let pt = render_privacy_policy_page("pt-BR");
        assert!(pt.contains("lang=\"pt-BR\""), "{pt}");
        assert!(pt.contains("Política de Privacidade"), "{pt}");
        assert!(pt.contains("28 de maio de 2026"), "{pt}");
        assert!(pt.contains("1. Informações que coletamos"), "{pt}");
        assert!(pt.contains("8. Contato"), "{pt}");
        assert!(pt.contains("mailto:solara.julia.a@gmail.com"), "{pt}");
        assert!(pt.contains("não vendemos"), "{pt}");
        assert!(pt.contains("não compartilhamos"), "{pt}");

        let en = render_privacy_policy_page("en");
        assert!(en.contains("Privacy Policy"), "{en}");
        assert!(en.contains("Last updated: May 28, 2026"), "{en}");
        assert!(en.contains("1. Information we collect"), "{en}");
        assert!(en.contains("do not sell"), "{en}");

        let es = render_privacy_policy_page("es");
        assert!(es.contains("Política de Privacidad"), "{es}");
        assert!(es.contains("28 de mayo de 2026"), "{es}");
        assert!(es.contains("8. Contacto"), "{es}");
    }

    #[test]
    fn maintenance_falls_back_and_escapes_message() {
        let fallback = render_maintenance_page("pt-BR", &MaintenancePageView { message: None });
        assert!(fallback.contains("Em manutenção"), "{fallback}");
        assert!(
            fallback.contains("Estamos fazendo alguns ajustes no Solara. Voltamos em breve 💛"),
            "{fallback}"
        );

        let empty = render_maintenance_page(
            "en",
            &MaintenancePageView {
                message: Some(String::new()),
            },
        );
        assert!(empty.contains("Under maintenance"), "{empty}");
        assert!(empty.contains("making some adjustments"), "{empty}");

        let custom = render_maintenance_page(
            "es",
            &MaintenancePageView {
                message: Some("<b>volvemos</b>".into()),
            },
        );
        assert!(custom.contains("En mantenimiento"), "{custom}");
        assert!(custom.contains("&lt;b&gt;volvemos&lt;/b&gt;"), "{custom}");
        assert!(!custom.contains("<b>volvemos</b>"), "{custom}");
    }
}
