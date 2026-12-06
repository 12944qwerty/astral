use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JObjectArray, JValue};

use crate::{interface::screen_geometry, launch::activities, runtime::bitmaps, runtime::java};

const NO_DATE: i64 = i64::MIN;
const IMAGE_SIDE_DP: f32 = 160.0;
const IMAGE_LIMIT: u64 = 8 * 1024 * 1024;
const GRAVITY_CENTER: i32 = 17;
const CALENDAR_YEAR: i32 = 1;
const CALENDAR_MONTH: i32 = 2;
const CALENDAR_DAY: i32 = 5;
const CALENDAR_HOUR: i32 = 11;
const CALENDAR_MINUTE: i32 = 12;
const INPUT_TEXT: i32 = 0x1;
const INPUT_CAP_SENTENCES: i32 = 0x4000;
const INPUT_MULTI_LINE: i32 = 0x20000;
const EDITOR_MIN_LINES: i32 = 5;
const EDITOR_MAX_LINES: i32 = 12;
const CLICK_LISTENER: &str = "android/content/DialogInterface$OnClickListener";
const DISMISS_LISTENER: &str = "android/content/DialogInterface$OnDismissListener";
const CANCEL_LISTENER: &str = "android/content/DialogInterface$OnCancelListener";

pub struct ConfirmText {
    pub title: String,
    pub message: String,
    pub confirm: String,
    pub cancel: String,
    pub image: String,
}

fn spec_text(spec: &serde_json::Value, field: &str, fallback: &str) -> String {
    spec[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

impl ConfirmText {
    pub fn from_spec(spec: &str) -> ConfirmText {
        let spec: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
        let details = spec["details"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|detail| detail["text"].as_str())
            .filter(|text| !text.is_empty())
            .map(|text| format!("\u{2022} {text}"))
            .collect::<Vec<_>>()
            .join("\n");
        let message = [
            spec_text(&spec, "subtitle", ""),
            spec_text(&spec, "message", ""),
            details,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
        ConfirmText {
            title: spec_text(&spec, "title", ""),
            message,
            confirm: spec_text(&spec, "confirm", "OK"),
            cancel: spec_text(&spec, "cancel", "Cancel"),
            image: spec_text(&spec, "image", ""),
        }
    }
}

pub struct DateSpec {
    pub title: String,
    pub mode: String,
    pub initial: i64,
    pub minimum: i64,
    pub maximum: i64,
}

impl DateSpec {
    pub fn from_spec(spec: &str) -> DateSpec {
        let spec: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
        let moment = |field: &str| spec[field].as_i64().unwrap_or(NO_DATE);
        DateSpec {
            title: spec_text(&spec, "title", ""),
            mode: spec_text(&spec, "mode", "date"),
            initial: moment("initial"),
            minimum: moment("minimum"),
            maximum: moment("maximum"),
        }
    }
}

fn once<T: Send + 'static>(
    answer: impl Fn(T) + Send + Sync + 'static,
) -> Arc<dyn Fn(T) + Send + Sync> {
    let answered = AtomicBool::new(false);
    Arc::new(move |value| {
        if !answered.swap(true, Ordering::SeqCst) {
            answer(value);
        }
    })
}

pub fn listener<'local>(
    env: &mut JNIEnv<'local>,
    interface: &'static str,
    action: impl for<'any> Fn(&mut JNIEnv<'any>, &JObjectArray<'any>) -> Result<()>
    + Send
    + Sync
    + 'static,
) -> Result<JObject<'local>> {
    let class = java::framework_class(env, interface)?;
    java::proxy(
        env,
        &class,
        Arc::new(move |env, invocation| {
            action(env, &invocation.arguments)?;
            Ok(JObject::null())
        }),
    )
}

pub fn simple_listener<'local>(
    env: &mut JNIEnv<'local>,
    interface: &'static str,
    action: impl Fn() + Send + Sync + 'static,
) -> Result<JObject<'local>> {
    listener(env, interface, move |_, _| {
        action();
        Ok(())
    })
}

fn int_argument(env: &mut JNIEnv, arguments: &JObjectArray, index: i32) -> Result<i32> {
    let boxed = java::element(env, arguments, index)?;
    env.call_method(&boxed, "intValue", "()I", &[])?.i()
}

