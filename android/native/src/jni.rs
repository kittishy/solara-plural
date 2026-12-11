//! Minimal hand-written JNI surface (std-only, no jni crate).
//!
//! Function-table indexes verified against the NDK sysroot `jni.h`
//! (27.1.12297006): the four reserved slots precede `GetVersion`, so each
//! index below is `(position in the JNINativeInterface struct) + 4`.
//! Verified indexes include NewStringUTF=167, GetStringUTFChars=169 and
//! ReleaseStringUTFChars=170 (also used by the WebView navigation policy).

use std::ffi::{c_char, c_void, CString};

pub type Table = [*const c_void; 256];
/// `JNIEnv*` in C is a pointer to a pointer to the function table.
pub type JniEnv = *const *const Table;
pub type JObj = *mut c_void;
pub type JClass = *mut c_void;
pub type JString = *mut c_void;
pub type JMethodId = *mut c_void;

const IDX_EXCEPTION_OCCURRED: usize = 15;
const IDX_EXCEPTION_CLEAR: usize = 17;
const IDX_NEW_GLOBAL_REF: usize = 21;
const IDX_DELETE_GLOBAL_REF: usize = 22;
const IDX_NEW_OBJECT: usize = 28;
const IDX_GET_OBJECT_CLASS: usize = 31;
const IDX_GET_METHOD_ID: usize = 33;
const IDX_CALL_OBJECT_METHOD: usize = 34;
const IDX_CALL_VOID_METHOD: usize = 61;
const IDX_GET_STATIC_METHOD_ID: usize = 113;
const IDX_CALL_STATIC_OBJECT_METHOD: usize = 114;
// CallStaticBooleanMethod: NDK 27.1 jni.h field order (Object=110 + 4
// reserved = 114 above; Boolean follows the A/V object variants at 113+4).
const IDX_CALL_STATIC_BOOLEAN_METHOD: usize = 117;
const IDX_CALL_STATIC_VOID_METHOD: usize = 141;
const IDX_FIND_CLASS: usize = 6;
const IDX_NEW_STRING_UTF: usize = 167;
const IDX_GET_STRING_UTF_CHARS: usize = 169;
const IDX_RELEASE_STRING_UTF_CHARS: usize = 170;

fn table(env: JniEnv) -> *const Table {
    unsafe { *env }
}

fn slot<T: Copy>(env: JniEnv, idx: usize) -> T {
    unsafe { std::mem::transmute_copy(&(*table(env))[idx]) }
}

type GetStringUtfCharsFn = unsafe extern "C" fn(*mut c_void, JString, *mut u8) -> *const c_char;
type ReleaseStringUtfCharsFn = unsafe extern "C" fn(*mut c_void, JString, *const c_char);
type NewStringUtfFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> JString;
type FindClassFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> JClass;
type GetMethodIdFn =
    unsafe extern "C" fn(*mut c_void, JClass, *const c_char, *const c_char) -> JMethodId;
type ExceptionOccurredFn = unsafe extern "C" fn(*mut c_void) -> JObj;
type ExceptionClearFn = unsafe extern "C" fn(*mut c_void);

pub fn clear_exception(env: JniEnv) -> bool {
    if env.is_null() {
        return false;
    }
    let occurred: ExceptionOccurredFn = slot(env, IDX_EXCEPTION_OCCURRED);
    let pending = unsafe { occurred(env as *mut c_void) };
    if !pending.is_null() {
        let clear: ExceptionClearFn = slot(env, IDX_EXCEPTION_CLEAR);
        unsafe { clear(env as *mut c_void) };
        return true;
    }
    false
}

