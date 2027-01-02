// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Explicit finite state machines for Studio workspace presets and background jobs.

use serde::{Deserialize, Serialize};

/// Panels shown by default for each workspace preset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresetPanels {
    pub asset_browser: bool,
    pub inspector: bool,
    pub viewport: bool,
    pub timeline: bool,
    pub diff_view: bool,
    pub jobs_panel: bool,
}

/// Curated task-focused workspace layouts selectable via Alt+1..Alt+6 or the command palette.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspacePreset {
    #[default]
    Overview,
    SpriteAnim,
    AreaLighting,
    DataL10n,
    Audio,
    PipelineExport,
}

impl WorkspacePreset {
    pub const ALL: [Self; 6] = [Self::Overview, Self::SpriteAnim, Self::AreaLighting, Self::DataL10n, Self::Audio, Self::PipelineExport];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::SpriteAnim => "Sprite & Anim",
            Self::AreaLighting => "Area & Lighting",
            Self::DataL10n => "Data & L10n",
            Self::Audio => "Audio",
            Self::PipelineExport => "Pipeline & Export",
        }
    }

    pub const fn shortcut_key(self) -> &'static str {
        match self {
            Self::Overview => "1",
            Self::SpriteAnim => "2",
            Self::AreaLighting => "3",
            Self::DataL10n => "4",
            Self::Audio => "5",
            Self::PipelineExport => "6",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Overview => "Browse disc archives, overlay layers, and recent workspace jobs",
            Self::SpriteAnim => "Author high-res spritesheets, pivots, hitboxes, and animation clips",
            Self::AreaLighting => "Inspect field scenes, atmosphere profiles, and point lights",
            Self::DataL10n => "Edit data tables, enemy scaling specs, and localization catalogs",
            Self::Audio => "Audition sequences, banks, and audio stream assets",
            Self::PipelineExport => "Run ComfyUI/chaiNNer presets, export packs, and sync hot-reload",
        }
    }

    pub fn from_shortcut(key: &str) -> Option<Self> {
        match key {
            "1" => Some(Self::Overview),
            "2" => Some(Self::SpriteAnim),
            "3" => Some(Self::AreaLighting),
            "4" => Some(Self::DataL10n),
            "5" => Some(Self::Audio),
            "6" => Some(Self::PipelineExport),
            _ => None,
        }
    }

    pub const fn default_panels(self) -> PresetPanels {
        match self {
            Self::Overview => PresetPanels { asset_browser: true, inspector: true, viewport: true, timeline: false, diff_view: true, jobs_panel: true },
            Self::SpriteAnim => PresetPanels { asset_browser: true, inspector: true, viewport: true, timeline: true, diff_view: false, jobs_panel: false },
            Self::AreaLighting => PresetPanels { asset_browser: true, inspector: true, viewport: true, timeline: false, diff_view: true, jobs_panel: false },
            Self::DataL10n => PresetPanels { asset_browser: true, inspector: true, viewport: false, timeline: false, diff_view: true, jobs_panel: false },
            Self::Audio => PresetPanels { asset_browser: true, inspector: true, viewport: false, timeline: true, diff_view: false, jobs_panel: false },
            Self::PipelineExport => PresetPanels { asset_browser: true, inspector: false, viewport: false, timeline: false, diff_view: true, jobs_panel: true },
        }
    }
}

/// Validated state machine tracking the active workspace preset and transition history.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkspaceStateMachine {
    current: WorkspacePreset,
    previous: Option<WorkspacePreset>,
    transitions: u64,
}

impl WorkspaceStateMachine {
    pub fn current(&self) -> WorkspacePreset {
        self.current
    }

    pub fn previous(&self) -> Option<WorkspacePreset> {
        self.previous
    }

    pub fn transitions(&self) -> u64 {
        self.transitions
    }

    pub fn transition_to(&mut self, next: WorkspacePreset) -> WorkspacePreset {
        if self.current != next {
            self.previous = Some(self.current);
            self.current = next;
            self.transitions = self.transitions.saturating_add(1);
        }
        self.current
    }

    pub fn toggle_previous(&mut self) -> WorkspacePreset {
        if let Some(prev) = self.previous { self.transition_to(prev) } else { self.current }
    }
}

/// Explicit lifecycle FSM for background Studio jobs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running { progress_pct: u8 },
    Succeeded,
    Failed { error: String },
    Cancelled,
}

impl JobStatus {
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed { .. } | Self::Cancelled)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Running { .. } => "Running",
            Self::Succeeded => "Succeeded",
            Self::Failed { .. } => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn can_transition(&self, next: &Self) -> bool {
        if let Self::Running { progress_pct } = next
            && *progress_pct > 100
        {
            return false;
        }
        matches!(
            (self, next),
            (Self::Queued, Self::Running { .. } | Self::Cancelled | Self::Failed { .. }) | (Self::Running { .. }, Self::Running { .. } | Self::Succeeded | Self::Failed { .. } | Self::Cancelled)
        )
    }

    /// Validates and applies a state transition; returns an error on illegal jumps.
    pub fn transition_to(&mut self, next: Self) -> crate::Result<Self> {
        if !self.can_transition(&next) {
            return Err(crate::Error::Invalid(format!("illegal job transition: {:?} -> {:?}", self, next)));
        }
        *self = next.clone();
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_preset_fsm_tracks_previous_and_shortcuts() {
        let mut fsm = WorkspaceStateMachine::default();
        assert_eq!(fsm.current(), WorkspacePreset::Overview);
        assert_eq!(fsm.transitions(), 0);
        fsm.transition_to(WorkspacePreset::Overview);
        assert_eq!(fsm.transitions(), 0);

        fsm.transition_to(WorkspacePreset::SpriteAnim);
        assert_eq!(fsm.previous(), Some(WorkspacePreset::Overview));
        assert!(fsm.current().default_panels().timeline);
        assert_eq!(fsm.toggle_previous(), WorkspacePreset::Overview);
        assert_eq!(WorkspacePreset::from_shortcut("6"), Some(WorkspacePreset::PipelineExport));
        assert_eq!(WorkspacePreset::from_shortcut("9"), None);
    }

    #[test]
    fn job_state_fsm_enforces_legal_transitions() {
        let mut state = JobStatus::Queued;
        assert!(state.transition_to(JobStatus::Succeeded).is_err());
        assert!(state.transition_to(JobStatus::Running { progress_pct: 101 }).is_err());

        assert!(state.transition_to(JobStatus::Running { progress_pct: 0 }).is_ok());
        assert!(state.transition_to(JobStatus::Running { progress_pct: 50 }).is_ok());
        assert!(!state.is_terminal());

        assert!(state.transition_to(JobStatus::Succeeded).is_ok());
        assert!(state.is_terminal());
        assert!(state.transition_to(JobStatus::Running { progress_pct: 10 }).is_err());

        let mut cancelled = JobStatus::Queued;
        assert!(cancelled.transition_to(JobStatus::Cancelled).is_ok());
        assert!(cancelled.is_terminal());
        assert!(cancelled.transition_to(JobStatus::Running { progress_pct: 0 }).is_err());
    }
}
