// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Pure-Rust port of `/palettes/cook` (`artwork/palettes.py`): lossless PS1 BGR555 CLUT
//! interchange (`json`, `clut`, `png`, `gpl`, `pal`), STP-preserving recolor, and `.zip` cooking.

use std::collections::BTreeMap;
use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::zip_io::{Error, base64_decode, sha256_hex, write_pk4_bytes};

pub const CLUT_FORMAT: &str = "bof3-clut-v1";

/// Converts one PS1 BGR555 16-bit CLUT word into 8-bit `[r, g, b]`.
pub const fn bgr555_to_rgb(word: u16) -> [u8; 3] {
    let r5 = (word & 31) as u8;
    let g5 = ((word >> 5) & 31) as u8;
    let b5 = ((word >> 10) & 31) as u8;
    [(r5 << 3) | (r5 >> 2), (g5 << 3) | (g5 >> 2), (b5 << 3) | (b5 >> 2)]
}

/// Recolors a PS1 BGR555 word while preserving bit-15 semi-transparency (STP) semantics:
/// transparent zero stays `0x0000`, opaque black becomes `0x8000`.
pub const fn recolor_bgr555(orig_word: u16, rgb: [u8; 3], alpha: Option<u8>) -> u16 {
    if matches!(alpha, Some(0)) {
        return 0;
    }
    let color = ((rgb[0] as u16) >> 3) | (((rgb[1] as u16) >> 3) << 5) | (((rgb[2] as u16) >> 3) << 10);
    if color == 0 { if alpha.is_none() && orig_word == 0 { 0 } else { 0x8000 } } else { (orig_word & 0x8000) | color }
}

/// Encodes CLUT words to a `16 x N` RGBA swatch PNG.
pub fn encode_clut_swatch_png(words: &[u16]) -> Result<Vec<u8>, Error> {
    if words.is_empty() || !words.len().is_multiple_of(16) {
        return Err(Error::Invalid("CLUT word count must be a non-zero multiple of 16".into()));
    }
    let rows = (words.len() / 16) as u32;
    let mut img = RgbaImage::new(16, rows);
    for (idx, &word) in words.iter().enumerate() {
        let [r, g, b] = bgr555_to_rgb(word);
        let a = if word == 0 { 0 } else { 255 };
        img.put_pixel((idx % 16) as u32, (idx / 16) as u32, Rgba([r, g, b, a]));
    }
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::Invalid(format!("encode CLUT PNG: {e}")))?;
    Ok(out.into_inner())
}

