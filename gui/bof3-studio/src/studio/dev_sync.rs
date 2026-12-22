//! Live `<workspace>/dev/` overlay synchronization with 1-frame `EngineHost::reload_asset()`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::engine_host::EngineHost;
use crate::studio::layers::LayerStack;
use crate::studio::substitutions::{SUBSTITUTIONS_FILE, SubstitutionRegistry};
use crate::workspace::Workspace;

const DEV_OVERLAY_DIR: &str = "dev";
const DEV_SYNC_STAMP: &str = ".studio_dev_sync_stamp";

/// Report returned by [`sync_to_dev_overlay`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DevSyncReport {
    pub dev_dir: String,
    pub written_files: usize,
    pub removed_stale_files: usize,
    pub reloaded_paths: Vec<String>,
    pub reload_errors: Vec<String>,
}

/// Writes active layer edits, structured docs, and modern substitutions into `<workspace>/dev/`,
/// prunes stale files from prior syncs, and calls `EngineHost::reload_asset()` for live hot-reload.
pub fn sync_to_dev_overlay(ws: &Workspace, stack: &LayerStack, subs: &SubstitutionRegistry, host: &mut dyn EngineHost) -> Result<DevSyncReport, String> {
    let dev_root = ws.root.join(DEV_OVERLAY_DIR);
    fs::create_dir_all(&dev_root).map_err(|e| format!("create {}: {e}", dev_root.display()))?;

    let stamp_path = dev_root.join(DEV_SYNC_STAMP);
    let previous: BTreeSet<String> = fs::read_to_string(&stamp_path).map(|raw| raw.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default();

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for path in stack.effective_assets(ws).keys() {
        let bytes = stack.read_effective_bytes(ws, path)?;
        files.insert(path.clone(), bytes);
    }
    for (doc_path, (_, content)) in stack.effective_docs() {
        files.insert(doc_path, content.into_bytes());
    }
    for entry in subs.entries.values() {
        if let Ok(bytes) = resolve_substitution_bytes(ws, stack, &entry.path) {
            files.insert(entry.path.clone(), bytes);
        }
        for comp in entry.companions.iter_paths() {
            if let Ok(bytes) = resolve_substitution_bytes(ws, stack, comp) {
                files.insert(comp.to_string(), bytes);
            }
        }
    }
    let manifest_json = serde_json::to_vec_pretty(subs).map_err(|e| format!("serialize {SUBSTITUTIONS_FILE}: {e}"))?;
    files.insert(SUBSTITUTIONS_FILE.to_string(), manifest_json);

    let mut current: BTreeSet<String> = BTreeSet::new();
    let mut reloaded_paths = Vec::new();
    let mut reload_errors = Vec::new();
    for (rel, data) in &files {
        write_atomic(&dev_root.join(rel), data)?;
        current.insert(rel.clone());
        match host.reload_asset(rel) {
            Ok(()) => reloaded_paths.push(rel.clone()),
            Err(err) => reload_errors.push(format!("{rel}: {err}")),
        }
    }

    let mut removed_stale_files = 0usize;
    for stale in previous.difference(&current) {
        let path = dev_root.join(stale);
        if path.is_file() && fs::remove_file(&path).is_ok() {
            removed_stale_files += 1;
        }
    }

    let stamp_body = current.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
    write_atomic(&stamp_path, stamp_body.as_bytes())?;

    Ok(DevSyncReport { dev_dir: dev_root.display().to_string(), written_files: current.len(), removed_stale_files, reloaded_paths, reload_errors })
}

fn resolve_substitution_bytes(ws: &Workspace, stack: &LayerStack, rel_path: &str) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = stack.read_effective_bytes(ws, rel_path) {
        return Ok(bytes);
    }
    let direct = ws.root.join("assets").join(rel_path);
    if direct.is_file() {
        return fs::read(&direct).map_err(|e| format!("read {}: {e}", direct.display()));
    }
    Err(format!("substitution asset bytes not found: {rel_path}"))
}

fn write_atomic(dest: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let tmp = dest.with_extension("studio-tmp");
    fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, dest).map_err(|e| format!("replace {}: {e}", dest.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_host::MockEngineHost;
    use crate::studio::substitutions::{SubstitutionEntry, SubstitutionKind};

    #[test]
    fn sync_writes_dev_overlay_reloads_host_and_prunes_stale() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-devsync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("ws");
        let stack = LayerStack::default();
        let mut subs = SubstitutionRegistry::default();
        let png = b"\x89PNGDATA";
        ws.put_asset("textures/hero.png", "texture", png, None, None, BTreeMap::new()).expect("put");
        ws.put_asset("audio/hit.opus", "audio", b"OPUS", None, None, BTreeMap::new()).expect("put audio");
        subs.register(SubstitutionEntry::from_bytes("tex.hero", SubstitutionKind::Texture, "textures/hero.png", Some("legacy.hero".into()), png).expect("entry")).expect("reg");
        subs.register(SubstitutionEntry::from_bytes("sfx.hit", SubstitutionKind::Audio, "audio/hit.opus", None, b"OPUS").expect("entry2")).expect("reg2");

        let mut host = MockEngineHost::new();
        let rep1 = sync_to_dev_overlay(&ws, &stack, &subs, &mut host).expect("sync1");
        assert!(rep1.written_files >= 3);
        assert_eq!(rep1.removed_stale_files, 0);
        assert!(rep1.reloaded_paths.iter().any(|p| p == "textures/hero.png"));
        assert!(dir.join("dev/textures/hero.png").is_file());
        assert!(dir.join("dev/substitutions.json").is_file());

        // Dropping the audio asset from workspace index + registry prunes it on next sync.
        ws.index.assets.remove("audio/hit.opus");
        subs.remove("sfx.hit");
        let rep2 = sync_to_dev_overlay(&ws, &stack, &subs, &mut host).expect("sync2");
        assert_eq!(rep2.removed_stale_files, 1);
        assert!(!dir.join("dev/audio/hit.opus").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