pub fn jstring_to_string(env: JniEnv, value: JString) -> Option<String> {
    if env.is_null() || value.is_null() {
        return None;
    }
    let get: GetStringUtfCharsFn = slot(env, IDX_GET_STRING_UTF_CHARS);
    let release: ReleaseStringUtfCharsFn = slot(env, IDX_RELEASE_STRING_UTF_CHARS);
    let ptr = unsafe { get(env as *mut c_void, value, std::ptr::null_mut()) };
    if ptr.is_null() {
        clear_exception(env);
        return None;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { release(env as *mut c_void, value, ptr) };
    Some(text)
}

pub fn string_to_jstring(env: JniEnv, value: &str) -> JString {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(ctext) = CString::new(value) else {
        return std::ptr::null_mut();
    };
    let f: NewStringUtfFn = slot(env, IDX_NEW_STRING_UTF);
    let result = unsafe { f(env as *mut c_void, ctext.as_ptr()) };
    if result.is_null() {
        clear_exception(env);
    }
    result
}

pub fn find_class(env: JniEnv, name: &str) -> Option<JClass> {
    let Ok(cname) = CString::new(name) else {
        return None;
    };
    let f: FindClassFn = slot(env, IDX_FIND_CLASS);
    let class = unsafe { f(env as *mut c_void, cname.as_ptr()) };
    if class.is_null() {
        clear_exception(env);
        None
    } else {
        Some(class)
    }
}

pub fn get_method_id(env: JniEnv, class: JClass, name: &str, sig: &str) -> Option<JMethodId> {
    let (Ok(cname), Ok(csig)) = (CString::new(name), CString::new(sig)) else {
        return None;
    };
    let f: GetMethodIdFn = slot(env, IDX_GET_METHOD_ID);
    let id = unsafe { f(env as *mut c_void, class, cname.as_ptr(), csig.as_ptr()) };
    if id.is_null() {
        clear_exception(env);
        None
    } else {
        Some(id)
    }
}

pub fn get_static_method_id(
    env: JniEnv,
    class: JClass,
    name: &str,
    sig: &str,
) -> Option<JMethodId> {
    let (Ok(cname), Ok(csig)) = (CString::new(name), CString::new(sig)) else {
        return None;
    };
    let f: GetMethodIdFn = slot(env, IDX_GET_STATIC_METHOD_ID);
    let id = unsafe { f(env as *mut c_void, class, cname.as_ptr(), csig.as_ptr()) };
    if id.is_null() {
        clear_exception(env);
        None
    } else {
        Some(id)
    }
}

pub fn get_object_class(env: JniEnv, obj: JObj) -> Option<JClass> {
    type F = unsafe extern "C" fn(*mut c_void, JObj) -> JClass;
    let f: F = slot(env, IDX_GET_OBJECT_CLASS);
    let class = unsafe { f(env as *mut c_void, obj) };
    if class.is_null() {
        clear_exception(env);
        None
    } else {
        Some(class)
    }
}

pub fn global_ref(env: JniEnv, obj: JObj) -> JObj {
    type F = unsafe extern "C" fn(*mut c_void, JObj) -> JObj;
    let f: F = slot(env, IDX_NEW_GLOBAL_REF);
    let result = unsafe { f(env as *mut c_void, obj) };
    if result.is_null() {
        clear_exception(env);
    }
    result
}

pub fn delete_global_ref(env: JniEnv, obj: JObj) {
    type F = unsafe extern "C" fn(*mut c_void, JObj);
    if obj.is_null() {
        return;
    }
    let f: F = slot(env, IDX_DELETE_GLOBAL_REF);
    unsafe { f(env as *mut c_void, obj) };
}

pub fn new_object_0(env: JniEnv, class: JClass, id: JMethodId) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    let obj = unsafe { f(env as *mut c_void, class, id) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn new_object_1(env: JniEnv, class: JClass, id: JMethodId, arg: JObj) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    let obj = unsafe { f(env as *mut c_void, class, id, arg) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn new_object_1_int(env: JniEnv, class: JClass, id: JMethodId, arg: i32) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    let obj = unsafe { f(env as *mut c_void, class, id, arg) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn new_object_2(env: JniEnv, class: JClass, id: JMethodId, a: JObj, b: JObj) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    let obj = unsafe { f(env as *mut c_void, class, id, a, b) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn new_object_2_int(
    env: JniEnv,
    class: JClass,
    id: JMethodId,
    a: i32,
    b: i32,
) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    let obj = unsafe { f(env as *mut c_void, class, id, a, b) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn new_object_2_int_float(
    env: JniEnv,
    class: JClass,
    id: JMethodId,
    a: i32,
    b: i32,
    w: f32,
) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_NEW_OBJECT);
    // C variadic promotion: float arguments pass as double.
    let obj = unsafe { f(env as *mut c_void, class, id, a, b, w as f64) };
    if obj.is_null() {
        clear_exception(env);
        None
    } else {
        Some(obj)
    }
}

pub fn call_void_0(env: JniEnv, obj: JObj, id: JMethodId) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id) };
    clear_exception(env);
}

pub fn call_void_1(env: JniEnv, obj: JObj, id: JMethodId, arg: JObj) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id, arg) };
    clear_exception(env);
}

