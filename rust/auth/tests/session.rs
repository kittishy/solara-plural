use solara_auth::{expired_cookie, session_digest};
#[test]
fn rejects_unissued_token_shapes() {
    assert!(session_digest("short").is_none());
    assert!(session_digest(&"z".repeat(64)).is_none());
    assert!(session_digest(&"00".repeat(32)).is_some());
}
#[test]
fn expires_only_the_host_cookie() {
    assert!(expired_cookie().starts_with("__Host-solara_session=;"));
    for flag in ["Max-Age=0", "HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(expired_cookie().contains(flag));
    }
}
