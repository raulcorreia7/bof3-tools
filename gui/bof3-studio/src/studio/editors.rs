//! Structured `schema = 1` mod editors with explicit retail diffing.
//!
//! Covers data table patches, localization catalogs, lighting/atmosphere overrides
//! (`media/materials/render.toml`), enemy scaling specs, and `--!strict` Luau script templates.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::workspace::WORKSPACE_SCHEMA;

/// One typed field edit targeting a record inside a game data table.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TableFieldEdit {
    pub record_id: String,
    pub field: String,
    pub retail_value: String,
    pub new_value: String,
}

/// Collection of non-destructive overrides for one named data table.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DataTablePatch {
    pub schema: u32,
    pub table: String,
    pub edits: Vec<TableFieldEdit>,
}

/// Retail-vs-mod diff entry for a data table field.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TableFieldDiff {
    pub record_id: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

impl DataTablePatch {
    pub fn new(table: impl Into<String>) -> Self {
        Self { schema: WORKSPACE_SCHEMA, table: table.into(), edits: Vec::new() }
    }

    pub fn set_field(&mut self, record_id: impl Into<String>, field: impl Into<String>, retail_value: impl Into<String>, new_value: impl Into<String>) {
        let record_id = record_id.into();
        let field = field.into();
        let edit = TableFieldEdit { record_id: record_id.clone(), field: field.clone(), retail_value: retail_value.into(), new_value: new_value.into() };
        if let Some(slot) = self.edits.iter_mut().find(|e| e.record_id == record_id && e.field == field) {
            *slot = edit;
        } else {
            self.edits.push(edit);
        }
    }

    pub fn diff_against_retail(&self) -> Vec<TableFieldDiff> {
        self.edits
            .iter()
            .filter(|e| e.retail_value != e.new_value)
            .map(|e| TableFieldDiff { record_id: e.record_id.clone(), field: e.field.clone(), before: e.retail_value.clone(), after: e.new_value.clone() })
            .collect()
    }

    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| format!("serialize data table patch: {e}"))
    }
}

/// Classification of a localization key comparison against the retail baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum L10nDiffKind {
    Added,
    Modified,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct L10nDiffEntry {
    pub section: String,
    pub key: String,
    pub kind: L10nDiffKind,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Unified `schema = 1` localization catalog supporting nested TOML tables.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LocalizationDoc {
    pub schema: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub strings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub game: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub master: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub area: BTreeMap<String, String>,
}

impl Default for LocalizationDoc {
    fn default() -> Self {
        Self { schema: WORKSPACE_SCHEMA, strings: BTreeMap::new(), game: BTreeMap::new(), master: BTreeMap::new(), area: BTreeMap::new() }
    }
}

impl LocalizationDoc {
    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| format!("serialize localization TOML: {e}"))
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        let doc: Self = toml::from_str(text).map_err(|e| format!("parse localization TOML: {e}"))?;
        if doc.schema != WORKSPACE_SCHEMA {
            return Err(format!("unsupported localization schema {}; expected {WORKSPACE_SCHEMA}", doc.schema));
        }
        Ok(doc)
    }

    pub fn diff_against(&self, retail: &Self) -> Vec<L10nDiffEntry> {
        let mut out = Vec::new();
        diff_map("strings", &retail.strings, &self.strings, &mut out);
        diff_map("game", &retail.game, &self.game, &mut out);
        diff_map("master", &retail.master, &self.master, &mut out);
        diff_map("area", &retail.area, &self.area, &mut out);
        out
    }
}

fn diff_map(section: &str, base: &BTreeMap<String, String>, current: &BTreeMap<String, String>, out: &mut Vec<L10nDiffEntry>) {
    let keys: BTreeSet<&String> = base.keys().chain(current.keys()).collect();
    for key in keys {
        match (base.get(key), current.get(key)) {
            (None, Some(after)) => out.push(L10nDiffEntry { section: section.into(), key: key.clone(), kind: L10nDiffKind::Added, before: None, after: Some(after.clone()) }),
            (Some(before), None) => out.push(L10nDiffEntry { section: section.into(), key: key.clone(), kind: L10nDiffKind::Missing, before: Some(before.clone()), after: None }),
            (Some(before), Some(after)) if before != after => {
                out.push(L10nDiffEntry { section: section.into(), key: key.clone(), kind: L10nDiffKind::Modified, before: Some(before.clone()), after: Some(after.clone()) })
            }
            _ => {}
        }
    }
}

