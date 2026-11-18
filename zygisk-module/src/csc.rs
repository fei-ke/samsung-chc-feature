use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

const MAX_XML: u64 = 2 * 1024 * 1024;

pub fn verify_file(path: &Path) -> Result<usize, String> {
    let file = OpenOptions::new()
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
    if metadata.len() > MAX_XML {
        return Err("file exceeds 2 MiB".into());
    }

    let mut xml = String::new();
    file.take(MAX_XML + 1)
        .read_to_string(&mut xml)
        .map_err(|err| format!("UTF-8 read failed: {err}"))?;
    if xml.len() as u64 > MAX_XML {
        return Err("file exceeds 2 MiB".into());
    }
    if !valid_xml(&xml) {
        return Err("invalid CSC XML header, encoding or FeatureSet".into());
    }
    Ok(xml.len())
}

fn valid_xml(xml: &str) -> bool {
    let Some(declaration) = xml.strip_prefix("<?xml") else {
        return false;
    };
    if !declaration.starts_with([' ', '\t', '\n', '\r']) {
        return false;
    }
    let Some((declaration, _)) = declaration.split_once("?>") else {
        return false;
    };
    // The Samsung loader honors the encoding declaration when it opens the file.
    if let Some((_, encoding)) = declaration.split_once("encoding") {
        let Some(value) = encoding.trim_start().strip_prefix('=') else {
            return false;
        };
        let value = value.trim_start();
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            return false;
        };
        let Some((encoding, _)) = value[1..].split_once(quote) else {
            return false;
        };
        if !encoding.eq_ignore_ascii_case("UTF-8") {
            return false;
        }
    }
    let Ok(document) = roxmltree::Document::parse(xml) else {
        return false;
    };
    document.descendants().any(|node| {
        node.has_tag_name("FeatureSet") && node.children().any(|child| child.is_element())
    })
}

pub fn unified_disabled() -> bool {
    let mut value = [0u8; 92];
    let len =
        unsafe { libc::__system_property_get(c"mdc.unified".as_ptr(), value.as_mut_ptr().cast()) };
    len == 5 && value[..5].eq_ignore_ascii_case(b"false")
}
