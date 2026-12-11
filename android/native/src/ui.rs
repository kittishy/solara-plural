//! View construction helpers: every widget on the rustui screens is created
//! and configured from Rust through JNI. Java only provides the Activity
//! host and the click-listener class (`NativeBridge.RustClickListener`).

use crate::jni::*;

pub const MATCH_PARENT: i32 = -1;
pub const WRAP_CONTENT: i32 = -2;

pub const BG: i32 = 0xFF0E_0B16u32 as i32;
pub const TEXT: i32 = 0xFFED_E8F5u32 as i32;
pub const MUTED: i32 = 0xFFB9_AFD3u32 as i32;
pub const ERROR: i32 = 0xFFF9_A8A8u32 as i32;
pub const ACCENT: i32 = 0xFF35_C48Du32 as i32;

fn method(env: JniEnv, class: JClass, name: &str, sig: &str) -> Option<JMethodId> {
    get_method_id(env, class, name, sig)
}

pub fn linear_layout(env: JniEnv, ctx: JObj) -> Option<JObj> {
    let class = find_class(env, "android/widget/LinearLayout")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    new_object_1(env, class, ctor, ctx)
}

pub fn set_orientation_vertical(env: JniEnv, layout: JObj) {
    if let Some(class) = get_object_class(env, layout) {
        if let Some(id) = method(env, class, "setOrientation", "(I)V") {
            call_void_int(env, layout, id, 1); // LinearLayout.VERTICAL
        }
    }
}

pub fn set_orientation_horizontal(env: JniEnv, layout: JObj) {
    if let Some(class) = get_object_class(env, layout) {
        if let Some(id) = method(env, class, "setOrientation", "(I)V") {
            call_void_int(env, layout, id, 0); // LinearLayout.HORIZONTAL
        }
    }
}

pub fn set_padding(env: JniEnv, view: JObj, l: i32, t: i32, r: i32, b: i32) {
    if let Some(class) = get_object_class(env, view) {
        if let Some(id) = method(env, class, "setPadding", "(IIII)V") {
            call_void_4int(env, view, id, l, t, r, b);
        }
    }
}

pub fn set_background_color(env: JniEnv, view: JObj, color: i32) {
    if let Some(class) = get_object_class(env, view) {
        if let Some(id) = method(env, class, "setBackgroundColor", "(I)V") {
            call_void_int(env, view, id, color);
        }
    }
}

pub fn text_view(env: JniEnv, ctx: JObj, text: &str, size_sp: f32, color: i32) -> Option<JObj> {
    let class = find_class(env, "android/widget/TextView")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    let view = new_object_1(env, class, ctor, ctx)?;
    set_text(env, view, text);
    if let Some(id) = method(env, class, "setTextSize", "(F)V") {
        call_void_float(env, view, id, size_sp);
    }
    if let Some(id) = method(env, class, "setTextColor", "(I)V") {
        call_void_int(env, view, id, color);
    }
    Some(view)
}

/// Centers text in both axes (used by the fixed-size avatar initials).
pub fn set_gravity_center(env: JniEnv, view: JObj) {
    if let Some(class) = get_object_class(env, view) {
        if let Some(id) = method(env, class, "setGravity", "(I)V") {
            call_void_int(env, view, id, 17); // Gravity.CENTER
        }
    }
}

pub fn set_text(env: JniEnv, view: JObj, text: &str) {
    if let Some(class) = get_object_class(env, view) {
        if let Some(id) = method(env, class, "setText", "(Ljava/lang/CharSequence;)V") {
            let js = string_to_jstring(env, text);
            if !js.is_null() {
                call_void_1(env, view, id, js);
            }
        }
    }
}

/// InputType flags (android.text.InputType).
pub const INPUT_EMAIL: i32 = 0x0000_0021; // TYPE_CLASS_TEXT | VARIATION_EMAIL_ADDRESS
pub const INPUT_PASSWORD: i32 = 0x0008_0081; // CLASS_TEXT | VARIATION_PASSWORD | NO_SUGGESTIONS
pub const INPUT_TEXT_MULTILINE: i32 = 0x0002_0001; // CLASS_TEXT | MULTI_LINE

