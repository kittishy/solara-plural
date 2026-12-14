//! SSR home page at `/{locale}`, mirroring the TS dashboard
//! (`app/(dashboard)/page.tsx` + `HomeContent.tsx`, `FrontNotePreview` and
//! `PinnedHomeNote`).
//!
//! The gate is NOT here: the Rust HTTP layer (`pages_home_http`) resolves
//! the session owner before calling this renderer, exactly like
//! `preview.rs` does for notes. These functions only turn already-
//! authorized view data into HTML with the shared `document()` shell and
//! `notes.css` variables; every user-controlled string is a Leptos
//! text/attribute interpolation, which escapes it.
//!
//! Deviations forced by the absence of JavaScript (see the HTTP module):
//! - The TS interactive remove/end buttons become plain POST forms to the
//!   SSR front actions, which run the same store operations as the JSON
//!   `DELETE`/`POST /api/front` handlers.
//! - The concealed front-note preview (`FrontNotePreview`'s reveal toggle)
//!   becomes a closed `<details>` element: keyboard accessible without JS,
//!   visually hidden until opened. When previews are shown, the note
//!   renders as the visible preview paragraph, as in TS.

use crate::{Labels, document, labels};
use leptos::prelude::*;
use percent_encoding::utf8_percent_encode;

fn enc(id: &str) -> String {
    utf8_percent_encode(id, crate::PATH_COMPONENT).to_string()
}

fn member_path(lang: &str, id: &str) -> String {
    format!("/{lang}/members/{}", enc(id))
}

fn note_path(lang: &str, id: &str) -> String {
    format!("/{lang}/notes/{}", enc(id))
}

/// One member row as the TS home cards show it (avatar, name, pronouns,
/// optional front tier; tags feed the recent-members detail line).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HomeMemberView {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub color: Option<String>,
    pub avatar_url: Option<String>,
    /// Raw stored tier (`primary`/`cofront`/...), localized by this module;
    /// `None` renders no tier label, like TS.
    pub tier: Option<String>,
    /// Stored tags, verbatim (TS `parseStoredTags`); only the first two
    /// appear in the recent-members detail line.
    pub tags: Vec<String>,
}

/// The current-front block. `members` empty is the "no one fronting"
/// state; `signature` is the `FrontStore` snapshot signature the end and
/// remove-member forms submit back as the expected-signature CAS token.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HomeFrontView {
    pub members: Vec<HomeMemberView>,
    pub note: Option<String>,
    /// Preformatted `HH:MM · duration` label (computed by the HTTP layer,
    /// mirroring TS `formatStartTime` + `formatFrontDuration`).
    pub started_label: Option<String>,
    pub signature: Option<String>,
}

/// The pinned-note shortcut (`PinnedHomeNote`): title only, never content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedHomeNoteView {
    pub id: String,
    pub title: String,
}

/// One recent-notes row: title plus category/privacy metadata, no excerpt
/// (mirroring the notes list, which omits content when previews are hidden
/// and shows only a clamped excerpt otherwise; home stays title-only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentNoteView {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HomeView {
    pub system_name: Option<String>,
    pub front: HomeFrontView,
    pub pinned: Option<PinnedHomeNoteView>,
    pub recent_notes: Vec<RecentNoteView>,
    pub recent_members: Vec<HomeMemberView>,
    /// TS `hasFrontHistory`: at least one past front entry named a member.
    pub has_front_history: bool,
    /// The `solara.hide-previews` cookie, set by the settings privacy page.
    pub hide_previews: bool,
    /// Localized error for a failed front action re-render.
    pub error: Option<String>,
}

struct HomeLabels {
    home: &'static str,
    greeting: &'static str,
    default_name: &'static str,
    now_fronting: &'static str,
    no_one_fronting: &'static str,
    edit_front: &'static str,
    end_front: &'static str,
    front_note: &'static str,
    reveal_note: &'static str,
    remove_named: &'static str,
    pinned: &'static str,
    recent_notes: &'static str,
    notes_empty: &'static str,
    recent_members: &'static str,
    recently_fronted: &'static str,
    no_members: &'static str,
    see_all: &'static str,
    quick_actions: &'static str,
    nav_front: &'static str,
    add_member: &'static str,
}