fn char_sequence<'local>(env: &mut JNIEnv<'local>, text: &str) -> Result<JObject<'local>> {
    Ok(JObject::from(env.new_string(text)?))
}

pub fn builder<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    env.new_object(
        "android/app/AlertDialog$Builder",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )
}

pub fn set_text(env: &mut JNIEnv, builder: &JObject, setter: &str, text: &str) -> Result<()> {
    let text = char_sequence(env, text)?;
    env.call_method(
        builder,
        setter,
        "(Ljava/lang/CharSequence;)Landroid/app/AlertDialog$Builder;",
        &[JValue::Object(&text)],
    )?;
    Ok(())
}

pub fn button(
    env: &mut JNIEnv,
    builder: &JObject,
    setter: &str,
    label: &str,
    action: impl for<'any> Fn(&mut JNIEnv<'any>) + Send + Sync + 'static,
) -> Result<()> {
    let label = char_sequence(env, label)?;
    let listener = listener(env, CLICK_LISTENER, move |env, _| {
        action(env);
        Ok(())
    })?;
    env.call_method(
        builder,
        setter,
        "(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;",
        &[JValue::Object(&label), JValue::Object(&listener)],
    )?;
    Ok(())
}

fn on_builder(
    env: &mut JNIEnv,
    builder: &JObject,
    setter: &str,
    interface: &'static str,
    action: impl Fn() + Send + Sync + 'static,
) -> Result<()> {
    let listener = simple_listener(env, interface, action)?;
    let signature = format!("(L{interface};)Landroid/app/AlertDialog$Builder;");
    env.call_method(builder, setter, &signature, &[JValue::Object(&listener)])?;
    Ok(())
}

pub fn on_dialog(
    env: &mut JNIEnv,
    dialog: &JObject,
    setter: &str,
    interface: &'static str,
    action: impl Fn() + Send + Sync + 'static,
) -> Result<()> {
    let listener = simple_listener(env, interface, action)?;
    let signature = format!("(L{interface};)V");
    env.call_method(dialog, setter, &signature, &[JValue::Object(&listener)])?;
    Ok(())
}

pub fn set_view(env: &mut JNIEnv, builder: &JObject, view: &JObject) -> Result<()> {
    env.call_method(
        builder,
        "setView",
        "(Landroid/view/View;)Landroid/app/AlertDialog$Builder;",
        &[JValue::Object(view)],
    )?;
    Ok(())
}

pub fn show(env: &mut JNIEnv, builder: &JObject) -> Result<()> {
    env.call_method(builder, "show", "()Landroid/app/AlertDialog;", &[])?;
    Ok(())
}

pub fn alert(env: &mut JNIEnv, title: String, message: String) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::usable_main(env)? else {
            return Ok(());
        };
        let builder = builder(env, &activity)?;
        set_text(env, &builder, "setTitle", &title)?;
        set_text(env, &builder, "setMessage", &message)?;
        let ok = char_sequence(env, "OK")?;
        env.call_method(
            &builder,
            "setPositiveButton",
            "(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;",
            &[JValue::Object(&ok), JValue::Object(&JObject::null())],
        )?;
        show(env, &builder)
    })
}

fn load_image(vm: jni::JavaVM, view: GlobalRef, address: String) {
    std::thread::spawn(move || {
        let Some(bytes) = astral_core::network::http::fetch_https(&address, IMAGE_LIMIT) else {
            return;
        };
        let Ok(mut env) = vm.attach_current_thread() else {
            return;
        };
        let shown = java::on_main(&mut env, move |env| {
            let Some(bitmap) = bitmaps::decode_png(env, &bytes)? else {
                return Ok(());
            };
            env.call_method(
                view.as_obj(),
                "setImageBitmap",
                "(Landroid/graphics/Bitmap;)V",
                &[JValue::Object(&bitmap)],
            )?;
            Ok(())
        });
        java::log_failure(&mut env, "show the confirm image", shown);
    });
}

