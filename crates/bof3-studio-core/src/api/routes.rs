//! Central transport-agnostic route dispatcher for all BOF3 Studio API endpoints.

use std::borrow::Cow;

use bof3_studio_schema::CapabilitiesResponse;
use serde_json::json;

use super::{ApiRequest, ApiResponse, StudioState, api_assets, api_editors, api_engine, api_media, api_substitutions, api_update};

pub const WORKSPACES: [&str; 13] = ["engine", "party", "tables", "events", "lighting", "script", "l10n", "catalog", "sprite", "area", "media", "save", "modern"];

fn normalize_studio_path(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix("/api/v1/studio/") {
        Cow::Owned(format!("/api/{rest}"))
    } else if let Some(rest) = path.strip_prefix("/studio/") {
        Cow::Owned(format!("/api/{rest}"))
    } else if !path.starts_with("/api/") && path != "/api/v1/health" && path != "/api/v1/capabilities" {
        let trimmed = path.trim_start_matches('/');
        Cow::Owned(format!("/api/{trimmed}"))
    } else {
        Cow::Borrowed(path)
    }
}

/// Builds the typed `/api/v1/capabilities` payload for `state`.
pub fn capabilities_payload(state: &StudioState) -> CapabilitiesResponse {
    CapabilitiesResponse {
        schema: 1,
        studio: true,
        workspaces: WORKSPACES.iter().map(|s| (*s).to_string()).collect(),
        engine_backend: Some(state.engine_host_kind.label().to_string()),
        disc_attached: state.disc_dir.is_some(),
        static_ui: state.static_dir.is_some(),
        binary_ws: true,
        sse_events: true,
    }
}

