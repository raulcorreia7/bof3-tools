//! Deterministic `schema = 1` `.pk4` (stored PKZIP) mod-pack exporter.
//!
//! Writes valid archives directly with zero extra dependencies and explicitly rejects bundled
//! 60fps opening movie files so packs comply with release asset policy.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use serde::Serialize;

use crate::studio::layers::LayerStack;
use crate::workspace::{WORKSPACE_SCHEMA, Workspace};

/// Metadata options emitted into `mod.toml` (`schema = 1`) for layered pack exports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackOptions {
    pub mod_id: String,
    pub mod_name: String,
    pub version: String,
    pub author: String,
    pub category: String,
    pub min_engine_version: Option<String>,
    pub scripts: bool,
    pub textures: bool,
    pub localization: bool,
}

impl PackOptions {
    pub fn assets_default(mod_id: impl Into<String>, mod_name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            mod_id: mod_id.into(),
            mod_name: mod_name.into(),
            version: version.into(),
            author: String::new(),
            category: "assets".into(),
            min_engine_version: None,
            scripts: false,
            textures: true,
            localization: false,
        }
    }

    pub fn render_manifest(&self) -> String {
        let mut out = format!("schema = {WORKSPACE_SCHEMA}\nid = \"{}\"\nname = \"{}\"\nversion = \"{}\"\ncategory = \"{}\"\n", self.mod_id, self.mod_name, self.version, self.category);
        if !self.author.is_empty() {
            out.push_str(&format!("author = \"{}\"\n", self.author));
        }
        if let Some(min_ver) = &self.min_engine_version {
            out.push_str(&format!("min_engine_version = \"{min_ver}\"\n"));
        }
        if self.scripts {
            out.push_str("scripts = true\n");
        }
        if self.textures {
            out.push_str("textures = true\n");
        }
        if self.localization {
            out.push_str("localization = true\n");
        }
        out
    }
}

/// Summary returned by layered pack exports.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackReport {
    pub file_count: usize,
    pub total_bytes: u64,
}

/// Summary returned by one-click Dev-Mode hot-reload sync.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SyncReport {
    pub written_files: usize,
    pub removed_stale_files: usize,
    pub target_dir: String,
}

