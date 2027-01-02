//! Headless Studio domain engine, non-destructive workspace, transport-agnostic API,
//! and optional Axum HTTP/WebSocket router for Breath of Fire III.

#![cfg_attr(not(feature = "editor-ffi"), forbid(unsafe_code))]

pub mod api;
pub mod cache;
pub mod catalog;
pub mod data_dir;
pub mod dev_sync;
pub mod dock;
pub mod editors;
pub mod engine_host;
#[doc(hidden)]
pub mod fixture;
pub mod history;
#[cfg(feature = "http")]
pub mod http;
pub mod l10n_workbench;
pub mod layers;
pub mod media;
pub mod modern_luau;
pub mod modern_validators;
pub mod pack;
pub mod palette;
pub mod pbr;
pub mod placeholder;
pub mod preview;
pub mod project;
pub mod rml_validator;
pub mod save;
pub mod save_v2;
pub mod scaffold;
pub mod scaling_sim;
pub mod spritesheet;
pub mod state;
pub mod substitution_kinds;
pub mod substitutions;
pub mod worker;
pub mod workflow;
pub mod workspace;

pub use bof3_catalog::schema;
pub use cache::{CacheBucket, CacheKey, CacheMetrics, DEFAULT_CACHE_BUDGET_BYTES, StudioAssetCache};
pub use dev_sync::{DevSyncReport, sync_to_dev_overlay};
pub use dock::{BottomPaneTab, CenterPaneTab, ConsoleLogBuffer, DockLayout, EntitySummary, InspectorHistory, LeftPaneTab, RightPaneTab, UnityWorkspaceState};
pub use editors::{
    AtmosphereProfile, DataTablePatch, EnemyScaleDiff, EnemyScaleSpec, L10nDiffEntry, L10nDiffKind, LocalizationDoc, LuauTemplateKind, PointLightDef, RenderOverridesDoc, SpellLightRule,
    TableFieldDiff, TableFieldEdit, luau_template, validate_strict_luau,
};
pub use history::{CommandHistory, StudioCommand};
pub use layers::{LayerAsset, LayerDiffEntry, LayerDiffKind, LayerOp, LayerStack, OverlayLayer, ResolvedAsset};
pub use modern_validators::{ModernLuauKind, RmlValidationReport, modern_luau_template, validate_rml};
pub use palette::{CommandPalette, PaletteAction, PaletteEntry, SearchHit, StructuredEditorKind, fuzzy_score};
pub use pbr::{
    GeneratedPbrSet, PbrChannel, PbrGenParams, PbrImportReport, SpriteBundleReport, detect_pbr_channel, export_spritesheet_bundle, generate_and_store_pbr_set, generate_pbr_from_albedo_png,
    import_pbr_set, import_spritesheet_bundle,
};
pub use placeholder::{
    ERROR_BLACK, ERROR_MAGENTA, FLAT_NORMAL_RGBA, PLACEHOLDER_CELL_SIZE, PLACEHOLDER_SIZE, flat_normal_png, flat_normal_rgba, missing_texture_png, missing_texture_rgba, resolve_texture_or_placeholder,
};
pub use scaffold::{ScaffoldKind, scaffold_item};
pub use state::{JobState, PresetPanels, WorkspacePreset, WorkspaceStateMachine};
pub use substitutions::{
    FallbackChain, PbrCompanions, SUBSTITUTIONS_FILE, SUBSTITUTIONS_SCHEMA, SubstitutionEntry, SubstitutionKind, SubstitutionRegistry, detect_companion_channel, validate_format_for_kind,
};
pub use worker::{JobEvent, JobKind, JobRecord, StudioWorker};
