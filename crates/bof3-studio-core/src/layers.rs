// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Non-destructive USD-style layered composition over a content-addressed SHA-256 `Workspace`.
//!
//! The imported retail disc index in `Workspace` remains read-only; all edits live inside named
//! `OverlayLayer`s ordered from lowest to highest priority so artists can toggle, reorder, diff,
//! and revert overrides without ever mutating base assets.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::workspace::{AssetRecord, WORKSPACE_SCHEMA, Workspace};

/// Immutable metadata pointing to a content-addressed blob in `Workspace`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Asset {
    pub path: String,
    pub kind: String,
    pub sha256: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meta: BTreeMap<String, String>,
}

impl From<&AssetRecord> for Asset {
    fn from(rec: &AssetRecord) -> Self {
        Self { path: rec.path.clone(), kind: rec.kind.clone(), sha256: rec.sha256.clone(), bytes: rec.bytes, meta: rec.meta.clone() }
    }
}

/// One non-destructive operation recorded inside an overlay layer.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Upsert(Asset),
    Delete,
}

/// Named, toggleable overlay layer stacked above the read-only retail base.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OverlayLayer {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ops: BTreeMap<String, Op>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub structured_docs: BTreeMap<String, String>,
}

impl OverlayLayer {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), enabled: true, ops: BTreeMap::new(), structured_docs: BTreeMap::new() }
    }
}

/// Winning asset record together with the id of the layer providing it (`"base"` for disc base).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedAsset {
    pub source_layer: String,
    pub asset: Asset,
}

/// Classification of an effective override compared against the read-only base.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Added,
    Modified,
    Deleted,
}

/// One entry in a layer-stack diff against the read-only retail base.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DiffEntry {
    pub path: String,
    pub kind: DiffKind,
    pub source_layer: String,
    pub base_sha256: Option<String>,
    pub new_sha256: Option<String>,
}

/// Ordered stack of non-destructive overlay layers persisted at `<workspace>/layers.json`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Stack {
    pub schema: u32,
    pub base_label: String,
    pub layers: Vec<OverlayLayer>,
}

impl Default for Stack {
    fn default() -> Self {
        Self { schema: WORKSPACE_SCHEMA, base_label: "retail-disc-base".to_string(), layers: vec![OverlayLayer::new("user", "User Overrides")] }
    }
}

impl Stack {
    pub fn new(base_label: impl Into<String>) -> Self {
        Self { schema: WORKSPACE_SCHEMA, base_label: base_label.into(), layers: Vec::new() }
    }

    pub fn layer(&self, id: &str) -> Option<&OverlayLayer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn layer_mut(&mut self, id: &str) -> Option<&mut OverlayLayer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn add_layer(&mut self, id: impl Into<String>, name: impl Into<String>) -> crate::Result<()> {
        let id = id.into();
        if id.is_empty() || id == "base" {
            return Err(crate::Error::Invalid(format!("invalid layer id: {id:?}")));
        }
        if self.layer(&id).is_some() {
            return Err(crate::Error::Invalid(format!("layer already exists: {id}")));
        }
        self.layers.push(OverlayLayer::new(id, name));
        Ok(())
    }

    pub fn remove_layer(&mut self, id: &str) -> bool {
        let before = self.layers.len();
        self.layers.retain(|l| l.id != id);
        self.layers.len() != before
    }

    pub fn set_layer_enabled(&mut self, id: &str, enabled: bool) -> crate::Result<bool> {
        let layer = self.layer_mut(id).ok_or_else(|| crate::Error::NotFound(format!("layer: {id}")))?;
        let previous = layer.enabled;
        layer.enabled = enabled;
        Ok(previous)
    }

    pub fn move_layer(&mut self, from_index: usize, to_index: usize) -> crate::Result<()> {
        if from_index >= self.layers.len() || to_index >= self.layers.len() {
            return Err(crate::Error::Invalid("layer index out of range".to_string()));
        }
        if from_index != to_index {
            let item = self.layers.remove(from_index);
            self.layers.insert(to_index, item);
        }
        Ok(())
    }

