// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Pure-Rust ports of `/cook/{edition}/{key}`, `/workspace/process`, `/workspace/export`,
//! `/mix`, and `/mix/subset` for browser WASM modpack cooking with zero Python server.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbaImage};
use serde::Deserialize;
use serde_json::json;

use crate::zip_io::{Error, base64_decode, read_pk4_entries, sha256_hex, write_pk4_bytes};

const MAX_PNG_BYTES: usize = 16 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_ARCHIVE_MEMBERS: usize = 1024;
const MAX_WORKSPACE_PIXELS: u64 = 64 * 1024 * 1024;

fn validate_key(key: &str) -> Result<(), Error> {
    if key.is_empty() || key.len() > 96 || !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Err(Error::Invalid(format!("invalid render key {key:?}")));
    }
    Ok(())
}

fn validate_edition(edition: &str) -> Result<(), Error> {
    match edition {
        "faithful" | "revamp" | "remaster" | "hd" | "classic" | "enhanced" | "modern" => Ok(()),
        other => Err(Error::Invalid(format!("unsupported edition: {other}"))),
    }
}

fn decode_png(bytes: &[u8], max_axis: u32) -> Result<RgbaImage, Error> {
    if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES {
        return Err(Error::Invalid("PNG payload empty or exceeds 16 MiB limit".into()));
    }
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png).map_err(|e| Error::Invalid(format!("invalid PNG: {e}")))?;
    if img.width() == 0 || img.height() == 0 || img.width().max(img.height()) > max_axis {
        return Err(Error::Invalid(format!("PNG dimensions {}x{} exceed max axis {max_axis}", img.width(), img.height())));
    }
    Ok(img.to_rgba8())
}

fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, Error> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::Invalid(format!("encode PNG: {e}")))?;
    Ok(out.into_inner())
}

/// Request for `POST /cook/{edition}/{key}[?layer=...]`.
#[derive(Clone, Debug, Deserialize)]
pub struct CookRequest {
    pub edition: String,
    pub key: String,
    #[serde(default = "default_layer")]
    pub layer: String,
    #[serde(default)]
    pub png_base64: Option<String>,
    #[serde(default)]
    pub bundle: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub base_pk4_base64: Option<String>,
}

fn default_layer() -> String {
    "render".into()
}

/// Splices validated PNG layer edits (`render`, `brightmaps`, `coverage`, or `bundle`) into a `.pk4`.
pub fn cook_texture_layer_pk4(req: &CookRequest) -> Result<Vec<u8>, Error> {
    validate_edition(&req.edition)?;
    validate_key(&req.key)?;

    let mut entries = if let Some(b64) = &req.base_pk4_base64 {
        let raw = base64_decode(b64)?;
        read_pk4_entries(&raw)?
    } else {
        let mut fresh = BTreeMap::new();
        let manifest = format!("schema = 1\nid = \"bof3.{}.{}\"\nname = \"Texture Edit ({})\"\nversion = \"1.0.0\"\ncategory = \"textures\"\n", req.edition, req.key, req.key);
        fresh.insert("mod.toml".into(), manifest.into_bytes());
        fresh
    };

    let mut layer_inputs: Vec<(String, Vec<u8>)> = Vec::new();
    if req.layer == "bundle" {
        let bundle = req.bundle.as_ref().ok_or_else(|| Error::Invalid("layer=bundle requires `bundle` map".into()))?;
        if bundle.is_empty() {
            return Err(Error::Invalid("bundle must contain at least one layer".into()));
        }
        for (layer_name, b64) in bundle {
            if !matches!(layer_name.as_str(), "render" | "brightmaps" | "coverage") {
                return Err(Error::Invalid(format!("invalid bundle layer: {layer_name}")));
            }
            layer_inputs.push((layer_name.clone(), base64_decode(b64)?));
        }
    } else if matches!(req.layer.as_str(), "render" | "brightmaps" | "coverage") {
        let b64 = req.png_base64.as_deref().ok_or_else(|| Error::Invalid("missing `png_base64`".into()))?;
        layer_inputs.push((req.layer.clone(), base64_decode(b64)?));
    } else {
        return Err(Error::Invalid(format!("invalid layer: {}", req.layer)));
    }

    for (layer_name, png_bytes) in layer_inputs {
        let decoded = decode_png(&png_bytes, 4096)?;
        let normalized = encode_png(&decoded)?;
        entries.insert(format!("media/{layer_name}/{}.png", req.key), normalized);
    }

    let total_bytes: usize = entries.values().map(Vec::len).sum();
    if entries.len() > MAX_ARCHIVE_MEMBERS || total_bytes > MAX_ARCHIVE_BYTES {
        return Err(Error::Invalid("cooked texture archive exceeds 1024 entries or 64 MiB limit".into()));
    }
    write_pk4_bytes(&entries).map_err(Error::from)
}

