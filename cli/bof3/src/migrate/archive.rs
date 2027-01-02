// SPDX-License-Identifier: MIT
//! Deterministic PKZIP (`.zip` / legacy `.pk4`) and directory I/O for `bof3 migrate`.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path};

use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};

const ZIP_LOCAL_SIG: u32 = 0x0403_4B50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4B50;
const ZIP_EOCD_SIG: u32 = 0x0605_4B50;
const ZIP_VERSION_NEEDED: u16 = 20;
const ZIP_METHOD_STORED: u16 = 0;
const ZIP_METHOD_DEFLATED: u16 = 8;
/// Normalized DOS timestamp: 1980-01-01 00:00:00 UTC.
const ZIP_EPOCH_TIME: u16 = 0x0000;
const ZIP_EPOCH_DATE: u16 = 0x0021;
const ZIP_EOCD_MIN_LEN: usize = 22;
const ZIP_MAX_COMMENT_LEN: usize = u16::MAX as usize;
const ZIP_FLAG_UTF8: u16 = 1 << 11;
const ZIP_MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;

/// Returns true when the file starts with a local ZIP header or EOCD signature.
pub fn is_zip_file(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    let sig = u32::from_le_bytes(magic);
    sig == ZIP_LOCAL_SIG || sig == ZIP_EOCD_SIG
}

/// Validates and normalizes an archive-relative POSIX path.
pub fn validate_entry_path(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("empty archive entry path".into());
    }
    if raw.contains('\0') {
        return Err(format!("archive entry contains NUL byte: {raw:?}"));
    }
    if raw.contains('\\') {
        return Err(format!("archive entry must use '/' separators: {raw:?}"));
    }
    if raw.starts_with('/') {
        return Err(format!("archive entry must be relative: {raw:?}"));
    }
    if raw.as_bytes().get(1) == Some(&b':') {
        return Err(format!("archive entry must not contain a drive prefix: {raw:?}"));
    }
    for segment in raw.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("invalid archive entry path: {raw:?}"));
        }
    }
    Ok(raw.to_string())
}

/// Rejects bundled 60fps opening movie assets excluded by release asset policy.
pub fn reject_forbidden_asset(entry_path: &str) -> Result<(), String> {
    let lower = entry_path.to_ascii_lowercase();
    let filename = lower.rsplit('/').next().unwrap_or(&lower);
    let forbidden_opening = filename.starts_with("opening-") && filename.ends_with(".mpg");
    if lower.contains("opening-60fps") || forbidden_opening {
        return Err(format!("refusing to migrate forbidden opening movie asset: {entry_path}"));
    }
    Ok(())
}

