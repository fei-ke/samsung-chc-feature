use std::{collections::HashMap, sync::Mutex};

use jni::{objects::JValue, JNIEnv};

static PENDING: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

pub fn prepare(features: HashMap<String, String>) -> bool {
    if features.is_empty() {
        return false;
    }
    let Ok(mut pending) = PENDING.lock() else {
        log::warn!("Could not stage FloatingFeature overrides");
        return false;
    };
    *pending = Some(features);
    true
}

pub fn apply(env: &mut JNIEnv<'_>) {
    let Some(features) = PENDING.lock().ok().and_then(|mut pending| pending.take()) else {
        return;
    };
    let result = env.with_local_frame(8, |env| {
        let class = env.find_class("com/samsung/android/feature/SemFloatingFeature")?;
        let instance = env
            .call_static_method(
                class,
                "getInstance",
                "()Lcom/samsung/android/feature/SemFloatingFeature;",
                &[],
            )?
            .l()?;
        // Keep the factory table and let Samsung's getters perform type conversion.
        let table = env
            .get_field(&instance, "mFeatureList", "Ljava/util/Hashtable;")?
            .l()?;
        for (key, value) in &features {
            // put returns the previous value. Release it and the strings on every iteration.
            env.with_local_frame(8, |env| {
                let key = env.new_string(key)?;
                let value = env.new_string(value)?;
                env.call_method(
                    &table,
                    "put",
                    "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    &[JValue::Object(&key), JValue::Object(&value)],
                )?;
                Ok::<(), jni::errors::Error>(())
            })?;
        }
        Ok::<(), jni::errors::Error>(())
    });
    match result {
        Ok(()) => log::info!("Applied {} FloatingFeature overrides", features.len()),
        Err(err) => {
            let _ = env.exception_clear();
            log::warn!("Could not finish FloatingFeature overrides: {err}");
        }
    }
}
