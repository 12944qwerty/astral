use std::sync::Mutex;

use astral_core::render::tooltip;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue, WeakRef};
use jni::{JNIEnv, JavaVM};

use crate::runtime::bridge::log;
use crate::runtime::java;

const BACKGROUND: i32 = 0xFA12_1214_u32 as i32;
const WHITE: i32 = -1;
const COMPLEX_UNIT_SP: i32 = 2;
const TEXT_SIZE: f32 = 14.0;
const MAXIMUM_LINES: i32 = 3;
const GRAVITY_CENTER: i32 = 17;
const GRAVITY_TOP_START: i32 = 48 | 8_388_611;
const MEASURE_UNSPECIFIED: i32 = 0;
const ACTION_DOWN: i32 = 0;
const NOTED_PREFIXES: [&str; 2] = ["navigation.channel:", "message.sticker:"];
const MAXIMUM_VISITED: usize = 4096;

struct Touch {
    x: f32,
    y: f32,
    activity: WeakRef,
}

static LAST_TOUCH: Mutex<Option<Touch>> = Mutex::new(None);
static SHOWN: Mutex<Option<GlobalRef>> = Mutex::new(None);

fn identifier_at(env: &mut JNIEnv, root: &JObject, x: i32, y: i32) -> Result<Option<String>> {
    let view_group = java::framework_class(env, "android/view/ViewGroup")?;
    let bounds = env.new_object("android/graphics/Rect", "()V", &[])?;
    let mut pending = vec![env.new_local_ref(root)?];
    let mut visited = 0;
    while let Some(view) = pending.pop() {
        if visited >= MAXIMUM_VISITED {
            break;
        }
        visited += 1;
        let shown = env.call_method(&view, "isShown", "()Z", &[])?.z()?;
        if !shown
            || !env
                .call_method(
                    &view,
                    "getGlobalVisibleRect",
                    "(Landroid/graphics/Rect;)Z",
                    &[JValue::Object(&bounds)],
                )?
                .z()?
            || !env
                .call_method(
                    &bounds,
                    "contains",
                    "(II)Z",
                    &[JValue::Int(x), JValue::Int(y)],
                )?
                .z()?
        {
            env.delete_local_ref(view)?;
            continue;
        }
        let node = env
            .call_method(
                &view,
                "createAccessibilityNodeInfo",
                "()Landroid/view/accessibility/AccessibilityNodeInfo;",
                &[],
            )?
            .l()?;
        if !node.is_null() {
            let name = env
                .call_method(&node, "getViewIdResourceName", "()Ljava/lang/String;", &[])?
                .l()?;
            let identifier = java::text(env, &name)?;
            if NOTED_PREFIXES
                .iter()
                .any(|prefix| identifier.starts_with(prefix))
            {
                return Ok(Some(identifier));
            }
            env.delete_local_ref(name)?;
            env.delete_local_ref(node)?;
        }
        if env.is_instance_of(&view, &view_group)? {
            let count = env.call_method(&view, "getChildCount", "()I", &[])?.i()?;
            for index in 0..count {
                let child = env
                    .call_method(
                        &view,
                        "getChildAt",
                        "(I)Landroid/view/View;",
                        &[JValue::Int(index)],
                    )?
                    .l()?;
                if !child.is_null() {
                    pending.push(child);
                }
            }
        }
        env.delete_local_ref(view)?;
    }
    Ok(None)
}

fn note_pressed(env: &mut JNIEnv, activity: &JObject, x: f32, y: f32) -> Result<()> {
    let window = env
        .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    if window.is_null() {
        return Ok(());
    }
    let decor = env
        .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()?;
    if decor.is_null() {
        return Ok(());
    }
    let found = env.with_local_frame(64, |env| identifier_at(env, &decor, x as i32, y as i32))?;
    if let Some(identifier) = found {
        unsafe {
            astral_core::wire::ids::astral_wire_note_pressed_identifier(
                identifier.as_ptr(),
                identifier.len(),
            )
        };
    }
    Ok(())
}