/// Global or per-area atmosphere profile matching `media/materials/render.toml`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AtmosphereProfile {
    pub fog_density: f64,
    pub fog_color_rgb: [f64; 3],
    pub solar_azimuth_deg: f64,
    pub daylight_phase: f64,
    pub ao_strength: f64,
    pub rim_strength: f64,
    pub shadow_strength: f64,
    #[serde(default = "default_weather_kind")]
    pub weather_kind: String,
    #[serde(default)]
    pub weather_intensity: f64,
    #[serde(default = "default_wind_direction")]
    pub wind_direction_deg: f64,
    #[serde(default)]
    pub planar_reflection_strength: f64,
    #[serde(default = "default_reflection_roughness")]
    pub planar_reflection_roughness: f64,
    #[serde(default = "default_contact_shadow_strength")]
    pub contact_shadow_strength: f64,
    #[serde(default = "default_contact_shadow_radius")]
    pub contact_shadow_radius: f64,
}

fn default_weather_kind() -> String {
    "clear".to_string()
}

fn default_wind_direction() -> f64 {
    45.0
}

fn default_reflection_roughness() -> f64 {
    0.25
}

fn default_contact_shadow_strength() -> f64 {
    0.5
}

fn default_contact_shadow_radius() -> f64 {
    0.35
}

impl Default for AtmosphereProfile {
    fn default() -> Self {
        Self {
            fog_density: 0.0,
            fog_color_rgb: [0.65, 0.72, 0.85],
            solar_azimuth_deg: 135.0,
            daylight_phase: 0.5,
            ao_strength: 1.0,
            rim_strength: 1.0,
            shadow_strength: 1.0,
            weather_kind: default_weather_kind(),
            weather_intensity: 0.0,
            wind_direction_deg: default_wind_direction(),
            planar_reflection_strength: 0.0,
            planar_reflection_roughness: default_reflection_roughness(),
            contact_shadow_strength: default_contact_shadow_strength(),
            contact_shadow_radius: default_contact_shadow_radius(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PointLightDef {
    pub id: String,
    pub position: [f64; 3],
    pub color_rgb: [f64; 3],
    pub radius: f64,
    pub intensity: f64,
    pub flicker_hz: f64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpellLightRule {
    pub module_id: i32,
    pub allow_effect_light: bool,
}

/// Declarative lighting, atmosphere, and spell-exclusion document (`media/materials/render.toml`).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RenderOverridesDoc {
    pub schema: u32,
    pub atmosphere: AtmosphereProfile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<PointLightDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_rules: Vec<SpellLightRule>,
}

impl Default for RenderOverridesDoc {
    fn default() -> Self {
        Self { schema: WORKSPACE_SCHEMA, atmosphere: AtmosphereProfile::default(), lights: Vec::new(), spell_rules: Vec::new() }
    }
}

impl RenderOverridesDoc {
    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| format!("serialize render.toml: {e}"))
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        let doc: Self = toml::from_str(text).map_err(|e| format!("parse render.toml: {e}"))?;
        if doc.schema != WORKSPACE_SCHEMA {
            return Err(format!("unsupported render.toml schema {}; expected {WORKSPACE_SCHEMA}", doc.schema));
        }
        Ok(doc)
    }

    /// Returns human-readable differences against the default retail lighting profile.
    pub fn diff_against_default(&self) -> Vec<String> {
        let def = Self::default();
        let mut diffs = Vec::new();
        if (self.atmosphere.fog_density - def.atmosphere.fog_density).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.fog_density: {} -> {}", def.atmosphere.fog_density, self.atmosphere.fog_density));
        }
        if (self.atmosphere.ao_strength - def.atmosphere.ao_strength).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.ao_strength: {} -> {}", def.atmosphere.ao_strength, self.atmosphere.ao_strength));
        }
        if (self.atmosphere.rim_strength - def.atmosphere.rim_strength).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.rim_strength: {} -> {}", def.atmosphere.rim_strength, self.atmosphere.rim_strength));
        }
        if (self.atmosphere.shadow_strength - def.atmosphere.shadow_strength).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.shadow_strength: {} -> {}", def.atmosphere.shadow_strength, self.atmosphere.shadow_strength));
        }
        if self.atmosphere.weather_kind != def.atmosphere.weather_kind {
            diffs.push(format!("atmosphere.weather_kind: {} -> {}", def.atmosphere.weather_kind, self.atmosphere.weather_kind));
        }
        if (self.atmosphere.weather_intensity - def.atmosphere.weather_intensity).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.weather_intensity: {} -> {}", def.atmosphere.weather_intensity, self.atmosphere.weather_intensity));
        }
        if (self.atmosphere.planar_reflection_strength - def.atmosphere.planar_reflection_strength).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.planar_reflection_strength: {} -> {}", def.atmosphere.planar_reflection_strength, self.atmosphere.planar_reflection_strength));
        }
        if (self.atmosphere.contact_shadow_strength - def.atmosphere.contact_shadow_strength).abs() > f64::EPSILON {
            diffs.push(format!("atmosphere.contact_shadow_strength: {} -> {}", def.atmosphere.contact_shadow_strength, self.atmosphere.contact_shadow_strength));
        }
        if !self.lights.is_empty() {
            diffs.push(format!("lights: 0 -> {} point emitters", self.lights.len()));
        }
        if !self.spell_rules.is_empty() {
            diffs.push(format!("spell_rules: 0 -> {} overrides", self.spell_rules.len()));
        }
        diffs
    }
}

