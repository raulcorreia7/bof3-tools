//! Layered modern game editor architecture for BOF3 Studio.
//!
//! Combines non-destructive USD-style overlay layers over the read-only disc base, transactional
//! undo/redo command history, explicit workspace and job state machines, companion PBR and
//! spritesheet round-tripping, structured mod editors with retail diffing, a background job worker,
//! and a fuzzy-filtered command palette.

pub mod dock;
pub mod editors;
pub mod history;
pub mod layers;
pub mod palette;
pub mod pbr;
pub mod scaffold;
pub mod state;
pub mod worker;

pub use dock::{BottomPaneTab, CenterPaneTab, ConsoleLogBuffer, DockLayout, EntitySummary, InspectorHistory, LeftPaneTab, RightPaneTab, UnityWorkspaceState};
pub use editors::{
    AtmosphereProfile, DataTablePatch, EnemyScaleDiff, EnemyScaleSpec, L10nDiffEntry, L10nDiffKind, LocalizationDoc, LuauTemplateKind, PointLightDef, RenderOverridesDoc, SpellLightRule,
    TableFieldDiff, TableFieldEdit, luau_template, validate_strict_luau,
};
pub use history::{CommandHistory, StudioCommand};
pub use layers::{LayerAsset, LayerDiffEntry, LayerDiffKind, LayerOp, LayerStack, OverlayLayer, ResolvedAsset};
pub use palette::{CommandPalette, PaletteAction, PaletteEntry, SearchHit, StructuredEditorKind, fuzzy_score};
pub use pbr::{
    GeneratedPbrSet, PbrChannel, PbrGenParams, PbrImportReport, SpriteBundleReport, detect_pbr_channel, export_spritesheet_bundle, generate_and_store_pbr_set, generate_pbr_from_albedo_png,
    import_pbr_set, import_spritesheet_bundle,
};
pub use scaffold::{ScaffoldKind, scaffold_item};
pub use state::{JobState, PresetPanels, WorkspacePreset, WorkspaceStateMachine};
pub use worker::{JobEvent, JobKind, JobRecord, StudioWorker};
