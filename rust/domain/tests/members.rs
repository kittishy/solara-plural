use solara_domain::members::{pagination, stored_tags};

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
