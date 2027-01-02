// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Modern Save Schema v2 binary envelope inspector and editor.
//!
//! Layout:
//! - 48-byte little-endian header (`magic = 0x32533342` / `"B3S2"`, `version = 2`, flags,
//!   `record_count`, `payload_len`, `mod_count`, 16 reserved bytes)
//! - Sorted active mod-list strings (`[u32 len][utf8]`)
//! - Sorted string-ID records (`[u32 key_len][u32 val_len][key_utf8][val_utf8]`)
//! - Trailing 32-byte SHA-256 over `header || payload`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Little-endian magic tag `"B3S2"`.
pub const SAVE_V2_MAGIC: u32 = 0x3253_3342;
/// Save Schema v2 format version.
pub const SAVE_V2_VERSION: u32 = 2;
/// Fixed header length in bytes.
pub const SAVE_V2_HEADER_BYTES: usize = 48;
/// Trailing SHA-256 digest length in bytes.
pub const SAVE_V2_DIGEST_BYTES: usize = 32;
/// Minimum legal envelope byte size.
pub const SAVE_V2_MIN_BYTES: usize = SAVE_V2_HEADER_BYTES + SAVE_V2_DIGEST_BYTES;

/// Decoded Save Schema v2 envelope.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Envelope {
    pub flags: u32,
    pub mods: Vec<String>,
    pub records: BTreeMap<String, String>,
}

/// Difference between a baseline mod list and the save envelope's active mod list.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ModListDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
}

/// Inspection report returned by [`inspect`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InspectReport {
    pub magic: u32,
    pub version: u32,
    pub valid_sha256: bool,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub record_count: usize,
    pub mods: Vec<String>,
    pub records: BTreeMap<String, String>,
    pub mod_diff: ModListDiff,
}