    /// Writes bytes once into the SHA-256 blob store and returns a `Asset` handle
    /// without mutating `layer.ops`. Callers using `History` should stage blobs with
    /// this method and then commit the layer mutation through `StudioCommand::UpsertAsset`
    /// so Undo accurately captures the pre-mutation layer entry.
    pub fn stage_blob(&self, ws: &Workspace, layer_id: &str, logical_path: &str, kind: &str, bytes: &[u8], meta: BTreeMap<String, String>) -> crate::Result<Asset> {
        if self.layer(layer_id).is_none() {
            return Err(crate::Error::NotFound(format!("layer: {layer_id}")));
        }
        let digest = crate::workspace::sha256_hex(bytes);
        let blob = crate::workspace::blob_path(&ws.root, &digest);
        if !blob.exists() {
            if let Some(parent) = blob.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&blob, bytes)?;
        }
        Ok(Asset { path: logical_path.to_string(), kind: kind.to_string(), sha256: digest, bytes: bytes.len() as u64, meta })
    }

    /// Writes bytes once into the SHA-256 blob store and records an upsert in `layer_id` without
    /// modifying the read-only base index.
    pub fn put_in_layer(&mut self, ws: &Workspace, layer_id: &str, logical_path: &str, kind: &str, bytes: &[u8], meta: BTreeMap<String, String>) -> crate::Result<Asset> {
        let asset = self.stage_blob(ws, layer_id, logical_path, kind, bytes, meta)?;
        let layer = self.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
        layer.ops.insert(logical_path.to_string(), Op::Upsert(asset.clone()));
        Ok(asset)
    }

    /// Masks an asset from lower layers or the read-only base using a tombstone in `layer_id`.
    pub fn delete_in_layer(&mut self, layer_id: &str, logical_path: &str) -> crate::Result<()> {
        let layer = self.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
        layer.ops.insert(logical_path.to_string(), Op::Delete);
        Ok(())
    }

    /// Resolves the highest-priority enabled layer entry for `logical_path`, falling back to base.
    pub fn resolve_asset(&self, ws: &Workspace, logical_path: &str) -> Option<ResolvedAsset> {
        for layer in self.layers.iter().rev() {
            if !layer.enabled {
                continue;
            }
            if let Some(op) = layer.ops.get(logical_path) {
                return match op {
                    Op::Upsert(asset) => Some(ResolvedAsset { source_layer: layer.id.clone(), asset: asset.clone() }),
                    Op::Delete => None,
                };
            }
        }
        ws.index.assets.get(logical_path).map(|rec| ResolvedAsset { source_layer: "base".to_string(), asset: Asset::from(rec) })
    }

    /// Returns all currently visible assets after applying enabled overlay layers over base.
    pub fn effective_assets(&self, ws: &Workspace) -> BTreeMap<String, ResolvedAsset> {
        let mut out: BTreeMap<String, ResolvedAsset> = ws.index.assets.iter().map(|(k, rec)| (k.clone(), ResolvedAsset { source_layer: "base".to_string(), asset: Asset::from(rec) })).collect();
        for layer in &self.layers {
            if !layer.enabled {
                continue;
            }
            for (path, op) in &layer.ops {
                match op {
                    Op::Upsert(asset) => {
                        out.insert(path.clone(), ResolvedAsset { source_layer: layer.id.clone(), asset: asset.clone() });
                    }
                    Op::Delete => {
                        out.remove(path);
                    }
                }
            }
        }
        out
    }

    /// Merges structured overlay documents (TOML, JSON, Luau) across enabled layers.
    pub fn effective_docs(&self) -> BTreeMap<String, (String, String)> {
        let mut out = BTreeMap::new();
        for layer in &self.layers {
            if !layer.enabled {
                continue;
            }
            for (path, content) in &layer.structured_docs {
                out.insert(path.clone(), (layer.id.clone(), content.clone()));
            }
        }
        out
    }

    /// Computes every effective addition, modification, and deletion relative to the base index.
    pub fn diff_against_base(&self, ws: &Workspace) -> Vec<DiffEntry> {
        let mut touched = BTreeSet::new();
        for layer in &self.layers {
            if layer.enabled {
                touched.extend(layer.ops.keys().cloned());
            }
        }
        let mut diffs = Vec::new();
        for path in touched {
            let base = ws.index.assets.get(&path);
            let winning = self.layers.iter().rev().filter(|l| l.enabled).find_map(|l| l.ops.get(&path).map(|op| (l.id.as_str(), op)));
            let Some((layer_id, op)) = winning else { continue };
            match (base, op) {
                (None, Op::Upsert(asset)) => diffs.push(DiffEntry { path, kind: DiffKind::Added, source_layer: layer_id.to_string(), base_sha256: None, new_sha256: Some(asset.sha256.clone()) }),
                (Some(b), Op::Upsert(asset)) if b.sha256 != asset.sha256 || b.meta != asset.meta => {
                    diffs.push(DiffEntry { path, kind: DiffKind::Modified, source_layer: layer_id.to_string(), base_sha256: Some(b.sha256.clone()), new_sha256: Some(asset.sha256.clone()) });
                }
                (Some(b), Op::Delete) => diffs.push(DiffEntry { path, kind: DiffKind::Deleted, source_layer: layer_id.to_string(), base_sha256: Some(b.sha256.clone()), new_sha256: None }),
                _ => {}
            }
        }
        diffs
    }

    /// Returns `(total_layers, enabled_layers, total_ops)` summary counts for UI badges.
    pub fn summary_counts(&self) -> (usize, usize, usize) {
        let total = self.layers.len();
        let enabled = self.layers.iter().filter(|l| l.enabled).count();
        let ops = self.layers.iter().map(|l| l.ops.len() + l.structured_docs.len()).sum();
        (total, enabled, ops)
    }

    /// Serializes the effective layer diff against base as JSON.
    pub fn diff_json(&self, ws: &Workspace) -> crate::Result<String> {
        Ok(serde_json::to_string_pretty(&self.diff_against_base(ws))?)
    }

    /// Reads the winning blob bytes for `logical_path` from the content-addressed store.
    pub fn read_effective_bytes(&self, ws: &Workspace, logical_path: &str) -> crate::Result<Vec<u8>> {
        let resolved = self.resolve_asset(ws, logical_path).ok_or_else(|| crate::Error::NotFound(format!("asset in active layers: {logical_path}")))?;
        let blob = crate::workspace::blob_path(&ws.root, &resolved.asset.sha256);
        Ok(fs::read(&blob)?)
    }

    /// Persists the layer stack atomically to `<workspace>/layers.json`.
    pub fn save_to_workspace(&self, ws: &Workspace) -> crate::Result<()> {
        crate::workspace::write_json_atomic(&ws.root, "layers.json", self)
    }

    /// Loads `<workspace>/layers.json`, or returns a default stack when absent.
    pub fn load_from_workspace(ws: &Workspace) -> crate::Result<Self> {
        let path = layers_path(&ws.root);
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)?;
        let stack: Self = serde_json::from_str(&raw)?;
        if stack.schema != WORKSPACE_SCHEMA {
            return Err(crate::Error::Invalid(format!("unsupported layers schema {}; expected {WORKSPACE_SCHEMA}", stack.schema)));
        }
        Ok(stack)
    }
}

