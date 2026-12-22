//! Deterministic `schema = 1` `.pk4` (stored PKZIP) mod-pack exporter.
//!
//! Writes valid archives directly with zero extra dependencies and explicitly rejects bundled
//! 60fps opening movie files so packs comply with release asset policy.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::workspace::{WORKSPACE_SCHEMA, Workspace};

/// Rejects filenames forbidden inside release/default mod archives.
pub fn is_forbidden_release_entry(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("opening-60fps") || lower.starts_with("opening-") && lower.ends_with(".mpg") || lower.starts_with("media/movies/") && lower.ends_with(".mpg")
}

/// Exports the deduplicated workspace as a `schema = 1` `.pk4` pack with `mod.toml`.
pub fn export_pk4(workspace: &Workspace, out_path: &Path, mod_id: &str, mod_name: &str, version: &str) -> Result<usize, String> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let manifest = format!("schema = {WORKSPACE_SCHEMA}\nid = \"{mod_id}\"\nname = \"{mod_name}\"\nversion = \"{version}\"\ncategory = \"assets\"\n");
    entries.push(("mod.toml".into(), manifest.into_bytes()));
    for logical in workspace.index.assets.keys() {
        if is_forbidden_release_entry(logical) {
            return Err(format!("refusing to pack forbidden opening movie asset: {logical}"));
        }
        let bytes = workspace.read_asset(logical)?;
        entries.push((logical.clone(), bytes));
    }
    let count = entries.len();
    write_stored_zip(out_path, &entries)?;
    Ok(count)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn write_stored_zip(out_path: &Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create output dir: {e}"))?;
    }
    let mut file = File::create(out_path).map_err(|e| format!("create {}: {e}", out_path.display()))?;
    let mut central = Vec::new();
    let mut offset = 0u32;

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let sum = crc32(data);
        let len = data.len() as u32;

        // Local file header (stored, method 0).
        file.write_all(&0x0403_4B50u32.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&20u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&sum.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&len.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&len.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&(name_bytes.len() as u16).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(name_bytes).map_err(|e| e.to_string())?;
        file.write_all(data).map_err(|e| e.to_string())?;

        // Central directory header.
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&sum.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset = offset.saturating_add(30 + name_bytes.len() as u32 + len);
    }

    let cd_size = central.len() as u32;
    let cd_offset = offset;
    file.write_all(&central).map_err(|e| e.to_string())?;

    // End of central directory.
    file.write_all(&0x0605_4B50u32.to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&(entries.len() as u16).to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&(entries.len() as u16).to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&cd_size.to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&cd_offset.to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn exports_pk4_and_rejects_forbidden_movie_assets() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-pack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("open");
        ws.put_asset("textures/hero.png", "texture", b"PNGDATA", None, None, BTreeMap::new()).expect("put");
        let out = dir.join("hero.pk4");
        assert_eq!(export_pk4(&ws, &out, "hero", "Hero Pack", "1.0.0").expect("export"), 2);
        let bytes = std::fs::read(&out).expect("read");
        assert!(bytes.starts_with(b"PK\x03\x04"));

        ws.put_asset("media/movies/opening-1080.mpg", "movie", b"MPG", None, None, BTreeMap::new()).expect("put movie");
        assert!(export_pk4(&ws, &out, "bad", "Bad", "1.0.0").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
