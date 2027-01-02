// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Full-game localization workbench helpers: textbox line-wrap preview and control-code validation.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const DEFAULT_TEXTBOX_COLS: usize = 32;
pub const DEFAULT_TEXTBOX_LINES: usize = 4;

const KNOWN_TAGS: &[&str] = &["wait", "nl", "pause", "clear", "end", "fast", "slow", "shake", "flash", "sfx", "color", "name", "item", "zenny", "num", "choice", "btn"];

/// One parsed control code found in a localization string.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ControlCode {
    pub raw: String,
    pub name: String,
    pub known: bool,
}

/// Validation and textbox preview result for one localized string.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct L10nValidationReport {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub pages: Vec<Vec<String>>,
    pub max_line_len: usize,
    pub control_codes: Vec<String>,
}

/// Validates `{...}` control codes, placeholder parity against `baseline`, and BoF3 textbox wrapping.
pub fn validate_and_preview_text(text: &str, baseline: Option<&str>, max_cols: usize, max_lines: usize) -> L10nValidationReport {
    let cols = max_cols.clamp(12, 64);
    let lines_per_page = max_lines.clamp(1, 8);
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut codes = Vec::new();
    let mut tokens_for_check = BTreeSet::new();

    // Parse `{tag}` or `{tag:arg}` tokens and detect unmatched braces.
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut body = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '}' {
                    closed = true;
                    break;
                }
                if inner == '{' {
                    errors.push("nested '{' inside control code".to_string());
                    break;
                }
                body.push(inner);
            }
            if !closed {
                errors.push("unclosed '{' control code".to_string());
            } else if body.trim().is_empty() {
                errors.push("empty '{}' control code".to_string());
            } else {
                let name = body.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
                let raw = format!("{{{body}}}");
                if !KNOWN_TAGS.contains(&name.as_str()) {
                    warnings.push(format!("unknown control code {raw}"));
                }
                if !matches!(name.as_str(), "nl" | "wait" | "pause" | "clear" | "fast" | "slow") {
                    tokens_for_check.insert(raw.clone());
                }
                codes.push(raw);
            }
        } else if ch == '}' {
            errors.push("unexpected closing '}' without matching '{'".to_string());
        }
    }

    if let Some(base) = baseline {
        let base_tokens = extract_subst_tokens(base);
        for tok in &base_tokens {
            if !tokens_for_check.contains(tok) {
                warnings.push(format!("missing placeholder {tok} present in baseline"));
            }
        }
    }

    let pages = wrap_textbox_pages(text, cols, lines_per_page);
    let max_line_len = pages.iter().flat_map(|p| p.iter()).map(|l| l.chars().count()).max().unwrap_or(0);
    if max_line_len > cols {
        warnings.push(format!("line exceeds textbox width ({max_line_len} > {cols} cols)"));
    }
    if pages.len() > 1 {
        warnings.push(format!("spans {} textbox pages ({lines_per_page} lines/page)", pages.len()));
    }

    L10nValidationReport { valid: errors.is_empty(), errors, warnings, pages, max_line_len, control_codes: codes }
}

fn extract_subst_tokens(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        let body = &after[..end];
        let name = body.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        if !matches!(name.as_str(), "nl" | "wait" | "pause" | "clear" | "fast" | "slow") && !body.trim().is_empty() {
            out.insert(format!("{{{body}}}"));
        }
        rest = &after[end + 1..];
    }
    out
}

/// Wraps text into pages of `max_lines` lines capped at `max_cols` visible characters.
/// Treats `{nl}` as a newline and `{wait}`/`{clear}` as a page break.
pub fn wrap_textbox_pages(text: &str, max_cols: usize, max_lines: usize) -> Vec<Vec<String>> {
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut page: Vec<String> = Vec::new();
    let mut line = String::new();

    let flush_line = |page: &mut Vec<String>, line: &mut String, pages: &mut Vec<Vec<String>>| {
        page.push(std::mem::take(line));
        if page.len() >= max_lines {
            pages.push(std::mem::take(page));
        }
    };

    let flush_page = |page: &mut Vec<String>, line: &mut String, pages: &mut Vec<Vec<String>>| {
        if !line.is_empty() || page.is_empty() {
            page.push(std::mem::take(line));
        }
        if !page.is_empty() {
            pages.push(std::mem::take(page));
        }
    };

    // Replace literal newlines and control tags with sentinel markers for clean word wrap.
    let normalized = text.replace('\r', "").replace('\n', " \x1eNL\x1e ");
    let mut rendered = String::with_capacity(normalized.len());
    let mut rest = normalized.as_str();
    while let Some(s) = rest.find('{') {
        rendered.push_str(&rest[..s]);
        if let Some(e) = rest[s + 1..].find('}') {
            let body = &rest[s + 1..s + 1 + e];
            let tag = body.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
            match tag.as_str() {
                "nl" => rendered.push_str(" \x1eNL\x1e "),
                "wait" | "clear" => rendered.push_str(" \x1ePG\x1e "),
                "name" => {
                    let who = body.split_once(':').map(|(_, v)| v).unwrap_or("Ryu");
                    rendered.push_str(who);
                }
                "item" => {
                    let item = body.split_once(':').map(|(_, v)| v).unwrap_or("Herb");
                    rendered.push_str(item);
                }
                "zenny" => rendered.push_str("1200"),
                _ => {}
            }
            rest = &rest[s + 1 + e + 1..];
        } else {
            rendered.push_str(&rest[s..]);
            rest = "";
        }
    }
    rendered.push_str(rest);

    for word in rendered.split_whitespace() {
        if word == "\x1eNL\x1e" {
            flush_line(&mut page, &mut line, &mut pages);
            continue;
        }
        if word == "\x1ePG\x1e" {
            flush_page(&mut page, &mut line, &mut pages);
            continue;
        }
        let wlen = word.chars().count();
        let llen = line.chars().count();
        if llen == 0 {
            line.push_str(word);
        } else if llen + 1 + wlen <= max_cols {
            line.push(' ');
            line.push_str(word);
        } else {
            flush_line(&mut page, &mut line, &mut pages);
            line.push_str(word);
        }
    }

    if !line.is_empty() {
        page.push(line);
    }
    if !page.is_empty() {
        pages.push(page);
    }
    if pages.is_empty() {
        pages.push(vec![String::new()]);
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_control_codes_and_wraps_pages() {
        let ok = validate_and_preview_text("Hello {name:Ryu}!{wait}Watch out past the cedar woods.", Some("Hi {name:Ryu}!"), 24, 2);
        assert!(ok.valid);
        assert_eq!(ok.pages.len(), 2);
        assert!(ok.control_codes.contains(&"{wait}".to_string()));
        assert!(ok.warnings.iter().any(|w| w.contains("pages")));

        let bad = validate_and_preview_text("Broken {wait text", None, 32, 4);
        assert!(!bad.valid);
        assert!(!bad.errors.is_empty());

        let missing = validate_and_preview_text("No name here", Some("Hello {name:Ryu}"), 32, 4);
        assert!(missing.valid);
        assert!(missing.warnings.iter().any(|w| w.contains("{name:Ryu}")));
    }
}
