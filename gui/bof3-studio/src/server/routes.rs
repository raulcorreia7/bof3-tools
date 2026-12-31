//! Central HTTP route dispatcher for BOF3 Studio.

use std::borrow::Cow;
use std::net::TcpStream;

use serde_json::json;

use super::{HttpRequest, ServerState, api_assets, api_editors, api_engine, api_media, api_substitutions, api_update, serve_static_asset, ui, write_error, write_json, write_response};

const WORKSPACES: [&str; 13] = ["engine", "party", "tables", "events", "lighting", "script", "l10n", "catalog", "sprite", "area", "media", "save", "modern"];

fn normalize_studio_path(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix("/api/v1/studio/") { Cow::Owned(format!("/api/{rest}")) } else { Cow::Borrowed(path) }
}

pub(crate) fn dispatch(stream: &mut TcpStream, state: &ServerState, req: &HttpRequest) -> Result<(), String> {
    let normalized = normalize_studio_path(&req.path);
    match (req.method.as_str(), normalized.as_ref()) {
        // Unified v1 health and capability negotiation shared with Svelte 5 Studio/Previews frontend.
        ("GET", "/api/v1/health") => write_json(
            stream,
            "200 OK",
            &json!({
                "ok": true,
                "studio": true,
                "disc": state.disc_dir.is_some(),
                "engine": state.engine_host_kind.label()
            }),
        ),
        ("GET", "/api/v1/capabilities") => write_json(
            stream,
            "200 OK",
            &json!({
                "schema": 1,
                "studio": true,
                "workspaces": WORKSPACES,
                "engine_backend": state.engine_host_kind.label(),
                "disc_attached": state.disc_dir.is_some(),
                "static_ui": state.static_dir.is_some()
            }),
        ),

        // Svelte 5 static bundle when `--static-dir` is configured; embedded UI fallback otherwise.
        ("GET", "/") | ("GET", "/index.html") => {
            if let Some(dir) = state.static_dir.as_deref() {
                serve_static_asset(stream, dir, "index.html")
            } else {
                write_response(stream, "200 OK", "text/html; charset=utf-8", ui::render_index_html().as_bytes())
            }
        }

        // Catalog, deduplication, layers, history, workflows, export.
        ("GET", "/api/stats") => api_assets::stats(stream, state),
        ("GET", "/api/assets") => api_assets::list_assets(stream, state, &req.query),
        ("GET", "/api/asset") => api_assets::get_asset(stream, state, &req.query),
        ("GET", "/api/asset/hex") => api_assets::get_asset_hex(stream, state, &req.query),
        ("GET", "/api/dedup") => api_assets::dedup_groups(stream, state),
        ("GET", "/api/layers") => api_assets::get_layers(stream, state),
        ("POST", "/api/layers") => api_assets::mutate_layers(stream, state, &req.body),
        ("GET", "/api/history") => api_assets::get_history(stream, state),
        ("POST", "/api/history/undo") => api_assets::history_undo(stream, state),
        ("POST", "/api/history/redo") => api_assets::history_redo(stream, state),
        ("GET", "/api/search") => api_assets::search(stream, state, &req.query),
        ("GET", "/api/palette") => api_assets::palette(stream, &req.query),
        ("GET", "/api/workflow") => api_assets::workflow(stream, &req.query),
        ("POST", "/api/export-pk4") => api_assets::export_pk4_route(stream, state, &req.query),

        // Structured editors: PBR/brightmap, textures, 3D area + glTF, tables, l10n, render, Luau.
        ("GET", "/api/pbr/channels") => api_editors::pbr_channels(stream, state, &req.query),
        ("POST", "/api/pbr/generate") => api_editors::pbr_generate(stream, state, &req.body),
        ("POST", "/api/texture") => api_editors::save_texture(stream, state, &req.body),
        ("GET", "/api/area/preview") => api_editors::area_preview(stream, state),
        ("GET", "/api/area/gltf") => api_editors::area_gltf(stream),
        ("GET", "/api/render-overrides") => api_editors::get_render_overrides(stream, state),
        ("POST", "/api/render-overrides") => api_editors::save_render_overrides(stream, state, &req.body),
        ("GET", "/api/tables") => api_editors::get_tables(stream, state),
        ("POST", "/api/tables") => api_editors::save_tables(stream, state, &req.body),
        ("GET", "/api/localization") => api_editors::get_localization(stream, state),
        ("POST", "/api/localization") => api_editors::save_localization(stream, state, &req.body),
        ("GET", "/api/enemy-scaling") => api_editors::get_enemy_scaling(stream, state),
        ("POST", "/api/enemy-scaling") => api_editors::save_enemy_scaling(stream, state, &req.body),
        ("POST", "/api/scaling/simulate") => api_editors::scaling_simulate(stream, &req.body),
        ("POST", "/api/l10n/validate") => api_editors::l10n_validate(stream, &req.body),
        ("POST", "/api/l10n/export-pk4") => api_editors::l10n_export_pk4(stream, state, &req.body),
        ("GET", "/api/luau/template") => api_editors::luau_template_route(stream, &req.query),
        ("POST", "/api/luau/validate") => api_editors::luau_validate_route(stream, &req.body),
        ("POST", "/api/scaffold") => api_editors::scaffold_route(stream, state, &req.body),

        // Disc media (XA / STR / CD-DA / WAV) and PS1 Memory Card save studio.
        ("GET", "/api/media/list") => api_media::list_media(stream, state),
        ("POST", "/api/media/inspect") => api_media::inspect_media(stream, state, &req.body),
        ("POST", "/api/media/export-wav") => api_media::export_wav(stream, state, &req.body),
        ("GET", "/api/save/status") => api_media::save_status(stream, state),
        ("POST", "/api/save/load") => api_media::save_load(stream, state, &req.body),
        ("POST", "/api/save/demo") => api_media::save_demo(stream, state),
        ("GET", "/api/save/slot") => api_media::save_slot(stream, state, &req.query),
        ("POST", "/api/save/patch") => api_media::save_patch(stream, state, &req.body),
        ("GET", "/api/save/export") => api_media::save_export(stream, state),

        // Live EngineHost viewport, ECS hierarchy/inspector, metrics, DevConsole.
        ("GET", "/api/engine/status") => api_engine::status(stream, state),
        ("POST", "/api/engine/mode") => api_engine::set_mode(stream, state, &req.body),
        ("POST", "/api/engine/input") => api_engine::set_input(stream, state, &req.body),
        ("GET", "/api/engine/frame") => api_engine::frame_png(stream, state, &req.query),
        ("GET", "/api/engine/entities") => api_engine::list_entities(stream, state),
        ("GET", "/api/engine/entity") => api_engine::get_entity(stream, state, &req.query),
        ("POST", "/api/engine/entity") => api_engine::set_entity(stream, state, &req.body),
        ("POST", "/api/engine/component") => api_engine::set_component(stream, state, &req.body),
        ("POST", "/api/engine/reload-asset") => api_engine::reload_asset(stream, state, &req.body),
        ("POST", "/api/engine/feedback-cue") => api_engine::trigger_feedback_cue(stream, state, &req.body),
        ("GET", "/api/engine/subsystems") => api_engine::list_subsystems(stream, state),
        ("POST", "/api/engine/subsystem") => api_engine::select_subsystem(stream, state, &req.body),
        ("POST", "/api/engine/command") => api_engine::exec_command(stream, state, &req.body),
        ("GET", "/api/engine/logs") => api_engine::drain_logs(stream, state),
        ("GET", "/api/engine/state") => api_engine::get_state(stream, state, &req.query),
        ("POST", "/api/engine/state") => api_engine::set_state(stream, state, &req.body),
        ("POST", "/api/engine/scene") => api_engine::load_scene(stream, state, &req.body),
        ("POST", "/api/engine/script") => api_engine::exec_script(stream, state, &req.body),
        ("POST", "/api/engine/entity/spawn") => api_engine::spawn_entity(stream, state, &req.body),
        ("POST", "/api/engine/entity/destroy") => api_engine::destroy_entity(stream, state, &req.body),
        ("POST", "/api/engine/entity/duplicate") => api_engine::duplicate_entity(stream, state, &req.body),
        ("POST", "/api/engine/time-scale") => api_engine::set_time_scale(stream, state, &req.body),

        // Update status and check routes.
        ("GET", "/api/update/status") => api_update::status(stream),
        ("POST", "/api/update/check") => api_update::check(stream, &req.body),

        // Modern replacements, standalone workspace mode, dev/ live sync, .pk4 v2, RML, Save v2.
        ("GET", "/api/workspace/mode") => api_substitutions::workspace_mode(stream, state),
        ("GET", "/api/substitutions") => api_substitutions::list_substitutions(stream, state, &req.query),
        ("POST", "/api/substitutions/register") => api_substitutions::register_substitution(stream, state, &req.body),
        ("POST", "/api/substitutions/remove") => api_substitutions::remove_substitution(stream, state, &req.body),
        ("POST", "/api/dev/sync") => api_substitutions::dev_sync(stream, state),
        ("POST", "/api/pack/v2") => api_substitutions::export_pk4_v2_route(stream, state, &req.body),
        ("POST", "/api/rml/validate") => api_substitutions::rml_validate_route(stream, &req.body),
        ("POST", "/api/save-v2/inspect") => api_substitutions::save_v2_inspect_route(stream, &req.body),
        ("POST", "/api/save-v2/patch") => api_substitutions::save_v2_patch_route(stream, &req.body),
        ("GET", "/api/luau/modern-template") => api_substitutions::luau_modern_template_route(stream, &req.query),
        ("GET", "/api/placeholder/texture") => api_substitutions::placeholder_texture_route(stream, &req.query),

        ("GET", path) if state.static_dir.is_some() && !path.starts_with("/api/") => serve_static_asset(stream, state.static_dir.as_deref().unwrap(), path),

        _ => write_error(stream, "404 Not Found", &format!("no route for {} {}", req.method, req.path)),
    }
}