/// Dispatches any Studio API request (whether prefixed with `/api/v1/studio/`, `/api/`, or bare route).
pub fn dispatch(state: &StudioState, req: &ApiRequest) -> ApiResponse {
    if req.method == "GET" && (req.path == "/api/v1/health" || req.path == "/health") {
        let layout = state.data_layout.as_ref();
        return ApiResponse::ok_json(&json!({
            "ok": true,
            "studio": true,
            "data_dir": layout.is_some(),
            "disc": state.disc_dir.is_some(),
            "mods": layout.is_some_and(|d| d.mods_dir.is_some()),
            "saves": layout.is_some_and(|d| d.saves_dir.is_some()),
            "vfs": layout.is_some_and(|d| d.vfs_dir.is_some()),
            "slices": layout.is_some_and(|d| d.slices_dir.is_some()),
            "engine": state.engine_host_kind.label()
        }));
    }
    if req.method == "GET" && (req.path == "/api/v1/capabilities" || req.path == "/capabilities") {
        return ApiResponse::ok_json(&capabilities_payload(state));
    }

    let normalized = normalize_studio_path(&req.path);
    match (req.method.as_str(), normalized.as_ref()) {
        // Catalog, deduplication, layers, history, workflows, export.
        ("GET", "/api/stats") => api_assets::stats(state),
        ("GET", "/api/assets") => api_assets::list_assets(state, &req.query),
        ("GET", "/api/asset") => api_assets::get_asset(state, &req.query),
        ("GET", "/api/asset/hex") => api_assets::get_asset_hex(state, &req.query),
        ("GET", "/api/dedup") => api_assets::dedup_groups(state),
        ("GET", "/api/layers") => api_assets::get_layers(state),
        ("POST", "/api/layers") => api_assets::mutate_layers(state, &req.body),
        ("GET", "/api/history") => api_assets::get_history(state),
        ("POST", "/api/history/undo") => api_assets::history_undo(state),
        ("POST", "/api/history/redo") => api_assets::history_redo(state),
        ("GET", "/api/search") => api_assets::search(state, &req.query),
        ("GET", "/api/palette") => api_assets::palette(&req.query),
        ("GET", "/api/workflow") => api_assets::workflow(&req.query),
        ("POST", "/api/export-pack") => api_assets::export_pack_route(state, &req.query),

        // Structured editors: PBR/brightmap, textures, 3D area + glTF, tables, l10n, render, Luau.
        ("GET", "/api/pbr/channels") => api_editors::pbr_channels(state, &req.query),
        ("POST", "/api/pbr/generate") => api_editors::pbr_generate(state, &req.body),
        ("POST", "/api/texture") => api_editors::save_texture(state, &req.body),
        ("GET", "/api/area/preview") => api_editors::area_preview(state),
        ("GET", "/api/area/gltf") => api_editors::area_gltf(),
        ("GET", "/api/render-overrides") => api_editors::get_render_overrides(state),
        ("POST", "/api/render-overrides") => api_editors::save_render_overrides(state, &req.body),
        ("GET", "/api/tables") => api_editors::get_tables(state),
        ("POST", "/api/tables") => api_editors::save_tables(state, &req.body),
        ("GET", "/api/localization") => api_editors::get_localization(state),
        ("POST", "/api/localization") => api_editors::save_localization(state, &req.body),
        ("GET", "/api/enemy-scaling") => api_editors::get_enemy_scaling(state),
        ("POST", "/api/enemy-scaling") => api_editors::save_enemy_scaling(state, &req.body),
        ("POST", "/api/scaling/simulate") => api_editors::scaling_simulate(&req.body),
        ("POST", "/api/l10n/validate") => api_editors::l10n_validate(&req.body),
        ("POST", "/api/l10n/export-pack") => api_editors::l10n_export_pack(state, &req.body),
        ("GET", "/api/luau/template") => api_editors::luau_template_route(&req.query),
        ("POST", "/api/luau/validate") => api_editors::luau_validate_route(&req.body),
        ("POST", "/api/scaffold") => api_editors::scaffold_route(state, &req.body),

        // Disc media (XA / STR / CD-DA / WAV) and PS1 Memory Card save studio.
        ("GET", "/api/media/list") => api_media::list_media(state),
        ("POST", "/api/media/inspect") => api_media::inspect_media(state, &req.body),
        ("POST", "/api/media/export-wav") => api_media::export_wav(state, &req.body),
        ("GET", "/api/save/status") => api_media::save_status(state),
        ("POST", "/api/save/load") => api_media::save_load(state, &req.body),
        ("POST", "/api/save/demo") => api_media::save_demo(state),
        ("GET", "/api/save/slot") => api_media::save_slot(state, &req.query),
        ("POST", "/api/save/patch") => api_media::save_patch(state, &req.body),
        ("GET", "/api/save/export") => api_media::save_export(state),

        // Live EngineHost viewport, ECS hierarchy/inspector, metrics, DevConsole.
        ("GET", "/api/engine/status") => api_engine::status(state),
        ("POST", "/api/engine/mode") => api_engine::set_mode(state, &req.body),
        ("POST", "/api/engine/input") => api_engine::set_input(state, &req.body),
        ("GET", "/api/engine/frame") => api_engine::frame_png(state, &req.query),
        ("GET", "/api/engine/entities") => api_engine::list_entities(state),
        ("GET", "/api/engine/entity") => api_engine::get_entity(state, &req.query),
        ("POST", "/api/engine/entity") => api_engine::set_entity(state, &req.body),
        ("POST", "/api/engine/component") => api_engine::set_component(state, &req.body),
        ("POST", "/api/engine/reload-asset") => api_engine::reload_asset(state, &req.body),
        ("POST", "/api/engine/feedback-cue") => api_engine::trigger_feedback_cue(state, &req.body),
        ("GET", "/api/engine/subsystems") => api_engine::list_subsystems(state),
        ("POST", "/api/engine/subsystem") => api_engine::select_subsystem(state, &req.body),
        ("POST", "/api/engine/command") => api_engine::exec_command(state, &req.body),
        ("GET", "/api/engine/logs") => api_engine::drain_logs(state),
        ("GET", "/api/engine/state") => api_engine::get_state(state, &req.query),
        ("POST", "/api/engine/state") => api_engine::set_state(state, &req.body),
        ("POST", "/api/engine/scene") => api_engine::load_scene(state, &req.body),
        ("POST", "/api/engine/script") => api_engine::exec_script(state, &req.body),
        ("POST", "/api/engine/entity/spawn") => api_engine::spawn_entity(state, &req.body),
        ("POST", "/api/engine/entity/destroy") => api_engine::destroy_entity(state, &req.body),
        ("POST", "/api/engine/entity/duplicate") => api_engine::duplicate_entity(state, &req.body),
        ("POST", "/api/engine/time-scale") => api_engine::set_time_scale(state, &req.body),

        // Update status and check routes.
        ("GET", "/api/update/status") => api_update::status(),
        ("POST", "/api/update/check") => api_update::check(&req.body),

        // Modern replacements, standalone workspace mode, dev/ live sync, .zip v2, RML, Save v2.
        ("GET", "/api/workspace/mode") => api_substitutions::workspace_mode(state),
        ("GET", "/api/substitutions") => api_substitutions::list_substitutions(state, &req.query),
        ("POST", "/api/substitutions/register") => api_substitutions::register_substitution(state, &req.body),
        ("POST", "/api/substitutions/remove") => api_substitutions::remove_substitution(state, &req.body),
        ("POST", "/api/dev/sync") => api_substitutions::dev_sync(state),
        ("POST", "/api/pack/v2") => api_substitutions::export_pack_v2_route(state, &req.body),
        ("POST", "/api/rml/validate") => api_substitutions::rml_validate_route(&req.body),
        ("POST", "/api/save-v2/inspect") => api_substitutions::save_v2_inspect_route(&req.body),
        ("POST", "/api/save-v2/patch") => api_substitutions::save_v2_patch_route(&req.body),
        ("GET", "/api/luau/modern-template") => api_substitutions::luau_modern_template_route(&req.query),
        ("GET", "/api/placeholder/texture") => api_substitutions::placeholder_texture_route(&req.query),

        _ => ApiResponse::error(404, &format!("no route for {} {}", req.method, req.path)),
    }
}
