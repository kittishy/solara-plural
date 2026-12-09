use solara_auth::registration::{Signup, SignupError};

#[test]
fn signup_matches_web_contract() {
    let signup = Signup::validate(
        " Sol ",
        " A@B.test ",
        "🌞🌞🌞🌞",
        Some("  intro "),
        Some("singlet"),
    )
    .unwrap();
    assert_eq!(signup.name, "Sol");
    assert_eq!(signup.email, "a@b.test");
    assert_eq!(signup.description.as_deref(), Some("intro"));
    assert_eq!(signup.account_type, "singlet");
    assert_eq!(
        Signup::validate("a", "a@b.c", "12345678", Some("  "), Some("admin"))
            .unwrap()
            .account_type,
        "system"
    );
    assert!(matches!(
        Signup::validate("", "x", "", None, None),
        Err(SignupError::Required)
    ));
    assert!(matches!(
        Signup::validate("a", "a@b@c.d", "12345678", None, None),
        Err(SignupError::Email)
    ));
    assert!(matches!(
        Signup::validate("a", "a@a.b", "1234567", None, None),
        Err(SignupError::Password)
    ));
}
