use std::{
    collections::HashMap,
    path::{Component, Path},
};

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config {
    pub global: Option<GlobalConfig>,
    pub spoof: HashMap<String, AppConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalConfig {
    #[allow(dead_code)] // Only the boot helper applies global overrides.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub properties: HashMap<String, String>,
    #[serde(default)]
    pub floating_features: HashMap<String, String>,
    #[serde(default)]
    pub csc_features: HashMap<String, String>,
}

impl GlobalConfig {
    fn validate(&self) -> Result<(), String> {
        for (map, prefix) in [
            (&self.csc_features, "CscFeature_"),
            (&self.floating_features, "SEC_FLOATING_FEATURE_"),
        ] {
            for (key, value) in map {
                if !key.starts_with(prefix)
                    || key.len() == prefix.len()
                    || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || value
                        .chars()
                        .any(|c| c < ' ' && !matches!(c, '\r' | '\n' | '\t'))
                {
                    return Err(format!("无效的全局特性键或值：{key}"));
                }
            }
        }
        for (key, value) in &self.properties {
            if key.is_empty()
                || key.starts_with(['-', '.'])
                || key.ends_with('.')
                || key.contains("..")
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-:@".contains(&b))
                || value.contains('\0')
            {
                return Err(format!("无效的全局系统属性：{key}"));
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub process: Option<Vec<String>>,
    pub csc_features: Option<HashMap<String, String>>,
    #[serde(default)]
    pub floating_features: HashMap<String, String>,
    #[serde(default)]
    pub properties: HashMap<String, String>,
    #[serde(default)]
    pub build: HashMap<String, String>,
}

fn default_enabled() -> bool {
    true
}

pub const MAX_CONFIG: usize = 128 * 1024;

pub struct Target<'a> {
    pub package: &'a str,
    pub process: &'a str,
}

impl<'a> Target<'a> {
    pub fn app(data_dir: &'a Path, process: &'a str) -> Option<Self> {
        if !data_dir.is_absolute()
            || data_dir
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return None;
        }
        let package = data_dir.file_name()?.to_str()?;
        // The framework configuration belongs exclusively to the server callback.
        if package == "android" {
            return None;
        }
        Some(Self { package, process })
    }

    pub fn server() -> Self {
        Self {
            package: "android",
            process: "system_server",
        }
    }
}

impl Config {
    pub fn parse(data: &[u8]) -> serde_yaml::Result<Self> {
        let mut yaml: serde_yaml::Value = serde_yaml::from_slice(data)?;
        yaml.apply_merge()?;
        let config: Self = serde_yaml::from_value(yaml)?;
        if let Some(global) = &config.global {
            global
                .validate()
                .map_err(<serde_yaml::Error as serde::de::Error>::custom)?;
        }
        Ok(config)
    }

    pub fn select(mut self, package: &str, process: &str) -> Option<AppConfig> {
        let app = self.spoof.remove(package)?;
        if !app.enabled {
            return None;
        }
        if app
            .process
            .as_ref()
            .is_some_and(|names| !names.iter().any(|name| name == process))
        {
            return None;
        }
        Some(app)
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Path, Target};

    #[test]
    fn global_is_optional_and_independent_of_process_selection() {
        assert!(Config::parse(b"spoof: {}").unwrap().global.is_none());
        let yaml = br#"base: &base {ro.test: "true"}
global:
  enabled: false
  properties: *base
  csc_features: {CscFeature_Test: "42"}
  floating_features: {SEC_FLOATING_FEATURE_TEST: "TRUE"}
spoof:
  app:
    properties: {<<: *base, ro.test: "false"}"#;
        let cfg = Config::parse(yaml).unwrap();
        let g = cfg.global.as_ref().unwrap();
        assert!(!g.enabled);
        assert_eq!(g.properties["ro.test"], "true");
        assert_eq!(g.csc_features["CscFeature_Test"], "42");
        assert_eq!(g.floating_features["SEC_FLOATING_FEATURE_TEST"], "TRUE");
        assert_eq!(
            cfg.select("app", "app").unwrap().properties["ro.test"],
            "false"
        );
        for invalid in [
            "enabled: 1",
            "build: {}",
            "process: []",
            "properties: {--file: x}",
            "csc_features: {x: test}",
            "floating_features: {SEC_FLOATING_FEATURE_TEST: true}",
        ] {
            assert!(
                Config::parse(format!("global: {{{invalid}}}\nspoof: {{}}").as_bytes()).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn csc_accepts_explicit_mdc_properties() {
        let yaml = br#"spoof:
  app:
    properties:
      mdc.system.path: /example
      mdc.omc.update_version: "1"
      mdc.unified: "true"
    csc_features: {CscFeature_Test: "value"}
"#;
        let app = Config::parse(yaml).unwrap().select("app", "app").unwrap();
        assert_eq!(app.properties.len(), 3);
        assert_eq!(app.csc_features.unwrap()["CscFeature_Test"], "value");
    }

    #[test]
    fn system_apps_and_framework_are_separate_targets() {
        let yaml = br#"spoof:
  android:
    process: [system_server]
    properties: {example: server}
    floating_features: {flag: "true"}
    build: {MODEL: demo}
    csc_features: {CscFeature_Test: "1"}
  com.android.settings:
    properties: {example: settings}
"#;
        let select = |target: &Target<'_>| {
            Config::parse(yaml)
                .unwrap()
                .select(target.package, target.process)
                .unwrap()
        };
        let server = Target::server();
        let app = select(&server);
        assert_eq!(app.properties["example"], "server");
        assert_eq!(app.floating_features["flag"], "true");
        assert_eq!(app.build["MODEL"], "demo");
        assert_eq!(app.csc_features.unwrap()["CscFeature_Test"], "1");
        let path = Path::new("/data/user_de/0/com.android.settings");
        let settings = Target::app(path, "com.android.settings").unwrap();
        assert_eq!(select(&settings).properties["example"], "settings");
        assert!(Target::app(Path::new("/data/user/0/android"), "android").is_none());
        assert!(Target::app(Path::new("/data/../com.android.settings"), "x").is_none());
        for fields in ["enabled: false", "process: []", "process: [android]"] {
            let yaml = format!("spoof: {{android: {{{fields}}}}}");
            assert!(Config::parse(yaml.as_bytes())
                .unwrap()
                .select(server.package, server.process)
                .is_none());
        }
    }

    #[test]
    fn enabled_gates_process_selection_per_app() {
        let yaml = br#"
spoof:
  default: {}
  disabled: {enabled: false, process: [main], properties: {key: value}}
  active: {enabled: true, process: [main]}
"#;
        let matches = |package, process| {
            Config::parse(yaml)
                .unwrap()
                .select(package, process)
                .is_some()
        };
        assert!(matches("default", "remote"));
        assert!(!matches("disabled", "main"));
        assert!(matches("active", "main"));
        assert!(!matches("active", "remote"));
    }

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
    floating_features: {<<: [*first, *second]}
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
            assert_eq!(app.floating_features[key], value);
            assert_eq!(app.csc_features.as_ref().unwrap()[key], value);
        }
    }

    #[test]
    fn floating_features_only_follow_process_selection() {
        let yaml = br#"spoof:
  app:
    process: ["app:remote"]
    floating_features: {flag: "true", count: "42"}
  disabled:
    enabled: false
    floating_features: {flag: "true"}
"#;
        let config = || Config::parse(yaml).unwrap();
        assert!(config().select("app", "app").is_none());
        assert!(config().select("disabled", "disabled").is_none());
        let app = config().select("app", "app:remote").unwrap();
        assert_eq!(app.floating_features["flag"], "true");
        assert_eq!(app.floating_features["count"], "42");
        assert!(app.properties.is_empty() && app.csc_features.is_none());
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
            for field in ["properties", "floating_features", "csc_features"] {
                let yaml = format!("spoof:\n  app:\n    {field}:\n      example: {value}\n");
                assert!(Config::parse(yaml.as_bytes()).is_err(), "{yaml}");
            }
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