/// Uncapped modern floating-point enemy scaling specification (`schema = 1`).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EnemyScaleSpec {
    pub schema: u32,
    pub band_offset: i64,
    pub hp_scale: f64,
    pub ap_scale: f64,
    pub power_scale: f64,
    pub defense_scale: f64,
    pub agility_scale: f64,
    pub intelligence_scale: f64,
    pub exp_scale: f64,
}

impl Default for EnemyScaleSpec {
    fn default() -> Self {
        Self { schema: WORKSPACE_SCHEMA, band_offset: 0, hp_scale: 1.0, ap_scale: 1.0, power_scale: 1.0, defense_scale: 1.0, agility_scale: 1.0, intelligence_scale: 1.0, exp_scale: 1.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EnemyScaleDiff {
    pub field: String,
    pub retail: f64,
    pub custom: f64,
}

impl EnemyScaleSpec {
    pub fn diff_against_retail(&self) -> Vec<EnemyScaleDiff> {
        let base = Self::default();
        let pairs = [
            ("band_offset", base.band_offset as f64, self.band_offset as f64),
            ("hp_scale", base.hp_scale, self.hp_scale),
            ("ap_scale", base.ap_scale, self.ap_scale),
            ("power_scale", base.power_scale, self.power_scale),
            ("defense_scale", base.defense_scale, self.defense_scale),
            ("agility_scale", base.agility_scale, self.agility_scale),
            ("intelligence_scale", base.intelligence_scale, self.intelligence_scale),
            ("exp_scale", base.exp_scale, self.exp_scale),
        ];
        pairs.into_iter().filter(|(_, r, c)| (r - c).abs() > 1e-9).map(|(f, retail, custom)| EnemyScaleDiff { field: f.into(), retail, custom }).collect()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema != WORKSPACE_SCHEMA {
            return Err(format!("unsupported enemy scaling schema {}; expected {WORKSPACE_SCHEMA}", self.schema));
        }
        if !(-99..=99).contains(&self.band_offset) {
            return Err(format!("band_offset {} outside -99..=99", self.band_offset));
        }
        let checks = [
            ("hp_scale", self.hp_scale),
            ("ap_scale", self.ap_scale),
            ("power_scale", self.power_scale),
            ("defense_scale", self.defense_scale),
            ("agility_scale", self.agility_scale),
            ("intelligence_scale", self.intelligence_scale),
            ("exp_scale", self.exp_scale),
        ];
        for (name, val) in checks {
            if !val.is_finite() || val <= 0.0 || val > 1000.0 {
                return Err(format!("{name} ({val}) must be finite and within (0, 1000]"));
            }
        }
        Ok(())
    }

    pub fn to_toml(&self) -> Result<String, String> {
        self.validate()?;
        toml::to_string_pretty(self).map_err(|e| format!("serialize EnemyScaleSpec: {e}"))
    }
}

/// Lightweight offline validator for `--!strict` Luau scripts.
///
/// Checks the `--!strict` directive, balanced block keywords (`function`/`if`/`for`/`while`/`do`
/// vs `end`, `repeat` vs `until`), and balanced delimiters (`()`, `{}`, `[]`) outside comments and
/// quoted strings. Returns warnings on success or a descriptive syntax error.
pub fn validate_strict_luau(source: &str) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    let first_line = source.lines().next().unwrap_or("").trim();
    if first_line != "--!strict" {
        warnings.push("missing `--!strict` directive on line 1".to_string());
    }

    let mut paren = 0i32;
    let mut brace = 0i32;
    let mut bracket = 0i32;
    let mut block_depth = 0i32;
    let mut repeat_depth = 0i32;

    for (line_idx, raw_line) in source.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = strip_luau_comment(raw_line);
        let mut in_quote: Option<char> = None;
        let mut escaped = false;
        let mut word = String::new();

        let flush_word = |w: &mut String, bd: &mut i32, rd: &mut i32| -> Result<(), String> {
            if w.is_empty() {
                return Ok(());
            }
            match w.as_str() {
                "function" | "if" | "do" => *bd += 1,
                "repeat" => *rd += 1,
                "end" => {
                    *bd -= 1;
                    if *bd < 0 {
                        return Err(format!("line {line_no}: unexpected `end` with no open block"));
                    }
                }
                "until" => {
                    *rd -= 1;
                    if *rd < 0 {
                        return Err(format!("line {line_no}: unexpected `until` with no matching `repeat`"));
                    }
                }
                _ => {}
            }
            w.clear();
            Ok(())
        };

        for ch in line.chars() {
            if let Some(q) = in_quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    in_quote = None;
                }
                continue;
            }
            if ch == '"' || ch == '\'' {
                flush_word(&mut word, &mut block_depth, &mut repeat_depth)?;
                in_quote = Some(ch);
                continue;
            }
            if ch.is_ascii_alphanumeric() || ch == '_' {
                word.push(ch);
            } else {
                flush_word(&mut word, &mut block_depth, &mut repeat_depth)?;
                match ch {
                    '(' => paren += 1,
                    ')' => {
                        paren -= 1;
                        if paren < 0 {
                            return Err(format!("line {line_no}: unmatched `)`"));
                        }
                    }
                    '{' => brace += 1,
                    '}' => {
                        brace -= 1;
                        if brace < 0 {
                            return Err(format!("line {line_no}: unmatched `}}`"));
                        }
                    }
                    '[' => bracket += 1,
                    ']' => {
                        bracket -= 1;
                        if bracket < 0 {
                            return Err(format!("line {line_no}: unmatched `]`"));
                        }
                    }
                    _ => {}
                }
            }
        }
        flush_word(&mut word, &mut block_depth, &mut repeat_depth)?;
        if in_quote.is_some() {
            return Err(format!("line {line_no}: unterminated string literal"));
        }
    }

    if paren != 0 {
        return Err(format!("unbalanced parentheses (delta {paren})"));
    }
    if brace != 0 {
        return Err(format!("unbalanced braces (delta {brace})"));
    }
    if bracket != 0 {
        return Err(format!("unbalanced brackets (delta {bracket})"));
    }
    if block_depth != 0 {
        return Err(format!("unclosed block keyword (`end` delta {block_depth})"));
    }
    if repeat_depth != 0 {
        return Err(format!("unclosed `repeat` block (`until` delta {repeat_depth})"));
    }
    Ok(warnings)
}

