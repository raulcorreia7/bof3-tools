// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Typed substitution categories, PBR companion metadata, and format policy checks.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Typed asset category supported by the modern substitution engine.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubstitutionKind {
    Texture,
    Sprite,
    Rig2d,
    Mesh3d,
    Particle,
    Audio,
    Video,
    UiScreen,
    UiTheme,
    LuauPrototype,
}

impl SubstitutionKind {
    pub const ALL: [Self; 10] = [Self::Texture, Self::Sprite, Self::Rig2d, Self::Mesh3d, Self::Particle, Self::Audio, Self::Video, Self::UiScreen, Self::UiTheme, Self::LuauPrototype];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Texture => "texture",
            Self::Sprite => "sprite",
            Self::Rig2d => "rig2d",
            Self::Mesh3d => "mesh3d",
            Self::Particle => "particle",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::UiScreen => "ui_screen",
            Self::UiTheme => "ui_theme",
            Self::LuauPrototype => "luau_prototype",
        }
    }

    pub fn from_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "texture" | "tex" | "pbr" => Some(Self::Texture),
            "sprite" | "spritesheet" => Some(Self::Sprite),
            "rig2d" | "rig" => Some(Self::Rig2d),
            "mesh3d" | "mesh" | "gltf" | "glb" => Some(Self::Mesh3d),
            "particle" | "particles" | "vfx" => Some(Self::Particle),
            "audio" | "sound" | "sfx" | "bgm" => Some(Self::Audio),
            "video" | "movie" => Some(Self::Video),
            "ui_screen" | "rml" => Some(Self::UiScreen),
            "ui_theme" | "rcss" => Some(Self::UiTheme),
            "luau_prototype" | "luau" | "prototype" => Some(Self::LuauPrototype),
            _ => None,
        }
    }

    pub const fn allowed_extensions(self) -> &'static [&'static str] {
        match self {
            Self::Texture => &["ktx2", "png", "webp", "qoi"],
            Self::Sprite | Self::Rig2d | Self::Particle => &["json"],
            Self::Mesh3d => &["gltf", "glb"],
            Self::Audio => &["opus", "flac", "ogg", "wav"],
            Self::Video => &["webm"],
            Self::UiScreen => &["rml"],
            Self::UiTheme => &["rcss"],
            Self::LuauPrototype => &["luau"],
        }
    }
}

/// Optional PBR and brightmap companion paths (`_n`, `_orm`, `_e`).
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct PbrCompanions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive: Option<String>,
}

impl PbrCompanions {
    pub fn iter_paths(&self) -> impl Iterator<Item = &str> {
        [self.normal.as_deref(), self.orm.as_deref(), self.emissive.as_deref()].into_iter().flatten()
    }
}

/// Ordered fallback resolution metadata for modern visual and media assets.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct FallbackChain {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preferred: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallbacks: Vec<String>,
}

/// Validates that `path` uses a format allowed for `kind` and returns the lowercase extension.
pub fn validate_format_for_kind(kind: SubstitutionKind, path: &str) -> crate::Result<String> {
    let lower = path.to_ascii_lowercase();
    if kind == SubstitutionKind::Sprite && lower.ends_with(".sprite.json") {
        return Ok("json".into());
    }
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).ok_or_else(|| crate::Error::Invalid(format!("missing file extension for {path}")))?;
    if !kind.allowed_extensions().contains(&ext.as_str()) {
        return Err(crate::Error::Invalid(format!("extension .{ext} is not valid for kind {} (allowed: {:?})", kind.label(), kind.allowed_extensions())));
    }
    Ok(ext)
}

/// Detects PBR companion suffix (`_n`, `_orm`, `_e`) from a texture path stem.
pub fn detect_companion_channel(path: &str) -> Option<&'static str> {
    let stem = Path::new(path).file_stem()?.to_str()?.to_ascii_lowercase();
    if stem.ends_with("_orm") {
        Some("orm")
    } else if stem.ends_with("_n") {
        Some("normal")
    } else if stem.ends_with("_e") {
        Some("emissive")
    } else {
        None
    }
}

pub(crate) fn validate_string_id(id: &str) -> crate::Result<()> {
    if id.is_empty() || id.len() > 128 {
        return Err(crate::Error::Invalid("substitution id must be 1..=128 characters".into()));
    }
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':')) {
        return Err(crate::Error::Invalid(format!("invalid character in substitution id: {id:?}")));
    }
    Ok(())
}

pub(crate) fn normalize_safe_path(raw: &str) -> crate::Result<String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(crate::Error::Invalid(format!("invalid relative path: {raw:?}")));
    }
    if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        return Err(crate::Error::Invalid(format!("drive-prefixed path forbidden: {raw:?}")));
    }
    let mut parts = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return Err(crate::Error::Invalid(format!("path traversal forbidden: {raw:?}"))),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(crate::Error::Invalid("empty normalized path".into()));
    }
    Ok(parts.join("/"))
}

/// Builds a default metadata map tag bag.
pub(crate) fn empty_meta() -> BTreeMap<String, String> {
    BTreeMap::new()
}