/// Encodes a Save Schema v2 envelope with sorted mods, sorted records, and trailing SHA-256.
pub fn encode(env: &Envelope) -> Vec<u8> {
    let sorted_mods: BTreeSet<&str> = env.mods.iter().map(String::as_str).collect();
    let mut payload = Vec::new();
    for mod_id in &sorted_mods {
        let bytes = mod_id.as_bytes();
        payload.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        payload.extend_from_slice(bytes);
    }
    for (key, value) in &env.records {
        let k = key.as_bytes();
        let v = value.as_bytes();
        payload.extend_from_slice(&(k.len() as u32).to_le_bytes());
        payload.extend_from_slice(&(v.len() as u32).to_le_bytes());
        payload.extend_from_slice(k);
        payload.extend_from_slice(v);
    }

    let mut out = Vec::with_capacity(SAVE_V2_HEADER_BYTES + payload.len() + SAVE_V2_DIGEST_BYTES);
    out.extend_from_slice(&SAVE_V2_MAGIC.to_le_bytes());
    out.extend_from_slice(&SAVE_V2_VERSION.to_le_bytes());
    out.extend_from_slice(&env.flags.to_le_bytes());
    out.extend_from_slice(&(env.records.len() as u32).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&(sorted_mods.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    debug_assert_eq!(out.len(), SAVE_V2_HEADER_BYTES);
    out.extend_from_slice(&payload);
    let digest = Sha256::digest(&out);
    out.extend_from_slice(&digest);
    out
}

use crate::{Error, Result};

/// Parses and verifies a Save Schema v2 binary envelope. Fails if magic, version, layout, or SHA-256 mismatch.
pub fn parse(bytes: &[u8]) -> Result<Envelope> {
    let report = inspect(bytes, &[])?;
    if !report.valid_sha256 {
        return Err(Error::Invalid(format!("save v2 SHA-256 mismatch: expected {}, got {}", report.expected_sha256, report.actual_sha256)));
    }
    Ok(Envelope { flags: read_u32_le(bytes, 8)?, mods: report.mods, records: report.records })
}

/// Parses a Save Schema v2 envelope and reports SHA-256 validity even when tampered.
pub fn inspect(bytes: &[u8], expected_mods: &[String]) -> Result<InspectReport> {
    if bytes.len() < SAVE_V2_MIN_BYTES {
        return Err(Error::Invalid(format!("save v2 truncated: {} bytes < minimum {SAVE_V2_MIN_BYTES}", bytes.len())));
    }
    let magic = read_u32_le(bytes, 0)?;
    if magic != SAVE_V2_MAGIC {
        return Err(Error::Invalid(format!("invalid save v2 magic: {magic:#010x} (expected {SAVE_V2_MAGIC:#010x})")));
    }
    let version = read_u32_le(bytes, 4)?;
    if version != SAVE_V2_VERSION {
        return Err(Error::Invalid(format!("unsupported save v2 version {version}; expected {SAVE_V2_VERSION}")));
    }
    let record_count = read_u32_le(bytes, 12)? as usize;
    let payload_len = read_u64_le(bytes, 16)? as usize;
    let mod_count = read_u32_le(bytes, 24)? as usize;

    let expected_total = SAVE_V2_HEADER_BYTES.checked_add(payload_len).and_then(|n| n.checked_add(SAVE_V2_DIGEST_BYTES)).ok_or_else(|| Error::Invalid("save v2 length overflow".to_string()))?;
    if bytes.len() != expected_total {
        return Err(Error::Invalid(format!("save v2 size mismatch: got {} bytes, header expects {expected_total}", bytes.len())));
    }

    let signed_end = SAVE_V2_HEADER_BYTES + payload_len;
    let actual_digest = Sha256::digest(&bytes[..signed_end]);
    let expected_digest = &bytes[signed_end..];
    let valid_sha256 = actual_digest.as_slice() == expected_digest;

    let payload = &bytes[SAVE_V2_HEADER_BYTES..signed_end];
    let mut cursor = 0usize;
    let mut mods = Vec::with_capacity(mod_count);
    for _ in 0..mod_count {
        let len = read_u32_le(payload, cursor)? as usize;
        cursor += 4;
        let end = cursor.checked_add(len).ok_or_else(|| Error::Invalid("mod string overflow".to_string()))?;
        let slice = payload.get(cursor..end).ok_or_else(|| Error::Invalid("truncated mod string".to_string()))?;
        let s = std::str::from_utf8(slice).map_err(|_| Error::Invalid("invalid UTF-8 mod id".to_string()))?;
        mods.push(s.to_string());
        cursor = end;
    }

    let mut records = BTreeMap::new();
    for _ in 0..record_count {
        let k_len = read_u32_le(payload, cursor)? as usize;
        let v_len = read_u32_le(payload, cursor + 4)? as usize;
        cursor += 8;
        let k_end = cursor.checked_add(k_len).ok_or_else(|| Error::Invalid("record key overflow".to_string()))?;
        let k_slice = payload.get(cursor..k_end).ok_or_else(|| Error::Invalid("truncated record key".to_string()))?;
        let key = std::str::from_utf8(k_slice).map_err(|_| Error::Invalid("invalid UTF-8 record key".to_string()))?;
        cursor = k_end;
        let v_end = cursor.checked_add(v_len).ok_or_else(|| Error::Invalid("record value overflow".to_string()))?;
        let v_slice = payload.get(cursor..v_end).ok_or_else(|| Error::Invalid("truncated record value".to_string()))?;
        let val = std::str::from_utf8(v_slice).map_err(|_| Error::Invalid("invalid UTF-8 record value".to_string()))?;
        records.insert(key.to_string(), val.to_string());
        cursor = v_end;
    }

    if cursor != payload.len() {
        return Err(Error::Invalid(format!("save v2 has {} trailing payload bytes", payload.len() - cursor)));
    }

    let mod_diff = diff_mod_lists(expected_mods, &mods);
    Ok(InspectReport {
        magic,
        version,
        valid_sha256,
        expected_sha256: hex_lower(expected_digest),
        actual_sha256: hex_lower(actual_digest.as_slice()),
        record_count: records.len(),
        mods,
        records,
        mod_diff,
    })
}

/// Applies string-ID upserts, removals, and optional mod-list replacement, re-encoding with a new SHA-256.
pub fn patch(bytes: &[u8], upserts: &BTreeMap<String, String>, removals: &[String], mods: Option<Vec<String>>) -> Result<Vec<u8>> {
    let mut env = parse(bytes)?;
    for key in removals {
        env.records.remove(key);
    }
    for (key, value) in upserts {
        env.records.insert(key.clone(), value.clone());
    }
    if let Some(new_mods) = mods {
        env.mods = new_mods;
    }
    Ok(encode(&env))
}

/// Computes sorted added, removed, and unchanged mod IDs between two lists.
pub fn diff_mod_lists(baseline: &[String], current: &[String]) -> ModListDiff {
    let base_set: BTreeSet<&str> = baseline.iter().map(String::as_str).collect();
    let curr_set: BTreeSet<&str> = current.iter().map(String::as_str).collect();
    ModListDiff {
        added: curr_set.difference(&base_set).map(|s| (*s).to_string()).collect(),
        removed: base_set.difference(&curr_set).map(|s| (*s).to_string()).collect(),
        unchanged: base_set.intersection(&curr_set).map(|s| (*s).to_string()).collect(),
    }
}

/// Builds a synthetic Save Schema v2 envelope for offline inspection and testing.
pub fn demo() -> Vec<u8> {
    let mut records = BTreeMap::new();
    records.insert("area.current".into(), "sanctum_north".into());
    records.insert("party.leader.hp".into(), "420".into());
    records.insert("party.leader.id".into(), "ryu".into());
    records.insert("party.zenny".into(), "12500".into());
    encode(&Envelope { flags: 0, mods: vec!["core.hd".into(), "balance.remix".into()], records })
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32> {
    let end = offset.checked_add(4).ok_or_else(|| Error::Invalid("offset overflow".to_string()))?;
    let slice: [u8; 4] = bytes.get(offset..end).ok_or_else(|| Error::Invalid("unexpected EOF reading u32".to_string()))?.try_into().map_err(|_| Error::Invalid("slice mismatch".to_string()))?;
    Ok(u32::from_le_bytes(slice))
}

fn read_u64_le(bytes: &[u8], offset: usize) -> Result<u64> {
    let end = offset.checked_add(8).ok_or_else(|| Error::Invalid("offset overflow".to_string()))?;
    let slice: [u8; 8] = bytes.get(offset..end).ok_or_else(|| Error::Invalid("unexpected EOF reading u64".to_string()))?.try_into().map_err(|_| Error::Invalid("slice mismatch".to_string()))?;
    Ok(u64::from_le_bytes(slice))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_patches_diffs_mods_and_detects_tampering() {
        let raw = demo();
        assert_eq!(&raw[0..4], b"B3S2");
        assert_eq!(read_u32_le(&raw, 4).expect("ver"), SAVE_V2_VERSION);

        let parsed = parse(&raw).expect("parse valid");
        assert_eq!(parsed.mods, vec!["balance.remix", "core.hd"]);
        assert_eq!(parsed.records.get("party.zenny").map(String::as_str), Some("12500"));

        let mut upserts = BTreeMap::new();
        upserts.insert("party.zenny".into(), "99999".into());
        upserts.insert("quest.custom_flag".into(), "true".into());
        let patched = patch(&raw, &upserts, &["party.leader.id".into()], Some(vec!["core.hd".into(), "extra.ui".into()])).expect("patch");
        let report = inspect(&patched, &["core.hd".into(), "balance.remix".into()]).expect("inspect");
        assert!(report.valid_sha256);
        assert_eq!(report.records.get("party.zenny").map(String::as_str), Some("99999"));
        assert!(!report.records.contains_key("party.leader.id"));
        assert_eq!(report.mod_diff.added, vec!["extra.ui"]);
        assert_eq!(report.mod_diff.removed, vec!["balance.remix"]);
        assert_eq!(report.mod_diff.unchanged, vec!["core.hd"]);

        // Flip a byte inside the first mod string and verify tamper detection.
        let mut tampered = patched.clone();
        tampered[SAVE_V2_HEADER_BYTES + 4] ^= 0x01;
        assert!(parse(&tampered).is_err());
        let bad_report = inspect(&tampered, &[]).expect("inspect tampered");
        assert!(!bad_report.valid_sha256);
    }
}