fn layers_path(root: &Path) -> std::path::PathBuf {
    root.join("layers.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(name: &str) -> Workspace {
        let dir = std::env::temp_dir().join(format!("bof3-studio-layers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Workspace::open_or_create(&dir).expect("workspace")
    }

    #[test]
    fn layers_compose_without_mutating_base_and_round_trip() {
        let mut ws = temp_ws("compose");
        ws.put_asset("textures/a.png", "texture", b"base-a", None, None, BTreeMap::new()).expect("base a");
        ws.put_asset("textures/b.png", "texture", b"base-b", None, None, BTreeMap::new()).expect("base b");
        let base_snapshot = ws.index.assets.clone();

        let mut stack = Stack::new("retail-disc");
        stack.add_layer("hd", "HD Upscale").expect("add hd");
        stack.add_layer("patch", "Artist Patch").expect("add patch");

        stack.put_in_layer(&ws, "hd", "textures/a.png", "texture", b"hd-a", BTreeMap::new()).expect("hd a");
        stack.put_in_layer(&ws, "patch", "textures/a.png", "texture", b"patch-a", BTreeMap::new()).expect("patch a");
        stack.put_in_layer(&ws, "hd", "textures/c.png", "texture", b"new-c", BTreeMap::new()).expect("hd c");
        stack.delete_in_layer("patch", "textures/b.png").expect("del b");

        // Base index is never mutated.
        assert_eq!(ws.index.assets, base_snapshot);
        assert_eq!(stack.resolve_asset(&ws, "textures/a.png").expect("a").source_layer, "patch");
        assert!(stack.resolve_asset(&ws, "textures/b.png").is_none());
        assert_eq!(stack.read_effective_bytes(&ws, "textures/a.png").expect("read a"), b"patch-a");

        // Disabling top layer immediately exposes lower layer and base.
        stack.set_layer_enabled("patch", false).expect("disable patch");
        assert_eq!(stack.resolve_asset(&ws, "textures/a.png").expect("a").source_layer, "hd");
        assert_eq!(stack.resolve_asset(&ws, "textures/b.png").expect("b").source_layer, "base");

        // Re-enable and verify diff + persistence round-trip.
        stack.set_layer_enabled("patch", true).expect("enable patch");
        let diffs = stack.diff_against_base(&ws);
        assert_eq!(diffs.len(), 3);
        assert_eq!(diffs[0].kind, DiffKind::Modified);
        assert_eq!(diffs[1].kind, DiffKind::Deleted);
        assert_eq!(diffs[2].kind, DiffKind::Added);

        stack.save_to_workspace(&ws).expect("save stack");
        let reloaded = Stack::load_from_workspace(&ws).expect("load stack");
        assert_eq!(reloaded, stack);
        let _ = fs::remove_dir_all(&ws.root);
    }
}