fn home_labels(copy: Labels) -> HomeLabels {
    match copy.lang {
        "pt-BR" => HomeLabels {
            home: "Início",
            greeting: "Olá, {name}",
            default_name: "Sistema",
            now_fronting: "Na frente agora",
            no_one_fronting: "Ninguém na frente — toque para definir",
            edit_front: "Editar frente",
            end_front: "Encerrar frente",
            front_note: "Anotação",
            reveal_note: "Mostrar nota da frente",
            remove_named: "Remover {name} da frente",
            pinned: "Nota fixada",
            recent_notes: "Notas recentes",
            notes_empty: "As notas que você escrever vão aparecer aqui.",
            recent_members: "Membros recentes",
            recently_fronted: "Estiveram na frente",
            no_members: "Nenhum membro ainda — toque para adicionar",
            see_all: "Ver tudo",
            quick_actions: "Ações rápidas",
            nav_front: "Frente",
            add_member: "Adicionar membro",
        },
        "es" => HomeLabels {
            home: "Inicio",
            greeting: "Hola, {name}",
            default_name: "Sistema",
            now_fronting: "Al frente ahora",
            no_one_fronting: "Nadie al frente — toca para definir",
            edit_front: "Editar front",
            end_front: "Terminar front",
            front_note: "Nota",
            reveal_note: "Mostrar nota del front",
            remove_named: "Quitar a {name} del frente",
            pinned: "Nota fijada",
            recent_notes: "Notas recientes",
            notes_empty: "Las notas que escribas vivirán aquí.",
            recent_members: "Miembros recientes",
            recently_fronted: "Al frente recientemente",
            no_members: "Sin miembros aún — toca para agregar",
            see_all: "Ver todo",
            quick_actions: "Acciones rápidas",
            nav_front: "Front",
            add_member: "Añadir miembro",
        },
        _ => HomeLabels {
            home: "Home",
            greeting: "Hello, {name}",
            default_name: "System",
            now_fronting: "Now fronting",
            no_one_fronting: "No one fronting — tap to set",
            edit_front: "Edit front",
            end_front: "End front",
            front_note: "Note",
            reveal_note: "Show front note",
            remove_named: "Remove {name} from front",
            pinned: "Pinned note",
            recent_notes: "Recent notes",
            notes_empty: "Notes you write will live here.",
            recent_members: "Recent members",
            recently_fronted: "Recently fronted",
            no_members: "No members yet — tap to add",
            see_all: "See all",
            quick_actions: "Quick actions",
            nav_front: "Front",
            add_member: "Add member",
        },
    }
}

/// TS `TIER_CONFIG[tier].labelKey` labels (`front.tier*` in `lib/i18n.ts`).
fn tier_label(lang: &str, tier: &str) -> Option<&'static str> {
    Some(match (lang, tier) {
        ("pt-BR", "primary") => "Primário",
        ("pt-BR", "coconscious") => "Co-consciente",
        ("pt-BR", "background") => "Em segundo plano",
        ("pt-BR", "guest") => "Convidado",
        ("es", "primary") => "Primario",
        ("es", "coconscious") => "Consciente",
        ("es", "background") => "En segundo plano",
        ("es", "guest") => "Invitado",
        (_, "primary") => "Primary",
        (_, "cofront") => "Co-front",
        (_, "coconscious") => "Co-conscious",
        (_, "background") => "Background",
        (_, "guest") => "Guest",
        _ => return None,
    })
}

/// Member colors reach a `style` attribute verbatim in TS
/// (`background: ${color}22`); here only hex colors are accepted, so a
/// stored value can never break out into extra CSS declarations.
fn safe_color(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    let hex = value.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) || !matches!(hex.len(), 3 | 6 | 8) {
        return None;
    }
    // Mirror TS `${color}22` alpha suffix for the canonical #RRGGBB form.
    Some(if hex.len() == 6 {
        format!("{value}22")
    } else {
        value.to_owned()
    })
}

