// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Procedural fallback textures for missing or corrupt modern replacement assets.
//!
//! Produces a Valve-style magenta/black checkerboard RGBA8 error texture and a flat tangent-space
//! normal map `(128, 128, 255, 255)` with zero external assets or dependencies.

use std::io::Cursor;

use image::{ImageBuffer, ImageFormat, Rgba};

/// Default square dimension for generated placeholder textures.
pub const PLACEHOLDER_SIZE: u32 = 32;
/// Checker square width in pixels for the missing-texture pattern.
pub const PLACEHOLDER_CELL_SIZE: u32 = 8;
/// Magenta RGBA8 error color (`#FF00FF`).
pub const ERROR_MAGENTA: [u8; 4] = [255, 0, 255, 255];
/// Black RGBA8 error color (`#000000`).
pub const ERROR_BLACK: [u8; 4] = [0, 0, 0, 255];
/// Flat tangent-space normal vector `(0, 0, 1)` encoded as RGBA8.
pub const FLAT_NORMAL_RGBA: [u8; 4] = [128, 128, 255, 255];

/// Generates a magenta/black checkerboard RGBA8 buffer of `size x size` pixels.
pub fn missing_texture_rgba(size: u32, cell_size: u32) -> Vec<u8> {
    let dim = size.max(1);
    let cell = cell_size.max(1);
    let mut out = Vec::with_capacity((dim as usize) * (dim as usize) * 4);
    for y in 0..dim {
        for x in 0..dim {
            let is_magenta = ((x / cell) + (y / cell)).is_multiple_of(2);
            out.extend_from_slice(if is_magenta { &ERROR_MAGENTA } else { &ERROR_BLACK });
        }
    }
    out
}

/// Generates a flat `(128, 128, 255, 255)` tangent-space normal map RGBA8 buffer.
pub fn flat_normal_rgba(size: u32) -> Vec<u8> {
    let dim = size.max(1);
    let pixels = (dim as usize) * (dim as usize);
    let mut out = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        out.extend_from_slice(&FLAT_NORMAL_RGBA);
    }
    out
}

/// Encodes the default magenta/black missing-texture checkerboard as PNG bytes.
pub fn missing_texture_png(size: u32, cell_size: u32) -> Option<Vec<u8>> {
    encode_png(size.max(1), missing_texture_rgba(size, cell_size))
}

/// Encodes the default flat tangent-space normal map as PNG bytes.
pub fn flat_normal_png(size: u32) -> Option<Vec<u8>> {
    encode_png(size.max(1), flat_normal_rgba(size))
}

/// Resolves PNG bytes for a replacement texture path, falling back to the checkerboard error
/// texture (or flat normal for `_n` companion paths) when missing or corrupt on disk.
pub fn resolve_texture(path: &str, bytes: Option<&[u8]>) -> Vec<u8> {
    if let Some(raw) = bytes
        && image::load_from_memory(raw).is_ok()
    {
        return raw.to_vec();
    }
    if super::substitution_kinds::detect_companion_channel(path) == Some("normal") {
        flat_normal_png(PLACEHOLDER_SIZE).unwrap_or_default()
    } else {
        missing_texture_png(PLACEHOLDER_SIZE, PLACEHOLDER_CELL_SIZE).unwrap_or_default()
    }
}

fn encode_png(size: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let buf: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(size, size, rgba)?;
    let mut cursor = Cursor::new(Vec::new());
    buf.write_to(&mut cursor, ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_textures_produce_checkerboard_and_flat_normal() {
        let rgba = missing_texture_rgba(16, 8);
        assert_eq!(rgba.len(), 16 * 16 * 4);
        assert_eq!(&rgba[0..4], &ERROR_MAGENTA);
        let cell_right = 8 * 4;
        assert_eq!(&rgba[cell_right..cell_right + 4], &ERROR_BLACK);
        let cell_diag = (8 * 16 + 8) * 4;
        assert_eq!(&rgba[cell_diag..cell_diag + 4], &ERROR_MAGENTA);

        let normal = flat_normal_rgba(8);
        assert_eq!(normal.len(), 8 * 8 * 4);
        assert!(normal.as_chunks::<4>().0.iter().all(|px| *px == FLAT_NORMAL_RGBA));

        // Corrupt bytes fall back to magenta/black PNG; `_n` falls back to flat normal PNG.
        let fallback_albedo = resolve_texture("textures/missing.png", Some(b"not-a-png"));
        let decoded_albedo = image::load_from_memory_with_format(&fallback_albedo, ImageFormat::Png).expect("png").to_rgba8();
        assert_eq!(decoded_albedo.get_pixel(0, 0).0, ERROR_MAGENTA);
        assert_eq!(decoded_albedo.get_pixel(PLACEHOLDER_CELL_SIZE, 0).0, ERROR_BLACK);

        let fallback_norm = resolve_texture("media/normals/missing_n.png", None);
        let decoded_norm = image::load_from_memory_with_format(&fallback_norm, ImageFormat::Png).expect("normal png").to_rgba8();
        assert_eq!(decoded_norm.get_pixel(0, 0).0, FLAT_NORMAL_RGBA);
    }
}
