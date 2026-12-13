mod config;
mod config_companion;
mod csc;
mod csc_decoder;
mod floating_feature;
mod generated_csc;
mod hook;

use std::path::{Component, Path};

use android_logger::Config;
use jni::{objects::JString, sys::jboolean, JNIEnv};
use zygisk_api::{
    api::{v4::ZygiskOption, ZygiskApi, V4},
    raw::ZygiskRaw,
    register_companion, register_module, ZygiskModule,
};

#[derive(Default)]
struct SamsungCscModule;

impl ZygiskModule for SamsungCscModule {
    type Api = V4;

    fn pre_app_specialize<'a>(
        &self,
        mut api: ZygiskApi<'a, V4>,
        mut env: JNIEnv<'a>,
        args: &'a mut <V4 as ZygiskRaw<'_>>::AppSpecializeArgs,
    ) {
        android_logger::init_once(
            Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("SamsungCscZygisk"),
        );

        let Some(process) = read_jstring(&mut env, args.nice_name).filter(|name| !name.is_empty())
        else {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
            return;
        };
        let uid = *args.uid;
        // The Zygisk header defines jboolean*, while zygisk-api 0.0.2 declares
        // this slot as Option<&jint>. Read the nullable pointer and its byte.
        let child_zygote = unsafe {
            let flag = (&raw const args.is_child_zygote)
                .cast::<*const jboolean>()
                .read();
            !flag.is_null() && flag.read() != 0
        };
        if !(10_000..=19_999).contains(&(uid % 100_000))
            || child_zygote
            || !configure(&mut api, &mut env, args.app_data_dir, &process)
        {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
        }
    }

    fn post_app_specialize<'a>(
        &self,
        _api: ZygiskApi<'a, V4>,
        mut env: JNIEnv<'a>,
        _args: &'a <V4 as ZygiskRaw<'_>>::AppSpecializeArgs,
    ) {
        floating_feature::apply(&mut env);
        if hook::activate_csc() {
            hook::reload_samsung_csc(&mut env);
        }
    }

    fn pre_server_specialize<'a>(
        &self,
        mut api: ZygiskApi<'a, V4>,
        _env: JNIEnv<'a>,
        _args: &'a mut <V4 as ZygiskRaw<'_>>::ServerSpecializeArgs,
    ) {
        api.set_option(ZygiskOption::DlCloseModuleLibrary);
    }
}

fn read_jstring(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    if value.is_null() {
        return None;
    }
    match env.get_string(value) {
        Ok(value) => Some(value.into()),
        Err(_) => {
            let _ = env.exception_clear();
            None
        }
    }
}

fn configure(
    api: &mut ZygiskApi<'_, V4>,
    env: &mut JNIEnv<'_>,
    app_data_dir: &JString<'_>,
    process: &str,
) -> bool {
    let Some(app_data_dir) = read_jstring(env, app_data_dir) else {
        return false;
    };
    let data_dir = Path::new(&app_data_dir);
    if !data_dir.is_absolute()
        || data_dir
            .components()
            .any(|part| part == Component::ParentDir)
    {
        return false;
    }
    let Some(package) = data_dir.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(config) = config_companion::read(api) else {
        return false;
    };
    let Some(app) = config.select(package, process) else {
        return false;
    };

    log::info!(
        "Matched {package} ({process}), CSC enabled: {}",
        app.csc_features.is_some()
    );
    let csc_override = match app.csc_features {
        Some(features) => match generated_csc::prepare(data_dir, features) {
            Ok(override_file) => Some(override_file),
            Err(reason) => {
                log::warn!("Using factory CSC for {package} ({process}): {reason}");
                None
            }
        },
        None => None,
    };
    let needs_hook = csc_override.is_some() || !app.properties.is_empty();
    let hooked = needs_hook && hook::install(api, env, app.properties, csc_override);
    hook::hook_build(env, app.build);
    if hooked {
        log::info!("Installed SystemProperties hook for {package} ({process})");
    } else if needs_hook {
        log::warn!("Failed to install SystemProperties hook for {package} ({process})");
    } else {
        log::info!("No SystemProperties hook needed for {package} ({process})");
    }
    let pending_floating = floating_feature::prepare(app.floating_features);
    hooked || pending_floating
}

register_module!(SamsungCscModule);
register_companion!(config_companion::serve);
