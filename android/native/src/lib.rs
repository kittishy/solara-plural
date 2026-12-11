//! Native Rust library embedded in the Solara Plural QA2 homologation APKs.
//!
//! Two shells consume it:
//! - `webview` flavor: navigation policy + health string for the WebView
//!   shell (the original QA APK, preserved as-is).
//! - `rustui` flavor: the full Rust-rendered UI (`app.rs`) — login, member
//!   list, front and notes against the QA2 API, with the session cookie
//!   persisted through the AndroidKeystore bridge (`session.rs`).
//!
//! No database, credentials or user data beyond the encrypted session
//! cookie ever reach this crate. The same policy/parsing functions are
//! unit-tested on the host (`cargo test`).

pub mod api;
pub mod app;
pub mod jni;
pub mod session;
pub mod ui;

use std::ffi::{c_char, CString};
use std::sync::OnceLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How the WebView shell must treat a navigation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Load inside the app WebView (preserves the session/navigation stack).
    Internal = 0,
    /// Hand off to the system browser / another app via ACTION_VIEW.
    External = 1,
    /// Refuse the navigation entirely (cleartext, file/data/javascript, ...).
    Block = 2,
}

fn split_scheme(url: &str) -> Option<(&str, &str)> {
    let idx = url.find(':')?;
    if idx == 0 {
        return None;
    }
    Some((&url[..idx], &url[idx + 1..]))
}

fn host_of(rest: &str) -> Option<&str> {
    let rest = rest.strip_prefix("//")?;
    let end = rest
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(rest.len());
    let authority = &rest[..end];
    // Strip any userinfo, then the port (or take the bracketed IPv6 literal).
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        stripped.split(']').next().unwrap_or(stripped)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

/// Navigation policy ported from the reference shell behavior: the QA2 host
/// itself is internal, other https hosts leave the WebView, cleartext http
/// never loads, and only a small allowlist of deep-link schemes is handed to
/// the system.
pub fn decide_navigation(url: &str, allowed_host: &str) -> Route {
    let url = url.trim();
    if url.is_empty() {
        return Route::Block;
    }
    let Some((scheme, rest)) = split_scheme(url) else {
        return Route::Block;
    };

    if scheme.eq_ignore_ascii_case("https") {
        let Some(host) = host_of(rest) else {
            return Route::Block;
        };
        if !allowed_host.is_empty() && host.eq_ignore_ascii_case(allowed_host) {
            Route::Internal
        } else {
            Route::External
        }
    } else if scheme.eq_ignore_ascii_case("http") {
        Route::Block
    } else if scheme.eq_ignore_ascii_case("tel")
        || scheme.eq_ignore_ascii_case("mailto")
        || scheme.eq_ignore_ascii_case("sms")
        || scheme.eq_ignore_ascii_case("intent")
        || scheme.eq_ignore_ascii_case("market")
    {
        Route::External
    } else {
        Route::Block
    }
}

pub fn health_string() -> String {
    format!(
        "solara-rust-native/{VERSION} arch={}",
        std::env::consts::ARCH
    )
}

/// Plain C export (proof-of-embedding for non-JNI consumers and `nm -D`).
#[no_mangle]
pub extern "C" fn solara_native_health() -> *const c_char {
    static HEALTH: OnceLock<CString> = OnceLock::new();
    HEALTH
        .get_or_init(|| CString::new(health_string()).expect("static health string has no NUL"))
        .as_ptr()
}

/// Plain C export mirroring [`decide_navigation`] for non-JNI consumers.
#[no_mangle]
pub extern "C" fn solara_native_decide_navigation(
    url: *const c_char,
    allowed_host: *const c_char,
) -> i32 {
    if url.is_null() || allowed_host.is_null() {
        return Route::Block as i32;
    }
    let url = unsafe { std::ffi::CStr::from_ptr(url) }.to_string_lossy();
    let host = unsafe { std::ffi::CStr::from_ptr(allowed_host) }.to_string_lossy();
    decide_navigation(&url, &host) as i32
}

/// `com.solara.plural.qa2.NativeBridge.nativeHealth`
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeHealth(
    env: jni::JniEnv,
    _class: jni::JObj,
) -> jni::JString {
    jni::string_to_jstring(env, &health_string())
}

/// `com.solara.plural.qa2.NativeBridge.nativeDecideNavigation(String, String)`
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeDecideNavigation(
    env: jni::JniEnv,
    _class: jni::JObj,
    url: jni::JString,
    allowed_host: jni::JString,
) -> i32 {
    let (Some(url), Some(host)) = (
        jni::jstring_to_string(env, url),
        jni::jstring_to_string(env, allowed_host),
    ) else {
        return Route::Block as i32;
    };
    decide_navigation(&url, &host) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "solara-rust-db-qa2.vercel.app";

    #[test]
    fn health_string_carries_name_and_version() {
        let health = health_string();
        assert!(health.starts_with("solara-rust-native/"), "{health}");
        assert!(health.contains(VERSION), "{health}");
    }

    #[test]
    fn qa2_https_is_internal() {
        assert_eq!(
            decide_navigation("https://solara-rust-db-qa2.vercel.app/en", HOST),
            Route::Internal
        );
        assert_eq!(
            decide_navigation("https://solara-rust-db-qa2.vercel.app:443/login", HOST),
            Route::Internal
        );
        assert_eq!(
            decide_navigation("HTTPS://SOLARA-RUST-DB-QA2.VERCEL.APP/front", HOST),
            Route::Internal
        );
    }

    #[test]
    fn other_https_hosts_are_external() {
        assert_eq!(
            decide_navigation("https://solara-plural.vercel.app/", HOST),
            Route::External
        );
        assert_eq!(
            decide_navigation("https://example.com/page?x=1", HOST),
            Route::External
        );
        // A QA2-lookalike suffix host must not be treated as internal.
        assert_eq!(
            decide_navigation("https://solara-rust-db-qa2.vercel.app.evil.test/", HOST),
            Route::External
        );
    }

    #[test]
    fn cleartext_and_script_schemes_are_blocked() {
        assert_eq!(
            decide_navigation("http://solara-rust-db-qa2.vercel.app/", HOST),
            Route::Block
        );
        assert_eq!(decide_navigation("file:///etc/hosts", HOST), Route::Block);
        assert_eq!(
            decide_navigation("javascript:alert(1)", HOST),
            Route::Block
        );
        assert_eq!(decide_navigation("data:text/html,hi", HOST), Route::Block);
        assert_eq!(decide_navigation("", HOST), Route::Block);
        assert_eq!(decide_navigation("not a url", HOST), Route::Block);
    }

    #[test]
    fn deep_link_schemes_are_external() {
        assert_eq!(decide_navigation("tel:+5511999999999", HOST), Route::External);
        assert_eq!(
            decide_navigation("mailto:qa@example.test", HOST),
            Route::External
        );
    }
}
