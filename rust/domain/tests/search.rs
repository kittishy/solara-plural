use solara_domain::search::normalize;

#[test]
fn preserves_non_latin_marks_and_normalizes_latin_accents_and_pasted_spaces() {
    assert_eq!(normalize("  JÚLIA\t de  Sá "), "julia de sa");
    assert_eq!(normalize("Ju\u{301}lia"), "julia");
    assert_eq!(normalize("が 星"), "が 星");
}
