//! Companion PBR (`_n`, `_orm`, `_e`) and unrestricted spritesheet bundle round-tripping.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use image::ImageFormat;
use serde::Serialize;

use crate::spritesheet::SpriteSheet;
use crate::studio::layers::LayerStack;
use crate::workspace::Workspace;

/// PBR texture channel mapping onto Enhanced companion namespaces.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PbrChannel {
    Albedo,
    Normal,
    Orm,
    Emissive,
}

impl PbrChannel {
    pub const fn logical_prefix(self) -> &'static str {
        match self {
            Self::Albedo => "textures",
            Self::Normal => "media/normals",
            Self::Orm => "media/orm",
            Self::Emissive => "media/emissive",
        }
    }

    pub const fn meta_key(self) -> &'static str {
        match self {
            Self::Albedo => "pbr.albedo",
            Self::Normal => "pbr.normal",
            Self::Orm => "pbr.orm",
            Self::Emissive => "pbr.emissive",
        }
    }

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Albedo => "",
            Self::Normal => "_n",
            Self::Orm => "_orm",
            Self::Emissive => "_e",
        }
    }
}

/// Strips a companion PBR suffix (`_n`, `_orm`, `_e`) from a PNG filename stem.
pub fn detect_pbr_channel(filename: &str) -> (String, PbrChannel) {
    let stem = filename.strip_suffix(".png").or_else(|| filename.strip_suffix(".PNG")).unwrap_or(filename);
    if let Some(base) = stem.strip_suffix("_orm").or_else(|| stem.strip_suffix("_ORM")) {
        return (base.to_string(), PbrChannel::Orm);
    }
    if let Some(base) = stem.strip_suffix("_n").or_else(|| stem.strip_suffix("_N")) {
        return (base.to_string(), PbrChannel::Normal);
    }
    if let Some(base) = stem.strip_suffix("_e").or_else(|| stem.strip_suffix("_E")) {
        return (base.to_string(), PbrChannel::Emissive);
    }
    (stem.to_string(), PbrChannel::Albedo)
}

/// Summary of an imported albedo plus auto-discovered companion PBR maps.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PbrImportReport {
    pub stem: String,
    pub albedo_path: String,
    pub companions: BTreeMap<String, String>,
    pub imported_count: usize,
}

/// Summary of an imported spritesheet bundle.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpriteBundleReport {
    pub id: String,
    pub frame_count: usize,
    pub image_path: String,
    pub companions: BTreeMap<String, String>,
}

fn validate_png_dimensions(bytes: &[u8], label: &Path) -> Result<(u32, u32), String> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png).map_err(|e| format!("decode PNG {}: {e}", label.display()))?;
    Ok((img.width(), img.height()))
}

/// Imports an albedo PNG and any sibling `_n.png`, `_orm.png`, `_e.png` companions into `layer_id`.
pub fn import_pbr_set(ws: &Workspace, stack: &mut LayerStack, layer_id: &str, albedo_path: &Path) -> Result<PbrImportReport, String> {
    let file_name = albedo_path.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("invalid albedo filename: {}", albedo_path.display()))?;
    let (stem, detected) = detect_pbr_channel(file_name);
    if detected != PbrChannel::Albedo {
        return Err(format!("expected albedo PNG, got companion map: {file_name}"));
    }
    let parent = albedo_path.parent().unwrap_or_else(|| Path::new("."));
    let albedo_bytes = fs::read(albedo_path).map_err(|e| format!("read {}: {e}", albedo_path.display()))?;
    let (width, height) = validate_png_dimensions(&albedo_bytes, albedo_path)?;

    let mut companions = BTreeMap::new();
    let mut imported_count = 0usize;
    for channel in [PbrChannel::Normal, PbrChannel::Orm, PbrChannel::Emissive] {
        let companion_file = parent.join(format!("{stem}{}.png", channel.suffix()));
        if !companion_file.is_file() {
            continue;
        }
        let bytes = fs::read(&companion_file).map_err(|e| format!("read {}: {e}", companion_file.display()))?;
        let (cw, ch) = validate_png_dimensions(&bytes, &companion_file)?;
        let logical = format!("{}/{stem}{}.png", channel.logical_prefix(), channel.suffix());
        let mut meta = BTreeMap::new();
        meta.insert("width".into(), cw.to_string());
        meta.insert("height".into(), ch.to_string());
        meta.insert("pbr.channel".into(), format!("{channel:?}").to_ascii_lowercase());
        meta.insert("pbr.stem".into(), stem.clone());
        stack.put_in_layer(ws, layer_id, &logical, "pbr", &bytes, meta)?;
        companions.insert(channel.meta_key().to_string(), logical);
        imported_count += 1;
    }

    let albedo_logical = format!("{}/{stem}.png", PbrChannel::Albedo.logical_prefix());
    let mut albedo_meta = companions.clone();
    albedo_meta.insert("width".into(), width.to_string());
    albedo_meta.insert("height".into(), height.to_string());
    albedo_meta.insert("pbr.channel".into(), "albedo".into());
    albedo_meta.insert("pbr.stem".into(), stem.clone());
    stack.put_in_layer(ws, layer_id, &albedo_logical, "texture", &albedo_bytes, albedo_meta)?;
    imported_count += 1;

    Ok(PbrImportReport { stem, albedo_path: albedo_logical, companions, imported_count })
}

