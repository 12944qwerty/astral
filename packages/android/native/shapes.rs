use astral_core::render::cutout::{self, AstralCutoutFrame, Kind};
use astral_core::render::image_assets;
use jni::JNIEnv;
use jni::objects::{JClass, JDoubleArray, JString};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jbyteArray, jdouble, jdoubleArray, jint};

fn doubles(env: &mut JNIEnv, values: &[jdouble]) -> jdoubleArray {
    let Ok(length) = i32::try_from(values.len()) else {
        return core::ptr::null_mut();
    };
    let Ok(array) = env.new_double_array(length) else {
        return core::ptr::null_mut();
    };
    if env.set_double_array_region(&array, 0, values).is_err() {
        return core::ptr::null_mut();
    }
    JDoubleArray::into_raw(array)
}

const fn kind_code(kind: Kind) -> jdouble {
    match kind {
        Kind::Island => 0.0,
        Kind::Notch => 1.0,
        Kind::Hole => 2.0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_cutoutShape<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    x: jdouble,
    y: jdouble,
    width: jdouble,
    height: jdouble,
) -> jdoubleArray {
    let frame = AstralCutoutFrame {
        x,
        y,
        width,
        height,
    };
    let Some(kind) = cutout::kind(frame) else {
        return core::ptr::null_mut();
    };
    let logo = cutout::logo_frame(kind, frame);
    doubles(
        &mut env,
        &[
            kind_code(kind),
            cutout::corner_radius(kind, frame),
            logo.x,
            logo.y,
            logo.width,
            logo.height,
        ],
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_isOwnAsset<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    name: JString<'local>,
) -> jboolean {
    let name = crate::text(&mut env, &name);
    let exists =
        image_assets::assets_directory().is_some_and(|assets| image_assets::exists(&name, &assets));
    if exists { JNI_TRUE } else { JNI_FALSE }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_assetImage<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    name: JString<'local>,
    pixels: jint,
    dark: jboolean,
) -> jbyteArray {
    let name = crate::text(&mut env, &name);
    let png = image_assets::assets_directory()
        .and_then(|assets| {
            image_assets::image(
                &name,
                &assets,
                u32::try_from(pixels).unwrap_or(0),
                dark != JNI_FALSE,
            )
        })
        .map(|image| image.png);
    crate::java_bytes(&mut env, png)
}
