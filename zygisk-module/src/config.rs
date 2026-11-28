use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Read,
    os::fd::{AsRawFd, FromRawFd, RawFd},
};

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config {
    pub spoof: HashMap<String, AppConfig>,
}

#[derive(Deserialize)]
pub struct AppConfig {
    pub process: Option<Vec<String>>,
    pub csc_features: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub properties: HashMap<String, String>,
    #[serde(default)]
    pub build: HashMap<String, String>,
}

pub const CSC_PATH: &str = "mdc.system.path";

impl Config {
    fn parse(data: &[u8]) -> serde_yaml::Result<Self> {
        let mut yaml: serde_yaml::Value = serde_yaml::from_slice(data)?;
        yaml.apply_merge()?;
        serde_yaml::from_value(yaml)
    }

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
        Self::parse(&data)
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
            || (app.csc_features.is_some()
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

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn app_merges_are_shallow_and_explicit_fields_win() {
        let yaml = r#"
shared: &app
  process: [main]
  csc_features: {Holiday: CHINA}
  properties: {shared: base}
  build: {MODEL: shared}
spoof:
  direct: *app
  local:
    process: null
    properties: {local: yes}
    <<: *app
    csc_features: {}
  clear:
    <<: *app
    process: []
    csc_features: null
"#;
        let config = Config::parse(yaml.as_bytes()).unwrap();
        let direct = &config.spoof["direct"];
        assert_eq!(direct.process.as_deref().unwrap(), ["main"]);
        assert_eq!(direct.properties["shared"], "base");
        let local = &config.spoof["local"];
        assert!(local.process.is_none());
        assert_eq!(local.properties.len(), 1);
        assert_eq!(local.properties["local"], "yes");
        assert!(local.csc_features.as_ref().unwrap().is_empty());
        assert_eq!(local.build["MODEL"], "shared");
        assert!(config.spoof["clear"].csc_features.is_none());
        assert!(config.select("clear", "main").is_none());
    }

    #[test]
    fn multiple_merge_sources_preserve_quoted_strings_and_source_priority() {
        let yaml = r#"
first: &first {flag: "true", code: "0x10", conflict: first, empty: ""}
second: &second {conflict: second, padded: "001", nullable: "null"}
spoof:
  app:
    properties:
      flag: "false"
      <<: [*first, *second]
      local: local
    build: {<<: [*first, *second]}
    csc_features: {<<: [*first, *second]}
"#;
        let config = Config::parse(yaml.as_bytes()).unwrap();
        let app = &config.spoof["app"];
        assert_eq!(app.properties["flag"], "false");
        assert_eq!(app.properties["local"], "local");
        assert_eq!(app.build["flag"], "true");
        for (key, value) in [
            ("code", "0x10"),
            ("conflict", "first"),
            ("padded", "001"),
            ("empty", ""),
            ("nullable", "null"),
        ] {
            assert_eq!(app.properties[key], value);
            assert_eq!(app.build[key], value);
            assert_eq!(app.csc_features.as_ref().unwrap()[key], value);
        }
    }

    #[test]
    fn invalid_merge_sources_reject_the_configuration() {
        for value in [
            "text",
            "null",
            "[{}, text]",
            "[[], {}]",
            "[{}, null]",
            "*missing",
        ] {
            for app in [
                format!("{{<<: {value}}}"),
                format!("{{properties: {{<<: {value}}}}}"),
            ] {
                let yaml = format!("spoof: {{app: {app}}}");
                assert!(Config::parse(yaml.as_bytes()).is_err(), "{yaml}");
            }
        }
    }

    #[test]
    fn string_fields_reject_non_string_yaml_values() {
        for value in ["true", "123", "0x10", "null", "~", ""] {
            let yaml = format!("spoof:\n  app:\n    properties:\n      example: {value}\n");
            assert!(Config::parse(yaml.as_bytes()).is_err(), "{yaml}");
        }
    }

    #[test]
    fn legacy_csc_is_ignored_without_affecting_known_fields() {
        let yaml = r#"
extra_metadata: example
spoof:
  com.example.legacy:
    csc: true
    properties:
      example.property: legacy
  com.example.generated:
    csc: false
    csc_features:
      CscFeature_Calendar_EnableLocalHolidayDisplay: CHINA
    properties:
      example.property: generated
"#;
        let legacy = Config::parse(yaml.as_bytes())
            .unwrap()
            .select("com.example.legacy", "com.example.legacy")
            .unwrap();
        assert!(legacy.csc_features.is_none());
        assert_eq!(legacy.properties["example.property"], "legacy");

        let generated = Config::parse(yaml.as_bytes())
            .unwrap()
            .select("com.example.generated", "com.example.generated")
            .unwrap();
        assert_eq!(generated.properties["example.property"], "generated");
        assert_eq!(
            generated.csc_features.unwrap()["CscFeature_Calendar_EnableLocalHolidayDisplay"],
            "CHINA"
        );
    }
}
