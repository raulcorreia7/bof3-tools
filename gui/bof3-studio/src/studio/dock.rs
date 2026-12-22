//! Unity-style 4-pane dockable workspace state, reflection inspector undo/redo, and bounded console.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine_host::{EngineHost, HostMetrics, LogEntry};
use crate::studio::state::WorkspacePreset;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftPaneTab {
    #[default]
    Hierarchy,
    Layers,
    Scaffold,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CenterPaneTab {
    #[default]
    Viewport,
    Timeline,
    WorkflowCompare,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RightPaneTab {
    #[default]
    Inspector,
    Diff,
    StructuredEditors,
    Substitutions,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BottomPaneTab {
    #[default]
    Console,
    Profiler,
    Pipeline,
}

/// Active tab configuration for the Unity-style 4-pane dockable layout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DockLayout {
    pub left: LeftPaneTab,
    pub center: CenterPaneTab,
    pub right: RightPaneTab,
    pub bottom: BottomPaneTab,
    pub bottom_open: bool,
    pub bottom_height_px: u32,
    pub compare_split_pct: u8,
    pub timeline_frame: u32,
}

impl Default for DockLayout {
    fn default() -> Self {
        Self {
            left: LeftPaneTab::Hierarchy,
            center: CenterPaneTab::Viewport,
            right: RightPaneTab::Inspector,
            bottom: BottomPaneTab::Console,
            bottom_open: true,
            bottom_height_px: 190,
            compare_split_pct: 50,
            timeline_frame: 0,
        }
    }
}

impl DockLayout {
    /// Aligns the 4 dockable panes with a selected `WorkspacePreset`.
    pub fn apply_preset(&mut self, preset: WorkspacePreset) {
        match preset {
            WorkspacePreset::Overview => {
                self.left = LeftPaneTab::Hierarchy;
                self.center = CenterPaneTab::Viewport;
                self.right = RightPaneTab::Inspector;
                self.bottom = BottomPaneTab::Console;
            }
            WorkspacePreset::SpriteAnim => {
                self.left = LeftPaneTab::Layers;
                self.center = CenterPaneTab::Timeline;
                self.right = RightPaneTab::Inspector;
                self.bottom = BottomPaneTab::Console;
            }
            WorkspacePreset::AreaLighting => {
                self.left = LeftPaneTab::Hierarchy;
                self.center = CenterPaneTab::Viewport;
                self.right = RightPaneTab::StructuredEditors;
                self.bottom = BottomPaneTab::Profiler;
            }
            WorkspacePreset::DataL10n => {
                self.left = LeftPaneTab::Layers;
                self.center = CenterPaneTab::Viewport;
                self.right = RightPaneTab::Diff;
                self.bottom = BottomPaneTab::Console;
            }
            WorkspacePreset::Audio => {
                self.left = LeftPaneTab::Hierarchy;
                self.center = CenterPaneTab::Timeline;
                self.right = RightPaneTab::Inspector;
                self.bottom = BottomPaneTab::Profiler;
            }
            WorkspacePreset::PipelineExport => {
                self.left = LeftPaneTab::Scaffold;
                self.center = CenterPaneTab::WorkflowCompare;
                self.right = RightPaneTab::Diff;
                self.bottom = BottomPaneTab::Pipeline;
            }
        }
        self.bottom_open = true;
    }
}

/// Summary row shown in the left-pane Scene Hierarchy tree.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EntitySummary {
    pub id: u64,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug)]
struct InspectorEdit {
    entity_id: u64,
    before_json: String,
    after_json: String,
}

/// Reversible Undo/Redo stack over live `EngineHost` JSON reflection edits.
#[derive(Clone, Debug, Default)]
pub struct InspectorHistory {
    undo_stack: Vec<InspectorEdit>,
    redo_stack: Vec<InspectorEdit>,
}

impl InspectorHistory {
    pub fn apply(&mut self, host: &mut dyn EngineHost, entity_id: u64, new_json: &str) -> Result<(), String> {
        let before_json = host.get_entity_json(entity_id)?;
        host.set_entity_json(entity_id, new_json)?;
        self.undo_stack.push(InspectorEdit { entity_id, before_json, after_json: new_json.to_string() });
        self.redo_stack.clear();
        Ok(())
    }

