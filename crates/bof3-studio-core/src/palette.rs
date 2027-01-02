// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Zero-allocation fuzzy subsequence matcher, Command Palette, and global workspace search.

use serde::Serialize;

use crate::layers::Stack;
use crate::scaffold::Kind;
use crate::state::WorkspacePreset;
use crate::workflow::Task;
use crate::workspace::Workspace;

/// Structured editor panes reachable from the Command Palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuredEditorKind {
    DataTables,
    Localization,
    Lighting,
    EnemyScaling,
    LuauTemplates,
}

/// Executable actions surfaced by the `Ctrl+K` Command Palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    SwitchPreset(WorkspacePreset),
    Undo,
    Redo,
    SaveEdits,
    ExportPackZip,
    ExportPackDir,
    DevHotReloadSync,
    RunComfyWorkflow(Task),
    RunChainnerTemplate(Task),
    OpenEditor(StructuredEditorKind),
    GeneratePbrMaps,
    InspectSaveCard,
    ScanDiscMedia,
    ToggleStudioDock,
    ScaffoldItem(Kind),
    OpenStandaloneWorkspace,
    RegisterModernReplacement,
    SyncDevOverlay,
    ExportPackV2,
    InspectSaveV2,
}

/// One searchable entry in the Command Palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entry {
    pub title: &'static str,
    pub category: &'static str,
    pub shortcut: &'static str,
    pub action: Action,
}

impl Entry {
    pub fn shortcut_aliases(&self) -> &'static [&'static str] {
        match self.action {
            Action::Redo => &["Ctrl+Shift+Z"],
            _ => &[],
        }
    }

    fn matches_shortcut(&self, query: &str) -> bool {
        std::iter::once(self.shortcut).chain(self.shortcut_aliases().iter().copied()).any(|key| key.eq_ignore_ascii_case(query))
    }
}

/// Global fuzzy search result across base and overlay assets.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchHit {
    pub path: String,
    pub source_layer: String,
    pub kind: String,
    pub score: i32,
}

/// Scores `query` as a case-insensitive subsequence of `candidate` with zero heap allocations.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut q_bytes = query.bytes().map(|b| b.to_ascii_lowercase());
    let mut needle = q_bytes.next()?;
    let mut consecutive = 0i32;
    let mut prev_is_sep = true;

    for (idx, b) in candidate.bytes().enumerate() {
        let ch = b.to_ascii_lowercase();
        if ch == needle {
            score += 10 + consecutive * 6;
            if idx == 0 {
                score += 15;
            } else if prev_is_sep {
                score += 10;
            }
            consecutive += 1;
            match q_bytes.next() {
                Some(next) => needle = next,
                None => return Some(score - (candidate.len() as i32 / 8)),
            }
        } else {
            consecutive = 0;
        }
        prev_is_sep = matches!(ch, b'/' | b'_' | b'-' | b'.' | b' ' | b'&');
    }
    None
}

/// Pre-built static command registry powering the `Ctrl+K` Command Palette.
pub struct Palette {
    entries: Vec<Entry>,
}

impl Default for Palette {
    fn default() -> Self {
        Self::new()
    }
}