/// Encodes CLUT words in GIMP `.gpl` or JASC `.pal` format.
pub fn encode_clut_text(id: &str, words: &[u16], jasc: bool) -> String {
    let mut lines =
        if jasc { vec!["JASC-PAL".to_owned(), "0100".to_owned(), words.len().to_string()] } else { vec!["GIMP Palette".to_owned(), format!("Name: {id}"), "Columns: 16".to_owned(), "#".to_owned()] };
    for (i, &word) in words.iter().enumerate() {
        let [r, g, b] = bgr555_to_rgb(word);
        if jasc {
            lines.push(format!("{r} {g} {b}"));
        } else {
            lines.push(format!("{r} {g} {b}\tIndex {i:04}"));
        }
    }
    let sep = if jasc { "\r\n" } else { "\n" };
    format!("{}{sep}", lines.join(sep))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CellInput {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub indices_base64: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CookRequest {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub words: Vec<u16>,
    #[serde(default)]
    pub overrides: BTreeMap<usize, [u8; 3]>,
    #[serde(default)]
    pub cells: Vec<CellInput>,
}

/// Cooks a verified PS1 BGR555 CLUT palette pack (`.zip`) with `.clut`, `.json`, `.png`, `.gpl`, `.pal`, and optional recolored cells.
pub fn cook_palette_zip(req: &CookRequest) -> Result<Vec<u8>, Error> {
    if req.id.is_empty() || !req.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')) {
        return Err(Error::Invalid(format!("invalid palette id: {:?}", req.id)));
    }
    if req.words.len() != 16 && req.words.len() != 256 {
        return Err(Error::Invalid("CLUT must contain exactly 16 or 256 BGR555 words".into()));
    }

    let mut words = req.words.clone();
    for (&idx, &rgb) in &req.overrides {
        let slot = words.get_mut(idx).ok_or_else(|| Error::Invalid(format!("palette override index {idx} out of range")))?;
        *slot = recolor_bgr555(*slot, rgb, None);
    }

    let mut clut_bytes = Vec::with_capacity(words.len() * 2);
    for &w in &words {
        clut_bytes.extend_from_slice(&w.to_le_bytes());
    }
    let sha = sha256_hex(&clut_bytes);
    let doc_json = serde_json::to_vec(&json!({
        "format": CLUT_FORMAT,
        "id": req.id,
        "sha256": sha,
        "words": words,
    }))?;
    let swatch_png = encode_clut_swatch_png(&words)?;
    let gpl = encode_clut_text(&req.id, &words, false);
    let pal = encode_clut_text(&req.id, &words, true);

    let mut entries = BTreeMap::new();
    let display_name = req.name.as_deref().unwrap_or(&req.id);
    let mod_toml = format!(
        "schema = 1\nid = \"bof3.palette.{}\"\nname = {}\nversion = \"1.0.0\"\ncategory = \"palettes\"\n",
        req.id,
        serde_json::to_string(display_name).unwrap_or_else(|_| "\"Palette\"".into())
    );
    entries.insert("mod.toml".into(), mod_toml.into_bytes());
    entries.insert(format!("palettes/{}.clut", req.id), clut_bytes);
    entries.insert(format!("palettes/{}.json", req.id), doc_json);
    entries.insert(format!("palettes/{}.png", req.id), swatch_png);
    entries.insert(format!("palettes/{}.gpl", req.id), gpl.into_bytes());
    entries.insert(format!("palettes/{}.pal", req.id), pal.into_bytes());

    for cell in &req.cells {
        if cell.width == 0 || cell.height == 0 || cell.width > 1024 || cell.height > 1024 {
            return Err(Error::Invalid(format!("invalid cell dimensions for {}", cell.key)));
        }
        let indices = base64_decode(&cell.indices_base64)?;
        if indices.len() != (cell.width as usize) * (cell.height as usize) {
            return Err(Error::Invalid(format!("cell {} index count mismatch", cell.key)));
        }
        let mut img = RgbaImage::new(cell.width, cell.height);
        for (i, &idx) in indices.iter().enumerate() {
            let word = *words.get(usize::from(idx)).unwrap_or(&0);
            let [r, g, b] = bgr555_to_rgb(word);
            let a = if word == 0 { 0 } else { 255 };
            img.put_pixel((i as u32) % cell.width, (i as u32) / cell.width, Rgba([r, g, b, a]));
        }
        let mut png_buf = Cursor::new(Vec::new());
        img.write_to(&mut png_buf, ImageFormat::Png).map_err(|e| Error::Invalid(format!("encode cell png: {e}")))?;
        entries.insert(format!("media/render/{}.png", cell.key), png_buf.into_inner());
    }

    write_pk4_bytes(&entries).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip_io::{base64_encode, read_pk4_entries};

    #[test]
    fn bgr555_stp_semantics_and_palette_zip_cook_work() {
        assert_eq!(bgr555_to_rgb(0x001F), [255, 0, 0]);
        assert_eq!(bgr555_to_rgb(0x03E0), [0, 255, 0]);
        assert_eq!(bgr555_to_rgb(0x7C00), [0, 0, 255]);
        // Transparent black stays 0, opaque black gets bit-15 STP (0x8000).
        assert_eq!(recolor_bgr555(0, [0, 0, 0], None), 0);
        assert_eq!(recolor_bgr555(0x001F, [0, 0, 0], None), 0x8000);
        assert_eq!(recolor_bgr555(0, [0, 0, 0], Some(255)), 0x8000);
        assert_eq!(recolor_bgr555(0x801F, [255, 0, 0], Some(0)), 0);

        let mut words = vec![0u16; 16];
        words[1] = 0x001F;
        let zip = cook_palette_zip(&CookRequest {
            id: "ryu_slot0".into(),
            name: Some("Ryu Crimson".into()),
            words,
            overrides: BTreeMap::from([(2, [0, 255, 0])]),
            cells: vec![CellInput { key: "ryu-cell-0".into(), width: 2, height: 2, indices_base64: base64_encode(&[0, 1, 2, 0]) }],
        })
        .expect("cook palette zip");
        let entries = read_pk4_entries(&zip).expect("read palette zip");
        assert!(entries.contains_key("palettes/ryu_slot0.clut"));
        assert!(entries.contains_key("palettes/ryu_slot0.json"));
        assert!(entries.contains_key("palettes/ryu_slot0.png"));
        assert!(entries.contains_key("palettes/ryu_slot0.gpl"));
        assert!(entries.contains_key("palettes/ryu_slot0.pal"));
        assert!(entries.contains_key("media/render/ryu-cell-0.png"));
    }
}
