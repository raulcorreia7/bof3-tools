//! Typed modern replacement and new-content substitution registry.
//!
//! Allows Studio to replace any legacy asset by string ID or author brand-new content with zero
//! legacy ceilings across textures/PBR, sprites/rigs/3D meshes/particles, audio/video, UI screens
//! and themes (`.rml`/`.rcss`), and unbounded `--!strict` Luau prototypes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use serde::{Deserialize, Serialize};

use crate::pack::is_forbidden_release_entry;
use crate::workspace::{Workspace, sha256_hex};

pub use super::substitution_kinds::{FallbackChain, PbrCompanions, SubstitutionKind, detect_companion_channel, validate_format_for_kind};
use super::substitution_kinds::{empty_meta, normalize_safe_path, validate_string_id};

/// Canonical schema version for the modern substitution manifest.
pub const SUBSTITUTIONS_SCHEMA: u32 = 2;
/// Relative filename storing the cached substitution registry inside a workspace.
pub const SUBSTITUTIONS_FILE: &str = "substitutions.json";

/// One typed replacement or brand-new content entry in the substitution registry.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SubstitutionEntry {
    pub id: String,
    pub kind: SubstitutionKind,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    pub format: String,
    pub sha256: String,
    pub bytes: u64,
    #[serde(default)]
    pub companions: PbrCompanions,
    #[serde(default)]
    pub fallback: FallbackChain,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meta: BTreeMap<String, String>,
}

impl SubstitutionEntry {
    /// Constructs a validated entry by computing digest metadata directly from `bytes`.
    pub fn from_bytes(id: impl Into<String>, kind: SubstitutionKind, path: impl Into<String>, replaces: Option<String>, bytes: &[u8]) -> Result<Self, String> {
        let id = id.into();
        let path = normalize_safe_path(&path.into())?;
        let format = validate_format_for_kind(kind, &path)?;
        let entry = Self {
            id,
            kind,
            path: path.clone(),
            replaces,
            format,
            sha256: sha256_hex(bytes),
            bytes: bytes.len() as u64,
            companions: PbrCompanions::default(),
            fallback: FallbackChain { preferred: path, fallbacks: Vec::new() },
            meta: empty_meta(),
        };
        entry.validate()?;
        Ok(entry)
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_string_id(&self.id)?;
        let normalized = normalize_safe_path(&self.path)?;
        if is_forbidden_release_entry(&normalized) {
            return Err(format!("forbidden release asset path: {normalized}"));
        }
        let expected_ext = validate_format_for_kind(self.kind, &normalized)?;
        if !self.format.eq_ignore_ascii_case(&expected_ext) {
            return Err(format!("format {:?} does not match path extension {:?}", self.format, expected_ext));
        }
        if let Some(rep) = &self.replaces
            && rep.trim().is_empty()
        {
            return Err("replaces target cannot be empty".into());
        }
        for companion in self.companions.iter_paths() {
            let safe = normalize_safe_path(companion)?;
            if is_forbidden_release_entry(&safe) {
                return Err(format!("forbidden companion asset path: {safe}"));
            }
        }
        for fb in &self.fallback.fallbacks {
            let _ = normalize_safe_path(fb)?;
        }
        Ok(())
    }
}

/// Persistent typed registry mapping string IDs to modern asset substitutions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SubstitutionRegistry {
    pub schema: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, SubstitutionEntry>,
}

impl Default for SubstitutionRegistry {
    fn default() -> Self {
        Self { schema: SUBSTITUTIONS_SCHEMA, entries: BTreeMap::new() }
    }
}

impl SubstitutionRegistry {
    /// Registers or updates a validated substitution entry.
    pub fn register(&mut self, entry: SubstitutionEntry) -> Result<(), String> {
        entry.validate()?;
        self.entries.insert(entry.id.clone(), entry);
        Ok(())
    }

    /// Removes a substitution by string ID. Returns `true` if it existed.
    pub fn remove(&mut self, id: &str) -> bool {
        self.entries.remove(id).is_some()
    }

    pub fn get(&self, id: &str) -> Option<&SubstitutionEntry> {
        self.entries.get(id)
    }

    /// Lists entries, optionally filtered by kind, in deterministic sorted ID order.
    pub fn list(&self, kind: Option<SubstitutionKind>) -> Vec<&SubstitutionEntry> {
        self.entries.values().filter(|entry| kind.is_none_or(|k| entry.kind == k)).collect()
    }