impl Palette {
    pub fn new() -> Self {
        let entries = vec![
            Entry { title: "Workspace: Overview", category: "Workspace", shortcut: "Alt+1", action: Action::SwitchPreset(WorkspacePreset::Overview) },
            Entry { title: "Workspace: Sprite & Anim", category: "Workspace", shortcut: "Alt+2", action: Action::SwitchPreset(WorkspacePreset::SpriteAnim) },
            Entry { title: "Workspace: Area & Lighting", category: "Workspace", shortcut: "Alt+3", action: Action::SwitchPreset(WorkspacePreset::AreaLighting) },
            Entry { title: "Workspace: Data & L10n", category: "Workspace", shortcut: "Alt+4", action: Action::SwitchPreset(WorkspacePreset::DataL10n) },
            Entry { title: "Workspace: Audio", category: "Workspace", shortcut: "Alt+5", action: Action::SwitchPreset(WorkspacePreset::Audio) },
            Entry { title: "Workspace: Pipeline & Export", category: "Workspace", shortcut: "Alt+6", action: Action::SwitchPreset(WorkspacePreset::PipelineExport) },
            Entry { title: "Edit: Undo", category: "Edit", shortcut: "Ctrl+Z", action: Action::Undo },
            Entry { title: "Edit: Redo", category: "Edit", shortcut: "Ctrl+Y", action: Action::Redo },
            Entry { title: "Project: Save Edits", category: "Project", shortcut: "Ctrl+S", action: Action::SaveEdits },
            Entry { title: "Export: Layered Mod Pack (.zip)", category: "Export", shortcut: "", action: Action::ExportPackZip },
            Entry { title: "Export: Layered Mod Directory", category: "Export", shortcut: "", action: Action::ExportPackDir },
            Entry { title: "Dev Mode: Hot-Reload Sync", category: "Export", shortcut: "", action: Action::DevHotReloadSync },
            Entry { title: "Editor: Data Tables", category: "Editor", shortcut: "", action: Action::OpenEditor(StructuredEditorKind::DataTables) },
            Entry { title: "Editor: Localization Catalog", category: "Editor", shortcut: "", action: Action::OpenEditor(StructuredEditorKind::Localization) },
            Entry { title: "Editor: Lighting & Atmosphere", category: "Editor", shortcut: "", action: Action::OpenEditor(StructuredEditorKind::Lighting) },
            Entry { title: "Editor: Enemy Scaling Spec", category: "Editor", shortcut: "", action: Action::OpenEditor(StructuredEditorKind::EnemyScaling) },
            Entry { title: "Editor: Luau Script Templates", category: "Editor", shortcut: "", action: Action::OpenEditor(StructuredEditorKind::LuauTemplates) },
            Entry { title: "Workflow: ComfyUI Upscale", category: "Workflow", shortcut: "", action: Action::RunComfyWorkflow(Task::Upscale) },
            Entry { title: "Workflow: ComfyUI PBR Maps", category: "Workflow", shortcut: "", action: Action::RunComfyWorkflow(Task::PbrMaps) },
            Entry { title: "Workflow: ComfyUI Frame Interpolate", category: "Workflow", shortcut: "", action: Action::RunComfyWorkflow(Task::FrameInterpolate) },
            Entry { title: "Workflow: chaiNNer Upscale Preset", category: "Workflow", shortcut: "", action: Action::RunChainnerTemplate(Task::Upscale) },
            Entry { title: "Workflow: chaiNNer PBR Preset", category: "Workflow", shortcut: "", action: Action::RunChainnerTemplate(Task::PbrMaps) },
            Entry { title: "PBR: Generate Normal/ORM/Emissive Maps", category: "PBR", shortcut: "", action: Action::GeneratePbrMaps },
            Entry { title: "Save: Inspect PS1 Memory Card", category: "Save", shortcut: "", action: Action::InspectSaveCard },
            Entry { title: "Media: Scan Disc XA/STR/CD-DA", category: "Media", shortcut: "", action: Action::ScanDiscMedia },
            Entry { title: "Studio: Toggle Dock Panels", category: "Workspace", shortcut: "", action: Action::ToggleStudioDock },
            Entry { title: "Scaffold: New Mod Pack", category: "Scaffold", shortcut: "", action: Action::ScaffoldItem(Kind::NewModPack) },
            Entry { title: "Scaffold: New Lighting Preset", category: "Scaffold", shortcut: "", action: Action::ScaffoldItem(Kind::NewLightingPreset) },
            Entry { title: "Open Standalone Workspace", category: "Workspace", shortcut: "", action: Action::OpenStandaloneWorkspace },
            Entry { title: "Register Modern Replacement", category: "Modern", shortcut: "", action: Action::RegisterModernReplacement },
            Entry { title: "Sync to dev/ Overlay", category: "Modern", shortcut: "", action: Action::SyncDevOverlay },
            Entry { title: "Export Mod Pack v2 (.zip)", category: "Export", shortcut: "", action: Action::ExportPackV2 },
            Entry { title: "Inspect Save v2", category: "Save", shortcut: "", action: Action::InspectSaveV2 },
        ];
        Self { entries }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Returns entries matching `query`, sorted from highest fuzzy score to lowest.
    pub fn filter(&self, query: &str) -> Vec<&Entry> {
        if query.split_once('+').is_some_and(|(modifier, _)| modifier.eq_ignore_ascii_case("ctrl") || modifier.eq_ignore_ascii_case("alt")) {
            return self.entries.iter().filter(|entry| entry.matches_shortcut(query)).collect();
        }
        let mut ranked: Vec<(i32, &Entry)> = self.entries.iter().filter_map(|e| fuzzy_score(query, e.title).map(|s| (s, e))).collect();
        if !query.is_empty() {
            ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(b.1.title)));
        }
        ranked.into_iter().map(|(_, e)| e).collect()
    }

    /// Performs a global fuzzy search across resolved base + overlay assets.
    pub fn search_workspace(query: &str, ws: &Workspace, stack: &Stack, limit: usize) -> Vec<SearchHit> {
        let mut hits: Vec<SearchHit> = stack
            .effective_assets(ws)
            .into_iter()
            .filter_map(|(path, resolved)| fuzzy_score(query, &path).map(|score| SearchHit { path, source_layer: resolved.source_layer, kind: resolved.asset.kind, score }))
            .collect();
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
        hits.truncate(limit);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn studio_shortcuts_resolve_to_one_command_each() {
        use Action::{Redo, SaveEdits, SwitchPreset, Undo};
        use WorkspacePreset::{AreaLighting, Audio, DataL10n, Overview, PipelineExport, SpriteAnim};
        let palette = Palette::new();
        for (key, action) in [
            ("Alt+1", SwitchPreset(Overview)),
            ("Alt+2", SwitchPreset(SpriteAnim)),
            ("Alt+3", SwitchPreset(AreaLighting)),
            ("Alt+4", SwitchPreset(DataL10n)),
            ("Alt+5", SwitchPreset(Audio)),
            ("Alt+6", SwitchPreset(PipelineExport)),
            ("Ctrl+Z", Undo),
            ("Ctrl+Shift+Z", Redo),
            ("Ctrl+Y", Redo),
            ("Ctrl+S", SaveEdits),
        ] {
            let found = palette.filter(key);
            assert_eq!(found.len(), 1, "{key}");
            assert_eq!(found[0].action, action);
        }
    }

    #[test]
    fn fuzzy_ranks_and_filters_palette_and_workspace() {
        let p = Palette::new();
        assert_eq!(p.filter("").len(), p.entries().len());
        let matches = p.filter("comfy pbr");
        assert!(!matches.is_empty());
        assert_eq!(matches[0].action, Action::RunComfyWorkflow(Task::PbrMaps));

        assert!(fuzzy_score("zip", "Export: Layered Mod Pack (.zip)").is_some());
        assert!(fuzzy_score("zzz", "Edit: Undo").is_none());

        let dir = std::env::temp_dir().join(format!("bof3-studio-palette-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("ws");
        ws.put_asset("textures/hero_idle.png", "texture", b"a", None, None, BTreeMap::new()).expect("a");
        ws.put_asset("media/normals/hero_idle_n.png", "pbr", b"b", None, None, BTreeMap::new()).expect("b");
        let stack = Stack::default();
        let hits = Palette::search_workspace("hero_n", &ws, &stack, 10);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].path, "media/normals/hero_idle_n.png");
        let exact_n = Palette::search_workspace("_n.png", &ws, &stack, 10);
        assert_eq!(exact_n.len(), 1);
        assert_eq!(exact_n[0].path, "media/normals/hero_idle_n.png");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