    pub fn undo(&mut self, host: &mut dyn EngineHost) -> Result<bool, String> {
        let Some(edit) = self.undo_stack.pop() else {
            return Ok(false);
        };
        host.set_entity_json(edit.entity_id, &edit.before_json)?;
        self.redo_stack.push(edit);
        Ok(true)
    }

    pub fn redo(&mut self, host: &mut dyn EngineHost) -> Result<bool, String> {
        let Some(edit) = self.redo_stack.pop() else {
            return Ok(false);
        };
        host.set_entity_json(edit.entity_id, &edit.after_json)?;
        self.undo_stack.push(edit);
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

/// Pre-reserved bounded ring buffer for DevConsole log streaming (zero unbounded growth).
#[derive(Clone, Debug)]
pub struct ConsoleLogBuffer {
    entries: VecDeque<LogEntry>,
    capacity: usize,
}

impl Default for ConsoleLogBuffer {
    fn default() -> Self {
        Self::new(512)
    }
}

impl ConsoleLogBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self { entries: VecDeque::with_capacity(cap), capacity: cap }
    }

    pub fn extend_bounded(&mut self, incoming: impl IntoIterator<Item = LogEntry>) {
        for entry in incoming {
            if self.entries.len() == self.capacity {
                self.entries.pop_front();
            }
            self.entries.push_back(entry);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &LogEntry> {
        self.entries.iter()
    }
}

/// Reusable state backing the Unity-style 4-pane player and editor shell.
pub struct UnityWorkspaceState {
    pub layout: DockLayout,
    pub inspector_history: InspectorHistory,
    pub console: ConsoleLogBuffer,
    pub entities: Vec<EntitySummary>,
    pub selected_entity: Option<u64>,
    pub selected_entity_json: String,
    pub metrics: HostMetrics,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub viewport_rgba: Vec<u8>,
    pub frame_revision: u64,
    pub entity_revision: u64,
    pub skipped_frame_syncs: u64,
    pub skipped_entity_syncs: u64,
    last_frame_sig: Option<(u8, u64, u32, u32, u32, u32, u64)>,
    last_entity_sig: Option<(u32, u32, u64)>,
    drain_scratch: Vec<LogEntry>,
}

impl Default for UnityWorkspaceState {
    fn default() -> Self {
        Self::new(320, 180)
    }
}

impl UnityWorkspaceState {
    pub fn new(width: u32, height: u32) -> Self {
        let size = (width as usize) * (height as usize) * 4;
        Self {
            layout: DockLayout::default(),
            inspector_history: InspectorHistory::default(),
            console: ConsoleLogBuffer::default(),
            entities: Vec::new(),
            selected_entity: None,
            selected_entity_json: String::new(),
            metrics: HostMetrics::new(),
            viewport_width: width,
            viewport_height: height,
            viewport_rgba: vec![0u8; size],
            frame_revision: 0,
            entity_revision: 0,
            skipped_frame_syncs: 0,
            skipped_entity_syncs: 0,
            last_frame_sig: None,
            last_entity_sig: None,
            drain_scratch: Vec::with_capacity(32),
        }
    }

    /// Marks the live viewport and ECS hierarchy dirty so the next sync re-renders and refreshes.
    pub fn mark_dirty(&mut self) {
        self.frame_revision = self.frame_revision.saturating_add(1);
        self.entity_revision = self.entity_revision.saturating_add(1);
    }

    /// Synchronizes cached metrics and console logs, re-rendering RGBA only when revision changed.
    pub fn sync_from_host(&mut self, host: &mut dyn EngineHost) -> Result<bool, String> {
        self.metrics = host.poll_metrics();
        self.drain_scratch.clear();
        host.drain_logs(&mut self.drain_scratch);
        self.console.extend_bounded(self.drain_scratch.drain(..));
        let sig = (host.mode() as u8, self.metrics.frame_index, self.metrics.hot_reload_count, self.metrics.entity_count, self.viewport_width, self.viewport_height, self.frame_revision);
        if self.last_frame_sig == Some(sig) {
            self.skipped_frame_syncs = self.skipped_frame_syncs.saturating_add(1);
            return Ok(false);
        }
        let required = (self.viewport_width as usize) * (self.viewport_height as usize) * 4;
        if self.viewport_rgba.len() != required {
            self.viewport_rgba.resize(required, 0);
        }
        let _ = host.render_rgba(self.viewport_width, self.viewport_height, &mut self.viewport_rgba);
        self.last_frame_sig = Some(sig);
        Ok(true)
    }

    /// Refreshes the cached Scene Hierarchy only when entity count, reloads, or manual revision changed.
    pub fn refresh_hierarchy(&mut self, host: &dyn EngineHost) -> Result<bool, String> {
        let m = host.poll_metrics();
        let sig = (m.hot_reload_count, m.entity_count, self.entity_revision);
        if self.last_entity_sig == Some(sig) {
            self.skipped_entity_syncs = self.skipped_entity_syncs.saturating_add(1);
            return Ok(false);
        }
        let raw = host.list_entities_json()?;
        let parsed: Vec<Value> = serde_json::from_str(&raw).map_err(|e| format!("parse hierarchy JSON: {e}"))?;
        self.entities.clear();
        for item in parsed {
            let id = item.get("id").and_then(Value::as_u64).unwrap_or(0);
            let name = item.get("name").and_then(Value::as_str).unwrap_or("Entity").to_string();
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("entity").to_string();
            self.entities.push(EntitySummary { id, name, kind });
        }
        if let Some(sel) = self.selected_entity {
            self.selected_entity_json = host.get_entity_json(sel).unwrap_or_default();
        }
        self.last_entity_sig = Some(sig);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_host::{MockEngineHost, PlayMode};
    use serde_json::json;

    #[test]
    fn dock_layout_inspector_undo_redo_and_bounded_console_work() {
        let mut unity = UnityWorkspaceState::new(64, 64);
        unity.layout.apply_preset(WorkspacePreset::PipelineExport);
        assert_eq!(unity.layout.left, LeftPaneTab::Scaffold);
        assert_eq!(unity.layout.center, CenterPaneTab::WorkflowCompare);
        assert_eq!(unity.layout.right, RightPaneTab::Diff);
        assert_eq!(unity.layout.bottom, BottomPaneTab::Pipeline);

        let mut host = MockEngineHost::new();
        host.set_mode(PlayMode::Playing).expect("play");
        unity.refresh_hierarchy(&host).expect("hierarchy");
        assert_eq!(unity.entities.len(), 3);

        // Reflection inspector apply / undo / redo.
        let orig = host.get_entity_json(2).expect("hero");
        let mut edited: Value = serde_json::from_str(&orig).expect("parse");
        edited["hp"] = json!(777);
        unity.inspector_history.apply(&mut host, 2, &edited.to_string()).expect("apply");
        assert!(host.get_entity_json(2).expect("get").contains("777"));
        assert!(unity.inspector_history.undo(&mut host).expect("undo"));
        assert!(host.get_entity_json(2).expect("get").contains("120"));
        assert!(unity.inspector_history.redo(&mut host).expect("redo"));
        assert!(host.get_entity_json(2).expect("get").contains("777"));

        // Reusable viewport buffer stays at fixed allocation across ticks, skipping unchanged revisions.
        let buf_ptr = unity.viewport_rgba.as_ptr();
        assert!(unity.sync_from_host(&mut host).expect("sync1"));
        assert!(!unity.sync_from_host(&mut host).expect("sync skip"));
        assert_eq!(unity.skipped_frame_syncs, 1);
        host.tick(1.0 / 60.0).expect("tick");
        assert!(unity.sync_from_host(&mut host).expect("sync2"));
        assert_eq!(unity.viewport_rgba.as_ptr(), buf_ptr);
        assert!(!unity.refresh_hierarchy(&host).expect("hier skip"));
        assert_eq!(unity.skipped_entity_syncs, 1);
        unity.mark_dirty();
        assert!(unity.refresh_hierarchy(&host).expect("hier dirty"));

        // Bounded console never exceeds capacity.
        let mut ring = ConsoleLogBuffer::new(3);
        for i in 0..10 {
            ring.extend_bounded([crate::engine_host::LogEntry { level: crate::engine_host::LogLevel::Info, message: format!("msg {i}") }]);
        }
        assert_eq!(ring.len(), 3);
    }
}
