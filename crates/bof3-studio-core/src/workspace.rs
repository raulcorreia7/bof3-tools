// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Modern content-addressed workspace backed by SHA-256 deduplication.
//!
//! Legacy read-only disc archives (`EMI`, `TIM`, `VAB`, tables) are converted into an organized
//! workspace tree (`assets/`, `blobs/`, `dedup_index.json`, `workspace.toml`) where identical
//! payloads, palettes, frames, or textures are stored exactly once and referenced by digest.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use bof3_catalog::archive::{Loaded, Path as ArchivePath};
use bof3_emi::{TYPE_VRAM, upload};
use psx_formats::gfx::vram;

/// Canonical schema version shared across modern Studio workspaces and mod packs.
pub const WORKSPACE_SCHEMA: u32 = 1;

/// One logical asset entry referencing a deduplicated blob by SHA-256 digest.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetRecord {
    /// Logical workspace path (for example `textures/area001_tim0.png` or `raw/AREA001.EMI/0.bin`).
    pub path: String,
    /// Asset category (`texture`, `audio`, `table`, `sprite`, `pbr`, `raw`).
    pub kind: String,
    /// Original disc archive path, when imported from a legacy disc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_archive: Option<String>,
    /// Original entry index inside the source archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_entry: Option<usize>,
    /// SHA-256 hex digest of the stored bytes.
    pub sha256: String,
    /// Byte length of the deduplicated payload.
    pub bytes: u64,
    /// Optional metadata tags (dimensions, CLUT count, PBR channel, etc.).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meta: BTreeMap<String, String>,
}

/// Content-addressed deduplication index persisted at `dedup_index.json`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DedupIndex {
    pub schema: u32,
    pub assets: BTreeMap<String, AssetRecord>,
}

impl Default for DedupIndex {
    fn default() -> Self {
        Self { schema: WORKSPACE_SCHEMA, assets: BTreeMap::new() }
    }
}

/// Summary statistics showing exact storage deduplication savings.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct DedupStats {
    pub logical_assets: usize,
    pub unique_blobs: usize,
    pub logical_bytes: u64,
    pub stored_bytes: u64,
    pub saved_bytes: u64,
}

/// Computes lowercase hex SHA-256 for an arbitrary byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Resolves the sharded blob path under `<workspace>/blobs/<hh>/<sha256>`.
pub fn blob_path(root: &Path, digest: &str) -> PathBuf {
    let shard = if digest.len() >= 2 { &digest[..2] } else { "00" };
    root.join("blobs").join(shard).join(digest)
}

/// Initializes a modern workspace directory and loads or creates `dedup_index.json`.
pub struct Workspace {
    pub root: PathBuf,
    pub index: DedupIndex,
}

impl Workspace {
    pub fn open_or_create(root: &Path) -> crate::Result<Self> {
        fs::create_dir_all(root.join("blobs"))?;
        fs::create_dir_all(root.join("assets"))?;
        fs::create_dir_all(root.join("workflows"))?;
        let manifest_path = root.join("workspace.toml");
        if !manifest_path.exists() {
            let content = format!("schema = {WORKSPACE_SCHEMA}\ntitle = \"BOF3 Modern Workspace\"\n\n[paths]\nblobs = \"blobs\"\nassets = \"assets\"\nworkflows = \"workflows\"\n");
            fs::write(&manifest_path, content)?;
        }
        let index_path = root.join("dedup_index.json");
        let index = if index_path.exists() {
            let raw = fs::read_to_string(&index_path)?;
            let parsed: DedupIndex = serde_json::from_str(&raw)?;
            if parsed.schema != WORKSPACE_SCHEMA {
                return Err(crate::Error::Invalid(format!("unsupported workspace schema {}; expected {WORKSPACE_SCHEMA}", parsed.schema)));
            }
            parsed
        } else {
            DedupIndex::default()
        };
        Ok(Self { root: root.to_path_buf(), index })
    }

