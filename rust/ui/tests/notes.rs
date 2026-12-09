use solara_ui::{NoteDetail, NoteSummary, render_note_page, render_notes_page};

fn example() -> NoteSummary {
    NoteSummary {
        id: "note/1".into(),
        title: "<b>Júlia</b>".into(),
        category: Some("Hoje".into()),
        is_private: true,
    }
}

#[test]
fn list_links_encode_ids_and_treat_private_titles_as_text() {
    let html = render_notes_page("pt-BR", vec![example()], "");
    assert!(html.contains("lang=\"pt-BR\""));
    assert!(html.contains("/pt-BR/notes/note%2F1"));
    assert!(html.contains("&lt;b&gt;Júlia&lt;/b&gt;"));
    assert!(html.contains("Privada"));
    assert!(!html.contains("<b>Júlia"));
}

#[test]
fn no_results_offer_a_localized_reset_and_keep_the_query_out_of_urls() {
    let html = render_notes_page("es", vec![], "consulta");
    assert!(html.contains("Limpiar búsqueda"));
    assert!(html.contains("method=\"post\""));
    assert!(!html.contains("?q="));
    assert!(html.contains("href=\"/es/notes\""));
}

#[test]
fn detail_escapes_multiline_text_and_defaults_to_english() {
    let html = render_note_page(
        "bogus",
        NoteDetail {
            summary: NoteSummary {
                title: String::new(),
                ..example()
            },
            content: "Line <one>\nSecond line".into(),
        },
    );
    assert!(html.contains("lang=\"en\""));
    assert!(html.contains("Untitled"));
    assert!(html.contains("Line &lt;one&gt;\nSecond line"));
    assert!(html.contains("href=\"/en/notes\""));
}
