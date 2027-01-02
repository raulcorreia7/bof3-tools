// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Deterministic pure-Rust PKZIP (`.pk4` / `.zip`) reader/writer, CRC-32, base64, and SHA-256 helpers.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};

pub use bof3_emi::stored_zip::{FIXED_DOS_DATE, FIXED_DOS_TIME, crc32, encode as write_pk4_bytes, validate_path as validate_archive_path};

/// Errors produced while reading or decoding archive entries or base64 payloads.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Zip(#[from] bof3_emi::stored_zip::Error),
    #[error("truncated zip {0}")]
    Truncated(&'static str),
    #[error("{0}")]
    Format(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("invalid base64 character")]
    InvalidBase64,
}

/// Computes lowercase hex SHA-256 digest.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use core::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, Error> {
    let slice = bytes.get(off..off + 2).ok_or(Error::Truncated("u16"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, Error> {
    let slice = bytes.get(off..off + 4).ok_or(Error::Truncated("u32"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Reads a PKZIP archive (`.pk4` / `.zip`) supporting Stored (0) and Deflate (8) entries.
pub fn read_pk4_entries(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    if bytes.len() < 22 {
        return Err(Error::Format("archive too small to contain EOCD".into()));
    }
    let search_start = bytes.len().saturating_sub(22 + 65535);
    let eocd_pos =
        (search_start..=bytes.len() - 22).rev().find(|&pos| bytes[pos..pos + 4] == 0x0605_4B50u32.to_le_bytes()).ok_or_else(|| Error::Format("missing ZIP end of central directory".into()))?;

    let entry_count = usize::from(read_u16_le(bytes, eocd_pos + 10)?);
    let cd_size = read_u32_le(bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_u32_le(bytes, eocd_pos + 16)? as usize;
    let cd_end = cd_offset.checked_add(cd_size).ok_or_else(|| Error::Format("central directory overflow".into()))?;
    if cd_end > bytes.len() {
        return Err(Error::Format("central directory extends past end of archive".into()));
    }

    let mut out = BTreeMap::new();
    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if cursor + 46 > cd_end || bytes[cursor..cursor + 4] != 0x0201_4B50u32.to_le_bytes() {
            return Err(Error::Format("invalid ZIP central directory header".into()));
        }
        let method = read_u16_le(bytes, cursor + 10)?;
        let expected_crc = read_u32_le(bytes, cursor + 16)?;
        let comp_size = read_u32_le(bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32_le(bytes, cursor + 24)? as usize;
        let name_len = usize::from(read_u16_le(bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(bytes, cursor + 32)?);
        let local_offset = read_u32_le(bytes, cursor + 42)? as usize;

        let name_slice = bytes.get(cursor + 46..cursor + 46 + name_len).ok_or(Error::Truncated("entry name"))?;
        let name = core::str::from_utf8(name_slice).map_err(|_| Error::Format("non-UTF-8 entry name".into()))?.to_owned();
        cursor = cursor + 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }
        validate_archive_path(&name)?;

        if local_offset + 30 > bytes.len() || bytes[local_offset..local_offset + 4] != 0x0403_4B50u32.to_le_bytes() {
            return Err(Error::Format(format!("invalid local file header for {name}")));
        }
        let l_name_len = usize::from(read_u16_le(bytes, local_offset + 26)?);
        let l_extra_len = usize::from(read_u16_le(bytes, local_offset + 28)?);
        let data_start = local_offset + 30 + l_name_len + l_extra_len;
        let data_end = data_start.checked_add(comp_size).ok_or_else(|| Error::Format("compressed entry overflow".into()))?;
        let raw = bytes.get(data_start..data_end).ok_or(Error::Truncated("entry payload"))?;

        let payload = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(raw);
                let mut buf = Vec::with_capacity(uncomp_size.min(64 * 1024 * 1024));
                dec.read_to_end(&mut buf).map_err(|e| Error::Format(format!("deflate decode {name}: {e}")))?;
                buf
            }
            other => return Err(Error::Format(format!("unsupported ZIP compression method {other} for {name}"))),
        };
        if payload.len() != uncomp_size || crc32(&payload) != expected_crc {
            return Err(Error::Format(format!("CRC or size mismatch for {name}")));
        }
        out.insert(name, payload);
    }
    Ok(out)
}

/// Decodes standard or URL-safe base64 ignoring ASCII whitespace.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err(Error::InvalidBase64),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// Encodes raw bytes as standard base64.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pk4_round_trip_is_deterministic_and_blocks_traversal() {
        let mut entries = BTreeMap::new();
        entries.insert("mod.toml".into(), b"api_version = 1\n".to_vec());
        entries.insert("scripts/data.luau".into(), b"return 1\n".to_vec());
        let a = write_pk4_bytes(&entries).expect("write a");
        let b = write_pk4_bytes(&entries).expect("write b");
        assert_eq!(a, b);
        assert!(a.starts_with(b"PK\x03\x04"));
        let parsed = read_pk4_entries(&a).expect("read back");
        assert_eq!(parsed, entries);

        let mut bad = BTreeMap::new();
        bad.insert("../escape.txt".into(), b"nope".to_vec());
        assert!(write_pk4_bytes(&bad).is_err());
    }
}
