// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Offline structural well-formedness and `nav-*` focus target validator for `.rml` UI screens.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Navigation focus attribute names verified against declared element IDs.
const NAV_ATTRS: [&str; 4] = ["nav-up", "nav-down", "nav-left", "nav-right"];
/// Reserved focus keywords that do not reference an element ID.
const NAV_KEYWORDS: [&str; 3] = ["auto", "none", "self"];

/// Result of structurally validating an `.rml` UI screen document.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RmlValidationReport {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub element_count: usize,
    pub element_ids: Vec<String>,
    pub nav_targets: Vec<String>,
}

/// Validates `.rml` XML-like well-formedness and checks `nav-*` focus target integrity.
pub fn validate_rml(source: &str) -> RmlValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut nav_refs: Vec<(String, String)> = Vec::new();
    let mut element_count = 0usize;

    let bytes = source.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if source[i..].starts_with("<!--") {
            if let Some(end) = source[i + 4..].find("-->") {
                i += 4 + end + 3;
                continue;
            }
            errors.push("unterminated XML comment".into());
            break;
        }
        if source[i..].starts_with("<?") || source[i..].starts_with("<!") {
            if let Some(end) = source[i..].find('>') {
                i += end + 1;
                continue;
            }
            errors.push("unterminated declaration tag".into());
            break;
        }
        let Some(tag_end_rel) = find_tag_close(&source[i + 1..]) else {
            errors.push("unterminated element tag".into());
            break;
        };
        let raw_tag = source[i + 1..i + 1 + tag_end_rel].trim();
        i += 1 + tag_end_rel + 1;

        if raw_tag.is_empty() {
            errors.push("empty tag `<>`".into());
            continue;
        }
        if let Some(closing) = raw_tag.strip_prefix('/') {
            let name = closing.trim().to_ascii_lowercase();
            match stack.pop() {
                Some(open) if open == name => {}
                Some(open) => errors.push(format!("mismatched closing tag </{name}>; expected </{open}>")),
                None => errors.push(format!("unexpected closing tag </{name}>")),
            }
            continue;
        }

        let self_closing = raw_tag.ends_with('/');
        let inner = if self_closing { raw_tag[..raw_tag.len() - 1].trim() } else { raw_tag };
        let (name_raw, attrs_raw) = match inner.find(|c: char| c.is_ascii_whitespace()) {
            Some(pos) => (&inner[..pos], &inner[pos..]),
            None => (inner, ""),
        };
        let tag_name = name_raw.to_ascii_lowercase();
        if tag_name.is_empty() || !tag_name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')) {
            errors.push(format!("invalid element name: {tag_name:?}"));
            continue;
        }
        element_count += 1;
        for (k, v) in parse_attributes(attrs_raw, &mut errors) {
            let key = k.to_ascii_lowercase();
            if key == "id" && !v.is_empty() {
                if !ids.insert(v.clone()) {
                    warnings.push(format!("duplicate element id {v:?}"));
                }
            } else if NAV_ATTRS.contains(&key.as_str()) && !v.is_empty() {
                nav_refs.push((key, v));
            }
        }
        if !self_closing {
            stack.push(tag_name);
        }
    }

    for unclosed in stack.into_iter().rev() {
        errors.push(format!("unclosed element <{unclosed}>"));
    }
    if element_count == 0 {
        errors.push("document contains no RML elements".into());
    }

    let mut nav_targets = Vec::new();
    for (attr, target) in nav_refs {
        nav_targets.push(target.clone());
        if !NAV_KEYWORDS.contains(&target.as_str()) && !ids.contains(&target) {
            errors.push(format!("{attr}={target:?} does not match any declared element id"));
        }
    }

    RmlValidationReport { valid: errors.is_empty(), errors, warnings, element_count, element_ids: ids.into_iter().collect(), nav_targets }
}

fn find_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(idx);
        }
    }
    None
}

fn parse_attributes(raw: &str, errors: &mut Vec<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let k_start = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '-' | '_' | ':')) {
            i += 1;
        }
        let key: String = chars[k_start..i].iter().collect();
        while i < chars.len() && chars[i].is_ascii_whitespace() {
            i += 1;
        }
        if key.is_empty() {
            i += 1;
            continue;
        }
        if i >= chars.len() || chars[i] != '=' {
            out.push((key, String::new()));
            continue;
        }
        i += 1;
        while i < chars.len() && chars[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= chars.len() || (chars[i] != '"' && chars[i] != '\'') {
            errors.push(format!("attribute {key} requires a quoted value"));
            continue;
        }
        let q = chars[i];
        i += 1;
        let v_start = i;
        while i < chars.len() && chars[i] != q {
            i += 1;
        }
        if i >= chars.len() {
            errors.push(format!("unterminated quote for attribute {key}"));
            break;
        }
        let val: String = chars[v_start..i].iter().collect();
        i += 1;
        out.push((key, val));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rml_validator_checks_structure_and_nav_focus() {
        let good = r#"<rml><body id="root"><button id="ok" nav-down="cancel">OK</button><button id="cancel" nav-up="ok" nav-left="none"/></body></rml>"#;
        let report = validate_rml(good);
        assert!(report.valid, "{:?}", report.errors);
        assert_eq!(report.element_count, 4);
        assert_eq!(report.nav_targets.len(), 3);

        let bad_nav = r#"<rml><body><button id="a" nav-right="missing_id">A</button></body></rml>"#;
        let report = validate_rml(bad_nav);
        assert!(!report.valid);
        assert!(report.errors.iter().any(|e| e.contains("missing_id")));

        let unclosed = r#"<rml><body><div id="x"><span></body></rml>"#;
        assert!(!validate_rml(unclosed).valid);
    }
}
