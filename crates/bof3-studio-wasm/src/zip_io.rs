//! Deterministic pure-Rust PKZIP (`.pk4` / `.zip`) reader/writer, CRC-32, base64, and SHA-256 helpers.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};

/// Fixed DOS modification time (00:00:00) for byte-reproducible archive builds.
pub const FIXED_DOS_TIME: u16 = 0x0000;
/// Fixed DOS modification date (1980-01-01) for byte-reproducible archive builds.
pub const FIXED_DOS_DATE: u16 = 0x0021;

/// Computes IEEE 802.3 CRC-32 (polynomial `0xEDB8_8320`).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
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

/// Validates a relative archive entry path against directory traversal or absolute paths.
pub fn validate_archive_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(format!("unsafe archive path: {path:?}"));
    }
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            return Err(format!("unsafe archive path segment in {path:?}"));
        }
    }
    Ok(())
}

/// Writes a deterministic Stored PKZIP archive (`.pk4` / `.zip`) from sorted entries.
pub fn write_pk4_bytes(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut count = 0u16;

    for (name, data) in entries {
        validate_archive_path(name)?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| "archive path too long")?;
        let data_len = u32::try_from(data.len()).map_err(|_| "archive entry exceeds 4 GiB")?;
        let offset = u32::try_from(out.len()).map_err(|_| "archive exceeds 4 GiB")?;
        let checksum = crc32(data);

        // Local file header (30 bytes + name + data).
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        out.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + name).
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        central.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        central.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        central.extend_from_slice(&checksum.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        count = count.checked_add(1).ok_or("too many archive entries")?;
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| "central directory offset overflow")?;
    let cd_size = u32::try_from(central.len()).map_err(|_| "central directory size overflow")?;
    out.extend_from_slice(&central);

    // End of central directory record (22 bytes).
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    Ok(out)
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, String> {
    let slice = bytes.get(off..off + 2).ok_or("truncated zip u16")?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = bytes.get(off..off + 4).ok_or("truncated zip u32")?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Reads a PKZIP archive (`.pk4` / `.zip`) supporting Stored (0) and Deflate (8) entries.
pub fn read_pk4_entries(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if bytes.len() < 22 {
        return Err("archive too small to contain EOCD".into());
    }
    let search_start = bytes.len().saturating_sub(22 + 65535);
    let eocd_pos = (search_start..=bytes.len() - 22).rev().find(|&pos| bytes[pos..pos + 4] == 0x0605_4B50u32.to_le_bytes()).ok_or("missing ZIP end of central directory")?;

    let entry_count = usize::from(read_u16_le(bytes, eocd_pos + 10)?);
    let cd_size = read_u32_le(bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_u32_le(bytes, eocd_pos + 16)? as usize;
    let cd_end = cd_offset.checked_add(cd_size).ok_or("central directory overflow")?;
    if cd_end > bytes.len() {
        return Err("central directory extends past end of archive".into());
    }

    let mut out = BTreeMap::new();
    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if cursor + 46 > cd_end || bytes[cursor..cursor + 4] != 0x0201_4B50u32.to_le_bytes() {
            return Err("invalid ZIP central directory header".into());
        }
        let method = read_u16_le(bytes, cursor + 10)?;
        let expected_crc = read_u32_le(bytes, cursor + 16)?;
        let comp_size = read_u32_le(bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32_le(bytes, cursor + 24)? as usize;
        let name_len = usize::from(read_u16_le(bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(bytes, cursor + 32)?);
        let local_offset = read_u32_le(bytes, cursor + 42)? as usize;

        let name_slice = bytes.get(cursor + 46..cursor + 46 + name_len).ok_or("truncated entry name")?;
        let name = core::str::from_utf8(name_slice).map_err(|_| "non-UTF-8 entry name")?.to_owned();
        cursor = cursor + 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }
        validate_archive_path(&name)?;

        if local_offset + 30 > bytes.len() || bytes[local_offset..local_offset + 4] != 0x0403_4B50u32.to_le_bytes() {
            return Err(format!("invalid local file header for {name}"));
        }
        let l_name_len = usize::from(read_u16_le(bytes, local_offset + 26)?);
        let l_extra_len = usize::from(read_u16_le(bytes, local_offset + 28)?);
        let data_start = local_offset + 30 + l_name_len + l_extra_len;
        let data_end = data_start.checked_add(comp_size).ok_or("compressed entry overflow")?;
        let raw = bytes.get(data_start..data_end).ok_or("truncated entry payload")?;

        let payload = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(raw);
                let mut buf = Vec::with_capacity(uncomp_size.min(64 * 1024 * 1024));
                dec.read_to_end(&mut buf).map_err(|e| format!("deflate decode {name}: {e}"))?;
                buf
            }
            other => return Err(format!("unsupported ZIP compression method {other} for {name}")),
        };
        if payload.len() != uncomp_size || crc32(&payload) != expected_crc {
            return Err(format!("CRC or size mismatch for {name}"));
        }
        out.insert(name, payload);
    }
    Ok(out)
}

/// Decodes standard or URL-safe base64 ignoring ASCII whitespace.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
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
            _ => return Err("invalid base64 character".into()),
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