fn confirm_image<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    address: String,
) -> Result<JObject<'local>> {
    let density = screen_geometry::density(env, activity)?;
    let side = (IMAGE_SIDE_DP * density) as i32;
    let image = env.new_object(
        "android/widget/ImageView",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let fit = env
        .get_static_field(
            "android/widget/ImageView$ScaleType",
            "FIT_CENTER",
            "Landroid/widget/ImageView$ScaleType;",
        )?
        .l()?;
    env.call_method(
        &image,
        "setScaleType",
        "(Landroid/widget/ImageView$ScaleType;)V",
        &[JValue::Object(&fit)],
    )?;
    let parameters = env.new_object(
        "android/widget/LinearLayout$LayoutParams",
        "(II)V",
        &[JValue::Int(side), JValue::Int(side)],
    )?;
    env.call_method(
        &image,
        "setLayoutParams",
        "(Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(&parameters)],
    )?;
    let layout = env.new_object(
        "android/widget/LinearLayout",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    env.call_method(
        &layout,
        "setGravity",
        "(I)V",
        &[JValue::Int(GRAVITY_CENTER)],
    )?;
    env.call_method(
        &layout,
        "setPadding",
        "(IIII)V",
        &[
            JValue::Int(0),
            JValue::Int(side / 8),
            JValue::Int(0),
            JValue::Int(0),
        ],
    )?;
    env.call_method(
        &layout,
        "addView",
        "(Landroid/view/View;)V",
        &[JValue::Object(&image)],
    )?;
    load_image(env.get_java_vm()?, env.new_global_ref(&image)?, address);
    Ok(layout)
}

pub fn confirm(env: &mut JNIEnv, request: u64, text: ConfirmText) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::usable_main(env)? else {
            app::complete_confirm(request, false);
            return Ok(());
        };
        let answer = once(move |accepted| app::complete_confirm(request, accepted));
        let builder = builder(env, &activity)?;
        set_text(env, &builder, "setTitle", &text.title)?;
        let accept = answer.clone();
        button(
            env,
            &builder,
            "setPositiveButton",
            &text.confirm,
            move |_| accept(true),
        )?;
        let decline = answer.clone();
        button(
            env,
            &builder,
            "setNegativeButton",
            &text.cancel,
            move |_| decline(false),
        )?;
        let dismissed = answer;
        on_builder(
            env,
            &builder,
            "setOnDismissListener",
            DISMISS_LISTENER,
            move || dismissed(false),
        )?;
        if !text.message.is_empty() {
            set_text(env, &builder, "setMessage", &text.message)?;
        }
        if !text.image.is_empty() {
            let image = confirm_image(env, &activity, text.image)?;
            set_view(env, &builder, &image)?;
        }
        show(env, &builder)
    })
}

fn calendar_field(env: &mut JNIEnv, calendar: &JObject, field: i32) -> Result<i32> {
    env.call_method(calendar, "get", "(I)I", &[JValue::Int(field)])?
        .i()
}

fn calendar_set(env: &mut JNIEnv, calendar: &JObject, field: i32, value: i32) -> Result<()> {
    env.call_method(
        calendar,
        "set",
        "(II)V",
        &[JValue::Int(field), JValue::Int(value)],
    )?;
    Ok(())
}

fn calendar_millis(env: &mut JNIEnv, calendar: &JObject) -> Result<i64> {
    env.call_method(calendar, "getTimeInMillis", "()J", &[])?
        .j()
}

type DateAnswer = Arc<dyn Fn(Option<i64>) + Send + Sync>;

fn pick_time(
    env: &mut JNIEnv,
    activity: &JObject,
    calendar: &GlobalRef,
    answer: DateAnswer,
) -> Result<()> {
    let hour = calendar_field(env, calendar.as_obj(), CALENDAR_HOUR)?;
    let minute = calendar_field(env, calendar.as_obj(), CALENDAR_MINUTE)?;
    let wide = env
        .call_static_method(
            "android/text/format/DateFormat",
            "is24HourFormat",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(activity)],
        )?
        .z()?;
    let chosen = answer.clone();
    let picked_calendar = calendar.clone();
    let set = listener(
        env,
        "android/app/TimePickerDialog$OnTimeSetListener",
        move |env, arguments| {
            let hour = int_argument(env, arguments, 1)?;
            let minute = int_argument(env, arguments, 2)?;
            calendar_set(env, picked_calendar.as_obj(), CALENDAR_HOUR, hour)?;
            calendar_set(env, picked_calendar.as_obj(), CALENDAR_MINUTE, minute)?;
            chosen(Some(calendar_millis(env, picked_calendar.as_obj())?));
            Ok(())
        },
    )?;
    let dialog = env.new_object(
        "android/app/TimePickerDialog",
        "(Landroid/content/Context;Landroid/app/TimePickerDialog$OnTimeSetListener;IIZ)V",
        &[
            JValue::Object(activity),
            JValue::Object(&set),
            JValue::Int(hour),
            JValue::Int(minute),
            JValue::Bool(u8::from(wide)),
        ],
    )?;
    on_dialog(
        env,
        &dialog,
        "setOnCancelListener",
        CANCEL_LISTENER,
        move || answer(None),
    )?;
    env.call_method(&dialog, "show", "()V", &[])?;
    Ok(())
}

