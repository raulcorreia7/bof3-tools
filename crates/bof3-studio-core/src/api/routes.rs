// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Central transport-agnostic route dispatcher for all BOF3 Studio API endpoints.

use std::borrow::Cow;

use bof3_studio_schema::CapabilitiesResponse;
use serde_json::json;

use super::{Request, Response, StudioState, assets, editors, engine, media, substitutions, update};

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
pub fn dispatch(state: &StudioState, req: &Request) -> Response {
    if req.method == "GET" && (req.path == "/api/v1/health" || req.path == "/health") {
        let layout = state.data_layout.as_ref();
        return Response::ok_json(&json!({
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
        return Response::ok_json(&capabilities_payload(state));
    }

    let normalized = normalize_studio_path(&req.path);
    match (req.method.as_str(), normalized.as_ref()) {
        // Catalog, deduplication, layers, history, workflows, export.
        ("GET", "/api/stats") => assets::stats(state),
        ("GET", "/api/assets") => assets::list_assets(state, &req.query),
        ("GET", "/api/asset") => assets::get_asset(state, &req.query),
        ("GET", "/api/asset/hex") => assets::get_asset_hex(state, &req.query),
        ("GET", "/api/dedup") => assets::dedup_groups(state),
        ("GET", "/api/layers") => assets::get_layers(state),
        ("POST", "/api/layers") => assets::mutate_layers(state, &req.body),
        ("GET", "/api/history") => assets::get_history(state),
        ("POST", "/api/history/undo") => assets::history_undo(state),
        ("POST", "/api/history/redo") => assets::history_redo(state),
        ("GET", "/api/search") => assets::search(state, &req.query),
        ("GET", "/api/palette") => assets::palette(&req.query),
        ("GET", "/api/workflow") => assets::workflow(&req.query),
        ("POST", "/api/export-pack") => assets::export_pack_route(state, &req.query),

        // Structured editors: PBR/brightmap, textures, 3D area + glTF, tables, l10n, render, Luau.
        ("GET", "/api/pbr/channels") => editors::pbr_channels(state, &req.query),
        ("POST", "/api/pbr/generate") => editors::pbr_generate(state, &req.body),
        ("POST", "/api/texture") => editors::save_texture(state, &req.body),
        ("GET", "/api/area/preview") => editors::area_preview(state),
        ("GET", "/api/area/gltf") => editors::area_gltf(),
        ("GET", "/api/render-overrides") => editors::get_render_overrides(state),
        ("POST", "/api/render-overrides") => editors::save_render_overrides(state, &req.body),
        ("GET", "/api/tables") => editors::get_tables(state),
        ("POST", "/api/tables") => editors::save_tables(state, &req.body),
        ("GET", "/api/localization") => editors::get_localization(state),
        ("POST", "/api/localization") => editors::save_localization(state, &req.body),
        ("GET", "/api/enemy-scaling") => editors::get_enemy_scaling(state),
        ("POST", "/api/enemy-scaling") => editors::save_enemy_scaling(state, &req.body),
        ("POST", "/api/scaling/simulate") => editors::scaling_simulate(&req.body),
        ("POST", "/api/l10n/validate") => editors::l10n_validate(&req.body),
        ("POST", "/api/l10n/export-pack") => editors::l10n_export_pack(state, &req.body),
        ("GET", "/api/luau/template") => editors::luau_template_route(&req.query),
        ("POST", "/api/luau/validate") => editors::luau_validate_route(&req.body),
        ("POST", "/api/scaffold") => editors::scaffold_route(state, &req.body),

        // Disc media (XA / STR / CD-DA / WAV) and PS1 Memory Card save studio.
        ("GET", "/api/media/list") => media::list_media(state),
        ("POST", "/api/media/inspect") => media::inspect_media(state, &req.body),
        ("POST", "/api/media/export-wav") => media::export_wav(state, &req.body),
        ("GET", "/api/save/status") => media::save_status(state),
        ("POST", "/api/save/load") => media::save_load(state, &req.body),
        ("POST", "/api/save/demo") => media::save_demo(state),
        ("GET", "/api/save/slot") => media::save_slot(state, &req.query),
        ("POST", "/api/save/patch") => media::save_patch(state, &req.body),
        ("GET", "/api/save/export") => media::save_export(state),

        // Live EngineHost viewport, ECS hierarchy/inspector, metrics, DevConsole.
        ("GET", "/api/engine/status") => engine::status(state),
        ("POST", "/api/engine/mode") => engine::set_mode(state, &req.body),
        ("POST", "/api/engine/input") => engine::set_input(state, &req.body),
        ("GET", "/api/engine/frame") => engine::frame_png(state, &req.query),
        ("GET", "/api/engine/entities") => engine::list_entities(state),
        ("GET", "/api/engine/entity") => engine::get_entity(state, &req.query),
        ("POST", "/api/engine/entity") => engine::set_entity(state, &req.body),
        ("POST", "/api/engine/component") => engine::set_component(state, &req.body),
        ("POST", "/api/engine/reload-asset") => engine::reload_asset(state, &req.body),
        ("POST", "/api/engine/feedback-cue") => engine::trigger_feedback_cue(state, &req.body),
        ("GET", "/api/engine/subsystems") => engine::list_subsystems(state),
        ("POST", "/api/engine/subsystem") => engine::select_subsystem(state, &req.body),
        ("POST", "/api/engine/command") => engine::exec_command(state, &req.body),
        ("GET", "/api/engine/logs") => engine::drain_logs(state),
        ("GET", "/api/engine/state") => engine::get_state(state, &req.query),
        ("POST", "/api/engine/state") => engine::set_state(state, &req.body),
        ("POST", "/api/engine/scene") => engine::load_scene(state, &req.body),
        ("POST", "/api/engine/script") => engine::exec_script(state, &req.body),
        ("POST", "/api/engine/entity/spawn") => engine::spawn_entity(state, &req.body),
        ("POST", "/api/engine/entity/destroy") => engine::destroy_entity(state, &req.body),
        ("POST", "/api/engine/entity/duplicate") => engine::duplicate_entity(state, &req.body),
        ("POST", "/api/engine/time-scale") => engine::set_time_scale(state, &req.body),

        // Update status and check routes.
        ("GET", "/api/update/status") => update::status(),
        ("POST", "/api/update/check") => update::check(&req.body),

        // Modern replacements, standalone workspace mode, dev/ live sync, .zip v2, RML, Save v2.
        ("GET", "/api/workspace/mode") => substitutions::workspace_mode(state),
        ("GET", "/api/substitutions") => substitutions::list_substitutions(state, &req.query),
        ("POST", "/api/substitutions/register") => substitutions::register_substitution(state, &req.body),
        ("POST", "/api/substitutions/remove") => substitutions::remove_substitution(state, &req.body),
        ("POST", "/api/dev/sync") => substitutions::dev_sync(state),
        ("POST", "/api/pack/v2") => substitutions::export_pack_v2_route(state, &req.body),
        ("POST", "/api/rml/validate") => substitutions::rml_validate_route(&req.body),
        ("POST", "/api/save-v2/inspect") => substitutions::save_v2_inspect_route(&req.body),
        ("POST", "/api/save-v2/patch") => substitutions::save_v2_patch_route(&req.body),
        ("GET", "/api/luau/modern-template") => substitutions::luau_modern_template_route(&req.query),
        ("GET", "/api/placeholder/texture") => substitutions::placeholder_texture_route(&req.query),

        _ => Response::error(404, &format!("no route for {} {}", req.method, req.path)),
    }
}
