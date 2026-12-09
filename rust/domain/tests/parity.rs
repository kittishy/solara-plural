use serde_json::{json, to_value, Value};
use solara_domain::{
    front,
    notes::{self, Mode},
};

fn note(body: Value, mode: Mode) -> Result<Value, String> {
    notes::normalize(&body, mode).map(|fields| to_value(fields).unwrap())
}
fn front(body: Value) -> Result<Value, String> {
    front::normalize(&body).map(|fields| to_value(fields).unwrap())
}

#[test]
fn private_new_note_and_optional_edits() {
    assert_eq!(
        note(json!({"content":"  hello  "}), Mode::Create).unwrap(),
        json!({"title":null,"content":"hello","category":null,"memberId":null,"isPrivate":true})
    );
    assert_eq!(note(json!({"content":"hello","title":42,"category":"  test  ","memberId":"  ","isPrivate":false,"isPinned":true}), Mode::Update).unwrap(),
        json!({"title":null,"content":"hello","category":"  test  ","memberId":null,"isPrivate":false,"isPinned":true}));
    let result = note(
        json!({"content":"ok","memberId":"  person ","isPrivate":0,"isPinned":"false"}),
        Mode::Update,
    )
    .unwrap();
    assert_eq!(
        result,
        json!({"title":null,"content":"ok","category":null,"memberId":"person"})
    );
    assert_eq!(
        note(json!({"content":"ok"}), Mode::Update).unwrap(),
        json!({"title":null,"content":"ok","category":null})
    );
}

#[test]
fn validates_in_route_order_and_counts_utf16_units() {
    assert_eq!(
        note(
            json!({"content":"\u{feff}  ","memberId":false}),
            Mode::Create
        )
        .unwrap_err(),
        "Content is required"
    );
    assert_eq!(
        note(
            json!({"content":"hi","title":"🌞".repeat(101),"memberId":42}),
            Mode::Update
        )
        .unwrap_err(),
        "Title is too long (max 200 characters)"
    );
    assert!(note(
        json!({"content":"🌞".repeat(10000),"title":"🌞".repeat(100)}),
        Mode::Create
    )
    .is_ok());
    assert_eq!(
        note(json!({"content":"🌞".repeat(10001)}), Mode::Create).unwrap_err(),
        "Content is too long (max 20000 characters)"
    );
    assert_eq!(
        note(json!({"content":"ok","memberId":5}), Mode::Update).unwrap_err(),
        "memberId must be a string or null"
    );
}

#[test]
fn front_preserves_member_order_and_cas_nullability() {
    assert_eq!(front(json!({"memberIds":[" b ","a","b"],"memberTiers":{"a":"guest"},"note":"  ","expectedFrontId":null})).unwrap(),
        json!({"memberIds":["b","a"],"memberTiers":{"a":"guest"},"note":null,"expectedFrontId":null}));
    assert_eq!(
        front(json!({"memberIds":["a"],"memberTiers":null,"note":null})).unwrap(),
        json!({"memberIds":["a"]})
    );
    assert_eq!(
        front(json!({"memberIds":["a"],"memberTiers":{},"expectedFrontSignature":"v1"})).unwrap(),
        json!({"memberIds":["a"],"memberTiers":{},"expectedFrontSignature":"v1"})
    );
}

#[test]
fn front_rejects_invalid_fields_in_route_order() {
    for (body, error) in [
        (json!({"memberIds":[],"note":"🌞".repeat(1001)}), "Note is too long (max 2000 characters)"),
        (json!({"expectedFrontId":3}),"expectedFrontId must be a string or null"),
        (json!({"expectedFrontSignature":true}),"expectedFrontSignature must be a string or null"),
        (json!({"memberIds":[]}), "memberIds must be a non-empty array"),
        (json!({"memberIds":["a"," "]}), "memberIds must only include member IDs"),
        (json!({"memberIds":["a"],"memberTiers":[]}), "memberTiers must be an object mapping member IDs to tier values"),
        (json!({"memberIds":["a"],"memberTiers":{"b":"cofront"}}), "memberTiers references member \"b\" not in memberIds"),
        (json!({"memberIds":["a"],"memberTiers":{"a":"host"}}), "Invalid tier \"host\" for member \"a\". Must be one of: primary, cofront, coconscious, background, guest"),
    ] { assert_eq!(front(body).unwrap_err(),error); }
}