fn show_date_picker(
    env: &mut JNIEnv,
    activity: &JObject,
    spec: &DateSpec,
    request: u64,
) -> Result<()> {
    let answer: DateAnswer = once(move |picked: Option<i64>| app::complete_date(request, picked));
    let calendar = env
        .call_static_method(
            "java/util/Calendar",
            "getInstance",
            "()Ljava/util/Calendar;",
            &[],
        )?
        .l()?;
    if spec.initial != NO_DATE {
        env.call_method(
            &calendar,
            "setTimeInMillis",
            "(J)V",
            &[JValue::Long(spec.initial)],
        )?;
    }
    let calendar = env.new_global_ref(&calendar)?;
    if spec.mode == "time" {
        return pick_time(env, activity, &calendar, answer);
    }
    let year = calendar_field(env, calendar.as_obj(), CALENDAR_YEAR)?;
    let month = calendar_field(env, calendar.as_obj(), CALENDAR_MONTH)?;
    let day = calendar_field(env, calendar.as_obj(), CALENDAR_DAY)?;
    let with_time = spec.mode == "datetime";
    let chosen = answer.clone();
    let picked_calendar = calendar.clone();
    let owner = env.new_global_ref(activity)?;
    let set = listener(
        env,
        "android/app/DatePickerDialog$OnDateSetListener",
        move |env, arguments| {
            let year = int_argument(env, arguments, 1)?;
            let month = int_argument(env, arguments, 2)?;
            let day = int_argument(env, arguments, 3)?;
            env.call_method(
                picked_calendar.as_obj(),
                "set",
                "(III)V",
                &[JValue::Int(year), JValue::Int(month), JValue::Int(day)],
            )?;
            if with_time {
                return pick_time(env, owner.as_obj(), &picked_calendar, chosen.clone());
            }
            chosen(Some(calendar_millis(env, picked_calendar.as_obj())?));
            Ok(())
        },
    )?;
    let dialog = env.new_object(
        "android/app/DatePickerDialog",
        "(Landroid/content/Context;Landroid/app/DatePickerDialog$OnDateSetListener;III)V",
        &[
            JValue::Object(activity),
            JValue::Object(&set),
            JValue::Int(year),
            JValue::Int(month),
            JValue::Int(day),
        ],
    )?;
    let picker = env
        .call_method(
            &dialog,
            "getDatePicker",
            "()Landroid/widget/DatePicker;",
            &[],
        )?
        .l()?;
    if spec.minimum != NO_DATE {
        env.call_method(&picker, "setMinDate", "(J)V", &[JValue::Long(spec.minimum)])?;
    }
    if spec.maximum != NO_DATE {
        env.call_method(&picker, "setMaxDate", "(J)V", &[JValue::Long(spec.maximum)])?;
    }
    if !spec.title.is_empty() {
        let title = char_sequence(env, &spec.title)?;
        env.call_method(
            &dialog,
            "setTitle",
            "(Ljava/lang/CharSequence;)V",
            &[JValue::Object(&title)],
        )?;
    }
    on_dialog(
        env,
        &dialog,
        "setOnCancelListener",
        CANCEL_LISTENER,
        move || answer(None),
    )?;
    env.call_method(&dialog, "show", "()V", &[])?;
    Ok(())
}

pub fn pick_date(env: &mut JNIEnv, request: u64, spec: DateSpec) -> Result<()> {
    java::on_main(env, move |env| match activities::usable_main(env)? {
        Some(activity) => show_date_picker(env, &activity, &spec, request),
        None => {
            app::complete_date(request, None);
            Ok(())
        }
    })
}

