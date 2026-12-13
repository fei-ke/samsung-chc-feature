use crate::config::default_enabled;
use serde::{de::Error as _, Deserialize};
use serde_yaml::Value;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct GlobalConfig {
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
    fn valid_entry(field: &str, key: &str, value: &str) -> bool {
        if field == "properties" {
            return !key.is_empty()
                && !key.starts_with(['-', '.'])
                && !key.ends_with('.')
                && !key.contains("..")
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-:@".contains(&b))
                && !value.contains('\0');
        }
        // Require a single XML element name, without interpreting attributes or markup.
        let tag = format!("<{key}/>");
        roxmltree::Document::parse(&tag).is_ok_and(|doc| doc.root_element().tag_name().name() == key)
            && value.chars().all(|c| matches!(c, '\t' | '\r' | '\n' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
    }

    // The editor reports errors before saving. At boot isolate hand-edited bad entries.
    fn check_entries(global: &mut Value, boot: bool) -> serde_yaml::Result<()> {
        for field in ["properties", "csc_features", "floating_features"] {
            let Some(table) = global.get_mut(field) else {
                continue;
            };
            let Some(map) = table.as_mapping_mut() else {
                if !boot {
                    return Err(serde_yaml::Error::custom(format!(
                        "global.{field} 应为映射"
                    )));
                }
                eprintln!("跳过无效的 global.{field}");
                *table = Value::Mapping(Default::default());
                continue;
            };
            let mut error = None;
            map.retain(|k, v| {
                if let (Some(key), Some(value)) = (k.as_str(), v.as_str()) {
                    if Self::valid_entry(field, key, value) {
                        return true;
                    }
                }
                let message = format!(
                    "global.{field} 中的键或值无效：{}",
                    k.as_str().unwrap_or("<非字符串>")
                );
                if boot {
                    eprintln!("跳过 {message}");
                } else {
                    error = Some(message);
                }
                false
            });
            if let Some(message) = error {
                return Err(serde_yaml::Error::custom(message));
            }
        }
        Ok(())
    }

    pub fn parse(data: &[u8], boot: bool) -> serde_yaml::Result<Option<Self>> {
        let mut root: Value = serde_yaml::from_slice(data)?;
        let Some(mut global) = root.as_mapping_mut().and_then(|map| map.remove("global")) else {
            return Ok(None);
        };
        if !global.is_mapping() {
            return Err(serde_yaml::Error::custom("global 应为映射"));
        }
        if boot && global.get("enabled").and_then(Value::as_bool) == Some(false) {
            return Ok(None);
        }
        global.apply_merge()?;
        if boot && global.get("enabled").and_then(Value::as_bool) == Some(false) {
            return Ok(None);
        }
        Self::check_entries(&mut global, boot)?;
        let cfg: Self = serde_yaml::from_value(global)?;
        Ok((!boot || cfg.enabled).then_some(cfg))
    }
}

#[cfg(test)]
mod tests {
    use super::GlobalConfig;
    use crate::config::Config;

    #[test]
    fn global_is_optional_and_independent_of_process_selection() {
        assert!(GlobalConfig::parse(b"spoof: {}", true).unwrap().is_none());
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
        let g = GlobalConfig::parse(yaml, false).unwrap().unwrap();
        assert!(GlobalConfig::parse(yaml, true).unwrap().is_none());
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
            "csc_features: {'bad name': x}",
            "properties: {--file: x}",
            "floating_features: {'x/><y': test}",
            "floating_features: {SEC_FLOATING_FEATURE_TEST: true}",
        ] {
            assert!(
                GlobalConfig::parse(
                    format!("global: {{{invalid}}}\nspoof: {{}}").as_bytes(),
                    false
                )
                .is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn boot_skips_bad_entries_and_keeps_unrelated_settings() {
        let yaml = br#"global:
  ignored: {x: y}
  properties: {--bad: bad, ro.ok: "yes"}
  csc_features: {bad: true, Calendar.mode: valid}
  floating_features: {a-b: "TRUE", "not a tag": invalid}
spoof: {app: {properties: {ro.ok: app}}}"#;
        let cfg = GlobalConfig::parse(yaml, true).unwrap().unwrap();
        assert_eq!(cfg.csc_features.len(), 1);
        assert_eq!(cfg.csc_features["Calendar.mode"], "valid");
        assert_eq!(cfg.floating_features.len(), 1);
        assert_eq!(cfg.floating_features["a-b"], "TRUE");
        assert_eq!(cfg.properties.len(), 1);
        assert_eq!(cfg.properties["ro.ok"], "yes");
        assert_eq!(
            Config::parse(yaml).unwrap().spoof["app"].properties["ro.ok"],
            "app"
        );
    }

    #[test]
    fn global_only_supports_unknown_fields_and_xml_names() {
        let data = "global: {custom: 42, csc_features: {测试.键: value}}".as_bytes();
        assert!(Config::parse(data).unwrap().spoof.is_empty());
        assert_eq!(
            GlobalConfig::parse(data, false)
                .unwrap()
                .unwrap()
                .csc_features["测试.键"],
            "value"
        );
    }
}
