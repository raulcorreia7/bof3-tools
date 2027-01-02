// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Companion PBR (`_n`, `_orm`, `_e`) and unrestricted spritesheet bundle round-tripping.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use std::io::Cursor;

use image::{ImageBuffer, ImageFormat, Rgba};
use serde::{Deserialize, Serialize};

use crate::layers::Stack;
use crate::spritesheet::SpriteSheet;
use crate::workspace::{WORKSPACE_SCHEMA, Workspace};

/// PBR texture channel mapping onto Enhanced companion namespaces.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Albedo,
    Normal,
    Orm,
    Emissive,
}

impl Channel {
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
pub fn detect_pbr_channel(filename: &str) -> (String, Channel) {
    let stem = filename.strip_suffix(".png").or_else(|| filename.strip_suffix(".PNG")).unwrap_or(filename);
    if let Some(base) = stem.strip_suffix("_orm").or_else(|| stem.strip_suffix("_ORM")) {
        return (base.to_string(), Channel::Orm);
    }
    if let Some(base) = stem.strip_suffix("_n").or_else(|| stem.strip_suffix("_N")) {
        return (base.to_string(), Channel::Normal);
    }
    if let Some(base) = stem.strip_suffix("_e").or_else(|| stem.strip_suffix("_E")) {
        return (base.to_string(), Channel::Emissive);
    }
    (stem.to_string(), Channel::Albedo)
}

/// Summary of an imported albedo plus auto-discovered companion PBR maps.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ImportReport {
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

/// Tuning parameters for multi-scale normal, ORM, and chroma-gated emissive brightmap generation.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct GenParams {
    pub normal_strength: f32,
    pub roughness_base: f32,
    pub roughness_contrast: f32,
    pub metallic_threshold: f32,
    pub emissive_chroma_threshold: f32,
    pub emissive_luma_threshold: f32,
    pub emissive_strength: f32,
    pub ao_strength: f32,
}

impl Default for GenParams {
    fn default() -> Self {
        Self {
            normal_strength: 1.8,
            roughness_base: 0.62,
            roughness_contrast: 0.35,
            metallic_threshold: 0.78,
            emissive_chroma_threshold: 0.32,
            emissive_luma_threshold: 0.58,
            emissive_strength: 1.0,
            ao_strength: 0.65,
        }
    }
}

/// Generated companion maps and `schema = 1` material descriptor for one albedo texture.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedPbrSet {
    pub stem: String,
    pub width: u32,
    pub height: u32,
    pub normal_png: Vec<u8>,
    pub orm_png: Vec<u8>,
    pub emissive_png: Vec<u8>,
    pub materials_toml: String,
}

