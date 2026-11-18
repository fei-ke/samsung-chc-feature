use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use zygisk_api::api::{ZygiskApi, V4};

use crate::{csc, csc_companion, csc_decoder};

pub struct CscOverride {
    directory: PathBuf,
    xml: String,
}

impl CscOverride {
    pub fn publish(self) -> Result<PathBuf, String> {
        write_file(&self.directory, &self.xml)?;
        log::info!(
            "Generated CSC file {} ({} bytes)",
            self.directory.join("cscfeature.xml").display(),
            self.xml.len()
        );
        Ok(self.directory)
    }
}

pub fn prepare(
    api: &mut ZygiskApi<'_, V4>,
    data_dir: &Path,
    features: BTreeMap<String, String>,
) -> Result<CscOverride, String> {
    if !csc::unified_disabled() {
        return Err("mdc.unified is not confirmed false".into());
    }
    if features.is_empty() {
        return Err("csc_features is empty".into());
    }
    let factory = csc_companion::read(api)?;
    let xml = csc_decoder::decode(factory)
        .map_err(|err| format!("could not decode factory CSC: {err}"))?;
    let xml = merge_features(&xml, features)?;
    Ok(CscOverride {
        directory: data_dir.join("files/csc-generated"),
        xml,
    })
}

fn merge_features(xml: &str, mut features: BTreeMap<String, String>) -> Result<String, String> {
    let document = csc::parse_xml(xml).ok_or("invalid factory CSC XML")?;
    for key in features.keys() {
        if !key.starts_with("CscFeature_")
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(format!("invalid CSC feature name: {key}"));
        }
    }
    let mut sets = document
        .descendants()
        .filter(|node| node.has_tag_name("FeatureSet"));
    let set = sets.next().ok_or("factory CSC has no FeatureSet")?;
    if sets.next().is_some() || set.tag_name().namespace().is_some() {
        return Err("factory CSC has an unsupported FeatureSet layout".into());
    }
    let close = xml[set.range()]
        .rfind("</")
        .ok_or("factory FeatureSet has no closing tag")?
        + set.range().start;
    let mut merged = String::with_capacity(xml.len());
    let mut cursor = 0;
    let mut replaced = std::collections::HashSet::new();
    for child in set.children().filter(|node| node.is_element()) {
        let name = child.tag_name().name();
        if replaced.contains(name) {
            return Err(format!("duplicate feature in factory CSC: {name}"));
        }
        if let Some(value) = features.remove(name) {
            let range = child.range();
            merged.push_str(&xml[cursor..range.start]);
            write_feature(&mut merged, name, &value);
            cursor = range.end;
            replaced.insert(name);
        }
    }
    merged.push_str(&xml[cursor..close]);
    for (name, value) in features {
        write_feature(&mut merged, &name, &value);
    }
    merged.push_str(&xml[close..]);
    if csc::parse_xml(&merged).is_none() {
        return Err("generated CSC XML is invalid".into());
    }
    Ok(merged)
}

fn write_feature(xml: &mut String, name: &str, value: &str) {
    xml.push('<');
    xml.push_str(name);
    xml.push('>');
    for ch in value.chars() {
        match ch {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '\r' => xml.push_str("&#13;"),
            _ => xml.push(ch),
        }
    }
    xml.push_str("</");
    xml.push_str(name);
    xml.push('>');
}

fn write_file(directory: &Path, xml: &str) -> Result<(), String> {
    let files = directory
        .parent()
        .ok_or("invalid generated CSC directory")?;
    for path in [files, directory] {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if !fs::symlink_metadata(path)
                    .map_err(|err| err.to_string())?
                    .is_dir()
                {
                    return Err(format!("{} is not a directory", path.display()));
                }
            }
            Err(err) => return Err(format!("could not create {}: {err}", path.display())),
        }
    }
    let temp = directory.join(format!(".cscfeature.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|err| format!("could not create {}: {err}", temp.display()))?;
    let result = file
        .write_all(xml.as_bytes())
        .and_then(|()| fs::rename(&temp, directory.join("cscfeature.xml")));
    if let Err(err) = result {
        let _ = fs::remove_file(&temp);
        return Err(format!("could not publish generated CSC file: {err}"));
    }
    Ok(())
}
