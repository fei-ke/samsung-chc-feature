use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

pub fn verify_file(path: &Path) -> Result<usize, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|err| format!("open failed: {err}"))?;
    let metadata = file
        .metadata()
        .map_err(|err| format!("stat failed: {err}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".into());
    }
    let mut xml = String::new();
    file.read_to_string(&mut xml)
        .map_err(|err| format!("UTF-8 read failed: {err}"))?;
    if parse_xml(&xml).is_none() {
        return Err("invalid CSC XML header, encoding or FeatureSet".into());
    }
    Ok(xml.len())
}

pub fn parse_xml(xml: &str) -> Option<roxmltree::Document<'_>> {
    let declaration = xml.strip_prefix("<?xml")?;
    if !declaration.starts_with([' ', '\t', '\n', '\r']) {
        return None;
    }
    let (declaration, _) = declaration.split_once("?>")?;
    // The Samsung loader honors the encoding declaration when it opens the file.
    if let Some((_, encoding)) = declaration.split_once("encoding") {
        let value = encoding.trim_start().strip_prefix('=')?;
        let value = value.trim_start();
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            return None;
        };
        let (encoding, _) = value[1..].split_once(quote)?;
        if !encoding.eq_ignore_ascii_case("UTF-8") {
            return None;
        }
    }
    let document = roxmltree::Document::parse(xml).ok()?;
    document
        .descendants()
        .any(|node| {
            node.has_tag_name("FeatureSet") && node.children().any(|child| child.is_element())
        })
        .then_some(document)
}

pub fn unified_disabled() -> bool {
    let mut value = [0u8; 92];
    let len =
        unsafe { libc::__system_property_get(c"mdc.unified".as_ptr(), value.as_mut_ptr().cast()) };
    len == 5 && value[..5].eq_ignore_ascii_case(b"false")
}