pub fn call_void_2(env: JniEnv, obj: JObj, id: JMethodId, a: JObj, b: JObj) -> bool {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id, a, b) };
    clear_exception(env)
}

pub fn call_void_int(env: JniEnv, obj: JObj, id: JMethodId, arg: i32) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id, arg) };
    clear_exception(env);
}

pub fn call_void_2int(env: JniEnv, obj: JObj, id: JMethodId, a: i32, b: i32) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id, a, b) };
    clear_exception(env);
}

pub fn call_void_4int(env: JniEnv, obj: JObj, id: JMethodId, a: i32, b: i32, c: i32, d: i32) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    unsafe { f(env as *mut c_void, obj, id, a, b, c, d) };
    clear_exception(env);
}

pub fn call_void_float(env: JniEnv, obj: JObj, id: JMethodId, arg: f32) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    // C variadic promotion: float arguments pass as double.
    unsafe { f(env as *mut c_void, obj, id, arg as f64) };
    clear_exception(env);
}

pub fn call_void_bool(env: JniEnv, obj: JObj, id: JMethodId, arg: bool) {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_VOID_METHOD);
    // C variadic promotion: bool/jboolean arguments pass as int.
    unsafe { f(env as *mut c_void, obj, id, if arg { 1i32 } else { 0i32 }) };
    clear_exception(env);
}

pub fn call_object_0(env: JniEnv, obj: JObj, id: JMethodId) -> Option<JObj> {
    type F = unsafe extern "C" fn(*mut c_void, JObj, JMethodId, ...) -> JObj;
    let f: F = slot(env, IDX_CALL_OBJECT_METHOD);
    let result = unsafe { f(env as *mut c_void, obj, id) };
    if result.is_null() {
        clear_exception(env);
        None
    } else {
        Some(result)
    }
}

pub fn call_static_void_0(env: JniEnv, class: JClass, id: JMethodId) {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_STATIC_VOID_METHOD);
    unsafe { f(env as *mut c_void, class, id) };
    clear_exception(env);
}

pub fn call_static_void_int(env: JniEnv, class: JClass, id: JMethodId, arg: i32) {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_STATIC_VOID_METHOD);
    unsafe { f(env as *mut c_void, class, id, arg) };
    clear_exception(env);
}

pub fn call_static_void_ctx(env: JniEnv, class: JClass, id: JMethodId, ctx: JObj) {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_STATIC_VOID_METHOD);
    unsafe { f(env as *mut c_void, class, id, ctx) };
    clear_exception(env);
}

pub fn call_static_void_ctx_string(
    env: JniEnv,
    class: JClass,
    id: JMethodId,
    ctx: JObj,
    value: JString,
) {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...);
    let f: F = slot(env, IDX_CALL_STATIC_VOID_METHOD);
    unsafe { f(env as *mut c_void, class, id, ctx, value) };
    clear_exception(env);
}

pub fn call_static_bool_ctx_string(
    env: JniEnv,
    class: JClass,
    id: JMethodId,
    ctx: JObj,
    value: JString,
) -> bool {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> u8;
    let f: F = slot(env, IDX_CALL_STATIC_BOOLEAN_METHOD);
    let result = unsafe { f(env as *mut c_void, class, id, ctx, value) };
    if clear_exception(env) {
        return false;
    }
    result != 0
}

pub fn call_static_bool_ctx(env: JniEnv, class: JClass, id: JMethodId, ctx: JObj) -> bool {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> u8;
    let f: F = slot(env, IDX_CALL_STATIC_BOOLEAN_METHOD);
    let result = unsafe { f(env as *mut c_void, class, id, ctx) };
    if clear_exception(env) {
        return false;
    }
    result != 0
}

pub fn call_static_string_ctx(
    env: JniEnv,
    class: JClass,
    id: JMethodId,
    ctx: JObj,
) -> Option<String> {
    type F = unsafe extern "C" fn(*mut c_void, JClass, JMethodId, ...) -> JString;
    let f: F = slot(env, IDX_CALL_STATIC_OBJECT_METHOD);
    let result = unsafe { f(env as *mut c_void, class, id, ctx) };
    if result.is_null() {
        clear_exception(env);
        return None;
    }
    jstring_to_string(env, result)
}
