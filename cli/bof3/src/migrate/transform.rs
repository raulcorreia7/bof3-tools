// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Schema v1 to v2 manifest transformation and deterministic stub generation.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Value as JsonValue, json};
use toml::Value as TomlValue;

const TARGET_SCHEMA: i64 = 2;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Kind of entry transformation recorded in a [`MigrationPlan`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    Migrated,
    Generated,
    Preserved,
    Removed,
}

impl ChangeKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Migrated => "~",
            Self::Generated => "+",
            Self::Preserved => "=",
            Self::Removed => "-",
        }
    }
}

/// One line item in a migration plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanItem {
    pub kind: ChangeKind,
    pub path: String,
    pub detail: String,
}

/// Result of migrating a pack or loose directory tree to `schema = 2`.
#[derive(Clone, Debug)]
pub struct MigrationPlan {
    pub source_schema: Option<i64>,
    pub entries: BTreeMap<String, Vec<u8>>,
    pub items: Vec<PlanItem>,
}

impl MigrationPlan {
    pub fn source_schema_label(&self) -> String {
        match self.source_schema {
            Some(version) => version.to_string(),
            None => "loose".into(),
        }
    }

    pub fn generated_count(&self) -> usize {
        self.items.iter().filter(|item| item.kind == ChangeKind::Generated).count()
    }

    pub fn removed_count(&self) -> usize {
        self.items.iter().filter(|item| item.kind == ChangeKind::Removed).count()
    }

    pub fn format_diff(&self) -> String {
        let mut out = String::new();
        for item in &self.items {
            let _ = writeln!(out, "  {} {} ({})", item.kind.tag(), item.path, item.detail);
        }
        out
    }
}

/// Migrates input entries (from a `.zip`, legacy `.pk4`, or loose folder) into a deterministic `schema = 2` tree.
pub fn migrate_entries(mut input: BTreeMap<String, Vec<u8>>, fallback_id: &str) -> crate::error::Result<MigrationPlan> {
    let mut output = BTreeMap::new();
    let mut items = Vec::new();

    let (source_schema, manifest_bytes, manifest_detail) = migrate_manifest(&mut input, fallback_id)?;
    output.insert("pack.toml".into(), manifest_bytes);
    items.push(PlanItem { kind: if source_schema.is_some() { ChangeKind::Migrated } else { ChangeKind::Generated }, path: "pack.toml".into(), detail: manifest_detail });
    if input.remove("mod.toml").is_some() {
        items.push(PlanItem { kind: ChangeKind::Removed, path: "mod.toml".into(), detail: "replaced by pack.toml".into() });
    }

    let mut legacy_data_toml = Vec::new();
    let mut sprite_pngs = Vec::new();
    for (path, bytes) in input {
        if is_legacy_data_toml(&path) {
            legacy_data_toml.push((path.clone(), bytes.clone()));
        }
        if is_loose_sprite_png(&path) {
            sprite_pngs.push((path.clone(), bytes.clone()));
        }
        output.insert(path.clone(), bytes);
        items.push(PlanItem { kind: ChangeKind::Preserved, path, detail: "unchanged".into() });
    }

    if !legacy_data_toml.is_empty() && !output.contains_key("data.luau") {
        let stub = generate_data_luau_stub(&legacy_data_toml)?;
        output.insert("data.luau".into(), stub.into_bytes());
        items.push(PlanItem { kind: ChangeKind::Generated, path: "data.luau".into(), detail: format!("generated --!strict stub from {} legacy data TOML file(s)", legacy_data_toml.len()) });
    }

    for (png_path, png_bytes) in sprite_pngs {
        let stub_path = sprite_stub_path(&png_path);
        let dir_sprite = match png_path.rfind('/') {
            Some(idx) => format!("{}/sprite.json", &png_path[..idx]),
            None => "sprite.json".into(),
        };
        if output.contains_key(&stub_path) || output.contains_key(&dir_sprite) {
            continue;
        }
        let (width, height) = parse_png_dimensions(&png_bytes).unwrap_or((0, 0));
        let stub_json = generate_sprite_stub_json(&png_path, width, height);
        output.insert(stub_path.clone(), stub_json.into_bytes());
        items.push(PlanItem { kind: ChangeKind::Generated, path: stub_path, detail: format!("generated sprite stub ({width}x{height})") });
    }

    items.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.detail.cmp(&b.detail)));
    Ok(MigrationPlan { source_schema, entries: output, items })
}

