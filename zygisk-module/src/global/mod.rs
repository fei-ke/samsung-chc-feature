mod csc_decoder;
mod xml;

use crate::{config::GlobalConfig, read, Config, Result, LIVE};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

const MODULE: &str = "/data/adb/modules/samsung-chc-feature";
const FLOATING: &str = "/system/etc/floating_feature.xml";
const FLOATING_OUTPUT: &str = "system/etc/floating_feature.xml";
const CSC_OUTPUT: &str = "global-cscfeature.xml";

fn getprop(name: &str) -> Result<String> {
    let out = Command::new("/system/bin/getprop").arg(name).output()?;
    if !out.status.success() {
        return Err(format!("读取 {name} 失败").into());
    }
    let value = String::from_utf8(out.stdout)?;
    Ok(value.strip_suffix('\n').unwrap_or(&value).to_owned())
}

fn csc_target(dir: &str) -> Result<PathBuf> {
    let path = Path::new(dir);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("无效的 mdc.system.path".into());
    }
    let target = path.join("cscfeature.xml").canonicalize()?;
    if !target.is_file() || target.file_name() != Some("cscfeature.xml".as_ref()) {
        return Err("无效的 CSC 文件".into());
    }
    Ok(target)
}

#[cfg(target_os = "android")]
fn copy_context(original: &Path, temp: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(original.as_os_str().as_bytes())?;
    let dest = CString::new(temp.as_os_str().as_bytes())?;
    let mut buf = [0u8; 512];
    let attr = c"security.selinux";
    // Both paths are NUL-terminated and the returned length is bounded by buf.len().
    unsafe {
        let len = libc::getxattr(
            source.as_ptr(),
            attr.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
        );
        if len <= 0
            || libc::setxattr(
                dest.as_ptr(),
                attr.as_ptr(),
                buf.as_ptr().cast(),
                len as usize,
                0,
            ) != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

fn publish(module: &Path, name: &str, original: &Path, xml: &str) -> Result<()> {
    // Keep incomplete files out of the automatically mounted system tree.
    let temp = module.join(format!(".global-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(xml.as_bytes())?;
        file.set_permissions(fs::Permissions::from_mode(
            fs::metadata(original)?.permissions().mode() & 0o777,
        ))?;
        file.sync_all()?;
        #[cfg(target_os = "android")]
        copy_context(original, &temp)?;
        fs::rename(&temp, module.join(name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn mount_csc(module: &Path, global: &GlobalConfig) -> Result<()> {
    let target = csc_target(&getprop("mdc.system.path")?)?;
    let unified = getprop("mdc.unified")?;
    let country = match unified.to_ascii_lowercase().as_str() {
        "false" => None,
        "true" => {
            let code = getprop("ro.csc.countryiso_code")?;
            if code.is_empty() {
                return Err("缺少 Unified CSC 区域".into());
            }
            Some(code)
        }
        _ => return Err("无法确定 mdc.unified".into()),
    };
    let xml = xml::csc(fs::read(&target)?, &global.csc_features, country.as_deref())?;
    publish(module, CSC_OUTPUT, &target, &xml)?;
    if !Command::new("/system/bin/mount")
        .args(["-o", "bind"])
        .arg(module.join(CSC_OUTPUT))
        .arg(&target)
        .status()?
        .success()
    {
        return Err(format!("无法挂载 {}", target.display()).into());
    }
    if fs::read(&target)? != xml.as_bytes() {
        return Err("CSC 挂载回读不一致".into());
    }
    println!("Mounted CSC at {}", target.display());
    Ok(())
}

fn prepare_floating(module: &Path, original: &Path, global: &GlobalConfig) -> Result<()> {
    let xml = xml::floating(&fs::read_to_string(original)?, &global.floating_features)?;
    publish(module, FLOATING_OUTPUT, original, &xml)
}

pub fn apply(dir: &Path) -> Result<()> {
    let module = Path::new(MODULE);
    let Some(global) = Config::parse(&read(&dir.join(LIVE))?)?
        .global
        .filter(|g| g.enabled)
    else {
        println!("Global overrides disabled");
        return Ok(());
    };
    println!(
        "Requested FloatingFeature={}, CSC={}, properties={}",
        global.floating_features.len(),
        global.csc_features.len(),
        global.properties.len()
    );
    let mut failed = false;
    if !global.floating_features.is_empty() {
        if let Err(err) = prepare_floating(module, Path::new(FLOATING), &global) {
            eprintln!("FloatingFeature: {err}");
            failed = true;
        }
    }
    if !global.csc_features.is_empty() {
        if let Err(err) = mount_csc(module, &global) {
            eprintln!("CSC: {err}");
            failed = true;
        }
    }
    for (key, value) in global.properties {
        // Never interpolate YAML into a shell command or write the persistent property store.
        let status = Command::new("resetprop")
            .args(["-n", "--", &key, &value])
            .status();
        if !status.is_ok_and(|s| s.success()) || getprop(&key).ok().as_ref() != Some(&value) {
            eprintln!("resetprop failed: {key}");
            failed = true;
        }
    }
    if failed {
        return Err("部分全局配置未生效".into());
    }
    Ok(())
}