/// Request for `POST /workspace/process`.
#[derive(Clone, Debug, Deserialize)]
pub struct WorkspaceProcessRequest {
    pub method: String,
    #[serde(default)]
    pub key: String,
    pub png_base64: String,
}

/// Pure-Rust 4x PNG processor matching `project/process.py:image4x` with crisp nearest-neighbor alpha.
pub fn workspace_process_png(req: &WorkspaceProcessRequest) -> Result<Vec<u8>, Error> {
    let filter = match req.method.as_str() {
        "faithful" => FilterType::Nearest,
        "bicubic" => FilterType::CatmullRom,
        "lanczos" | "revamp" | "remaster" | "hd" | "contours" | "fusion" | "ink" | "silk" | "clarity" => FilterType::Lanczos3,
        other => return Err(Error::Invalid(format!("unsupported CPU process method: {other}"))),
    };
    let png_bytes = base64_decode(&req.png_base64)?;
    let src = decode_png(&png_bytes, 1024)?;
    let dst_w = src.width() * 4;
    let dst_h = src.height() * 4;

    let mut upscaled = imageops::resize(&src, dst_w, dst_h, filter);
    // Crisp nearest-neighbor alpha channel matches `rgba.getchannel("A").resize(4x, NEAREST)`.
    let alpha_nearest = imageops::resize(&src, dst_w, dst_h, FilterType::Nearest);
    for (dst_px, alpha_px) in upscaled.pixels_mut().zip(alpha_nearest.pixels()) {
        dst_px[3] = alpha_px[3];
    }

    if matches!(req.method.as_str(), "revamp" | "remaster" | "hd" | "clarity") {
        let sharpened = imageops::unsharpen(&upscaled, 0.85, 2);
        for (dst_px, sharp_px) in upscaled.pixels_mut().zip(sharpened.pixels()) {
            dst_px[0] = sharp_px[0];
            dst_px[1] = sharp_px[1];
            dst_px[2] = sharp_px[2];
        }
    }

    encode_png(&upscaled)
}

#[derive(Clone, Debug, Deserialize)]
pub struct WorkspaceExportItem {
    pub key: String,
    pub png: String,
}

/// Request for `POST /workspace/export`.
#[derive(Clone, Debug, Deserialize)]
pub struct WorkspaceExportRequest {
    pub version: u32,
    pub edition: String,
    #[serde(default)]
    pub exact: bool,
    pub items: Vec<WorkspaceExportItem>,
}

/// Validates and packages 1..=128 texture edits into a deterministic `studio-project.zip`.
pub fn workspace_export_zip(req: &WorkspaceExportRequest) -> Result<Vec<u8>, Error> {
    if req.version != 1 {
        return Err(Error::Invalid("workspace export version must equal 1".into()));
    }
    validate_edition(&req.edition)?;
    if req.items.is_empty() || req.items.len() > 128 {
        return Err(Error::Invalid("select between 1 and 128 texture edits".into()));
    }

    let mut entries = BTreeMap::new();
    let mut seen_keys = BTreeSet::new();
    let mut total_pixels = 0u64;
    let mut manifest_items = Vec::with_capacity(req.items.len());

    for item in &req.items {
        validate_key(&item.key)?;
        if !seen_keys.insert(item.key.clone()) {
            return Err(Error::Invalid(format!("duplicate texture key: {}", item.key)));
        }
        let png_bytes = base64_decode(&item.png)?;
        let decoded = decode_png(&png_bytes, 4096)?;
        total_pixels = total_pixels.saturating_add(u64::from(decoded.width()) * u64::from(decoded.height()));
        if total_pixels > MAX_WORKSPACE_PIXELS {
            return Err(Error::Invalid("total exported pixels exceed 64M limit".into()));
        }
        let out_bytes = if req.exact { png_bytes } else { encode_png(&decoded)? };
        manifest_items.push(json!({
            "key": item.key,
            "width": decoded.width(),
            "height": decoded.height(),
            "sha256": sha256_hex(&out_bytes),
        }));
        entries.insert(format!("media/render/{}.png", item.key), out_bytes);
    }

    let mod_toml = format!("schema = 1\nid = \"bof3.{}.workspace\"\nname = \"Studio Workspace Export ({})\"\nversion = \"1.0.0\"\ncategory = \"textures\"\n", req.edition, req.edition);
    entries.insert("mod.toml".into(), mod_toml.into_bytes());
    let manifest_json = serde_json::to_vec_pretty(&json!({
        "schema": 1,
        "edition": req.edition,
        "exact": req.exact,
        "items": manifest_items,
    }))?;
    entries.insert("manifest.json".into(), manifest_json);
    write_pk4_bytes(&entries).map_err(Error::from)
}

/// Request for `POST /mix` and `POST /mix/subset`.
#[derive(Clone, Debug, Deserialize)]
pub struct MixPk4Request {
    pub id: String,
    pub name: String,
    pub archives_base64: Vec<String>,
    #[serde(default)]
    pub include_keys: Option<Vec<String>>,
    #[serde(default)]
    pub exclude_keys: Vec<String>,
}

