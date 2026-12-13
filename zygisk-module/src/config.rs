use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config {
    pub spoof: HashMap<String, AppConfig>,
}

#[derive(Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub process: Option<Vec<String>>,
    pub csc_features: Option<BTreeMap<String, String>>,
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
pub const CSC_PATH: &str = "mdc.system.path";

impl Config {
    pub fn parse(data: &[u8]) -> serde_yaml::Result<Self> {
        let mut yaml: serde_yaml::Value = serde_yaml::from_slice(data)?;
        yaml.apply_merge()?;
        serde_yaml::from_value(yaml)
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
            for field in ["properties", "floating_features"] {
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
