//! Deterministic `schema = 1` / `schema = 2` `.zip` (stored PKZIP) mod-pack exporter.
//!
//! Writes valid archives directly with zero extra dependencies and explicitly rejects bundled
//! 60fps opening movie files so packs comply with release asset policy.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::studio::layers::LayerStack;
use crate::studio::substitutions::SubstitutionRegistry;
use crate::workspace::{WORKSPACE_SCHEMA, Workspace, sha256_hex};

/// Canonical mod-pack v2 manifest schema version.
pub const PACK_SCHEMA_V2: u32 = 2;
/// Fixed ZIP DOS modification time (00:00:00) for reproducible archive builds.
pub const FIXED_DOS_TIME: u16 = 0x0000;
/// Fixed ZIP DOS modification date (1980-01-01) for reproducible archive builds.
pub const FIXED_DOS_DATE: u16 = 0x0021;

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

/// Metadata options emitted into `pack.toml` (`schema = 2`) for modern mod-pack v2 exports.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PackOptionsV2 {
    pub id: String,
    pub name: String,
    pub version: String,
    pub engine_compat: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub replaces: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl PackOptionsV2 {
    pub fn default_for(id: impl Into<String>, name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            engine_compat: ">=0.8.0".into(),
            author: String::new(),
            dependencies: Vec::new(),
            conflicts: Vec::new(),
            replaces: Vec::new(),
            capabilities: vec!["assets".into()],
        }
    }

    pub fn render_manifest(&self, content_digest: &str, replaces_all: &[String]) -> Result<String, String> {
        #[derive(Serialize)]
        struct PackManifestV2<'a> {
            schema: u32,
            id: &'a str,
            name: &'a str,
            version: &'a str,
            engine_compat: &'a str,
            #[serde(skip_serializing_if = "str::is_empty")]
            author: &'a str,
            dependencies: Vec<&'a str>,
            conflicts: Vec<&'a str>,
            replaces: &'a [String],
            capabilities: Vec<&'a str>,
            digest: &'a str,
        }
        let manifest = PackManifestV2 {
            schema: PACK_SCHEMA_V2,
            id: &self.id,
            name: &self.name,
            version: &self.version,
            engine_compat: &self.engine_compat,
            author: &self.author,
            dependencies: sorted_unique_refs(&self.dependencies),
            conflicts: sorted_unique_refs(&self.conflicts),
            replaces: replaces_all,
            capabilities: sorted_unique_refs(&self.capabilities),
            digest: content_digest,
        };
        toml::to_string_pretty(&manifest).map_err(|e| format!("serialize pack.toml: {e}"))
    }
}

/// Report returned by [`export_pack_v2`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackReportV2 {
    pub schema: u32,
    pub file_count: usize,
    pub total_bytes: u64,
    pub content_digest: String,
    pub archive_sha256: String,
}

fn sorted_unique_refs(items: &[String]) -> Vec<&str> {
    let set: BTreeSet<&str> = items.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
    set.into_iter().collect()
}

fn sorted_unique_owned(a: &[String], b: &[String]) -> Vec<String> {
    let set: BTreeSet<String> = a.iter().chain(b.iter()).filter(|s| !s.is_empty()).cloned().collect();
    set.into_iter().collect()
}

/// Exports the resolved workspace, overlay stack, and modern substitutions as a deterministic
/// `schema = 2` `.zip` stored PKZIP archive with `pack.toml`, SHA-256 digest, fixed DOS epoch
/// timestamps, and release asset policy enforcement.
pub fn export_pack_v2(ws: &Workspace, stack: &LayerStack, subs: &SubstitutionRegistry, out_path: &Path, opts: &PackOptionsV2) -> Result<PackReportV2, String> {
    if opts.id.trim().is_empty() || opts.id.contains('/') || opts.id.contains('\\') || opts.id.contains("..") {
        return Err(format!("invalid pack v2 id: {:?}", opts.id));
    }
    let mut map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for path in stack.effective_assets(ws).keys() {
        check_pack_entry_policy(path)?;
        map.insert(path.clone(), stack.read_effective_bytes(ws, path)?);
    }
    for (doc_path, (_, content)) in stack.effective_docs() {
        check_pack_entry_policy(&doc_path)?;
        map.insert(doc_path, content.into_bytes());
    }
    for entry in subs.entries.values() {
        check_pack_entry_policy(&entry.path)?;
        if !map.contains_key(&entry.path) {
            if let Ok(bytes) = stack.read_effective_bytes(ws, &entry.path) {
                map.insert(entry.path.clone(), bytes);
            } else if ws.root.join("assets").join(&entry.path).is_file() {
                let bytes = fs::read(ws.root.join("assets").join(&entry.path)).map_err(|e| format!("read {}: {e}", entry.path))?;
                map.insert(entry.path.clone(), bytes);
            }
        }
        for comp in entry.companions.iter_paths() {
            check_pack_entry_policy(comp)?;
            if !map.contains_key(comp)
                && let Ok(bytes) = stack.read_effective_bytes(ws, comp)
            {
                map.insert(comp.to_string(), bytes);
            }
        }
    }
    if !subs.entries.is_empty() {
        let manifest_json = serde_json::to_vec_pretty(subs).map_err(|e| format!("serialize substitutions: {e}"))?;
        map.insert(crate::studio::substitutions::SUBSTITUTIONS_FILE.into(), manifest_json);
    }

    let mut hasher = Sha256::new();
    for (path, data) in &map {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        hasher.update((data.len() as u64).to_le_bytes());
        hasher.update(Sha256::digest(data));
    }
    let content_digest = hex_digest(&hasher.finalize());
    let replaces_all = sorted_unique_owned(&opts.replaces, &subs.replaces_list());
    let manifest_toml = opts.render_manifest(&content_digest, &replaces_all)?;

    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(map.len() + 1);
    entries.push(("pack.toml".into(), manifest_toml.into_bytes()));
    entries.extend(map);
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let total_bytes = entries.iter().fold(0u64, |acc, (_, b)| acc.saturating_add(b.len() as u64));
    write_stored_zip(out_path, &entries)?;
    let archive_bytes = fs::read(out_path).map_err(|e| format!("read {}: {e}", out_path.display()))?;
    let archive_sha256 = sha256_hex(&archive_bytes);
    Ok(PackReportV2 { schema: PACK_SCHEMA_V2, file_count: entries.len(), total_bytes, content_digest, archive_sha256 })
}

