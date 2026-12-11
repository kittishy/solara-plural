//! Native Rust bridge embedded in the Solara Plural QA2 homologation APK.
//!
//! Owns the small pieces of Android-shell logic ported from the Capacitor
//! reference app (`solara-plural-apk`):
//! - the navigation policy (same-host stays in the WebView, external hosts go
//!   to the system browser, cleartext and non-web schemes are blocked), and
//! - a health/version string the shell displays and exposes to page JS.
//!
//! No database, credentials or user data ever reach this crate. The same
//! decision functions are unit-tested on the host (`cargo test`).

use std::ffi::{c_char, c_void, CString};
use std::sync::OnceLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How the Android shell must treat a navigation request.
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

// ---------------------------------------------------------------------------
// Minimal hand-written JNI surface (std-only, no jni crate dependency).
// Function-table indexes verified against the NDK sysroot jni.h:
// NewStringUTF = 167, GetStringUTFLength = 168, GetStringUTFChars = 169,
// ReleaseStringUTFChars = 170 (four reserved slots precede GetVersion).
// ---------------------------------------------------------------------------

type JniEnv = *const *const JniNativeInterface;
type JString = *mut c_void;

type NewStringUtfFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> JString;
type GetStringUtfCharsFn = unsafe extern "C" fn(*mut c_void, JString, *mut u8) -> *const c_char;
type ReleaseStringUtfCharsFn = unsafe extern "C" fn(*mut c_void, JString, *const c_char);

#[repr(C)]
#[allow(dead_code)]
struct JniNativeInterface {
    _pre_new_string_utf: [*const c_void; 167],
    new_string_utf: Option<NewStringUtfFn>,
    _get_string_utf_length: *const c_void,
    get_string_utf_chars: Option<GetStringUtfCharsFn>,
    release_string_utf_chars: Option<ReleaseStringUtfCharsFn>,
}

fn new_string_utf(env: JniEnv, value: &CString) -> JString {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    match unsafe { (*(*env)).new_string_utf } {
        Some(f) => unsafe { f(env as *mut c_void, value.as_ptr()) },
        None => std::ptr::null_mut(),
    }
}

fn jstring_to_string(env: JniEnv, value: JString) -> Option<String> {
    if env.is_null() || value.is_null() {
        return None;
    }
    let (get, release) = unsafe {
        (
            (*(*env)).get_string_utf_chars?,
            (*(*env)).release_string_utf_chars?,
        )
    };
    let ptr = unsafe { get(env as *mut c_void, value, std::ptr::null_mut()) };
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { release(env as *mut c_void, value, ptr) };
    Some(text)
}

/// `com.solara.plural.qa2.NativeBridge.nativeHealth`
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeHealth(
    env: JniEnv,
    _class: *mut c_void,
) -> JString {
    match CString::new(health_string()) {
        Ok(text) => new_string_utf(env, &text),
        Err(_) => std::ptr::null_mut(),
    }
}

/// `com.solara.plural.qa2.NativeBridge.nativeDecideNavigation(String, String)`
#[no_mangle]
pub extern "system" fn Java_com_solara_plural_qa2_NativeBridge_nativeDecideNavigation(
    env: JniEnv,
    _class: *mut c_void,
    url: JString,
    allowed_host: JString,
) -> i32 {
    let (Some(url), Some(host)) = (jstring_to_string(env, url), jstring_to_string(env, allowed_host))
    else {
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