fn strip_luau_comment(line: &str) -> &str {
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

/// Built-in `--!strict` Luau template generators for rapid mod scaffolding.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LuauTemplateKind {
    HookOverride,
    RenderLighting,
    EnemyScaling,
    DevStation,
}

/// Returns `(filename, strict_luau_source, retail_diff_summary)` for a template kind.
pub fn luau_template(kind: LuauTemplateKind, mod_id: &str) -> (&'static str, String, &'static str) {
    match kind {
        LuauTemplateKind::HookOverride => (
            "scripts/hook_override.luau",
            format!(
                "--!strict\n-- Hook override template for {mod_id}\n\nexport type HookContext = {{\n    value: number,\n}}\n\nlocal function apply_override(ctx: HookContext): number\n    return ctx.value\nend\n\nreturn apply_override\n"
            ),
            "+ adds custom hook override callback (retail behavior unchanged until edited)",
        ),
        LuauTemplateKind::RenderLighting => (
            "scripts/render_lighting.luau",
            format!(
                "--!strict\n-- Render atmosphere and spell lighting template for {mod_id}\n\nexport type LightingRule = {{\n    module_id: number,\n    allow_effect_light: boolean,\n}}\n\nlocal rules: {{ LightingRule }} = {{\n    {{ module_id = 1, allow_effect_light = false }},\n}}\n\nreturn rules\n"
            ),
            "+ overrides effect lighting per spell module id (retail enables default light)",
        ),
        LuauTemplateKind::EnemyScaling => (
            "scripts/enemy_scaling.luau",
            format!(
                "--!strict\n-- Uncapped enemy scaling template for {mod_id}\n\nexport type ScaleSpec = {{\n    hp_scale: number,\n    power_scale: number,\n    exp_scale: number,\n}}\n\nlocal spec: ScaleSpec = {{\n    hp_scale = 1.5,\n    power_scale = 1.2,\n    exp_scale = 1.5,\n}}\n\nreturn spec\n"
            ),
            "+ scales enemy hp/power/exp above 1.0x retail baseline",
        ),
        LuauTemplateKind::DevStation => (
            "scripts/dev_station.luau",
            format!(
                "--!strict\n-- Dev Room station registration template for {mod_id}\n\nexport type StationConfig = {{\n    id: string,\n    label: string,\n}}\n\nlocal station: StationConfig = {{\n    id = \"{mod_id}.station\",\n    label = \"Custom Station\",\n}}\n\nreturn station\n"
            ),
            "+ registers a custom testing pedestal inside the Dev Room",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_table_and_l10n_and_render_and_scaling_round_trip_with_diffs() {
        let mut table = DataTablePatch::new("enemies");
        table.set_field("goblin", "hp", "24", "48");
        table.set_field("goblin", "name", "Goblin", "Goblin");
        assert_eq!(table.diff_against_retail().len(), 1);
        assert!(table.to_toml().expect("toml").contains("goblin"));

        let mut retail_l10n = LocalizationDoc::default();
        retail_l10n.game.insert("game.item.herb".into(), "Herb".into());
        retail_l10n.game.insert("game.item.old".into(), "Old".into());
        let mut mod_l10n = LocalizationDoc::default();
        mod_l10n.game.insert("game.item.herb".into(), "Healing Herb".into());
        mod_l10n.game.insert("game.item.new".into(), "Elixir".into());
        let text = mod_l10n.to_toml().expect("l10n toml");
        assert_eq!(LocalizationDoc::from_toml(&text).expect("l10n parse"), mod_l10n);
        assert_eq!(mod_l10n.diff_against(&retail_l10n).len(), 3);

        let mut render = RenderOverridesDoc::default();
        render.atmosphere.fog_density = 0.25;
        render.spell_rules.push(SpellLightRule { module_id: 12, allow_effect_light: false });
        let rtoml = render.to_toml().expect("render toml");
        assert_eq!(RenderOverridesDoc::from_toml(&rtoml).expect("render parse"), render);
        assert_eq!(render.diff_against_default().len(), 2);

        let scale = EnemyScaleSpec { hp_scale: 2.5, exp_scale: 3.0, ..EnemyScaleSpec::default() };
        assert_eq!(scale.diff_against_retail().len(), 2);
        assert!(scale.to_toml().expect("scale toml").contains("2.5"));

        let (file, src, diff) = luau_template(LuauTemplateKind::RenderLighting, "demo.mod");
        assert!(file.ends_with(".luau"));
        assert!(src.starts_with("--!strict"));
        assert!(!diff.is_empty());
        assert!(validate_strict_luau(&src).expect("valid luau").is_empty());
        assert!(validate_strict_luau("local function broken()\n  return 1\n").is_err());
        assert!(validate_strict_luau("return { a = 1 ").is_err());
        assert!(EnemyScaleSpec { hp_scale: -1.0, ..EnemyScaleSpec::default() }.validate().is_err());

        // Backwards compatibility: older render.toml without weather/reflection fields parses cleanly.
        let legacy_toml = r#"
schema = 1

[atmosphere]
fog_density = 0.1
fog_color_rgb = [0.5, 0.5, 0.5]
solar_azimuth_deg = 120.0
daylight_phase = 0.5
ao_strength = 1.0
rim_strength = 1.0
shadow_strength = 1.0
"#;
        let parsed = RenderOverridesDoc::from_toml(legacy_toml).expect("legacy parse");
        assert_eq!(parsed.atmosphere.weather_kind, "clear");
        assert_eq!(parsed.atmosphere.planar_reflection_strength, 0.0);
        assert!((parsed.atmosphere.contact_shadow_strength - 0.5).abs() < f64::EPSILON);
    }
}