    /// Returns sorted unique legacy asset IDs targeted by active substitutions.
    pub fn replaces_list(&self) -> Vec<String> {
        let unique: BTreeSet<String> = self.entries.values().filter_map(|e| e.replaces.clone()).collect();
        unique.into_iter().collect()
    }

    /// Persists the substitution manifest atomically to `<workspace>/substitutions.json`.
    pub fn save_to_workspace(&self, ws: &Workspace) -> Result<(), String> {
        let target = ws.root.join(SUBSTITUTIONS_FILE);
        let tmp = ws.root.join("substitutions.json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("serialize {SUBSTITUTIONS_FILE}: {e}"))?;
        fs::write(&tmp, text).map_err(|e| format!("write tmp {SUBSTITUTIONS_FILE}: {e}"))?;
        fs::rename(&tmp, &target).map_err(|e| format!("replace {SUBSTITUTIONS_FILE}: {e}"))
    }

    /// Loads `<workspace>/substitutions.json`, returning an empty registry when absent.
    pub fn load_from_workspace(ws: &Workspace) -> Result<Self, String> {
        let path = ws.root.join(SUBSTITUTIONS_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path).map_err(|e| format!("read {SUBSTITUTIONS_FILE}: {e}"))?;
        let reg: Self = serde_json::from_str(&raw).map_err(|e| format!("parse {SUBSTITUTIONS_FILE}: {e}"))?;
        if reg.schema != SUBSTITUTIONS_SCHEMA {
            return Err(format!("unsupported substitutions schema {}; expected {SUBSTITUTIONS_SCHEMA}", reg.schema));
        }
        Ok(reg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_accepts_all_modern_kinds_and_rejects_bad_inputs() {
        let samples = [
            ("tex.hero", SubstitutionKind::Texture, "textures/hero.ktx2"),
            ("tex.hero_png", SubstitutionKind::Texture, "textures/hero.png"),
            ("tex.hero_webp", SubstitutionKind::Texture, "textures/hero.webp"),
            ("tex.hero_qoi", SubstitutionKind::Texture, "textures/hero.qoi"),
            ("spr.hero", SubstitutionKind::Sprite, "sprites/hero.sprite.json"),
            ("rig.hero", SubstitutionKind::Rig2d, "rigs/hero.json"),
            ("mesh.arena", SubstitutionKind::Mesh3d, "meshes/arena.glb"),
            ("vfx.fire", SubstitutionKind::Particle, "particles/fire.json"),
            ("sfx.hit", SubstitutionKind::Audio, "audio/hit.opus"),
            ("bgm.town", SubstitutionKind::Audio, "audio/town.flac"),
            ("vid.intro", SubstitutionKind::Video, "video/intro.webm"),
            ("ui.hud", SubstitutionKind::UiScreen, "ui/hud.rml"),
            ("ui.theme", SubstitutionKind::UiTheme, "ui/theme.rcss"),
            ("luau.affix", SubstitutionKind::LuauPrototype, "scripts/affix.luau"),
        ];
        let mut reg = SubstitutionRegistry::default();
        for (id, kind, path) in samples {
            let entry = SubstitutionEntry::from_bytes(id, kind, path, Some(format!("legacy.{id}")), b"data").expect("valid entry");
            reg.register(entry).expect("register");
        }
        assert_eq!(reg.entries.len(), samples.len());
        assert_eq!(reg.list(Some(SubstitutionKind::Texture)).len(), 4);
        assert_eq!(reg.replaces_list().len(), samples.len());
        assert_eq!(detect_companion_channel("textures/hero_n.png"), Some("normal"));
        assert_eq!(detect_companion_channel("textures/hero_orm.ktx2"), Some("orm"));
        assert_eq!(detect_companion_channel("textures/hero_e.webp"), Some("emissive"));

        assert!(SubstitutionEntry::from_bytes("bad.ext", SubstitutionKind::Audio, "audio/song.png", None, b"x").is_err());
        assert!(SubstitutionEntry::from_bytes("bad.trav", SubstitutionKind::Texture, "../escape.png", None, b"x").is_err());
        assert!(SubstitutionEntry::from_bytes("bad.mov", SubstitutionKind::Video, "media/movies/opening-1080.mpg", None, b"x").is_err());
        assert!(reg.remove("tex.hero"));
        assert!(!reg.remove("tex.hero"));
    }
}
