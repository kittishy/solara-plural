use serde_json::{json, Value};
use solara_domain::members::{
    first_cap_violation, normalize_custom_value, pagination, read_tags, stored_option_values,
    stored_tags, tags_cap_violation,
};

#[test]
fn existing_member_query_contract() {
    assert_eq!(pagination(None, None), (500, 0));
    assert_eq!(pagination(Some("0"), Some("-4")), (500, 0));
    assert_eq!(pagination(Some(" +12members"), Some("10.9")), (12, 10));
    assert_eq!(pagination(Some("-2"), Some("x")), (1, 0));
    assert_eq!(pagination(Some("999999999999999999999"), None), (500, 0));
}

#[test]
fn reads_old_tag_data_without_changing_values() {
    assert_eq!(
        stored_tags(Some(r#"[" Head ",null,5,""]"#)),
        vec![" Head ", ""]
    );
    assert!(stored_tags(Some("invalid")).is_empty());
    assert!(stored_tags(None).is_empty());
}

#[test]
fn read_tags_matches_the_ts_contract() {
    assert_eq!(read_tags(None), Some(vec![]));
    assert_eq!(read_tags(Some(&Value::Null)), Some(vec![]));
    assert_eq!(
        read_tags(Some(&json!(["  a ", "", "b"]))),
        Some(vec!["a".to_string(), "b".to_string()])
    );
    assert_eq!(read_tags(Some(&json!([1]))), None);
    assert_eq!(read_tags(Some(&json!("tag"))), None);
}

#[test]
fn caps_report_the_first_violation_in_route_order() {
    let long = "x".repeat(101);
    assert_eq!(
        first_cap_violation(&[
            ("Name", Some(&json!("ok")), 100),
            ("Pronouns", Some(&json!(long.clone())), 100),
        ])
        .as_deref(),
        Some("Pronouns is too long (max 100 characters)")
    );
    // Non-strings are ignored by the cap check, like TS.
    assert_eq!(
        first_cap_violation(&[("Name", Some(&json!(42)), 100)]),
        None
    );
    assert_eq!(
        tags_cap_violation(&vec!["t".to_string(); 51]).as_deref(),
        Some("Too many tags (max 50)")
    );
    assert_eq!(
        tags_cap_violation(&["x".repeat(51)]).as_deref(),
        Some("Tag is too long (max 50 characters)")
    );
}

#[test]
fn custom_values_normalize_like_ts() {
    assert_eq!(
        normalize_custom_value("text", Some(&json!("  hi  "))).as_deref(),
        Some("hi")
    );
    assert_eq!(normalize_custom_value("text", Some(&json!("  "))), None);
    assert_eq!(
        normalize_custom_value("number", Some(&json!("1,5"))).as_deref(),
        Some("1.5")
    );
    assert_eq!(
        normalize_custom_value("number", Some(&json!("0x10"))).as_deref(),
        Some("16")
    );
    assert_eq!(normalize_custom_value("number", Some(&json!("abc"))), None);
    assert_eq!(
        normalize_custom_value("date", Some(&json!("2026-13-45"))).as_deref(),
        Some("2026-13-45")
    );
    assert_eq!(
        normalize_custom_value("date", Some(&json!("2026/01/01"))),
        None
    );
    assert_eq!(
        normalize_custom_value("checkbox", Some(&json!(true))).as_deref(),
        Some("true")
    );
    assert_eq!(
        normalize_custom_value("checkbox", Some(&json!("anything"))).as_deref(),
        Some("false")
    );
    let long = normalize_custom_value("text", Some(&json!("x".repeat(600)))).unwrap();
    assert_eq!(long.encode_utf16().count(), 500);
}

#[test]
fn stored_option_values_slugify_and_dedupe_like_ts() {
    let options = r#"[{"label":"  First Choice "},{"label":"first-choice"},{"label":"Second!"},{"label":42},"Third"]"#;
    assert_eq!(
        stored_option_values(Some(options)),
        vec![
            "first-choice".to_string(),
            "second".to_string(),
            "third".to_string()
        ]
    );
    assert!(stored_option_values(Some("not json")).is_empty());
    assert!(stored_option_values(None).is_empty());
}
