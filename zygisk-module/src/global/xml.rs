use crate::Result;
use roxmltree::{Document, Node};
use std::collections::HashMap;

pub fn floating(xml: &str, features: &HashMap<String, String>) -> Result<String> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if !root.has_tag_name("SecFloatingFeatureSet") {
        return Err("无法识别 FloatingFeature 根节点".into());
    }
    merge(xml, &[root], features)
}

pub fn csc(
    data: Vec<u8>,
    features: &HashMap<String, String>,
    country: Option<&str>,
) -> Result<String> {
    let xml = super::csc_decoder::decode(data)?;
    let doc = Document::parse(&xml)?;
    let sets_for = |region: &str| {
        doc.descendants()
            .filter(|node| {
                node.has_tag_name("FeatureSet")
                    && node.attribute("countryISO").unwrap_or_default() == region
            })
            .collect::<Vec<_>>()
    };
    let mut sets = sets_for(country.unwrap_or_default());
    if sets.is_empty() && country.is_some() {
        sets = sets_for("");
    }
    if sets.is_empty() {
        return Err("未找到当前区域或默认 CSC FeatureSet".into());
    }
    merge(&xml, &sets, features)
}

fn line_indent(xml: &str, pos: usize) -> Option<&str> {
    let line = xml[..pos].rsplit('\n').next()?;
    line.bytes()
        .all(|c| matches!(c, b' ' | b'\t'))
        .then_some(line)
}

// Splice in document order so all offsets refer to the original XML.
fn merge(xml: &str, sets: &[Node<'_, '_>], features: &HashMap<String, String>) -> Result<String> {
    let newline = if xml.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = String::with_capacity(xml.len());
    let mut cursor = 0;
    for set in sets {
        let range = set.range();
        if range.start < cursor {
            return Err("不支持嵌套的 CSC FeatureSet".into());
        }
        let mut pending: std::collections::BTreeMap<_, _> =
            features.iter().map(|(k, v)| (k.as_str(), v)).collect();
        for child in set.children().filter(|n| n.is_element()) {
            let name = child.tag_name().name();
            let Some(value) = features.get(name) else {
                continue;
            };
            pending.remove(name);
            let r = child.range();
            result.push_str(&xml[cursor..r.start]);
            write_feature(&mut result, name, value);
            cursor = r.end;
        }
        if !pending.is_empty() {
            let outer = line_indent(xml, range.start).unwrap_or("");
            let fallback = format!("{outer}    ");
            let indent = set
                .children()
                .filter(|n| n.is_element())
                .find_map(|n| line_indent(xml, n.range().start))
                .unwrap_or(&fallback);
            let empty = xml[range.clone()].ends_with("/>");
            let end = if empty {
                range.end - 2
            } else {
                range.start + xml[range.clone()].rfind("</").ok_or("缺少特性表结束标签")?
            };
            let closing_indent = line_indent(xml, end).unwrap_or(outer);
            if empty {
                result.push_str(&xml[cursor..end]);
                result.push('>');
            } else {
                result.push_str(xml[cursor..end].trim_end_matches([' ', '\t']));
            }
            if !result.ends_with('\n') {
                result.push_str(newline);
            }
            for (name, value) in pending {
                result.push_str(indent);
                write_feature(&mut result, name, value);
                result.push_str(newline);
            }
            result.push_str(closing_indent);
            if empty {
                result.push_str("</");
                result.push_str(set.tag_name().name());
                result.push('>');
            } else {
                result.push_str(&xml[end..range.end]);
            }
        } else {
            result.push_str(&xml[cursor..range.end]);
        }
        cursor = range.end;
    }
    result.push_str(&xml[cursor..]);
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
        assert!(out.contains("<!--keep--><A>&lt;&amp;&gt;</A><B>same</B>\n    <C>中文</C>\n"));
    }

    #[test]
    fn only_selected_country_changes() {
        let xml = br#"<?xml version="1.0"?><SamsungMobileFeature><FeatureSet><A>base</A></FeatureSet><FeatureSet countryISO="TW"><A>tw</A><A>tw</A></FeatureSet><FeatureSet countryISO="HK"><A>hk</A></FeatureSet></SamsungMobileFeature>"#;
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
        assert_eq!(csc(xml.to_vec(), &overrides, Some("CN")).unwrap(), base);
    }

    #[test]
    fn replace_all_matching_nodes_and_append_missing_keys_once() {
        let src = "<SecFloatingFeatureSet><A>1</A><B>x</B><A>2</A><B>y</B></SecFloatingFeatureSet>";
        let items = HashMap::from([("A".into(), "new".into()), ("C".into(), "added".into())]);
        assert_eq!(
            floating(src, &items).unwrap(),
            "<SecFloatingFeatureSet><A>new</A><B>x</B><A>new</A><B>y</B>\n    <C>added</C>\n</SecFloatingFeatureSet>"
        );
    }

    #[test]
    fn reject_invalid_or_ambiguous_input() {
        let items = HashMap::from([("A".into(), "value".into())]);
        for text in ["<wrong/>", "<broken>"] {
            assert!(floating(text, &items).is_err());
        }
        assert!(csc(vec![0x2f, 0x27, 0], &items, None).is_err());
        assert!(csc(
            b"<root><FeatureSet countryISO='HK'/></root>".to_vec(),
            &items,
            Some("TW")
        )
        .is_err());
    }

    #[test]
    fn all_matching_sets_and_empty_sets_accept_new_keys() {
        let xml = "\u{feff}  \n<root><FeatureSet/><FeatureSet><A>old</A></FeatureSet></root>";
        let out = csc(
            xml.as_bytes().to_vec(),
            &HashMap::from([("A".into(), "new".into())]),
            None,
        )
        .unwrap();
        assert!(out.starts_with("<?xml "));
        assert_eq!(out.matches("<A>new</A>").count(), 2);
    }

    #[test]
    fn append_inherits_crlf_and_tabs() {
        let xml = "<SecFloatingFeatureSet>\r\n\t<A>x</A>\r\n</SecFloatingFeatureSet>\r\n";
        let items = HashMap::from([("B".into(), "y".into()), ("C".into(), "z".into())]);
        let out = floating(xml, &items).unwrap();
        assert_eq!(
            out,
            xml.replace(
                "</SecFloatingFeatureSet>",
                "\t<B>y</B>\r\n\t<C>z</C>\r\n</SecFloatingFeatureSet>"
            )
        );
        assert_eq!(floating(&out, &items).unwrap(), out);
    }

    #[test]
    #[ignore = "use CHC_FIXTURES with copies of both Samsung XML files"]
    fn device_files() {
        let dir = std::path::PathBuf::from(std::env::var("CHC_FIXTURES").unwrap());
        let ff = std::fs::read_to_string(dir.join("floating_feature.xml")).unwrap();
        let data = std::fs::read(dir.join("cscfeature.xml")).unwrap();
        let key = "SEC_FLOATING_FEATURE_COMMON_SUPPORT_BIXBY_TOUCH";
        let out = floating(
            &ff,
            &HashMap::from([
                (key.into(), "FALSE".into()),
                ("Probe.A".into(), "one".into()),
                ("Probe.B".into(), "two".into()),
            ]),
        )
        .unwrap();
        assert!(out.contains("\n    <Probe.A>one</Probe.A>\n    <Probe.B>two</Probe.B>\n"));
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