/// Merges ordered `.pk4` / `.zip` archives and optionally filters draw-stream keys (`/mix` & `/mix/subset`).
pub fn mix_pk4_archives(req: &MixPk4Request) -> Result<Vec<u8>, Error> {
    if req.archives_base64.is_empty() {
        return Err(Error::Invalid("provide at least one archive to mix".into()));
    }
    let include_set: Option<BTreeSet<&str>> = req.include_keys.as_ref().map(|v| v.iter().map(String::as_str).collect());
    let exclude_set: BTreeSet<&str> = req.exclude_keys.iter().map(String::as_str).collect();

    let mut merged = BTreeMap::new();
    for b64 in &req.archives_base64 {
        let raw = base64_decode(b64)?;
        let archive = read_pk4_entries(&raw)?;
        for (path, data) in archive {
            if path == "mod.toml" || path == "mix-manifest.json" {
                continue;
            }
            if let Some(key) = media_key_from_path(&path) {
                if exclude_set.contains(key) {
                    continue;
                }
                if let Some(inc) = &include_set
                    && !inc.contains(key)
                {
                    continue;
                }
            }
            merged.insert(path, data);
        }
    }

    let total_bytes: usize = merged.values().map(Vec::len).sum();
    if merged.len() > MAX_ARCHIVE_MEMBERS || total_bytes > MAX_ARCHIVE_BYTES {
        return Err(Error::Invalid("mixed archive exceeds 1024 entries or 64 MiB limit".into()));
    }
    let digest_map: BTreeMap<String, String> = merged.iter().map(|(k, v)| (k.clone(), sha256_hex(v))).collect();
    let mod_toml = format!("schema = 1\nid = \"{}\"\nname = {}\nversion = \"1.0.0\"\ncategory = \"mix\"\n", req.id, serde_json::to_string(&req.name).unwrap_or_else(|_| "\"Mixed Pack\"".into()));
    merged.insert("mod.toml".into(), mod_toml.into_bytes());
    merged.insert("mix-manifest.json".into(), serde_json::to_vec_pretty(&json!({ "schema": 1, "entries": digest_map }))?);
    write_pk4_bytes(&merged).map_err(Error::from)
}

fn media_key_from_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("media/render/").or_else(|| path.strip_prefix("media/brightmaps/")).or_else(|| path.strip_prefix("media/coverage/"))?;
    rest.strip_suffix(".png")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip_io::base64_encode;

    fn tiny_png() -> Vec<u8> {
        let mut img = RgbaImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                let alpha = if x == 0 && y == 0 { 0 } else { 255 };
                img.put_pixel(x, y, image::Rgba([80, 140, 220, alpha]));
            }
        }
        encode_png(&img).expect("encode tiny png")
    }

    #[test]
    fn cooks_texture_layer_upscales_4x_and_exports_workspace_and_mix() {
        let png = tiny_png();
        let b64 = base64_encode(&png);

        let cooked =
            cook_texture_layer_pk4(&CookRequest { edition: "enhanced".into(), key: "ryu-idle-01".into(), layer: "render".into(), png_base64: Some(b64.clone()), bundle: None, base_pk4_base64: None })
                .expect("cook texture");
        let entries = read_pk4_entries(&cooked).expect("read cooked");
        assert!(entries.contains_key("media/render/ryu-idle-01.png"));

        let up = workspace_process_png(&WorkspaceProcessRequest { method: "revamp".into(), key: "ryu-idle-01".into(), png_base64: b64.clone() }).expect("process 4x");
        let up_img = decode_png(&up, 4096).expect("decode 4x");
        assert_eq!((up_img.width(), up_img.height()), (16, 16));
        assert_eq!(up_img.get_pixel(0, 0)[3], 0, "nearest alpha must stay transparent at (0,0)");
        assert_eq!(up_img.get_pixel(8, 8)[3], 255);

        let exported = workspace_export_zip(&WorkspaceExportRequest {
            version: 1,
            edition: "enhanced".into(),
            exact: false,
            items: vec![WorkspaceExportItem { key: "ryu-idle-01".into(), png: b64.clone() }, WorkspaceExportItem { key: "nina-idle-01".into(), png: b64 }],
        })
        .expect("export zip");
        let mixed = mix_pk4_archives(&MixPk4Request {
            id: "bof3.subset".into(),
            name: "Subset".into(),
            archives_base64: vec![base64_encode(&exported)],
            include_keys: Some(vec!["ryu-idle-01".into()]),
            exclude_keys: Vec::new(),
        })
        .expect("mix subset");
        let mixed_entries = read_pk4_entries(&mixed).expect("read mixed");
        assert!(mixed_entries.contains_key("media/render/ryu-idle-01.png"));
        assert!(!mixed_entries.contains_key("media/render/nina-idle-01.png"));
    }
}