/// Exports a spritesheet manifest (`sprite.toml`, `atlas.json`) alongside its PNG atlas.
pub fn export_spritesheet_bundle(sheet: &SpriteSheet, png_bytes: &[u8], out_dir: &Path) -> Result<(), String> {
    let _ = validate_png_dimensions(png_bytes, out_dir)?;
    sheet.save_to_dir(out_dir)?;
    let image_path = out_dir.join(&sheet.image);
    fs::write(&image_path, png_bytes).map_err(|e| format!("write {}: {e}", image_path.display()))
}

/// Imports a spritesheet bundle (`sprite.toml`, `atlas.json`, PNG, and optional `_n`/`_orm`/`_e`).
pub fn import_spritesheet_bundle(ws: &Workspace, stack: &mut LayerStack, layer_id: &str, bundle_dir: &Path) -> Result<SpriteBundleReport, String> {
    let toml_path = bundle_dir.join("sprite.toml");
    let sheet = SpriteSheet::load_from_toml(&toml_path)?;
    let image_file = bundle_dir.join(&sheet.image);
    let pbr = import_pbr_set(ws, stack, layer_id, &image_file)?;

    let toml_bytes = fs::read(&toml_path).map_err(|e| format!("read {}: {e}", toml_path.display()))?;
    let mut meta = BTreeMap::new();
    meta.insert("sprite.id".into(), sheet.id.clone());
    meta.insert("sprite.frames".into(), sheet.frames.len().to_string());
    meta.insert("sprite.fps".into(), sheet.default_fps.to_string());
    stack.put_in_layer(ws, layer_id, &format!("sprites/{}/sprite.toml", sheet.id), "sprite", &toml_bytes, meta.clone())?;

    let atlas_path = bundle_dir.join("atlas.json");
    if atlas_path.is_file() {
        let atlas_bytes = fs::read(&atlas_path).map_err(|e| format!("read {}: {e}", atlas_path.display()))?;
        stack.put_in_layer(ws, layer_id, &format!("sprites/{}/atlas.json", sheet.id), "sprite", &atlas_bytes, meta)?;
    }

    Ok(SpriteBundleReport { id: sheet.id, frame_count: sheet.frames.len(), image_path: pbr.albedo_path, companions: pbr.companions })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use std::io::Cursor;

    fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(w, h, Rgba(rgba));
        let mut cursor = Cursor::new(Vec::new());
        buf.write_to(&mut cursor, ImageFormat::Png).expect("encode png");
        cursor.into_inner()
    }

    #[test]
    fn detects_pbr_channels_and_round_trips_spritesheet_bundle() {
        assert_eq!(detect_pbr_channel("hero.png"), ("hero".into(), PbrChannel::Albedo));
        assert_eq!(detect_pbr_channel("hero_n.png"), ("hero".into(), PbrChannel::Normal));
        assert_eq!(detect_pbr_channel("hero_orm.png"), ("hero".into(), PbrChannel::Orm));
        assert_eq!(detect_pbr_channel("hero_e.png"), ("hero".into(), PbrChannel::Emissive));

        let base = std::env::temp_dir().join(format!("bof3-studio-pbr-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ws = Workspace::open_or_create(&base.join("ws")).expect("ws");
        let mut stack = LayerStack::default();

        let bundle = base.join("bundle");
        let mut sheet = SpriteSheet::new("hero_hd", 128, 128, 24);
        for i in 0..20 {
            sheet.add_frame(&format!("walk_{i:02}"), None, None, None);
        }
        sheet.expand_frames_2x("walk");
        let png = solid_png(16, 16, [200, 100, 50, 255]);
        export_spritesheet_bundle(&sheet, &png, &bundle).expect("export bundle");
        fs::write(bundle.join("hero_hd_n.png"), solid_png(16, 16, [128, 128, 255, 255])).expect("n");
        fs::write(bundle.join("hero_hd_orm.png"), solid_png(16, 16, [255, 180, 0, 255])).expect("orm");
        fs::write(bundle.join("hero_hd_e.png"), solid_png(16, 16, [0, 0, 0, 255])).expect("e");

        let report = import_spritesheet_bundle(&ws, &mut stack, "user", &bundle).expect("import");
        assert_eq!(report.id, "hero_hd");
        assert_eq!(report.frame_count, 40);
        assert_eq!(report.companions.len(), 3);
        assert!(stack.resolve_asset(&ws, "media/normals/hero_hd_n.png").is_some());
        assert!(stack.resolve_asset(&ws, "media/orm/hero_hd_orm.png").is_some());
        assert!(stack.resolve_asset(&ws, "media/emissive/hero_hd_e.png").is_some());
        assert!(stack.resolve_asset(&ws, "sprites/hero_hd/sprite.toml").is_some());
        assert!(stack.resolve_asset(&ws, "sprites/hero_hd/atlas.json").is_some());
        let _ = fs::remove_dir_all(&base);
    }
}
