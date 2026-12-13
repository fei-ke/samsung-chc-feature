use crate::Result;
use roxmltree::{Document, Node};
use std::collections::HashMap;

pub fn floating(xml: &str, features: &HashMap<String, String>) -> Result<String> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if !root.has_tag_name("SecFloatingFeatureSet") {
        return Err("无法识别 FloatingFeature 根节点".into());
    }
    merge(xml, root, features)
}

pub fn csc(
    data: Vec<u8>,
    features: &HashMap<String, String>,
    country: Option<&str>,
) -> Result<String> {
    let xml = super::csc_decoder::decode(data)?;
    let doc = Document::parse(&xml)?;
    let mut sets = doc.descendants().filter(|node| {
        node.has_tag_name("FeatureSet")
            && node.attribute("countryISO").unwrap_or_default() == country.unwrap_or_default()
    });
    let set = sets.next().ok_or("未找到当前区域的 CSC FeatureSet")?;
    if sets.next().is_some() {
        return Err("当前区域有多个 CSC FeatureSet".into());
    }
    merge(&xml, set, features)
}

// Splice only the requested elements, keeping declarations, comments and other regions intact.
fn merge(xml: &str, set: Node<'_, '_>, features: &HashMap<String, String>) -> Result<String> {
    let mut pending: std::collections::BTreeMap<_, _> =
        features.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let range = set.range();
    let end = xml[range.clone()].rfind("</").ok_or("缺少特性表结束标签")? + range.start;
    let mut result = String::with_capacity(xml.len());
    let mut cursor = 0;
    for child in set.children().filter(|n| n.is_element()) {
        let name = child.tag_name().name();
        if !features.contains_key(name) {
            continue;
        }
        let value = pending
            .remove(name)
            .ok_or_else(|| format!("原厂文件含重复键：{name}"))?;
        let r = child.range();
        result.push_str(&xml[cursor..r.start]);
        write_feature(&mut result, name, value);
        cursor = r.end;
    }
    result.push_str(&xml[cursor..end]);
    for (name, value) in pending {
        write_feature(&mut result, name, value);
    }
    result.push_str(&xml[end..]);
    Document::parse(&result)?;
    Ok(result)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_preserves_bom_comments_and_escapes_text() {
        let src = "\u{feff}<?xml version=\"1.0\"?><SecFloatingFeatureSet><!--keep--><A>old</A><B>same</B></SecFloatingFeatureSet>";
        let out = floating(
            src,
            &HashMap::from([("A".into(), "<&>".into()), ("C".into(), "中文".into())]),
        )
        .unwrap();
        assert!(out.starts_with('\u{feff}'));
        assert!(out.contains("<!--keep--><A>&lt;&amp;&gt;</A><B>same</B><C>中文</C>"));
    }

    #[test]
    fn only_selected_country_changes() {
        let xml = br#"<?xml version="1.0"?><SamsungMobileFeature><FeatureSet><A>base</A></FeatureSet><FeatureSet countryISO="TW"><A>tw</A></FeatureSet><FeatureSet countryISO="HK"><A>hk</A></FeatureSet></SamsungMobileFeature>"#;
        let overrides = HashMap::from([("A".into(), "new".into())]);
        let tw = csc(xml.to_vec(), &overrides, Some("TW")).unwrap();
        assert_eq!(
            tw,
            std::str::from_utf8(xml).unwrap().replace(">tw<", ">new<")
        );
        let base = csc(xml.to_vec(), &overrides, None).unwrap();
        assert_eq!(
            base,
            std::str::from_utf8(xml).unwrap().replace(">base<", ">new<")
        );
        assert!(csc(xml.to_vec(), &overrides, Some("CN")).is_err());
    }

    #[test]
    fn reject_invalid_or_ambiguous_input() {
        let items = HashMap::from([("A".into(), "value".into())]);
        for text in [
            "<wrong/>",
            "<SecFloatingFeatureSet><A>1</A><A>2</A></SecFloatingFeatureSet>",
            "<broken>",
        ] {
            assert!(floating(text, &items).is_err());
        }
        assert!(csc(vec![0x2f, 0x27, 0], &items, None).is_err());
        assert!(csc(
            br#"<?xml version="1.0"?><root><FeatureSet/><FeatureSet/></root>"#.to_vec(),
            &items,
            None
        )
        .is_err());
    }

    #[test]
    #[ignore = "use CHC_FIXTURES with copies of both Samsung XML files"]
    fn device_files() {
        let dir = std::path::PathBuf::from(std::env::var("CHC_FIXTURES").unwrap());
        let ff = std::fs::read_to_string(dir.join("floating_feature.xml")).unwrap();
        let data = std::fs::read(dir.join("cscfeature.xml")).unwrap();
        let key = "SEC_FLOATING_FEATURE_COMMON_SUPPORT_BIXBY_TOUCH";
        let out = floating(&ff, &HashMap::from([(key.into(), "FALSE".into())])).unwrap();
        assert!(out.contains(&format!("<{key}>FALSE</{key}>")));
        let out = csc(
            data,
            &HashMap::from([
                (
                    "CscFeature_Calendar_EnableLocalHolidayDisplay".into(),
                    "CHINA".into(),
                ),
                ("CscFeature_Probe".into(), "1".into()),
            ]),
            None,
        )
        .unwrap();
        assert!(out.contains("<CscFeature_Calendar_EnableLocalHolidayDisplay>CHINA</CscFeature_Calendar_EnableLocalHolidayDisplay>"));
        assert!(out.contains("<CscFeature_Probe>1</CscFeature_Probe>"));
    }
}
