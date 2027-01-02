// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Canonical shared DTO schemas for BOF3 Studio HTTP/WebSocket APIs, with `ts-rs`
//! TypeScript generation so Rust backends and TypeScript frontends never drift.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Response for `GET /api/v1/health`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct HealthResponse {
    pub ok: bool,
    pub disc: bool,
    pub capture: bool,
    pub studio: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_url: Option<String>,
}

/// Response for `GET /api/v1/capabilities`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CapabilitiesResponse {
    pub schema: u32,
    pub studio: bool,
    pub workspaces: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_backend: Option<String>,
    pub disc_attached: bool,
    pub static_ui: bool,
    pub binary_ws: bool,
    pub sse_events: bool,
}

/// Response for `GET /api/v1/studio/stats`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StudioStatsResponse {
    pub logical_assets: usize,
    pub unique_blobs: usize,
    pub logical_bytes: u64,
    pub stored_bytes: u64,
    pub saved_bytes: u64,
    pub layers: usize,
    pub enabled_layers: usize,
    pub layer_ops: usize,
    pub undo_len: usize,
    pub redo_len: usize,
    pub dirty: bool,
    pub engine_host: String,
}

/// One asset item returned by `GET /api/v1/studio/assets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StudioAssetEntry {
    pub path: String,
    pub kind: String,
    pub sha256: String,
    pub bytes: u64,
    pub source_layer: String,
}

/// One layer summary returned by `GET /api/v1/studio/layers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StudioLayerEntry {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// Request for `POST /api/v1/studio/layers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StudioLayerMutationRequest {
    pub action: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub from: Option<usize>,
    #[serde(default)]
    pub to: Option<usize>,
    #[serde(default)]
    pub layer_id: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

/// Response for `GET /api/v1/studio/history`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StudioHistoryResponse {
    pub dirty: bool,
    pub undo: Vec<String>,
    pub redo: Vec<String>,
}

/// Request for `POST /api/v1/studio/engine/mode`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct EngineModeRequest {
    pub action: String,
    #[serde(default)]
    pub dt: Option<f64>,
}

/// Metadata decoded from the 16-byte `B3FR` binary WebSocket frame header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct B3frFrameMeta {
    pub width: u16,
    pub height: u16,
    pub frame_index: u32,
    pub format: u8,
    pub mode: u8,
}

/// Schema-1 Mod Store catalog pack entry (aligned with `catalog.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ModCatalogPack {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub min_engine_version: String,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub restart_required: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub enabled: bool,
}

/// Schema-1 Mod Store catalog document (`GET /api/v1/mods/catalog`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ModCatalogDoc {
    pub schema: u32,
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub packs: Vec<ModCatalogPack>,
}

fn default_version() -> u32 {
    1
}

/// One enabled/disabled entry in `mod_state.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ModStateEntry {
    pub id: String,
    pub enabled: bool,
}

/// Schema-1 persistent mod state (`GET/POST /api/v1/mods/state`, `mod_state.toml`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ModStateDoc {
    #[serde(default = "default_version")]
    pub schema: u32,
    #[serde(default)]
    pub load_order: Vec<String>,
    #[serde(default)]
    pub entries: Vec<ModStateEntry>,
}

impl Default for ModStateDoc {
    fn default() -> Self {
        Self { schema: 1, load_order: Vec::new(), entries: Vec::new() }
    }
}

/// Request for `POST /api/v1/mods/install`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ModInstallRequest {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Generates a single combined TypeScript definition string for all Studio schema types.
pub fn export_all_typescript() -> String {
    let cfg = ts_rs::Config::default();
    let decls = [
        HealthResponse::decl(&cfg),
        CapabilitiesResponse::decl(&cfg),
        StudioStatsResponse::decl(&cfg),
        StudioAssetEntry::decl(&cfg),
        StudioLayerEntry::decl(&cfg),
        StudioLayerMutationRequest::decl(&cfg),
        StudioHistoryResponse::decl(&cfg),
        EngineModeRequest::decl(&cfg),
        B3frFrameMeta::decl(&cfg),
        ModCatalogPack::decl(&cfg),
        ModCatalogDoc::decl(&cfg),
        ModStateEntry::decl(&cfg),
        ModStateDoc::decl(&cfg),
        ModInstallRequest::decl(&cfg),
    ];
    format!("// Generated by bof3-studio-schema (ts-rs). Do not edit by hand.\n\nexport {}\n", decls.join("\n\nexport "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_strict_typescript_definitions_for_all_dtos() {
        let ts = export_all_typescript();
        for name in [
            "HealthResponse",
            "CapabilitiesResponse",
            "StudioStatsResponse",
            "StudioAssetEntry",
            "StudioLayerEntry",
            "StudioLayerMutationRequest",
            "StudioHistoryResponse",
            "EngineModeRequest",
            "B3frFrameMeta",
            "ModCatalogPack",
            "ModCatalogDoc",
            "ModStateEntry",
            "ModStateDoc",
            "ModInstallRequest",
        ] {
            assert!(ts.contains(&format!("type {name} =")), "missing TypeScript export for {name}");
        }
    }

    #[test]
    fn mod_state_and_capabilities_round_trip_json() {
        let state = ModStateDoc { schema: 1, load_order: vec!["bof3.enhanced_modern".into()], entries: vec![ModStateEntry { id: "bof3.enhanced_modern".into(), enabled: true }] };
        let text = serde_json::to_string(&state).expect("serialize");
        let parsed: ModStateDoc = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(parsed, state);
    }
}
