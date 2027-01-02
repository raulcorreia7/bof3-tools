// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Pure-Rust port of `/character-pack` (`actors/character_packs.py`):
//! exact BOF3 `GFX_DecodeLzss` ring decoder, actor texel unpacker, FNV-1a cell draw keys,
//! and deterministic `character.zip` packager.

use std::collections::BTreeMap;
use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::json;

use crate::palettes::bgr555_to_rgb;
use crate::zip_io::{Error, base64_decode, write_pk4_bytes};

/// Exact BOF3 `GFX_DecodeLzss` decoder: 512-byte ring initialized with 494 zero bytes.
pub fn decode_bof3_lzss(source: &[u8], count: usize) -> Result<Vec<u8>, Error> {
    if count > 4 * 1024 * 1024 {
        return Err(Error::Invalid("LZSS output count exceeds 4 MiB safety limit".into()));
    }
    let mut out = vec![0u8; 494];
    out.reserve(count);
    let mut pos_in = 0usize;
    let target = count + 494;

    while out.len() < target {
        let flags = *source.get(pos_in).ok_or_else(|| Error::Invalid("truncated LZSS flag byte".into()))?;
        pos_in += 1;
        for bit in 0..8 {
            if (flags & (1 << bit)) != 0 {
                let lit = *source.get(pos_in).ok_or_else(|| Error::Invalid("truncated LZSS literal".into()))?;
                pos_in += 1;
                out.push(lit);
            } else {
                let lo = usize::from(*source.get(pos_in).ok_or_else(|| Error::Invalid("truncated LZSS match lo".into()))?);
                let hi = usize::from(*source.get(pos_in + 1).ok_or_else(|| Error::Invalid("truncated LZSS match hi".into()))?);
                pos_in += 2;
                let ring_pos = lo | ((hi & 16) << 4);
                let mut rel = (ring_pos as isize) - ((out.len() & 511) as isize);
                if rel >= 0 {
                    rel -= 512;
                }
                let run_len = (hi & 15) + 3;
                for _ in 0..run_len {
                    let src_idx = (out.len() as isize + rel) as usize;
                    let byte = out[src_idx];
                    out.push(byte);
                }
            }
            if out.len() >= target {
                break;
            }
        }
    }
    Ok(out[494..target].to_vec())
}

/// Computes FNV-1a 64-bit draw key over raw cell RGBA pixels.
pub fn fnv1a64_cell_key(rgba: &[u8]) -> String {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in rgba {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("{hash:016x}")
}

#[derive(Clone, Debug, Deserialize)]
pub struct CharacterCellSpec {
    pub key: Option<String>,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub encoding: String,
    pub data_base64: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Request {
    pub id: String,
    pub name: String,
    pub clut: Vec<u16>,
    pub cells: Vec<CharacterCellSpec>,
}

/// Decodes raw/LZSS actor cells against a PS1 BGR555 CLUT and packages `character.zip`.
pub fn cook_character_pack_zip(req: &Request) -> Result<Vec<u8>, Error> {
    if req.id.is_empty() || !req.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')) {
        return Err(Error::Invalid(format!("invalid character pack id: {:?}", req.id)));
    }
    if req.clut.len() != 16 && req.clut.len() != 256 {
        return Err(Error::Invalid("character CLUT must contain 16 or 256 BGR555 words".into()));
    }
    if req.cells.is_empty() || req.cells.len() > 256 {
        return Err(Error::Invalid("character pack must contain 1..=256 cells".into()));
    }

    let mut entries = BTreeMap::new();
    let mut cell_records = Vec::with_capacity(req.cells.len());

    for (idx, cell) in req.cells.iter().enumerate() {
        if cell.width == 0 || cell.height == 0 || cell.width > 512 || cell.height > 512 {
            return Err(Error::Invalid(format!("invalid character cell dimensions {}x{}", cell.width, cell.height)));
        }
        let expected_pixels = (cell.width as usize) * (cell.height as usize);
        let raw = base64_decode(&cell.data_base64)?;
        let indices = match cell.encoding.as_str() {
            "lzss" => decode_bof3_lzss(&raw, expected_pixels)?,
            "" | "raw" => {
                if raw.len() != expected_pixels {
                    return Err(Error::Invalid(format!("cell {idx} raw pixel length mismatch")));
                }
                raw
            }
            other => return Err(Error::Invalid(format!("unsupported cell encoding: {other}"))),
        };

        let mut img = RgbaImage::new(cell.width, cell.height);
        for (p, &clut_idx) in indices.iter().enumerate() {
            let word = *req.clut.get(usize::from(clut_idx)).unwrap_or(&0);
            let [r, g, b] = bgr555_to_rgb(word);
            let a = if word == 0 { 0 } else { 255 };
            img.put_pixel((p as u32) % cell.width, (p as u32) / cell.width, Rgba([r, g, b, a]));
        }
        let draw_key = cell.key.clone().unwrap_or_else(|| format!("cell-{}", fnv1a64_cell_key(img.as_raw())));
        let mut png_buf = Cursor::new(Vec::new());
        img.write_to(&mut png_buf, ImageFormat::Png).map_err(|e| Error::Invalid(format!("encode cell PNG: {e}")))?;
        entries.insert(format!("media/render/{draw_key}.png"), png_buf.into_inner());
        cell_records.push(json!({ "index": idx, "key": draw_key, "width": cell.width, "height": cell.height }));
    }

    let mod_toml =
        format!("schema = 1\nid = \"{}\"\nname = {}\nversion = \"1.0.0\"\ncategory = \"characters\"\n", req.id, serde_json::to_string(&req.name).unwrap_or_else(|_| "\"Character Pack\"".into()));
    entries.insert("mod.toml".into(), mod_toml.into_bytes());
    entries.insert("character.json".into(), serde_json::to_vec_pretty(&json!({ "schema": 1, "id": req.id, "name": req.name, "cells": cell_records }))?);
    write_pk4_bytes(&entries).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip_io::{base64_encode, read_pk4_entries};

    #[test]
    fn decodes_bof3_lzss_and_cooks_character_pack_zip() {
        // Flag byte 0xFF => 8 literal bytes [1, 2, 1, 2, 1, 2, 1, 2].
        let encoded = [0xFFu8, 1, 2, 1, 2, 1, 2, 1, 2];
        let decoded = decode_bof3_lzss(&encoded, 8).expect("decode literals");
        assert_eq!(decoded, vec![1, 2, 1, 2, 1, 2, 1, 2]);

        // Flag byte 0x01: 1 literal (7) at ring pos 494, then back-reference to ring pos 494 (lo=238, hi=16|0 => len 3).
        let rle = [0x01u8, 7, 238, 16];
        let decoded_rle = decode_bof3_lzss(&rle, 4).expect("decode lzss back-ref");
        assert_eq!(decoded_rle, vec![7, 7, 7, 7]);

        let mut clut = vec![0u16; 16];
        clut[1] = 0x7C00;
        clut[2] = 0x03E0;
        let zip = cook_character_pack_zip(&Request {
            id: "bof3.ryu_custom".into(),
            name: "Ryu Custom".into(),
            clut,
            cells: vec![CharacterCellSpec { key: None, width: 4, height: 2, encoding: "lzss".into(), data_base64: base64_encode(&encoded) }],
        })
        .expect("cook character zip");
        let entries = read_pk4_entries(&zip).expect("read character zip");
        assert!(entries.contains_key("mod.toml"));
        assert!(entries.contains_key("character.json"));
        assert!(entries.keys().any(|k| k.starts_with("media/render/cell-")));
    }
}