fn safe_avatar_url(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.starts_with("https://")
        || value.starts_with("http://")
        || value.starts_with("data:image/")
    {
        Some(value.to_owned())
    } else {
        None
    }
}

fn avatar(member: &HomeMemberView, size: u32) -> AnyView {
    let mut style = format!("width:{size}px;height:{size}px");
    if let Some(color) = safe_color(member.color.as_deref()) {
        style.push_str(&format!(";background:{color}"));
    }
    match safe_avatar_url(member.avatar_url.as_deref()) {
        Some(url) => view! {
            <span aria-hidden="true" style=style>
                <img src=url alt="" width=size.to_string() height=size.to_string()/>
            </span>
        }
        .into_any(),
        None => {
            let initial = member
                .name
                .chars()
                .next()
                .map(|first| first.to_uppercase().collect::<String>())
                .unwrap_or_default();
            view! {
                <span aria-hidden="true" style=style>{initial}</span>
            }
            .into_any()
        }
    }
}

fn fronting_detail(member: &HomeMemberView, lang: &str) -> Option<String> {
    let pronouns = member.pronouns.clone().filter(|value| !value.is_empty());
    let tier = member
        .tier
        .as_deref()
        .and_then(|tier| tier_label(lang, tier).map(str::to_owned));
    match (pronouns, tier) {
        (Some(pronouns), Some(tier)) => Some(format!("{pronouns} · {tier}")),
        (Some(pronouns), None) => Some(pronouns),
        (None, tier) => tier,
    }
}

/// TS recent-members detail: pronouns, else the first two stored tags.
fn recent_detail(member: &HomeMemberView) -> Option<String> {
    if let Some(pronouns) = member.pronouns.clone().filter(|value| !value.is_empty()) {
        return Some(pronouns);
    }
    let tags: Vec<&str> = member
        .tags
        .iter()
        .take(2)
        .map(String::as_str)
        .filter(|tag| !tag.is_empty())
        .collect();
    (!tags.is_empty()).then(|| tags.join(" · "))
}