fn utf16(env: &mut JNIEnv, sequence: &JObject) -> Result<Vec<u16>> {
    if sequence.is_null() {
        return Ok(Vec::new());
    }
    let text = env
        .call_method(sequence, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    Ok(java::text(env, &text)?.encode_utf16().collect())
}

fn slice(units: &[u16], start: i32, end: i32) -> &[u16] {
    let start = usize::try_from(start).unwrap_or(0).min(units.len());
    let end = usize::try_from(end).unwrap_or(0).clamp(start, units.len());
    &units[start..end]
}

fn byte_limit<'local>(env: &mut JNIEnv<'local>, maximum: usize) -> Result<JObject<'local>> {
    let class = java::framework_class(env, "android/text/InputFilter")?;
    java::proxy(
        env,
        &class,
        Arc::new(move |env, invocation| {
            let arguments = &invocation.arguments;
            let source = java::element(env, arguments, 0)?;
            let start = int_argument(env, arguments, 1)?;
            let end = int_argument(env, arguments, 2)?;
            let destination = java::element(env, arguments, 3)?;
            let replace_start = int_argument(env, arguments, 4)?;
            let replace_end = int_argument(env, arguments, 5)?;
            let source = utf16(env, &source)?;
            let destination = utf16(env, &destination)?;
            let length = destination.len() as i32;
            let next: Vec<u16> = [
                slice(&destination, 0, replace_start),
                slice(&source, start, end),
                slice(&destination, replace_end, length),
            ]
            .concat();
            if String::from_utf16_lossy(&next).len() <= maximum {
                Ok(JObject::null())
            } else {
                Ok(JObject::from(env.new_string("")?))
            }
        }),
    )
}

fn editor<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    value: &str,
    maximum: usize,
) -> Result<JObject<'local>> {
    let editor = env.new_object(
        "android/widget/EditText",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let value = char_sequence(env, value)?;
    env.call_method(
        &editor,
        "setText",
        "(Ljava/lang/CharSequence;)V",
        &[JValue::Object(&value)],
    )?;
    let length = env.call_method(&value, "length", "()I", &[])?.i()?;
    env.call_method(&editor, "setSelection", "(I)V", &[JValue::Int(length)])?;
    env.call_method(
        &editor,
        "setInputType",
        "(I)V",
        &[JValue::Int(
            INPUT_TEXT | INPUT_MULTI_LINE | INPUT_CAP_SENTENCES,
        )],
    )?;
    env.call_method(
        &editor,
        "setMinLines",
        "(I)V",
        &[JValue::Int(EDITOR_MIN_LINES)],
    )?;
    env.call_method(
        &editor,
        "setMaxLines",
        "(I)V",
        &[JValue::Int(EDITOR_MAX_LINES)],
    )?;
    let filter = byte_limit(env, maximum)?;
    let filter_class = java::framework_class(env, "android/text/InputFilter")?;
    let filters = env.new_object_array(1, &filter_class, &filter)?;
    env.call_method(
        &editor,
        "setFilters",
        "([Landroid/text/InputFilter;)V",
        &[JValue::Object(&filters)],
    )?;
    Ok(editor)
}

fn editor_text(env: &mut JNIEnv, editor: &JObject) -> Result<String> {
    let editable = env
        .call_method(editor, "getText", "()Landroid/text/Editable;", &[])?
        .l()?;
    let text = env
        .call_method(&editable, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &text)
}

pub fn edit_text(
    env: &mut JNIEnv,
    request: u64,
    title: String,
    value: String,
    maximum: i32,
) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::usable_main(env)? else {
            app::complete_text_edit(request, None);
            return Ok(());
        };
        let answer = once(move |edited: Option<String>| app::complete_text_edit(request, edited));
        let field = editor(
            env,
            &activity,
            &value,
            usize::try_from(maximum).unwrap_or(0),
        )?;
        let held = env.new_global_ref(&field)?;
        let builder = builder(env, &activity)?;
        set_text(env, &builder, "setTitle", &title)?;
        set_view(env, &builder, &field)?;
        let cancel = answer.clone();
        button(env, &builder, "setNegativeButton", "Cancel", move |_| {
            cancel(None)
        })?;
        let save = answer.clone();
        button(env, &builder, "setPositiveButton", "Save", move |env| {
            let edited = java::attempt(env, |env| editor_text(env, held.as_obj()));
            save(edited);
        })?;
        on_builder(
            env,
            &builder,
            "setOnCancelListener",
            CANCEL_LISTENER,
            move || answer(None),
        )?;
        show(env, &builder)
    })
}