fn record_touch(env: &mut JNIEnv, chain: &JObject) -> Result<()> {
    let event = java::argument(env, chain, 0)?;
    if event.is_null()
        || env
            .call_method(&event, "getActionMasked", "()I", &[])?
            .i()?
            != ACTION_DOWN
    {
        return Ok(());
    }
    let x = env.call_method(&event, "getRawX", "()F", &[])?.f()?;
    let y = env.call_method(&event, "getRawY", "()F", &[])?.f()?;
    let activity = java::this_object(env, chain)?;
    if let Some(weak) = env.new_weak_ref(&activity)? {
        *LAST_TOUCH
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Touch {
            x,
            y,
            activity: weak,
        });
    }
    note_pressed(env, &activity, x, y)
}

pub fn watch_touches(env: &mut JNIEnv) -> Result<()> {
    let activity = env.find_class("android/app/Activity")?;
    let motion_event = env.find_class("android/view/MotionEvent")?;
    let dispatch = java::declared_method(env, &activity, "dispatchTouchEvent", &[&motion_event])?;
    java::hook(env, &dispatch, |env, chain| {
        let recorded = record_touch(env, chain);
        java::log_failure(env, "note the pressed node", recorded);
        java::proceed(env, chain)
    })
}

fn density_and_width(env: &mut JNIEnv, activity: &JObject) -> Result<(f32, i32)> {
    let resources = env
        .call_method(
            activity,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let metrics = env
        .call_method(
            &resources,
            "getDisplayMetrics",
            "()Landroid/util/DisplayMetrics;",
            &[],
        )?
        .l()?;
    let density = env.get_field(&metrics, "density", "F")?.f()?;
    let width = env.get_field(&metrics, "widthPixels", "I")?.i()?;
    Ok((density, width))
}

fn safe_top(env: &mut JNIEnv, decor: &JObject) -> Result<i32> {
    let insets = env
        .call_method(
            decor,
            "getRootWindowInsets",
            "()Landroid/view/WindowInsets;",
            &[],
        )?
        .l()?;
    if insets.is_null() {
        return Ok(0);
    }
    env.call_method(&insets, "getSystemWindowInsetTop", "()I", &[])?
        .i()
}

fn label<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    text: &str,
    density: f32,
) -> Result<JObject<'local>> {
    let label = env.new_object(
        "android/widget/TextView",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let text = env.new_string(text)?;
    env.call_method(
        &label,
        "setText",
        "(Ljava/lang/CharSequence;)V",
        &[JValue::Object(&text)],
    )?;
    env.call_method(&label, "setTextColor", "(I)V", &[JValue::Int(WHITE)])?;
    env.call_method(
        &label,
        "setTextSize",
        "(IF)V",
        &[JValue::Int(COMPLEX_UNIT_SP), JValue::Float(TEXT_SIZE)],
    )?;
    let paint = env
        .call_method(&label, "getPaint", "()Landroid/text/TextPaint;", &[])?
        .l()?;
    env.call_method(&paint, "setFakeBoldText", "(Z)V", &[JValue::Bool(1)])?;
    env.call_method(&label, "setMaxLines", "(I)V", &[JValue::Int(MAXIMUM_LINES)])?;
    env.call_method(
        &label,
        "setMaxWidth",
        "(I)V",
        &[JValue::Int(
            (tooltip::MAX_TEXT_WIDTH as f32 * density) as i32,
        )],
    )?;
    env.call_method(&label, "setGravity", "(I)V", &[JValue::Int(GRAVITY_CENTER)])?;
    let background = env.new_object("android/graphics/drawable/GradientDrawable", "()V", &[])?;
    env.call_method(&background, "setColor", "(I)V", &[JValue::Int(BACKGROUND)])?;
    env.call_method(
        &background,
        "setCornerRadius",
        "(F)V",
        &[JValue::Float(tooltip::RADIUS as f32 * density)],
    )?;
    env.call_method(
        &label,
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&background)],
    )?;
    env.call_method(
        &label,
        "measure",
        "(II)V",
        &[
            JValue::Int(MEASURE_UNSPECIFIED),
            JValue::Int(MEASURE_UNSPECIFIED),
        ],
    )?;
    Ok(label)
}

