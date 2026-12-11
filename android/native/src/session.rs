//! Secure session persistence via the Java `SecureStore` bridge
//! (AndroidKeystore AES-GCM; ciphertext only in private preferences).
//! The Rust side decides *what* to store; Java owns the platform crypto.

use crate::jni::*;

const STORE_CLASS: &str = "com/solara/plural/qa2/SecureStore";

pub fn save(env: JniEnv, activity: JObj, cookie_pair: &str) -> bool {
    let Some(class) = find_class(env, STORE_CLASS) else {
        return false;
    };
    let Some(id) = get_static_method_id(env, class, "save", "(Landroid/content/Context;Ljava/lang/String;)Z") else {
        return false;
    };
    let value = string_to_jstring(env, cookie_pair);
    if value.is_null() {
        return false;
    }
    // Include the synchronous commit result: a failed write must not be
    // reported as a persisted session.
    call_static_bool_ctx_string(env, class, id, activity, value)
}

pub fn load(env: JniEnv, activity: JObj) -> Option<String> {
    let class = find_class(env, STORE_CLASS)?;
    let id = get_static_method_id(env, class, "load", "(Landroid/content/Context;)Ljava/lang/String;")?;
    let value = call_static_string_ctx(env, class, id, activity)?;
    let value = value.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub fn clear(env: JniEnv, activity: JObj) {
    if let Some(class) = find_class(env, STORE_CLASS) {
        if let Some(id) = get_static_method_id(env, class, "clear", "(Landroid/content/Context;)V") {
            call_static_void_ctx(env, class, id, activity);
        }
    }
}
