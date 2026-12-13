mod config;
mod config_companion;
mod csc;
mod csc_decoder;
mod floating_feature;
mod generated_csc;
mod hook;

use config::Target;
use std::path::Path;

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
        init_logger();
        let Some(process) = read_jstring(&mut env, args.nice_name).filter(|name| !name.is_empty())
        else {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
            return;
        };
        // The Zygisk header defines jboolean*, while zygisk-api 0.0.2 declares
        // this slot as Option<&jint>. Read the nullable pointer and its byte.
        let child_zygote = unsafe {
            let flag = (&raw const args.is_child_zygote)
                .cast::<*const jboolean>()
                .read();
            !flag.is_null() && flag.read() != 0
        };
        let data_dir = read_jstring(&mut env, args.app_data_dir);
        let target = data_dir
            .as_deref()
            .and_then(|dir| Target::app(Path::new(dir), &process));
        if child_zygote || !target.is_some_and(|target| configure(&mut api, &mut env, target)) {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
        }
    }

    fn post_app_specialize<'a>(
        &self,
        _api: ZygiskApi<'a, V4>,
        mut env: JNIEnv<'a>,
        _args: &'a <V4 as ZygiskRaw<'_>>::AppSpecializeArgs,
    ) {
        activate(&mut env);
    }

    fn pre_server_specialize<'a>(
        &self,
        mut api: ZygiskApi<'a, V4>,
        mut env: JNIEnv<'a>,
        _args: &'a mut <V4 as ZygiskRaw<'_>>::ServerSpecializeArgs,
    ) {
        init_logger();
        if !configure(&mut api, &mut env, Target::server()) {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
        }
    }

    fn post_server_specialize<'a>(
        &self,
        _api: ZygiskApi<'a, V4>,
        mut env: JNIEnv<'a>,
        _args: &'a <V4 as ZygiskRaw<'_>>::ServerSpecializeArgs,
    ) {
        activate(&mut env);
    }
}

fn init_logger() {
    android_logger::init_once(
        Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("SamsungCscZygisk"),
    );
}

fn activate(env: &mut JNIEnv<'_>) {
    floating_feature::apply(env);
    if hook::activate_csc() {
        hook::reload_samsung_csc(env);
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

fn configure(api: &mut ZygiskApi<'_, V4>, env: &mut JNIEnv<'_>, target: Target<'_>) -> bool {
    let Target {
        package,
        process,
        csc_directory,
    } = target;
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
        Some(features) => match generated_csc::prepare(csc_directory, features) {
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