fn dismiss_shown(env: &mut JNIEnv) -> Result<()> {
    let shown = SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(popup) = shown {
        env.call_method(popup.as_obj(), "dismiss", "()V", &[])?;
    }
    Ok(())
}

fn dismiss_if_shown(env: &mut JNIEnv, popup: &GlobalRef) -> Result<()> {
    let mut shown = SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let same = match shown.as_ref() {
        Some(current) => env.is_same_object(current.as_obj(), popup.as_obj())?,
        None => false,
    };
    if same {
        *shown = None;
        drop(shown);
        env.call_method(popup.as_obj(), "dismiss", "()V", &[])?;
    }
    Ok(())
}

fn show_now(env: &mut JNIEnv, text: &str) -> Result<()> {
    let touch = LAST_TOUCH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|touch| (touch.x, touch.y, touch.activity.clone()));
    let Some((x, y, weak)) = touch else {
        return Ok(());
    };
    let Some(activity) = weak.upgrade_local(env)? else {
        return Ok(());
    };
    if env.call_method(&activity, "isFinishing", "()Z", &[])?.z()? {
        return Ok(());
    }
    dismiss_shown(env)?;
    let (density, screen) = density_and_width(env, &activity)?;
    let density_f64 = f64::from(density);
    let label = label(env, &activity, text, density)?;
    let measured_width = env
        .call_method(&label, "getMeasuredWidth", "()I", &[])?
        .i()?;
    let measured_height = env
        .call_method(&label, "getMeasuredHeight", "()I", &[])?
        .i()?;
    let window = env
        .call_method(&activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    let decor = env
        .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()?;
    let top = safe_top(env, &decor)?;
    let (body_width, body_height) = tooltip::body_size(
        f64::from(measured_width) / density_f64,
        f64::from(measured_height) / density_f64,
    );
    let placed = tooltip::place(
        tooltip::touch_anchor(f64::from(x) / density_f64, f64::from(y) / density_f64),
        body_width,
        body_height,
        f64::from(screen) / density_f64,
        f64::from(top) / density_f64,
    );
    let pixels = |points: f64| (points * density_f64) as i32;
    let (padding_x, padding_y) = (pixels(tooltip::PADDING_X), pixels(tooltip::PADDING_Y));
    env.call_method(
        &label,
        "setPadding",
        "(IIII)V",
        &[
            JValue::Int(padding_x),
            JValue::Int(padding_y),
            JValue::Int(padding_x),
            JValue::Int(padding_y),
        ],
    )?;
    let body_top = if placed.below {
        tooltip::ARROW_HEIGHT
    } else {
        0.0
    };
    let popup = env.new_object(
        "android/widget/PopupWindow",
        "(Landroid/view/View;IIZ)V",
        &[
            JValue::Object(&label),
            JValue::Int(pixels(placed.width)),
            JValue::Int(pixels(placed.height - tooltip::ARROW_HEIGHT)),
            JValue::Bool(0),
        ],
    )?;
    env.call_method(&popup, "setTouchable", "(Z)V", &[JValue::Bool(0)])?;
    let animation = env
        .get_static_field("android/R$style", "Animation_Toast", "I")?
        .i()?;
    env.call_method(
        &popup,
        "setAnimationStyle",
        "(I)V",
        &[JValue::Int(animation)],
    )?;
    env.call_method(
        &popup,
        "showAtLocation",
        "(Landroid/view/View;III)V",
        &[
            JValue::Object(&decor),
            JValue::Int(GRAVITY_TOP_START),
            JValue::Int(pixels(placed.x)),
            JValue::Int(pixels(placed.y + body_top)),
        ],
    )?;
    let popup = env.new_global_ref(&popup)?;
    *SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(popup.clone());
    java::on_main_after(env, i64::from(tooltip::VISIBLE_MS), move |env| {
        dismiss_if_shown(env, &popup)
    })
}

pub fn show(vm: &JavaVM, text: String) -> bool {
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    let posted = java::on_main(&mut env, move |env| show_now(env, &text));
    match posted {
        Ok(()) => true,
        Err(error) => {
            let described = java::describe_failure(&mut env, &error);
            log(&format!("Failed to show a tooltip: {described}"));
            false
        }
    }
}
