use std::{collections::HashMap, sync::OnceLock};

use jni::{
    objects::{JString, JValue},
    strings::JNIStr,
    sys::{jclass, jstring, JNIEnv as RawEnv, JNINativeMethod},
    JNIEnv,
};
use zygisk_api::api::{ZygiskApi, V4};

type NativeGet = unsafe extern "C" fn(*mut RawEnv, jclass, jstring, jstring) -> jstring;

static ORIGINAL: OnceLock<NativeGet> = OnceLock::new();
static OVERRIDES: OnceLock<HashMap<String, String>> = OnceLock::new();

unsafe extern "C" fn native_get(
    raw_env: *mut RawEnv,
    class: jclass,
    raw_key: jstring,
    default: jstring,
) -> jstring {
    // A successful Zygisk registration supplies the displaced JNI entry point.
    let Some(original) = ORIGINAL.get() else {
        return default;
    };
    let fallback = || unsafe { original(raw_env, class, raw_key, default) };
    let (Ok(mut env), Some(overrides)) = (unsafe { JNIEnv::from_raw(raw_env) }, OVERRIDES.get())
    else {
        return fallback();
    };
    let key = unsafe { JString::from_raw(raw_key) };
    let Some(key) = crate::read_jstring(&mut env, &key) else {
        return fallback();
    };

    let Some(value) = overrides.get(&key) else {
        return fallback();
    };
    match env.new_string(value) {
        Ok(result) => result.into_raw(),
        Err(_) => {
            let _ = env.exception_clear();
            fallback()
        }
    }
}

pub fn install(
    api: &mut ZygiskApi<'_, V4>,
    env: &mut JNIEnv<'_>,
    properties: HashMap<String, String>,
) -> bool {
    let mut methods = [JNINativeMethod {
        name: c"native_get".as_ptr().cast_mut(),
        signature: c"(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
            .as_ptr()
            .cast_mut(),
        fnPtr: native_get as *mut _,
    }];

    // Zygisk takes JNIEnv by value. The cloned handle is used only for registration.
    unsafe {
        api.hook_jni_native_methods(
            env.unsafe_clone(),
            JNIStr::from_ptr(c"android/os/SystemProperties".as_ptr()),
            &mut methods,
        );
    }
    let original = methods[0].fnPtr;
    if original.is_null() || original == native_get as *mut _ {
        log::warn!("Could not hook SystemProperties.native_get(String, String)");
        return false;
    }

    let original: NativeGet = unsafe { std::mem::transmute(original) };
    let _ = ORIGINAL.set(original);
    let _ = OVERRIDES.set(properties);
    true
}

pub fn hook_build(env: &mut JNIEnv<'_>, build: HashMap<String, String>) {
    if build.is_empty() {
        return;
    }
    let Ok(class) = env.find_class("android/os/Build") else {
        let _ = env.exception_clear();
        return;
    };
    for (name, value) in build {
        if env
            .with_local_frame(2, |env| {
                let field = env.get_static_field_id(&class, &name, "Ljava/lang/String;")?;
                let value = env.new_string(value)?;
                env.set_static_field(&class, field, JValue::Object(&value))
            })
            .is_err()
        {
            let _ = env.exception_clear();
            log::warn!("Could not set android.os.Build.{name}");
        }
    }
}
