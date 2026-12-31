//! One-click scaffolding for new mods, game modules, sprite content, lighting presets, and L10n.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::spritesheet::SpriteSheet;
use crate::studio::editors::{LocalizationDoc, RenderOverridesDoc};
use crate::workspace::WORKSPACE_SCHEMA;

/// Supported Studio scaffolding templates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaffoldKind {
    NewModPack,
    NewGameModule,
    NewSpriteContent,
    NewLightingPreset,
    NewLocalization,
}

impl ScaffoldKind {
    pub const ALL: [Self; 5] = [Self::NewModPack, Self::NewGameModule, Self::NewSpriteContent, Self::NewLightingPreset, Self::NewLocalization];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NewModPack => "New Mod Pack",
            Self::NewGameModule => "New Game Module",
            Self::NewSpriteContent => "New Sprite Content",
            Self::NewLightingPreset => "New Lighting Preset",
            Self::NewLocalization => "New Localization",
        }
    }
}

fn validate_slug(slug: &str) -> Result<(), String> {
    if slug.is_empty() || slug.len() > 64 {
        return Err("slug must be 1..64 ASCII characters".to_string());
    }
    let valid = slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_' || b == b'.');
    if !valid || slug.contains("..") {
        return Err(format!("invalid slug {slug:?}: use lowercase [a-z0-9._-]"));
    }
    Ok(())
}

fn write_no_clobber(path: &Path, content: &str) -> Result<(), String> {
    if path.exists() {
        return Err(format!("refusing to overwrite existing file: {}", path.display()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Generates a new `schema = 1` content or mod skeleton under `root/<slug>/` without clobbering.
pub fn scaffold_item(root: &Path, kind: ScaffoldKind, slug: &str, title: &str) -> Result<Vec<PathBuf>, String> {
    validate_slug(slug)?;
    let target = root.join(slug);
    let mut created = Vec::new();
    match kind {
        ScaffoldKind::NewModPack => {
            let manifest = target.join("mod.toml");
            let script = target.join("scripts/main.luau");
            write_no_clobber(&manifest, &format!("schema = {WORKSPACE_SCHEMA}\nid = \"{slug}\"\nname = \"{title}\"\nversion = \"0.1.0\"\ncategory = \"mod\"\nscripts = true\ntextures = true\n"))?;
            write_no_clobber(&script, &format!("--!strict\n-- Entry script for {title} ({slug})\n\nreturn {{ id = \"{slug}\" }}\n"))?;
            created.extend([manifest, script]);
        }
        ScaffoldKind::NewGameModule => {
            let manifest = target.join("game.toml");
            let script = target.join("scripts/boot.luau");
            write_no_clobber(&manifest, &format!("schema = {WORKSPACE_SCHEMA}\nid = \"{slug}\"\ntitle = \"{title}\"\nversion = \"0.1.0\"\n"))?;
            write_no_clobber(&script, &format!("--!strict\n-- Standalone game boot script for {title}\n\nreturn {{ title = \"{title}\" }}\n"))?;
            created.extend([manifest, script]);
        }
        ScaffoldKind::NewSpriteContent => {
            let mut sheet = SpriteSheet::new(slug, 64, 64, 12);
            sheet.add_frame("idle_00", None, None, None);
            sheet.save_to_dir(&target)?;
            created.extend([target.join("sprite.toml"), target.join("atlas.json")]);
        }
        ScaffoldKind::NewLightingPreset => {
            let file = target.join("media/materials/render.toml");
            let text = RenderOverridesDoc::default().to_toml()?;
            write_no_clobber(&file, &text)?;
            created.push(file);
        }
        ScaffoldKind::NewLocalization => {
            let file = target.join("localization/en.toml");
            let mut doc = LocalizationDoc::default();
            doc.strings.insert("mod.title".into(), title.to_string());
            write_no_clobber(&file, &doc.to_toml()?)?;
            created.push(file);
        }
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffolds_all_kinds_and_rejects_bad_slugs() {
        let base = std::env::temp_dir().join(format!("bof3-studio-scaffold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert!(scaffold_item(&base, ScaffoldKind::NewModPack, "../escape", "Bad").is_err());
        assert!(scaffold_item(&base, ScaffoldKind::NewModPack, "Upper", "Bad").is_err());

        for (idx, kind) in ScaffoldKind::ALL.iter().enumerate() {
            let slug = format!("sample_{idx}");
            let files = scaffold_item(&base, *kind, &slug, "Sample").expect("scaffold");
            assert!(!files.is_empty());
            for f in &files {
                assert!(f.is_file());
            }
        }
        assert!(scaffold_item(&base, ScaffoldKind::NewModPack, "sample_0", "Dup").is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