pub fn render_home_page(locale: &str, view: &HomeView) -> String {
    let copy = labels(locale);
    let s = home_labels(copy);
    let lang = copy.lang;
    let front_href = format!("/{lang}/front");
    let members_href = format!("/{lang}/members");
    let notes_href = format!("/{lang}/notes");

    let greeting_name = view
        .system_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| s.default_name.to_owned());
    let greeting = s.greeting.replace("{name}", &greeting_name);

    let started = view
        .front
        .started_label
        .clone()
        .filter(|label| !view.front.members.is_empty() && !label.is_empty());
    let edit_link = (!view.front.members.is_empty())
        .then(|| view! { <a href=front_href.clone()>{s.edit_front}</a> }.into_any());

    let front_body = if view.front.members.is_empty() {
        view! {
            <p>
                <a class="note-link" href=front_href.clone()>{s.no_one_fronting}</a>
            </p>
        }
        .into_any()
    } else {
        let remove_action = format!("/{lang}/front/remove-member");
        let end_action = format!("/{lang}/front/end");
        let signature = view.front.signature.clone().unwrap_or_default();
        let rows = view
            .front
            .members
            .iter()
            .map(|member| {
                let href = member_path(lang, &member.id);
                let remove_label = s.remove_named.replace("{name}", &member.name);
                let detail =
                    fronting_detail(member, lang).map(|text| view! { <span class="metadata">{text}</span> });
                let sig = signature.clone();
                view! {
                    <li>
                        <a class="note-link" href=href>
                            {avatar(member, 44)}
                            <strong>{member.name.clone()}</strong>
                            {detail}
                        </a>
                        <form method="post" action=remove_action.clone()>
                            <input type="hidden" name="member_id" value=member.id.clone()/>
                            <input type="hidden" name="expected_front_signature" value=sig/>
                            <button type="submit" title=remove_label.clone() aria-label=remove_label>{"×"}</button>
                        </form>
                    </li>
                }
            })
            .collect_view();
        let note_preview = view
            .front
            .note
            .clone()
            .filter(|note| !note.is_empty())
            .map(|note| {
                if view.hide_previews {
                    view! {
                        <details class="private-preview">
                            <summary>{s.reveal_note}</summary>
                            <p class="content">{note}</p>
                        </details>
                    }
                    .into_any()
                } else {
                    view! {
                        <p>
                            <strong>{format!("{}: ", s.front_note)}</strong>{note}
                        </p>
                    }
                    .into_any()
                }
            });
        let end_signature = view.front.signature.clone().unwrap_or_default();
        view! {
            <ul>{rows}</ul>
            {note_preview}
            <form method="post" action=end_action>
                <input type="hidden" name="expected_front_signature" value=end_signature/>
                <button type="submit">{s.end_front}</button>
            </form>
        }
        .into_any()
    };

    let pinned = view.pinned.as_ref().map(|pinned| {
        let href = note_path(lang, &pinned.id);
        let title = crate::title_or_fallback(pinned.title.clone(), copy);
        view! {
            <p>
                <a class="note-link" href=href>
                    <span class="metadata"><span>{s.pinned}</span></span>
                    <strong>{title}</strong>
                </a>
            </p>
        }
        .into_any()
    });

    let quick_actions = view! {
        <nav aria-label=s.quick_actions>
            <h2>{s.quick_actions}</h2>
            <ul>
                <li><a class="note-link" href=front_href.clone()>{s.nav_front}</a></li>
                <li><a class="note-link" href=notes_href.clone()>{copy.notes}</a></li>
                <li><a class="note-link" href=format!("{members_href}/new")>{s.add_member}</a></li>
            </ul>
        </nav>
    };

    let recent_members_title = if view.has_front_history {
        s.recently_fronted
    } else {
        s.recent_members
    };
    let recent_members_body = if view.recent_members.is_empty() {
        view! {
            <p>
                <a class="note-link" href=format!("{members_href}/new")>{s.no_members}</a>
            </p>
        }
        .into_any()
    } else {
        let rows = view
            .recent_members
            .iter()
            .map(|member| {
                let href = member_path(lang, &member.id);
                let detail = recent_detail(member)
                    .map(|text| view! { <span class="metadata">{text}</span> });
                view! {
                    <li>
                        <a class="note-link" href=href>
                            {avatar(member, 36)}
                            <strong>{member.name.clone()}</strong>
                            {detail}
                        </a>
                    </li>
                }
            })
            .collect_view();
        view! { <ul>{rows}</ul> }.into_any()
    };

    let recent_notes_body = if view.recent_notes.is_empty() {
        view! { <p class="empty">{s.notes_empty}</p> }.into_any()
    } else {
        let rows = view
            .recent_notes
            .iter()
            .map(|note| {
                let href = note_path(lang, &note.id);
                let category = note
                    .category
                    .clone()
                    .filter(|value| !value.trim().is_empty())
                    .map(|name| view! { <span>{name}</span> });
                view! {
                    <li>
                        <a class="note-link" href=href>
                            <strong>{crate::title_or_fallback(note.title.clone(), copy)}</strong>
                            <span class="metadata">
                                {category}
                                <span>{if note.is_private { copy.private } else { copy.system }}</span>
                            </span>
                        </a>
                    </li>
                }
            })
            .collect_view();
        view! { <ul>{rows}</ul> }.into_any()
    };

    document(
        copy,
        s.home,
        view! {
            <header>
                <p>{greeting}</p>
                <h1>{s.home}</h1>
            </header>
            {view.error.clone().map(|text| view! { <p role="alert">{text}</p> })}
            <section aria-labelledby="home-front-title">
                <header>
                    <h2 id="home-front-title">{s.now_fronting}</h2>
                    {started.clone().map(|label| view! { <p class="metadata">{label}</p> })}
                    {edit_link}
                </header>
                {front_body}
            </section>
            {pinned}
            {quick_actions}
            <section aria-labelledby="home-recent-title">
                <header>
                    <h2 id="home-recent-title">{recent_members_title}</h2>
                    <a href=members_href.clone()>{s.see_all}</a>
                </header>
                {recent_members_body}
            </section>
            <section aria-labelledby="home-recent-notes-title">
                <header>
                    <h2 id="home-recent-notes-title">{s.recent_notes}</h2>
                    <a href=notes_href.clone()>{s.see_all}</a>
                </header>
                {recent_notes_body}
            </section>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> HomeMemberView {
        HomeMemberView {
            id: id.into(),
            name: name.into(),
            pronouns: Some("she/her".into()),
            color: Some("#aabbcc".into()),
            avatar_url: None,
            tier: Some("cofront".into()),
            tags: vec![],
        }
    }

    fn sample_view() -> HomeView {
        HomeView {
            system_name: Some("Star <System>".into()),
            front: HomeFrontView {
                members: vec![member("m/1", "<Ana>"), member("m2", "Bo")],
                note: Some("secret <note>".into()),
                started_label: Some("14:32 · 2h 5m".into()),
                signature: Some("v1-deadbeef".into()),
            },
            pinned: Some(PinnedHomeNoteView {
                id: "n 1".into(),
                title: "Pinned <title>".into(),
            }),
            recent_notes: vec![RecentNoteView {
                id: "n2".into(),
                title: "Recent <note>".into(),
                category: Some("diary".into()),
                is_private: true,
            }],
            recent_members: vec![HomeMemberView {
                tags: vec!["one".into(), "two".into(), "three".into()],
                ..member("m3", "Cy")
            }],
            has_front_history: true,
            hide_previews: false,
            error: None,
        }
    }

    #[test]
    fn home_localizes_greeting_fronting_and_actions() {
        let pt = render_home_page("pt-BR", &sample_view());
        assert!(pt.contains("Olá, Star &lt;System&gt;"), "{pt}");
        assert!(pt.contains("Início"));
        assert!(pt.contains("Na frente agora"));
        assert!(pt.contains("Editar frente"));
        assert!(pt.contains("/pt-BR/front"));
        assert!(pt.contains("Encerrar frente"));
        assert!(pt.contains("/pt-BR/front/end"));
        assert!(pt.contains("name=\"expected_front_signature\" value=\"v1-deadbeef\""));
        assert!(pt.contains("14:32 · 2h 5m"));
        // Per-member remove labels carry the member name (TS removeNamedMember).
        assert!(
            pt.contains("aria-label=\"Remover &lt;Ana&gt; da frente\""),
            "{pt}"
        );
        assert!(pt.contains("aria-label=\"Remover Bo da frente\""));
        assert!(pt.contains("title=\"Remover Bo da frente\""));
        assert!(pt.contains("/pt-BR/front/remove-member"));
        assert!(
            pt.contains("name=\"member_id\" value=\"m%2F1\"") || pt.contains("value=\"m/1\""),
            "{pt}"
        );
        // Tier + pronouns detail, localized.
        assert!(pt.contains("she/her · Co-front"));
        // Pinned shortcut: label + title only.
        assert!(pt.contains("Nota fixada"));
        assert!(pt.contains("/pt-BR/notes/n%201"));
        assert!(pt.contains("Pinned &lt;title&gt;"));
        // Recent sections.
        assert!(pt.contains("Estiveram na frente"));
        assert!(pt.contains("she/her"), "{pt}");
        assert!(pt.contains("Notas recentes"));
        assert!(pt.contains("/pt-BR/notes/n2"));
        assert!(pt.contains("Recent &lt;note&gt;"));
        assert!(pt.contains("Privada"));
        assert!(pt.contains("Ações rápidas"));
        assert!(pt.contains("Ver tudo"));

        let es = render_home_page("es", &sample_view());
        assert!(es.contains("Hola, Star &lt;System&gt;"));
        assert!(es.contains("Al frente ahora"));
        assert!(es.contains("Quitar a Bo del frente"));
        assert!(es.contains("Notas recientes"));

        let en = render_home_page("en", &sample_view());
        assert!(en.contains("Remove Bo from front"));
        assert!(!en.contains("Anotação"));
        assert!(en.contains("Note:"));
        assert!(en.contains("secret &lt;note&gt;"));
    }

    #[test]
    fn home_escapes_member_names_and_ids() {
        let html = render_home_page("en", &sample_view());
        assert!(html.contains("&lt;Ana&gt;"));
        assert!(!html.contains("<Ana>"));
        assert!(html.contains("/en/members/m%2F1"), "{html}");
        assert!(!html.contains("/en/members/m/1"));
    }

    #[test]
    fn home_empty_front_and_default_greeting() {
        let view = HomeView {
            front: HomeFrontView::default(),
            ..HomeView::default()
        };
        let pt = render_home_page("pt-BR", &view);
        assert!(pt.contains("Olá, Sistema"));
        assert!(pt.contains("Ninguém na frente — toque para definir"));
        assert!(pt.contains("/pt-BR/front"));
        assert!(!pt.contains("/pt-BR/front/end"));
        assert!(!pt.contains("Editar frente"));
        assert!(pt.contains("Membros recentes"));
        assert!(pt.contains("Nenhum membro ainda — toque para adicionar"));
        assert!(pt.contains("As notas que você escrever vão aparecer aqui."));
        assert!(!pt.contains("Nota fixada"));
    }

    #[test]
    fn home_pinned_untitled_fallback() {
        let mut view = sample_view();
        view.pinned = Some(PinnedHomeNoteView {
            id: "n9".into(),
            title: String::new(),
        });
        let html = render_home_page("en", &view);
        assert!(html.contains("Pinned note"));
        assert!(html.contains("Untitled"));
    }

    #[test]
    fn hide_previews_conceals_front_note_on_and_off() {
        let shown = render_home_page("pt-BR", &sample_view());
        assert!(shown.contains("Anotação:"));
        assert!(shown.contains("secret &lt;note&gt;"));
        assert!(!shown.contains("<details"));

        let mut hidden_view = sample_view();
        hidden_view.hide_previews = true;
        let hidden = render_home_page("pt-BR", &hidden_view);
        // Concealed like TS ConcealedNote: a reveal control, closed by
        // default, and no visible preview paragraph.
        assert!(
            hidden.contains("<details class=\"private-preview\""),
            "{hidden}"
        );
        assert!(hidden.contains("Mostrar nota da frente"));
        assert!(hidden.contains("secret &lt;note&gt;"));
        assert!(!hidden.contains("Anotação:"));
        assert!(!hidden.contains("open"), "{hidden}");
    }

    #[test]
    fn home_recent_member_detail_falls_back_to_two_tags() {
        let mut view = sample_view();
        view.recent_members = vec![HomeMemberView {
            pronouns: None,
            tags: vec!["one".into(), "two".into(), "three".into()],
            ..member("m4", "Dee")
        }];
        let html = render_home_page("en", &view);
        assert!(html.contains("one · two"));
        assert!(!html.contains("three"));
    }

    #[test]
    fn home_avatars_validate_color_and_url() {
        let mut view = sample_view();
        view.front.members[0].color = Some("red;position:fixed".into());
        view.front.members[0].avatar_url = Some("javascript:alert(1)".into());
        view.front.members[1].avatar_url = Some("https://example.test/a.png".into());
        let html = render_home_page("en", &view);
        assert!(!html.contains("position:fixed"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("https://example.test/a.png"));
        // Valid hex color from the sample member in recent list keeps alpha suffix.
        assert!(html.contains("#aabbcc22"));
    }
}