    /// Stores bytes once in the content-addressed blob store and records the logical asset.
    pub fn put_asset(&mut self, logical_path: &str, kind: &str, bytes: &[u8], source_archive: Option<&str>, source_entry: Option<usize>, meta: BTreeMap<String, String>) -> crate::Result<AssetRecord> {
        let digest = sha256_hex(bytes);
        let path = blob_path(&self.root, &digest);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, bytes)?;
        }
        let record =
            AssetRecord { path: logical_path.to_string(), kind: kind.to_string(), source_archive: source_archive.map(str::to_string), source_entry, sha256: digest, bytes: bytes.len() as u64, meta };
        self.index.assets.insert(logical_path.to_string(), record.clone());
        Ok(record)
    }

    /// Reads the raw bytes backing a logical asset path.
    pub fn read_asset(&self, logical_path: &str) -> crate::Result<Vec<u8>> {
        let rec = self.index.assets.get(logical_path).ok_or_else(|| crate::Error::NotFound(format!("asset: {logical_path}")))?;
        let path = blob_path(&self.root, &rec.sha256);
        Ok(fs::read(&path)?)
    }

    /// Computes exact deduplication savings across the current index.
    pub fn stats(&self) -> DedupStats {
        let mut unique: BTreeMap<&str, u64> = BTreeMap::new();
        let mut logical_bytes = 0u64;
        for rec in self.index.assets.values() {
            logical_bytes = logical_bytes.saturating_add(rec.bytes);
            unique.entry(&rec.sha256).or_insert(rec.bytes);
        }
        let stored_bytes: u64 = unique.values().copied().sum();
        DedupStats { logical_assets: self.index.assets.len(), unique_blobs: unique.len(), logical_bytes, stored_bytes, saved_bytes: logical_bytes.saturating_sub(stored_bytes) }
    }

    /// Removes unreferenced blob files from `blobs/` and returns how many were pruned.
    pub fn compact(&self) -> crate::Result<usize> {
        let live: BTreeSet<&str> = self.index.assets.values().map(|r| r.sha256.as_str()).collect();
        let mut pruned = 0usize;
        let blobs_root = self.root.join("blobs");
        if !blobs_root.exists() {
            return Ok(0);
        }
        for shard in fs::read_dir(&blobs_root)?.flatten() {
            if !shard.path().is_dir() {
                continue;
            }
            for entry in fs::read_dir(shard.path())?.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !live.contains(name.as_ref()) {
                    fs::remove_file(entry.path())?;
                    pruned += 1;
                }
            }
        }
        Ok(pruned)
    }

    /// Saves `dedup_index.json` atomically via temp file + rename.
    pub fn save(&self) -> crate::Result<()> {
        write_json_atomic(&self.root, "dedup_index.json", &self.index)
    }

    /// Exports legacy `.EMI` archives from a read-only disc folder into the deduplicated workspace.
    ///
    /// Decodes TIM textures to lossless PNGs alongside deduplicated raw entry payloads so artists
    /// and automated workflows can edit modern formats directly without touching the disc.
    pub fn import_legacy_disc(&mut self, disc_root: &Path, max_archives: Option<usize>) -> crate::Result<DedupStats> {
        let disc = disc_root.canonicalize()?;
        let mut archives = Vec::new();
        collect_emis(&disc, &disc, &mut archives);
        archives.sort();
        if let Some(limit) = max_archives {
            archives.truncate(limit);
        }
        for rel in archives {
            let bytes = fs::read(disc.join(&rel.0))?;
            let loaded = match Loaded::parse(rel.clone(), bytes) {
                Ok(parsed) => parsed,
                Err(_) => continue,
            };
            let stem = rel.0.replace('\\', "/");
            for (idx, entry) in loaded.entries().iter().enumerate() {
                let payload = loaded.original(idx);
                let logical_raw = format!("raw/{stem}/{idx:04}.bin");
                let mut meta = BTreeMap::new();
                meta.insert("file_type".into(), format!("0x{:x}", entry.file_type));
                meta.insert("format".into(), format!("{:?}", loaded.formats[idx]));
                self.put_asset(&logical_raw, "raw", payload, Some(&stem), Some(idx), meta)?;

                if entry.file_type == TYPE_VRAM
                    && let Ok(img) = vram::upload_image(payload, upload::descriptor(entry.ram_ptr))
                    && let Some(png) = encode_rgba_png(&img.rgba, img.width, img.height)
                {
                    let logical_png = format!("textures/{stem}/{idx:04}.png");
                    let mut tmeta = BTreeMap::new();
                    tmeta.insert("width".into(), img.width.to_string());
                    tmeta.insert("height".into(), img.height.to_string());
                    self.put_asset(&logical_png, "texture", &png, Some(&stem), Some(idx), tmeta)?;
                }
            }
        }
        self.save()?;
        Ok(self.stats())
    }
}

pub(crate) fn write_json_atomic<T: Serialize>(root: &Path, filename: &str, value: &T) -> crate::Result<()> {
    let target = root.join(filename);
    let tmp = root.join(format!("{filename}.tmp"));
    let text = serde_json::to_string_pretty(value)?;
    fs::write(&tmp, text)?;
    Ok(fs::rename(&tmp, &target)?)
}

fn collect_emis(root: &Path, current: &Path, out: &mut Vec<ArchivePath>) {
    let Ok(entries) = fs::read_dir(current) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_emis(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("emi"))
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(ArchivePath(rel.to_string_lossy().replace('\\', "/")));
        }
    }
}

fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    use image::{ImageBuffer, Rgba};
    let buf: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(width, height, rgba.to_vec())?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    buf.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_stores_identical_payloads_once_and_compacts_orphans() {
        let tmp = std::env::temp_dir().join(format!("bof3-studio-ws-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut ws = Workspace::open_or_create(&tmp).expect("open workspace");
        ws.put_asset("textures/a.png", "texture", b"identical-bytes", None, None, BTreeMap::new()).expect("put a");
        ws.put_asset("textures/b.png", "texture", b"identical-bytes", None, None, BTreeMap::new()).expect("put b");
        ws.put_asset("textures/c.png", "texture", b"unique-bytes", None, None, BTreeMap::new()).expect("put c");
        ws.save().expect("save");

        let stats = ws.stats();
        assert_eq!(stats.logical_assets, 3);
        assert_eq!(stats.unique_blobs, 2);
        assert_eq!(stats.saved_bytes, b"identical-bytes".len() as u64);

        let orphan = blob_path(&tmp, "deadbeef00112233");
        fs::create_dir_all(orphan.parent().expect("parent")).expect("mkdir");
        fs::write(&orphan, b"orphan").expect("write orphan");
        assert_eq!(ws.compact().expect("compact"), 1);

        let reopened = Workspace::open_or_create(&tmp).expect("reopen");
        assert_eq!(reopened.read_asset("textures/a.png").expect("read a"), b"identical-bytes");
        let _ = fs::remove_dir_all(&tmp);
    }
}
