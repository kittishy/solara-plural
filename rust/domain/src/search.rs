use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static LATIN_MARKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\p{Latin})\p{M}+").expect("constant Unicode expression"));

pub fn normalize(value: &str) -> String {
    let decomposed: String = value.nfd().collect();
    LATIN_MARKS
        .replace_all(&decomposed, "$1")
        .nfc()
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