pub fn edit_text(env: JniEnv, ctx: JObj, hint: &str, input_type: i32) -> Option<JObj> {
    let class = find_class(env, "android/widget/EditText")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    let view = new_object_1(env, class, ctor, ctx)?;
    if let Some(id) = method(env, class, "setHint", "(Ljava/lang/CharSequence;)V") {
        let js = string_to_jstring(env, hint);
        if !js.is_null() {
            call_void_1(env, view, id, js);
        }
    }
    if let Some(id) = method(env, class, "setInputType", "(I)V") {
        call_void_int(env, view, id, input_type);
    }
    set_padding(env, view, 16, 20, 16, 20);
    Some(view)
}

pub fn edit_set_min_lines(env: JniEnv, edit: JObj, lines: i32) {
    if let Some(class) = get_object_class(env, edit) {
        if let Some(id) = method(env, class, "setMinLines", "(I)V") {
            call_void_int(env, edit, id, lines);
        }
    }
}

pub fn get_edit_text(env: JniEnv, edit: JObj) -> String {
    let Some(class) = get_object_class(env, edit) else {
        return String::new();
    };
    let Some(id) = method(env, class, "getText", "()Landroid/text/Editable;") else {
        return String::new();
    };
    let Some(editable) = call_object_0(env, edit, id) else {
        return String::new();
    };
    let Some(object_class) = find_class(env, "java/lang/Object") else {
        return String::new();
    };
    let Some(to_string_id) = method(env, object_class, "toString", "()Ljava/lang/String;") else {
        return String::new();
    };
    match call_object_0(env, editable, to_string_id) {
        Some(js) => jstring_to_string(env, js).unwrap_or_default(),
        None => String::new(),
    }
}

pub fn button(env: JniEnv, ctx: JObj, label: &str, click_id: i32) -> Option<JObj> {
    let class = find_class(env, "android/widget/Button")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    let view = new_object_1(env, class, ctor, ctx)?;
    set_text(env, view, label);
    // Attach the Java listener that forwards clicks back into Rust.
    let listener_class = find_class(env, "com/solara/plural/qa2/NativeBridge$RustClickListener")?;
    let listener_ctor = get_method_id(env, listener_class, "<init>", "(I)V")?;
    let listener = new_object_1_int(env, listener_class, listener_ctor, click_id)?;
    if let Some(id) = method(env, class, "setOnClickListener", "(Landroid/view/View$OnClickListener;)V") {
        call_void_1(env, view, id, listener);
    }
    Some(view)
}

pub fn add_view(env: JniEnv, parent: JObj, child: JObj) {
    if let Some(class) = get_object_class(env, parent) {
        if let Some(id) = method(env, class, "addView", "(Landroid/view/View;)V") {
            call_void_1(env, parent, id, child);
        }
    }
}

/// Sets explicit LayoutParams (used for the MATCH_PARENT scroll area).
/// Weighted children measured zero in horizontal rows on device, so the
/// layouts avoid LinearLayout weight entirely (see app.rs render order).
pub fn set_layout_params(env: JniEnv, view: JObj, width: i32, height: i32) {
    let Some(params_class) = find_class(env, "android/view/ViewGroup$LayoutParams") else {
        return;
    };
    let Some(ctor) = get_method_id(env, params_class, "<init>", "(II)V") else {
        return;
    };
    let Some(params) = new_object_2_int(env, params_class, ctor, width, height) else {
        return;
    };
    if let Some(class) = get_object_class(env, view) {
        if let Some(id) = method(env, class, "setLayoutParams", "(Landroid/view/ViewGroup$LayoutParams;)V") {
            call_void_1(env, view, id, params);
        }
    }
}

pub fn scroll_view(env: JniEnv, ctx: JObj) -> Option<JObj> {
    let class = find_class(env, "android/widget/ScrollView")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    new_object_1(env, class, ctor, ctx)
}

/// Horizontal counterpart for wide action rows: fixed-width horizontal
/// rows overflow the viewport on narrow screens (320dp), pushing buttons
/// like Sair/Tier/Excluir completely off-screen. Wrapping the row makes
/// every action reachable by horizontal scrolling instead.
pub fn horizontal_scroll_view(env: JniEnv, ctx: JObj) -> Option<JObj> {
    let class = find_class(env, "android/widget/HorizontalScrollView")?;
    let ctor = get_method_id(env, class, "<init>", "(Landroid/content/Context;)V")?;
    new_object_1(env, class, ctor, ctx)
}

pub fn set_content_view(env: JniEnv, activity: JObj, view: JObj) {
    if let Some(class) = get_object_class(env, activity) {
        if let Some(id) = method(env, class, "setContentView", "(Landroid/view/View;)V") {
            call_void_1(env, activity, id, view);
        }
    }
}
