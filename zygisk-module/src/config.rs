use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    os::fd::{AsRawFd, FromRawFd, RawFd},
};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub spoof: HashMap<String, AppConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    pub process: Option<Vec<String>>,
    #[serde(default)]
    pub csc: bool,
    #[serde(default)]
    pub properties: HashMap<String, String>,
    #[serde(default)]
    pub build: HashMap<String, String>,
}

pub const CSC_PATH: &str = "mdc.system.path";

impl Config {
    pub fn read(module_dir: RawFd, log_read_failure: bool) -> Option<Self> {
        if module_dir < 0 {
            if log_read_failure {
                log::warn!("Zygisk did not provide the module directory");
            }
            return None;
        }
        // Zygisk transfers ownership of the module directory descriptor to the caller.
        let module_dir = unsafe { File::from_raw_fd(module_dir) };
        let fd = unsafe {
            libc::openat(
                module_dir.as_raw_fd(),
                c"config.yml".as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            if log_read_failure {
                log::warn!(
                    "Cannot open config.yml: {}",
                    std::io::Error::last_os_error()
                );
            }
            return None;
        }
        let file = unsafe { File::from_raw_fd(fd) };
        const MAX_CONFIG: u64 = 128 * 1024;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || metadata.len() > MAX_CONFIG {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAX_CONFIG + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 > MAX_CONFIG {
            return None;
        }
        serde_yaml::from_slice(&data)
            .map_err(|err| log::warn!("Invalid config.yml: {err}"))
            .ok()
    }

    pub fn select(mut self, package: &str, process: &str) -> Option<AppConfig> {
        let app = self.spoof.remove(package)?;
        if app
            .process
            .as_ref()
            .is_some_and(|names| !names.iter().any(|name| name == process))
        {
            return None;
        }
        if app.properties.contains_key(CSC_PATH)
            || (app.csc
                && ["mdc.unified", "mdc.omc.update_version"]
                    .iter()
                    .any(|key| app.properties.contains_key(*key)))
        {
            log::warn!("Invalid CSC property mapping for {package}");
            return None;
        }
        Some(app)
    }
}
