//! Zero-allocation fuzzy subsequence matcher, Command Palette, and global workspace search.

use serde::Serialize;

use crate::studio::layers::LayerStack;
use crate::studio::scaffold::ScaffoldKind;
use crate::studio::state::WorkspacePreset;
use crate::workflow::WorkflowTask;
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
pub enum PaletteAction {
    SwitchPreset(WorkspacePreset),
    Undo,
    Redo,
    SaveEdits,
    ExportPackZip,
    ExportPackDir,
    DevHotReloadSync,
    RunComfyWorkflow(WorkflowTask),
    RunChainnerTemplate(WorkflowTask),
    OpenEditor(StructuredEditorKind),
    GeneratePbrMaps,
    InspectSaveCard,
    ScanDiscMedia,
    ToggleStudioDock,
    ScaffoldItem(ScaffoldKind),
    OpenStandaloneWorkspace,
    RegisterModernReplacement,
    SyncDevOverlay,
    ExportPackV2,
    InspectSaveV2,
}

/// One searchable entry in the Command Palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PaletteEntry {
    pub title: &'static str,
    pub category: &'static str,
    pub shortcut: &'static str,
    pub action: PaletteAction,
}

impl PaletteEntry {
    pub fn shortcut_aliases(&self) -> &'static [&'static str] {
        match self.action {
            PaletteAction::Redo => &["Ctrl+Shift+Z"],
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
pub struct CommandPalette {
    entries: Vec<PaletteEntry>,
}

impl Default for CommandPalette {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandPalette {
    pub fn new() -> Self {
        let entries = vec![
            PaletteEntry { title: "Workspace: Overview", category: "Workspace", shortcut: "Alt+1", action: PaletteAction::SwitchPreset(WorkspacePreset::Overview) },
            PaletteEntry { title: "Workspace: Sprite & Anim", category: "Workspace", shortcut: "Alt+2", action: PaletteAction::SwitchPreset(WorkspacePreset::SpriteAnim) },
            PaletteEntry { title: "Workspace: Area & Lighting", category: "Workspace", shortcut: "Alt+3", action: PaletteAction::SwitchPreset(WorkspacePreset::AreaLighting) },
            PaletteEntry { title: "Workspace: Data & L10n", category: "Workspace", shortcut: "Alt+4", action: PaletteAction::SwitchPreset(WorkspacePreset::DataL10n) },
            PaletteEntry { title: "Workspace: Audio", category: "Workspace", shortcut: "Alt+5", action: PaletteAction::SwitchPreset(WorkspacePreset::Audio) },
            PaletteEntry { title: "Workspace: Pipeline & Export", category: "Workspace", shortcut: "Alt+6", action: PaletteAction::SwitchPreset(WorkspacePreset::PipelineExport) },
            PaletteEntry { title: "Edit: Undo", category: "Edit", shortcut: "Ctrl+Z", action: PaletteAction::Undo },
            PaletteEntry { title: "Edit: Redo", category: "Edit", shortcut: "Ctrl+Y", action: PaletteAction::Redo },
            PaletteEntry { title: "Project: Save Edits", category: "Project", shortcut: "Ctrl+S", action: PaletteAction::SaveEdits },
            PaletteEntry { title: "Export: Layered Mod Pack (.zip)", category: "Export", shortcut: "", action: PaletteAction::ExportPackZip },
            PaletteEntry { title: "Export: Layered Mod Directory", category: "Export", shortcut: "", action: PaletteAction::ExportPackDir },
            PaletteEntry { title: "Dev Mode: Hot-Reload Sync", category: "Export", shortcut: "", action: PaletteAction::DevHotReloadSync },
            PaletteEntry { title: "Editor: Data Tables", category: "Editor", shortcut: "", action: PaletteAction::OpenEditor(StructuredEditorKind::DataTables) },
            PaletteEntry { title: "Editor: Localization Catalog", category: "Editor", shortcut: "", action: PaletteAction::OpenEditor(StructuredEditorKind::Localization) },
            PaletteEntry { title: "Editor: Lighting & Atmosphere", category: "Editor", shortcut: "", action: PaletteAction::OpenEditor(StructuredEditorKind::Lighting) },
            PaletteEntry { title: "Editor: Enemy Scaling Spec", category: "Editor", shortcut: "", action: PaletteAction::OpenEditor(StructuredEditorKind::EnemyScaling) },
            PaletteEntry { title: "Editor: Luau Script Templates", category: "Editor", shortcut: "", action: PaletteAction::OpenEditor(StructuredEditorKind::LuauTemplates) },
            PaletteEntry { title: "Workflow: ComfyUI Upscale", category: "Workflow", shortcut: "", action: PaletteAction::RunComfyWorkflow(WorkflowTask::Upscale) },
            PaletteEntry { title: "Workflow: ComfyUI PBR Maps", category: "Workflow", shortcut: "", action: PaletteAction::RunComfyWorkflow(WorkflowTask::PbrMaps) },
            PaletteEntry { title: "Workflow: ComfyUI Frame Interpolate", category: "Workflow", shortcut: "", action: PaletteAction::RunComfyWorkflow(WorkflowTask::FrameInterpolate) },
            PaletteEntry { title: "Workflow: chaiNNer Upscale Preset", category: "Workflow", shortcut: "", action: PaletteAction::RunChainnerTemplate(WorkflowTask::Upscale) },
            PaletteEntry { title: "Workflow: chaiNNer PBR Preset", category: "Workflow", shortcut: "", action: PaletteAction::RunChainnerTemplate(WorkflowTask::PbrMaps) },
            PaletteEntry { title: "PBR: Generate Normal/ORM/Emissive Maps", category: "PBR", shortcut: "", action: PaletteAction::GeneratePbrMaps },
            PaletteEntry { title: "Save: Inspect PS1 Memory Card", category: "Save", shortcut: "", action: PaletteAction::InspectSaveCard },
            PaletteEntry { title: "Media: Scan Disc XA/STR/CD-DA", category: "Media", shortcut: "", action: PaletteAction::ScanDiscMedia },
            PaletteEntry { title: "Studio: Toggle Dock Panels", category: "Workspace", shortcut: "", action: PaletteAction::ToggleStudioDock },
            PaletteEntry { title: "Scaffold: New Mod Pack", category: "Scaffold", shortcut: "", action: PaletteAction::ScaffoldItem(ScaffoldKind::NewModPack) },
            PaletteEntry { title: "Scaffold: New Lighting Preset", category: "Scaffold", shortcut: "", action: PaletteAction::ScaffoldItem(ScaffoldKind::NewLightingPreset) },
            PaletteEntry { title: "Open Standalone Workspace", category: "Workspace", shortcut: "", action: PaletteAction::OpenStandaloneWorkspace },
            PaletteEntry { title: "Register Modern Replacement", category: "Modern", shortcut: "", action: PaletteAction::RegisterModernReplacement },
            PaletteEntry { title: "Sync to dev/ Overlay", category: "Modern", shortcut: "", action: PaletteAction::SyncDevOverlay },
            PaletteEntry { title: "Export Mod Pack v2 (.zip)", category: "Export", shortcut: "", action: PaletteAction::ExportPackV2 },
            PaletteEntry { title: "Inspect Save v2", category: "Save", shortcut: "", action: PaletteAction::InspectSaveV2 },
        ];
        Self { entries }
    }

    pub fn entries(&self) -> &[PaletteEntry] {
        &self.entries
    }

    /// Returns entries matching `query`, sorted from highest fuzzy score to lowest.
    pub fn filter(&self, query: &str) -> Vec<&PaletteEntry> {
        if query.split_once('+').is_some_and(|(modifier, _)| modifier.eq_ignore_ascii_case("ctrl") || modifier.eq_ignore_ascii_case("alt")) {
            return self.entries.iter().filter(|entry| entry.matches_shortcut(query)).collect();
        }
        let mut ranked: Vec<(i32, &PaletteEntry)> = self.entries.iter().filter_map(|e| fuzzy_score(query, e.title).map(|s| (s, e))).collect();
        if !query.is_empty() {
            ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(b.1.title)));
        }
        ranked.into_iter().map(|(_, e)| e).collect()
    }

    /// Performs a global fuzzy search across resolved base + overlay assets.
    pub fn search_workspace(query: &str, ws: &Workspace, stack: &LayerStack, limit: usize) -> Vec<SearchHit> {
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
        use PaletteAction::{Redo, SaveEdits, SwitchPreset, Undo};
        use WorkspacePreset::{AreaLighting, Audio, DataL10n, Overview, PipelineExport, SpriteAnim};
        let palette = CommandPalette::new();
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
        let p = CommandPalette::new();
        assert_eq!(p.filter("").len(), p.entries().len());
        let matches = p.filter("comfy pbr");
        assert!(!matches.is_empty());
        assert_eq!(matches[0].action, PaletteAction::RunComfyWorkflow(WorkflowTask::PbrMaps));

        assert!(fuzzy_score("zip", "Export: Layered Mod Pack (.zip)").is_some());
        assert!(fuzzy_score("zzz", "Edit: Undo").is_none());

        let dir = std::env::temp_dir().join(format!("bof3-studio-palette-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("ws");
        ws.put_asset("textures/hero_idle.png", "texture", b"a", None, None, BTreeMap::new()).expect("a");
        ws.put_asset("media/normals/hero_idle_n.png", "pbr", b"b", None, None, BTreeMap::new()).expect("b");
        let stack = LayerStack::default();
        let hits = CommandPalette::search_workspace("hero_n", &ws, &stack, 10);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].path, "media/normals/hero_idle_n.png");
        let exact_n = CommandPalette::search_workspace("_n.png", &ws, &stack, 10);
        assert_eq!(exact_n.len(), 1);
        assert_eq!(exact_n[0].path, "media/normals/hero_idle_n.png");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