/// Reads all file entries from a `.zip` or legacy `.pk4` archive (STORED and DEFLATED).
pub fn read_zip_entries(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let data = fs::read(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    parse_zip_bytes(&data)
}

/// Parses PKZIP bytes supporting method 0 (stored) and method 8 (deflated).
pub fn parse_zip_bytes(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let eocd = find_eocd(data)?;
    let total_entries = read_u16(data, eocd + 10)? as usize;
    let cd_size = read_u32(data, eocd + 12)? as usize;
    let cd_offset = read_u32(data, eocd + 16)? as usize;
    let cd_end = cd_offset.checked_add(cd_size).filter(|&end| end <= eocd).ok_or_else(|| "corrupt ZIP: central directory exceeds archive bounds".to_string())?;

    let mut cursor = cd_offset;
    let mut entries = BTreeMap::new();
    for _ in 0..total_entries {
        if cursor + 46 > cd_end || read_u32(data, cursor)? != ZIP_CENTRAL_SIG {
            return Err("corrupt ZIP: invalid central directory header".into());
        }
        let method = read_u16(data, cursor + 10)?;
        let expected_crc = read_u32(data, cursor + 16)?;
        let comp_size = read_u32(data, cursor + 20)? as usize;
        let uncomp_size = read_u32(data, cursor + 24)? as u64;
        let name_len = read_u16(data, cursor + 28)? as usize;
        let extra_len = read_u16(data, cursor + 30)? as usize;
        let comment_len = read_u16(data, cursor + 32)? as usize;
        let local_offset = read_u32(data, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let next_cursor = name_end + extra_len + comment_len;
        if next_cursor > cd_end {
            return Err("corrupt ZIP: central directory entry truncated".into());
        }
        let raw_name = std::str::from_utf8(&data[name_start..name_end]).map_err(|err| format!("corrupt ZIP: non-UTF-8 entry name: {err}"))?;
        cursor = next_cursor;
        if raw_name.ends_with('/') {
            continue;
        }
        let name = validate_entry_path(raw_name)?;
        reject_forbidden_asset(&name)?;
        if uncomp_size > ZIP_MAX_ENTRY_BYTES {
            return Err(format!("archive entry exceeds size limit: {name}"));
        }
        let payload = read_local_payload(data, local_offset, method, comp_size, uncomp_size, expected_crc, &name)?;
        if entries.insert(name.clone(), payload).is_some() {
            return Err(format!("duplicate archive entry: {name}"));
        }
    }
    Ok(entries)
}

fn find_eocd(data: &[u8]) -> Result<usize, String> {
    if data.len() < ZIP_EOCD_MIN_LEN {
        return Err("corrupt ZIP: file too short".into());
    }
    let search_start = data.len().saturating_sub(ZIP_EOCD_MIN_LEN + ZIP_MAX_COMMENT_LEN);
    let mut pos = data.len() - ZIP_EOCD_MIN_LEN;
    loop {
        if read_u32(data, pos)? == ZIP_EOCD_SIG {
            let comment_len = read_u16(data, pos + 20)? as usize;
            if pos + ZIP_EOCD_MIN_LEN + comment_len == data.len() {
                return Ok(pos);
            }
        }
        if pos == search_start {
            break;
        }
        pos -= 1;
    }
    Err("corrupt ZIP: end of central directory record not found".into())
}

fn read_local_payload(data: &[u8], local_offset: usize, method: u16, comp_size: usize, uncomp_size: u64, expected_crc: u32, entry_name: &str) -> Result<Vec<u8>, String> {
    if local_offset + 30 > data.len() || read_u32(data, local_offset)? != ZIP_LOCAL_SIG {
        return Err(format!("corrupt ZIP: invalid local header for {entry_name}"));
    }
    let name_len = read_u16(data, local_offset + 26)? as usize;
    let extra_len = read_u16(data, local_offset + 28)? as usize;
    let start = local_offset.checked_add(30).and_then(|v| v.checked_add(name_len)).and_then(|v| v.checked_add(extra_len)).ok_or_else(|| format!("corrupt ZIP: offset overflow for {entry_name}"))?;
    let end = start.checked_add(comp_size).filter(|&v| v <= data.len()).ok_or_else(|| format!("corrupt ZIP: truncated payload for {entry_name}"))?;
    let compressed = &data[start..end];
    let decoded = match method {
        ZIP_METHOD_STORED => {
            if compressed.len() as u64 != uncomp_size {
                return Err(format!("corrupt ZIP: stored size mismatch for {entry_name}"));
            }
            compressed.to_vec()
        }
        ZIP_METHOD_DEFLATED => {
            let decoder = DeflateDecoder::new(compressed);
            let mut limited = decoder.take(uncomp_size.saturating_add(1));
            let mut out = Vec::with_capacity(uncomp_size as usize);
            limited.read_to_end(&mut out).map_err(|err| format!("corrupt ZIP: inflate failed for {entry_name}: {err}"))?;
            if out.len() as u64 != uncomp_size {
                return Err(format!("corrupt ZIP: inflated size mismatch for {entry_name}"));
            }
            out
        }
        other => {
            return Err(format!("unsupported ZIP compression method {other} for {entry_name}"));
        }
    };
    let actual_crc = crc32(&decoded);
    if actual_crc != expected_crc {
        return Err(format!("corrupt ZIP: CRC32 mismatch for {entry_name} (expected {expected_crc:#010x}, got {actual_crc:#010x})"));
    }
    Ok(decoded)
}

/// Writes a deterministic stored PKZIP archive (sorted entries, normalized epoch timestamps).
pub fn write_stored_zip(path: &Path, entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    }
    let bytes = encode_stored_zip(entries)?;
    let mut file = File::create(path).map_err(|err| format!("create {}: {err}", path.display()))?;
    file.write_all(&bytes).map_err(|err| format!("write {}: {err}", path.display()))?;
    Ok(bytes)
}

/// Encodes entries into deterministic stored PKZIP bytes in memory.
pub fn encode_stored_zip(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let entry_count = u16::try_from(entries.len()).map_err(|_| format!("too many archive entries ({})", entries.len()))?;

    for (name, data) in entries {
        validate_entry_path(name)?;
        reject_forbidden_asset(name)?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| format!("entry path too long: {name}"))?;
        let data_len = u32::try_from(data.len()).map_err(|_| format!("entry exceeds 4 GiB limit: {name}"))?;
        let offset = u32::try_from(out.len()).map_err(|_| "archive exceeds 4 GiB ZIP32 offset limit".to_string())?;
        let sum = crc32(data);
        let flags = if name.is_ascii() { 0 } else { ZIP_FLAG_UTF8 };

        // Local file header (stored, DOS epoch timestamp).
        out.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
        out.extend_from_slice(&ZIP_VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&ZIP_METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&ZIP_EPOCH_TIME.to_le_bytes());
        out.extend_from_slice(&ZIP_EPOCH_DATE.to_le_bytes());
        out.extend_from_slice(&sum.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header.
        central.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
        central.extend_from_slice(&ZIP_VERSION_NEEDED.to_le_bytes());
        central.extend_from_slice(&ZIP_VERSION_NEEDED.to_le_bytes());
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&ZIP_METHOD_STORED.to_le_bytes());
        central.extend_from_slice(&ZIP_EPOCH_TIME.to_le_bytes());
        central.extend_from_slice(&ZIP_EPOCH_DATE.to_le_bytes());
        central.extend_from_slice(&sum.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_size = u32::try_from(central.len()).map_err(|_| "central directory exceeds 4 GiB".to_string())?;
    let cd_offset = u32::try_from(out.len()).map_err(|_| "archive exceeds 4 GiB ZIP32 offset limit".to_string())?;
    out.extend_from_slice(&central);

    // End of central directory.
    out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// Recursively reads all regular files from a directory using sorted POSIX relative paths.
pub fn read_dir_entries(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut entries = BTreeMap::new();
    collect_dir_entries(root, root, &mut entries)?;
    Ok(entries)
}

fn collect_dir_entries(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut children =
        fs::read_dir(dir).map_err(|err| format!("read dir {}: {err}", dir.display()))?.collect::<Result<Vec<_>, _>>().map_err(|err| format!("read dir entry in {}: {err}", dir.display()))?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let name = child.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | ".DS_Store" | ".studio_sync_stamp") {
            continue;
        }
        let path = child.path();
        let file_type = child.file_type().map_err(|err| format!("stat {}: {err}", path.display()))?;
        if file_type.is_symlink() {
            return Err(format!("refusing to follow symlink: {}", path.display()));
        }
        if file_type.is_dir() {
            collect_dir_entries(root, &path, out)?;
        } else if file_type.is_file() {
            let rel = path.strip_prefix(root).map_err(|err| format!("strip prefix {}: {err}", path.display()))?;
            let mut parts = Vec::new();
            for comp in rel.components() {
                if let Component::Normal(seg) = comp {
                    parts.push(seg.to_str().ok_or_else(|| format!("non-UTF-8 path: {}", path.display()))?);
                }
            }
            let key = validate_entry_path(&parts.join("/"))?;
            reject_forbidden_asset(&key)?;
            let data = fs::read(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
            out.insert(key, data);
        }
    }
    Ok(())
}

/// Writes sorted entries into an unpacked directory.
pub fn write_dir_entries(root: &Path, entries: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| format!("create {}: {err}", root.display()))?;
    for (rel, data) in entries {
        validate_entry_path(rel)?;
        reject_forbidden_asset(rel)?;
        let dest = root.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
        }
        fs::write(&dest, data).map_err(|err| format!("write {}: {err}", dest.display()))?;
    }
    Ok(())
}

/// Returns the lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Returns a deterministic SHA-256 digest covering sorted entry paths and contents.
pub fn tree_sha256_hex(entries: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hasher = Sha256::new();
    for (name, data) in entries {
        hasher.update((name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update((data.len() as u64).to_le_bytes());
        hasher.update(data);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn read_u16(data: &[u8], offset: usize) -> Result<u16, String> {
    let slice = data.get(offset..offset + 2).ok_or_else(|| "corrupt ZIP: unexpected EOF reading u16".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, String> {
    let slice = data.get(offset..offset + 4).ok_or_else(|| "corrupt ZIP: unexpected EOF reading u32".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