fn migrate_manifest(input: &mut BTreeMap<String, Vec<u8>>, fallback_id: &str) -> crate::error::Result<(Option<i64>, Vec<u8>, String)> {
    let (source_name, raw_bytes) = if let Some(bytes) = input.remove("pack.toml") {
        ("pack.toml", Some(bytes))
    } else if let Some(bytes) = input.get("mod.toml").cloned() {
        ("mod.toml", Some(bytes))
    } else {
        ("loose", None)
    };

    let Some(bytes) = raw_bytes else {
        let mut table = toml::map::Map::new();
        table.insert("schema".into(), TomlValue::Integer(TARGET_SCHEMA));
        table.insert("id".into(), TomlValue::String(fallback_id.into()));
        table.insert("name".into(), TomlValue::String(fallback_id.into()));
        table.insert("version".into(), TomlValue::String("0.1.0".into()));
        let rendered = render_canonical_manifest(&table)?;
        return Ok((None, rendered.into_bytes(), "synthesized schema = 2 manifest for loose folder".into()));
    };

    let text = std::str::from_utf8(&bytes).map_err(|err| crate::error::Error::Invalid(format!("{source_name} is not valid UTF-8: {err}")))?;
    let mut table: toml::Table = toml::from_str(text).map_err(|err| crate::error::Error::Invalid(format!("parse {source_name}: {err}")))?;
    let schema = match table.get("schema") {
        Some(TomlValue::Integer(v)) => *v,
        Some(other) => {
            return Err(crate::error::Error::Invalid(format!("{source_name}: schema must be an integer, found {}", other.type_str())));
        }
        None if source_name == "mod.toml" => 1,
        None => {
            return Err(crate::error::Error::Invalid(format!("{source_name}: missing integer 'schema' field")));
        }
    };
    if schema != 1 && schema != TARGET_SCHEMA {
        return Err(crate::error::Error::Invalid(format!("{source_name}: unsupported schema {schema} (expected 1 or 2)")));
    }

    table.insert("schema".into(), TomlValue::Integer(TARGET_SCHEMA));
    if !table.contains_key("id") {
        table.insert("id".into(), TomlValue::String(fallback_id.into()));
    }
    let rendered = render_canonical_manifest(&table)?;
    let detail = if schema == TARGET_SCHEMA { format!("normalized {source_name} (schema 2)") } else { format!("migrated {source_name} (schema {schema} -> 2)") };
    Ok((Some(schema), rendered.into_bytes(), detail))
}

