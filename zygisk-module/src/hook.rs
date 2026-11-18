use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use jni::{
    objects::{JString, JValue},
    strings::JNIStr,
    sys::{jclass, jstring, JNIEnv as RawEnv, JNINativeMethod},
    JNIEnv,
};
use zygisk_api::api::{ZygiskApi, V4};

use crate::{config::CSC_PATH, csc, generated_csc::CscOverride};

type NativeGet = unsafe extern "C" fn(*mut RawEnv, jclass, jstring, jstring) -> jstring;

struct Overrides {
    properties: HashMap<String, String>,
}

static ORIGINAL: OnceLock<NativeGet> = OnceLock::new();
static OVERRIDES: OnceLock<Overrides> = OnceLock::new();
static PENDING_CSC: Mutex<Option<CscOverride>> = Mutex::new(None);
static ACTIVE_CSC: OnceLock<PathBuf> = OnceLock::new();

pub fn activate_csc() -> bool {
    let Ok(mut pending) = PENDING_CSC.lock() else {
        return false;
    };
    let Some(override_file) = pending.take() else {
        return false;
    };
    match override_file.publish() {
        Ok(directory) => ACTIVE_CSC.set(directory).is_ok(),
        Err(reason) => {
            log::warn!("Using original {CSC_PATH}: {reason}");
            false
        }
    }
}

pub fn reload_samsung_csc(env: &mut JNIEnv<'_>, calendar: bool) {
    let Some(directory) = ACTIVE_CSC.get() else {
        return;
    };
    if checked_csc_directory(directory).is_none() {
        return;
    }

    // A singleton can already contain the factory table when the app starts.
    // Use Samsung's loader so this process sees the redirected directory even then.
    let result = env.with_local_frame(8, |env| {
        let class = env.find_class("com/samsung/android/feature/SemCscFeature")?;
        let instance = env
            .call_static_method(
                class,
                "getInstance",
                "()Lcom/samsung/android/feature/SemCscFeature;",
                &[],
            )?
            .l()?;
        env.call_method(&instance, "loadFeatureFile", "()V", &[])?;
        log::info!(
            "Ran native SemCscFeature loader for {}",
            directory.display()
        );
        if calendar {
            let key = env.new_string("CscFeature_Calendar_EnableLocalHolidayDisplay")?;
            let value = env
                .call_method(
                    &instance,
                    "getString",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&key)],
                )?
                .l()?;
            let value = JString::from(value);
            if let Some(value) = crate::read_jstring(env, &value) {
                log::info!("Native CSC CscFeature_Calendar_EnableLocalHolidayDisplay={value}");
            }
        }
        Ok::<(), jni::errors::Error>(())
    });
    if let Err(err) = result {
        let _ = env.exception_clear();
        log::warn!("Could not refresh or verify native SemCscFeature: {err}");
    }
}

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

    let value = if key == CSC_PATH {
        ACTIVE_CSC
            .get()
            .and_then(|directory| checked_csc_directory(directory))
    } else {
        overrides.properties.get(&key).map(String::as_str)
    };
    match value {
        Some(value) => match env.new_string(value) {
            Ok(result) => {
                if key == CSC_PATH {
                    log::info!("Redirecting {CSC_PATH} to {value}");
                }
                result.into_raw()
            }
            Err(_) => {
                let _ = env.exception_clear();
                if key == CSC_PATH {
                    log::warn!("Using original {CSC_PATH}: could not allocate JNI string");
                }
                fallback()
            }
        },
        None => fallback(),
    }
}

fn checked_csc_directory(directory: &std::path::Path) -> Option<&str> {
    if !csc::unified_disabled() {
        log::warn!("Using original {CSC_PATH}: mdc.unified is not confirmed false");
        return None;
    }

    let path = directory.join("cscfeature.xml");
    match csc::verify_file(&path) {
        Ok(bytes) => {
            log::info!(
                "Read and validated CSC file {} ({bytes} bytes)",
                path.display()
            );
            directory.to_str()
        }
        Err(reason) => {
            log::warn!("Using original {CSC_PATH}: {}: {reason}", path.display());
            None
        }
    }
}

pub fn install(
    api: &mut ZygiskApi<'_, V4>,
    env: &mut JNIEnv<'_>,
    properties: HashMap<String, String>,
    csc_override: Option<CscOverride>,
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
    let _ = OVERRIDES.set(Overrides { properties });
    if let Ok(mut pending) = PENDING_CSC.lock() {
        *pending = csc_override;
    }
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