fn check_pack_entry_policy(path: &str) -> Result<(), String> {
    if path.is_empty() || path.contains('\\') || path.starts_with('/') || path.split('/').any(|s| s == "..") {
        return Err(format!("unsafe pack entry path: {path}"));
    }
    if is_forbidden_release_entry(path) {
        return Err(format!("refusing to pack forbidden opening movie asset: {path}"));
    }
    Ok(())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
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

/// Exports the resolved layered workspace as a deterministic `schema = 1` `.zip` archive.
pub fn export_layered_pack_zip(ws: &Workspace, stack: &LayerStack, out_path: &Path, opts: &PackOptions) -> Result<PackReport, String> {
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

/// Exports the deduplicated workspace as a `schema = 1` `.zip` pack with `mod.toml`.
pub fn export_pack_zip(workspace: &Workspace, out_path: &Path, mod_id: &str, mod_name: &str, version: &str) -> Result<usize, String> {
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
        file.write_all(&FIXED_DOS_TIME.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&FIXED_DOS_DATE.to_le_bytes()).map_err(|e| e.to_string())?;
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
        central.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        central.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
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
    fn exports_pack_zip_and_rejects_forbidden_movie_assets() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-pack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("open");
        ws.put_asset("textures/hero.png", "texture", b"PNGDATA", None, None, BTreeMap::new()).expect("put");
        let out = dir.join("hero.zip");
        assert_eq!(export_pack_zip(&ws, &out, "hero", "Hero Pack", "1.0.0").expect("export"), 2);
        let bytes = std::fs::read(&out).expect("read");
        assert!(bytes.starts_with(b"PK\x03\x04"));

        ws.put_asset("media/movies/opening-1080.mpg", "movie", b"MPG", None, None, BTreeMap::new()).expect("put movie");
        assert!(export_pack_zip(&ws, &out, "bad", "Bad", "1.0.0").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_layered_dir_zip_and_syncs_with_stale_cleanup() {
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

        let out_zip = base.join("demo.zip");
        let report_zip = export_layered_pack_zip(&ws, &stack, &out_zip, &opts).expect("zip export");
        assert_eq!(report_zip.file_count, 4);
        assert!(fs::read(&out_zip).expect("read zip").starts_with(b"PK\x03\x04"));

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

    #[test]
    fn exports_pack_v2_deterministically_with_pack_toml_and_dos_epoch() {
        let base = std::env::temp_dir().join(format!("bof3-studio-pack-v2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut ws = Workspace::open_or_create(&base.join("ws")).expect("ws");
        ws.put_asset("textures/hero.png", "texture", b"HERO-BYTES", None, None, BTreeMap::new()).expect("put");
        ws.put_asset("ui/hud.rml", "ui_screen", b"<rml><body/></rml>", None, None, BTreeMap::new()).expect("put rml");
        let stack = LayerStack::default();
        let mut subs = SubstitutionRegistry::default();
        subs.register(
            crate::studio::substitutions::SubstitutionEntry::from_bytes(
                "tex.hero",
                crate::studio::substitutions::SubstitutionKind::Texture,
                "textures/hero.png",
                Some("legacy.hero".into()),
                b"HERO-BYTES",
            )
            .expect("entry"),
        )
        .expect("reg");

        let mut opts = PackOptionsV2::default_for("demo.modern", "Demo Modern", "2.0.0");
        opts.dependencies.push("core.base".into());
        opts.capabilities.push("modern_ui".into());
        let out_a = base.join("a.zip");
        let out_b = base.join("b.zip");
        let rep_a = export_pack_v2(&ws, &stack, &subs, &out_a, &opts).expect("export a");
        let rep_b = export_pack_v2(&ws, &stack, &subs, &out_b, &opts).expect("export b");
        assert_eq!(rep_a.schema, PACK_SCHEMA_V2);
        assert_eq!(rep_a.archive_sha256, rep_b.archive_sha256);
        assert_eq!(rep_a.content_digest, rep_b.content_digest);
        let bytes_a = fs::read(&out_a).expect("read a");
        let bytes_b = fs::read(&out_b).expect("read b");
        assert_eq!(bytes_a, bytes_b);
        // Verify fixed DOS epoch time/date in first local header (offsets 10..14).
        assert_eq!(u16::from_le_bytes([bytes_a[10], bytes_a[11]]), FIXED_DOS_TIME);
        assert_eq!(u16::from_le_bytes([bytes_a[12], bytes_a[13]]), FIXED_DOS_DATE);
        let text = String::from_utf8_lossy(&bytes_a);
        assert!(text.contains("pack.toml"));
        assert!(text.contains("schema = 2"));
        assert!(text.contains("legacy.hero"));
        assert!(text.contains("core.base"));
        let _ = fs::remove_dir_all(&base);
    }
}