fn render_canonical_manifest(table: &toml::Table) -> crate::error::Result<String> {
    const PRIORITY: &[&str] = &["schema", "id", "name", "version"];
    let mut ordered = toml::map::Map::new();
    for &key in PRIORITY {
        if let Some(value) = table.get(key) {
            ordered.insert(key.into(), value.clone());
        }
    }
    let mut rest: Vec<(&String, &TomlValue)> = table.iter().filter(|(k, _)| !PRIORITY.contains(&k.as_str())).collect();
    rest.sort_by_key(|(k, _)| *k);
    for (key, value) in rest {
        ordered.insert(key.clone(), value.clone());
    }
    let mut text = toml::to_string_pretty(&ordered).map_err(|err| crate::error::Error::Invalid(format!("serialize pack.toml: {err}")))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn is_legacy_data_toml(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if !lower.ends_with(".toml") {
        return false;
    }
    if matches!(lower.as_str(), "mod.toml" | "pack.toml" | "catalog.toml") {
        return false;
    }
    lower.starts_with("data/") || lower.starts_with("tables/")
}

fn is_loose_sprite_png(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if !lower.ends_with(".png") {
        return false;
    }
    lower.starts_with("sprites/") || lower.starts_with("textures/sprites/") || lower.starts_with("media/sprites/")
}

fn sprite_stub_path(png_path: &str) -> String {
    let stem = png_path.strip_suffix(".png").or_else(|| png_path.strip_suffix(".PNG")).unwrap_or(png_path);
    format!("{stem}.sprite.json")
}

/// Extracts `(width, height)` from a PNG IHDR chunk when valid.
pub fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || bytes[..8] != PNG_SIGNATURE {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

fn generate_data_luau_stub(sources: &[(String, Vec<u8>)]) -> crate::error::Result<String> {
    let mut out = String::new();
    out.push_str("--!strict\n");
    out.push_str("-- Auto-generated by `bof3 migrate` from legacy data TOML files.\n");
    out.push_str("-- Review and tighten table types before shipping.\n\n");
    out.push_str("local data: { [string]: any } = {\n");
    for (path, bytes) in sources {
        let text = std::str::from_utf8(bytes).map_err(|err| crate::error::Error::Invalid(format!("{path} is not valid UTF-8: {err}")))?;
        let table: toml::Table = toml::from_str(text).map_err(|err| crate::error::Error::Invalid(format!("parse {path}: {err}")))?;
        let _ = writeln!(out, "    [{}] = {{", quote_luau_string(path));
        write_toml_table_luau(&mut out, &table, 2);
        out.push_str("    },\n");
    }
    out.push_str("}\n\nreturn data\n");
    Ok(out)
}

fn write_toml_table_luau(out: &mut String, table: &toml::Table, indent: usize) {
    let pad = "    ".repeat(indent);
    let mut entries: Vec<(&String, &TomlValue)> = table.iter().collect();
    entries.sort_by_key(|(k, _)| *k);
    for (key, value) in entries {
        let formatted_key = format_luau_key(key);
        let rendered = format_toml_value_luau(value, indent);
        let _ = writeln!(out, "{pad}{formatted_key} = {rendered},");
    }
}

fn format_toml_value_luau(value: &TomlValue, indent: usize) -> String {
    match value {
        TomlValue::String(s) => quote_luau_string(s),
        TomlValue::Integer(i) => i.to_string(),
        TomlValue::Float(f) => format!("{f}"),
        TomlValue::Boolean(b) => b.to_string(),
        TomlValue::Datetime(dt) => quote_luau_string(&dt.to_string()),
        TomlValue::Array(items) => {
            if items.is_empty() {
                return "{}".into();
            }
            let rendered: Vec<String> = items.iter().map(|item| format_toml_value_luau(item, indent + 1)).collect();
            format!("{{ {} }}", rendered.join(", "))
        }
        TomlValue::Table(table) => {
            if table.is_empty() {
                return "{}".into();
            }
            let mut inner = String::from("{\n");
            write_toml_table_luau(&mut inner, table, indent + 1);
            let close_pad = "    ".repeat(indent);
            let _ = write!(inner, "{close_pad}}}");
            inner
        }
    }
}

fn format_luau_key(key: &str) -> String {
    let is_ident = !key.is_empty() && key.bytes().enumerate().all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()));
    if is_ident && !is_luau_keyword(key) { key.to_string() } else { format!("[{}]", quote_luau_string(key)) }
}

fn is_luau_keyword(word: &str) -> bool {
    matches!(
        word,
        "and" | "break" | "do" | "else" | "elseif" | "end" | "false" | "for" | "function" | "if" | "in" | "local" | "nil" | "not" | "or" | "repeat" | "return" | "then" | "true" | "until" | "while"
    )
}

fn quote_luau_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn generate_sprite_stub_json(sheet_path: &str, width: u32, height: u32) -> String {
    let value: JsonValue = json!({
        "schema": 1,
        "sheet": sheet_path,
        "cell_width": width,
        "cell_height": height,
        "clips": {},
        "palettes": []
    });
    let mut rendered = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
    rendered.push('\n');
    rendered
}