/// Generates multi-scale tangent-space normal (`_n.png`), packed AO/Roughness/Metallic (`_orm.png`),
/// chroma-gated emissive brightmap (`_e.png`), and `materials.toml` (`schema = 1`) from an albedo PNG.
pub fn generate_pbr_from_albedo_png(stem: &str, albedo_png: &[u8], params: &GenParams) -> crate::Result<GeneratedPbrSet> {
    let img = image::load_from_memory_with_format(albedo_png, ImageFormat::Png)?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(crate::Error::Invalid("albedo texture has zero dimensions".into()));
    }

    let wu = w as usize;
    let hu = h as usize;
    let raw = img.as_raw();
    let mut luma_plane = Vec::with_capacity(wu * hu);
    for px in raw.as_chunks::<4>().0 {
        luma_plane.push((0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2])) / 255.0);
    }

    let mut normal_raw = vec![0u8; wu * hu * 4];
    let mut orm_raw = vec![0u8; wu * hu * 4];
    let mut emissive_raw = vec![0u8; wu * hu * 4];
    let strength = params.normal_strength.clamp(0.0, 16.0);
    let max_x = wu - 1;
    let max_y = hu - 1;

    for y in 0..hu {
        let rm2 = y.saturating_sub(2) * wu;
        let rm1 = y.saturating_sub(1) * wu;
        let r0 = y * wu;
        let rp1 = (y + 1).min(max_y) * wu;
        let rp2 = (y + 2).min(max_y) * wu;
        let row_byte = r0 * 4;
        for x in 0..wu {
            let off = row_byte + x * 4;
            let p = &raw[off..off + 4];
            if p[3] == 0 {
                normal_raw[off..off + 4].copy_from_slice(&[128, 128, 255, 0]);
                orm_raw[off..off + 4].copy_from_slice(&[255, 220, 0, 0]);
                continue;
            }
            let xm2 = x.saturating_sub(2);
            let xm1 = x.saturating_sub(1);
            let xp1 = (x + 1).min(max_x);
            let xp2 = (x + 2).min(max_x);

            let l_lm1 = luma_plane[r0 + xm1];
            let l_rp1 = luma_plane[r0 + xp1];
            let l_tm1 = luma_plane[rm1 + x];
            let l_bm1 = luma_plane[rp1 + x];
            let l_tl = luma_plane[rm1 + xm1];
            let l_tr = luma_plane[rm1 + xp1];
            let l_bl = luma_plane[rp1 + xm1];
            let l_br = luma_plane[rp1 + xp1];

            // Multi-scale Sobel gradient (1px detail + 2px macro bevel).
            let dx1 = (l_tr + 2.0 * l_rp1 + l_br) - (l_tl + 2.0 * l_lm1 + l_bl);
            let dy1 = (l_bl + 2.0 * l_bm1 + l_br) - (l_tl + 2.0 * l_tm1 + l_tr);
            let dx2 = luma_plane[r0 + xp2] - luma_plane[r0 + xm2];
            let dy2 = luma_plane[rp2 + x] - luma_plane[rm2 + x];
            let nx = -(dx1 * 0.7 + dx2 * 0.3) * strength;
            let ny = -(dy1 * 0.7 + dy2 * 0.3) * strength;
            let nz = 1.0f32;
            let inv_len = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
            normal_raw[off..off + 4].copy_from_slice(&[
                ((nx * inv_len * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                ((ny * inv_len * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                ((nz * inv_len * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]);

            // AO from local 3x3 neighborhood mean vs center height; R=AO, G=Roughness, B=Metallic.
            let center_l = luma_plane[r0 + x];
            let nbr_mean = (l_lm1 + l_rp1 + l_tm1 + l_bm1) * 0.25;
            let cavity = (nbr_mean - center_l).max(0.0);
            let ao = (1.0 - cavity * 2.5 * params.ao_strength).clamp(0.15, 1.0);
            let slope = (dx1 * dx1 + dy1 * dy1).sqrt().clamp(0.0, 1.0);
            let roughness = (params.roughness_base + (slope - 0.2) * params.roughness_contrast + (0.5 - center_l) * 0.15).clamp(0.08, 1.0);

            let rf = f32::from(p[0]) / 255.0;
            let gf = f32::from(p[1]) / 255.0;
            let bf = f32::from(p[2]) / 255.0;
            let max_c = rf.max(gf).max(bf);
            let min_c = rf.min(gf).min(bf);
            let chroma = max_c - min_c;
            let metal_mask =
                if chroma < 0.16 && center_l > params.metallic_threshold { ((center_l - params.metallic_threshold) / (1.0 - params.metallic_threshold).max(0.01)).clamp(0.0, 1.0) } else { 0.0 };
            orm_raw[off..off + 4].copy_from_slice(&[(ao * 255.0) as u8, (roughness * 255.0) as u8, (metal_mask * 255.0) as u8, 255]);

            // Chroma-gated brightmap (using HSV value so pure red/blue runes emit while neutral bright stone stays dark).
            let gate = if chroma >= params.emissive_chroma_threshold && max_c >= params.emissive_luma_threshold {
                let c_fac = ((chroma - params.emissive_chroma_threshold) / (1.0 - params.emissive_chroma_threshold).max(0.01)).clamp(0.0, 1.0);
                let v_fac = ((max_c - params.emissive_luma_threshold) / (1.0 - params.emissive_luma_threshold).max(0.01)).clamp(0.0, 1.0);
                (c_fac * 0.5 + v_fac * 0.5) * params.emissive_strength
            } else {
                0.0
            };
            emissive_raw[off..off + 4].copy_from_slice(&[(rf * gate * 255.0).clamp(0.0, 255.0) as u8, (gf * gate * 255.0).clamp(0.0, 255.0) as u8, (bf * gate * 255.0).clamp(0.0, 255.0) as u8, 255]);
        }
    }

    let normal_buf = ImageBuffer::from_raw(w, h, normal_raw).expect("normal buffer size");
    let orm_buf = ImageBuffer::from_raw(w, h, orm_raw).expect("orm buffer size");
    let emissive_buf = ImageBuffer::from_raw(w, h, emissive_raw).expect("emissive buffer size");

    let encode = |buf: &ImageBuffer<Rgba<u8>, Vec<u8>>| -> crate::Result<Vec<u8>> {
        let mut cursor = Cursor::new(Vec::new());
        buf.write_to(&mut cursor, ImageFormat::Png)?;
        Ok(cursor.into_inner())
    };

    let materials_toml = format!(
        "schema = {WORKSPACE_SCHEMA}\n\n[material.{stem}]\nalbedo = \"textures/{stem}.png\"\nnormal = \"media/normals/{stem}_n.png\"\norm = \"media/orm/{stem}_orm.png\"\nemissive = \"media/emissive/{stem}_e.png\"\nnormal_strength = {:.3}\nroughness_base = {:.3}\nemissive_strength = {:.3}\n",
        params.normal_strength, params.roughness_base, params.emissive_strength
    );

    Ok(GeneratedPbrSet { stem: stem.to_string(), width: w, height: h, normal_png: encode(&normal_buf)?, orm_png: encode(&orm_buf)?, emissive_png: encode(&emissive_buf)?, materials_toml })
}

/// Generates and stores `_n.png`, `_orm.png`, `_e.png`, and `materials.toml` in `layer_id`.
pub fn generate_and_store_pbr_set(ws: &Workspace, stack: &mut Stack, layer_id: &str, stem: &str, albedo_png: &[u8], params: &GenParams) -> crate::Result<ImportReport> {
    let generated = generate_pbr_from_albedo_png(stem, albedo_png, params)?;
    let mut companions = BTreeMap::new();
    for (channel, bytes) in [(Channel::Normal, &generated.normal_png), (Channel::Orm, &generated.orm_png), (Channel::Emissive, &generated.emissive_png)] {
        let logical = format!("{}/{stem}{}.png", channel.logical_prefix(), channel.suffix());
        let mut meta = BTreeMap::new();
        meta.insert("width".into(), generated.width.to_string());
        meta.insert("height".into(), generated.height.to_string());
        meta.insert("pbr.channel".into(), format!("{channel:?}").to_ascii_lowercase());
        meta.insert("pbr.stem".into(), stem.to_string());
        stack.put_in_layer(ws, layer_id, &logical, "pbr", bytes, meta)?;
        companions.insert(channel.meta_key().to_string(), logical);
    }
    if let Some(layer) = stack.layer_mut(layer_id) {
        layer.structured_docs.insert(format!("media/materials/{stem}.toml"), generated.materials_toml);
    }
    let albedo_logical = format!("textures/{stem}.png");
    Ok(ImportReport { stem: stem.to_string(), albedo_path: albedo_logical, companions, imported_count: 3 })
}

fn validate_png_dimensions(bytes: &[u8], label: &Path) -> crate::Result<(u32, u32)> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png).map_err(|e| crate::Error::Invalid(format!("decode PNG {}: {e}", label.display())))?;
    Ok((img.width(), img.height()))
}

/// Imports an albedo PNG and any sibling `_n.png`, `_orm.png`, `_e.png` companions into `layer_id`.
pub fn import_pbr_set(ws: &Workspace, stack: &mut Stack, layer_id: &str, albedo_path: &Path) -> crate::Result<ImportReport> {
    let file_name = albedo_path.file_name().and_then(|n| n.to_str()).ok_or_else(|| crate::Error::Invalid(format!("invalid albedo filename: {}", albedo_path.display())))?;
    let (stem, detected) = detect_pbr_channel(file_name);
    if detected != Channel::Albedo {
        return Err(crate::Error::Invalid(format!("expected albedo PNG, got companion map: {file_name}")));
    }
    let parent = albedo_path.parent().unwrap_or_else(|| Path::new("."));
    let albedo_bytes = fs::read(albedo_path)?;
    let (width, height) = validate_png_dimensions(&albedo_bytes, albedo_path)?;

    let mut companions = BTreeMap::new();
    let mut imported_count = 0usize;
    for channel in [Channel::Normal, Channel::Orm, Channel::Emissive] {
        let companion_file = parent.join(format!("{stem}{}.png", channel.suffix()));
        if !companion_file.is_file() {
            continue;
        }
        let bytes = fs::read(&companion_file)?;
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

    let albedo_logical = format!("{}/{stem}.png", Channel::Albedo.logical_prefix());
    let mut albedo_meta = companions.clone();
    albedo_meta.insert("width".into(), width.to_string());
    albedo_meta.insert("height".into(), height.to_string());
    albedo_meta.insert("pbr.channel".into(), "albedo".into());
    albedo_meta.insert("pbr.stem".into(), stem.clone());
    stack.put_in_layer(ws, layer_id, &albedo_logical, "texture", &albedo_bytes, albedo_meta)?;
    imported_count += 1;

    Ok(ImportReport { stem, albedo_path: albedo_logical, companions, imported_count })
}

/// Exports a spritesheet manifest (`sprite.toml`, `atlas.json`) alongside its PNG atlas.
pub fn export_spritesheet_bundle(sheet: &SpriteSheet, png_bytes: &[u8], out_dir: &Path) -> crate::Result<()> {
    let _ = validate_png_dimensions(png_bytes, out_dir)?;
    sheet.save_to_dir(out_dir)?;
    let image_path = out_dir.join(&sheet.image);
    Ok(fs::write(&image_path, png_bytes)?)
}

/// Imports a spritesheet bundle (`sprite.toml`, `atlas.json`, PNG, and optional `_n`/`_orm`/`_e`).
pub fn import_spritesheet_bundle(ws: &Workspace, stack: &mut Stack, layer_id: &str, bundle_dir: &Path) -> crate::Result<SpriteBundleReport> {
    let toml_path = bundle_dir.join("sprite.toml");
    let sheet = SpriteSheet::load_from_toml(&toml_path)?;
    let image_file = bundle_dir.join(&sheet.image);
    let pbr = import_pbr_set(ws, stack, layer_id, &image_file)?;

    let toml_bytes = fs::read(&toml_path)?;
    let mut meta = BTreeMap::new();
    meta.insert("sprite.id".into(), sheet.id.clone());
    meta.insert("sprite.frames".into(), sheet.frames.len().to_string());
    meta.insert("sprite.fps".into(), sheet.default_fps.to_string());
    stack.put_in_layer(ws, layer_id, &format!("sprites/{}/sprite.toml", sheet.id), "sprite", &toml_bytes, meta.clone())?;

    let atlas_path = bundle_dir.join("atlas.json");
    if atlas_path.is_file() {
        let atlas_bytes = fs::read(&atlas_path)?;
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
        assert_eq!(detect_pbr_channel("hero.png"), ("hero".into(), Channel::Albedo));
        assert_eq!(detect_pbr_channel("hero_n.png"), ("hero".into(), Channel::Normal));
        assert_eq!(detect_pbr_channel("hero_orm.png"), ("hero".into(), Channel::Orm));
        assert_eq!(detect_pbr_channel("hero_e.png"), ("hero".into(), Channel::Emissive));

        let base = std::env::temp_dir().join(format!("bof3-studio-pbr-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ws = Workspace::open_or_create(&base.join("ws")).expect("ws");
        let mut stack = Stack::default();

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

        // Generate multi-scale PBR + chroma-gated emissive brightmap from a synthetic albedo texture.
        let mut synth: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                let px = if x == 4 && y == 4 {
                    Rgba([255, 60, 20, 255])
                } else if x < 4 {
                    Rgba([220, 220, 220, 255])
                } else {
                    Rgba([80, 80, 80, 255])
                };
                synth.put_pixel(x, y, px);
            }
        }
        let mut synth_png = Cursor::new(Vec::new());
        synth.write_to(&mut synth_png, ImageFormat::Png).expect("encode synth");
        let generated = generate_pbr_from_albedo_png("gem", &synth_png.into_inner(), &GenParams::default()).expect("gen pbr");
        assert!(generated.materials_toml.contains("schema = 1"));
        let em = image::load_from_memory_with_format(&generated.emissive_png, ImageFormat::Png).expect("em").to_rgba8();
        assert!(em.get_pixel(4, 4)[0] > 0, "saturated bright pixel should emit");
        assert_eq!(em.get_pixel(1, 1)[0], 0, "neutral bright pixel must stay dark");
        let _ = fs::remove_dir_all(&base);
    }
}
