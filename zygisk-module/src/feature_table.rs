use std::{collections::HashMap, sync::Mutex};

use jni::{objects::JValue, JNIEnv};

type Values = HashMap<String, String>;

struct Pending {
    floating: Values,
    csc: Values,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

pub fn prepare(floating: Values, csc: Values) -> bool {
    if floating.is_empty() && csc.is_empty() {
        return false;
    }
    let Ok(mut pending) = PENDING.lock() else {
        log::warn!("Could not stage feature overrides");
        return false;
    };
    *pending = Some(Pending { floating, csc });
    true
}

pub fn apply(env: &mut JNIEnv<'_>) {
    let Some(pending) = PENDING.lock().ok().and_then(|mut pending| pending.take()) else {
        return;
    };
    apply_table(env, "SemFloatingFeature", pending.floating);
    apply_table(env, "SemCscFeature", pending.csc);
}

fn apply_table(env: &mut JNIEnv<'_>, name: &str, features: Values) {
    let Some(first) = features.keys().next() else {
        return;
    };
    let class_name = format!("com/samsung/android/feature/{name}");
    let result = env.with_local_frame(12, |env| {
        let class = env.find_class(&class_name)?;
        let instance = env
            .call_static_method(class, "getInstance", format!("()L{class_name};"), &[])?
            .l()?;

        // A normal CSC query lets Samsung refresh a stale inherited table before we write.
        if name == "SemCscFeature" {
            let key = env.new_string(first)?;
            env.call_method(
                &instance,
                "getString",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&key)],
            )?;
        }
        let table = env
            .get_field(&instance, "mFeatureList", "Ljava/util/Hashtable;")?
            .l()?;
        for (key, value) in &features {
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
        // Verify after all writes so a clear during an earlier query cannot go unnoticed.
        let mut verified = 0;
        for (key, value) in &features {
            let matches = env.with_local_frame(8, |env| {
                let tag = env.new_string(key)?;
                let actual = env
                    .call_method(
                        &instance,
                        "getString",
                        "(Ljava/lang/String;)Ljava/lang/String;",
                        &[JValue::Object(&tag)],
                    )?
                    .l()?;
                let expected = env.new_string(value)?;
                env.call_method(
                    &expected,
                    "equals",
                    "(Ljava/lang/Object;)Z",
                    &[JValue::Object(&actual)],
                )?
                .z()
            })?;
            if matches {
                verified += 1;
            } else {
                log::warn!("{name} readback mismatch for {key}");
            }
        }
        Ok::<_, jni::errors::Error>(verified)
    });
    match result {
        Ok(count) => log::info!("{name}: verified {count}/{} overrides", features.len()),
        Err(err) => {
            let _ = env.exception_clear();
            log::warn!("Could not finish {name} overrides: {err}");
        }
    }
}