fn collect_layered_entries(ws: &Workspace, stack: &LayerStack, opts: &PackOptions) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    entries.push(("mod.toml".into(), opts.render_manifest().into_bytes()));

    let effective_assets = stack.effective_assets(ws);
    for path in effective_assets.keys() {
        if is_forbidden_release_entry(path) {
            return Err(format!("refusing to pack forbidden opening movie asset: {path}"));
        }
        let bytes = stack.read_effective_bytes(ws, path)?;
        entries.push((path.clone(), bytes));
    }
    for (doc_path, (_, content)) in stack.effective_docs() {
        if is_forbidden_release_entry(&doc_path) {
            return Err(format!("refusing to pack forbidden opening movie asset: {doc_path}"));
        }
        entries.push((doc_path, content.into_bytes()));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// Exports the resolved layered workspace as an unpacked `schema = 1` mod directory.
pub fn export_layered_pack_dir(ws: &Workspace, stack: &LayerStack, out_dir: &Path, opts: &PackOptions) -> Result<PackReport, String> {
    let entries = collect_layered_entries(ws, stack, opts)?;
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let mut total_bytes = 0u64;
    for (rel, data) in &entries {
        let dest = out_dir.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        fs::write(&dest, data).map_err(|e| format!("write {}: {e}", dest.display()))?;
        total_bytes = total_bytes.saturating_add(data.len() as u64);
    }
    Ok(PackReport { file_count: entries.len(), total_bytes })
}

/// Exports the resolved layered workspace as a deterministic `schema = 1` `.pk4` archive.
pub fn export_layered_pack_pk4(ws: &Workspace, stack: &LayerStack, out_path: &Path, opts: &PackOptions) -> Result<PackReport, String> {
    let entries = collect_layered_entries(ws, stack, opts)?;
    let total_bytes = entries.iter().fold(0u64, |acc, (_, b)| acc.saturating_add(b.len() as u64));
    write_stored_zip(out_path, &entries)?;
    Ok(PackReport { file_count: entries.len(), total_bytes })
}

/// Synchronizes resolved layer outputs into `<mods_root>/<mod_id>/` for live hot-reload testing,
/// pruning stale files tracked from the previous sync stamp.
pub fn sync_to_dev_mods_dir(ws: &Workspace, stack: &LayerStack, mods_root: &Path, opts: &PackOptions) -> Result<SyncReport, String> {
    if opts.mod_id.is_empty() || opts.mod_id.contains('/') || opts.mod_id.contains('\\') || opts.mod_id.contains("..") {
        return Err(format!("invalid mod id for sync: {:?}", opts.mod_id));
    }
    let target = mods_root.join(&opts.mod_id);
    fs::create_dir_all(&target).map_err(|e| format!("create {}: {e}", target.display()))?;

    let stamp_path = target.join(".studio_sync_stamp");
    let previous: BTreeSet<String> = fs::read_to_string(&stamp_path).map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default();

    let entries = collect_layered_entries(ws, stack, opts)?;
    let mut current: BTreeSet<String> = BTreeSet::new();
    for (rel, data) in &entries {
        let dest = target.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let tmp = dest.with_extension("studio-tmp");
        fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &dest).map_err(|e| format!("replace {}: {e}", dest.display()))?;
        current.insert(rel.clone());
    }

    let mut removed = 0usize;
    for stale in previous.difference(&current) {
        let path = target.join(stale);
        if path.is_file() && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    let stamp_body = current.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
    fs::write(&stamp_path, stamp_body).map_err(|e| format!("write sync stamp: {e}"))?;

    Ok(SyncReport { written_files: current.len(), removed_stale_files: removed, target_dir: target.display().to_string() })
}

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

    #[test]
    fn exports_layered_dir_pk4_and_syncs_with_stale_cleanup() {
        let base = std::env::temp_dir().join(format!("bof3-studio-layered-pack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut ws = Workspace::open_or_create(&base.join("ws")).expect("ws");
        ws.put_asset("textures/a.png", "texture", b"base-a", None, None, BTreeMap::new()).expect("base a");

        let mut stack = LayerStack::default();
        stack.put_in_layer(&ws, "user", "textures/a.png", "texture", b"hd-a", BTreeMap::new()).expect("hd a");
        stack.put_in_layer(&ws, "user", "textures/b.png", "texture", b"hd-b", BTreeMap::new()).expect("hd b");
        stack.layer_mut("user").expect("user").structured_docs.insert("media/materials/render.toml".into(), "schema = 1\n".into());

        let opts = PackOptions {
            mod_id: "demo.hd".into(),
            mod_name: "Demo HD".into(),
            version: "1.0.0".into(),
            author: "Author".into(),
            category: "assets".into(),
            min_engine_version: Some("0.6.4".into()),
            scripts: true,
            textures: true,
            localization: true,
        };

        let out_dir = base.join("unpacked");
        let report_dir = export_layered_pack_dir(&ws, &stack, &out_dir, &opts).expect("dir export");
        assert_eq!(report_dir.file_count, 4);
        assert_eq!(fs::read(out_dir.join("textures/a.png")).expect("read a"), b"hd-a");
        assert!(out_dir.join("media/materials/render.toml").is_file());

        let out_pk4 = base.join("demo.pk4");
        let report_pk4 = export_layered_pack_pk4(&ws, &stack, &out_pk4, &opts).expect("pk4 export");
        assert_eq!(report_pk4.file_count, 4);
        assert!(fs::read(&out_pk4).expect("read pk4").starts_with(b"PK\x03\x04"));

        // First sync writes 4 files; removing b.png and re-syncing prunes it cleanly.
        let mods_root = base.join("mods");
        let sync1 = sync_to_dev_mods_dir(&ws, &stack, &mods_root, &opts).expect("sync1");
        assert_eq!(sync1.written_files, 4);
        assert_eq!(sync1.removed_stale_files, 0);

        stack.delete_in_layer("user", "textures/b.png").expect("del b");
        let sync2 = sync_to_dev_mods_dir(&ws, &stack, &mods_root, &opts).expect("sync2");
        assert_eq!(sync2.written_files, 3);
        assert_eq!(sync2.removed_stale_files, 1);
        assert!(!mods_root.join("demo.hd/textures/b.png").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
