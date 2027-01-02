//! Structured editor endpoints: PBR/brightmap generation, texture save, 3D area + glTF,
//! render overrides, data tables, localization, enemy scaling, `--!strict` Luau, and scaffolding.

use std::collections::BTreeMap;

use bof3_formats::gltf::{self, Geometry, Node, Primitive};
use serde_json::{Value, json};

use crate::studio::editors::{DataTablePatch, EnemyScaleSpec, LocalizationDoc, LuauTemplateKind, RenderOverridesDoc, luau_template, validate_strict_luau};
use crate::studio::history::StudioCommand;
use crate::studio::l10n_workbench::{DEFAULT_TEXTBOX_COLS, DEFAULT_TEXTBOX_LINES, validate_and_preview_text};
use crate::studio::pbr::{PbrGenParams, generate_pbr_from_albedo_png};
use crate::studio::scaffold::{ScaffoldKind, scaffold_item};
use crate::studio::scaling_sim::{ScalingSimParams, simulate_curves};

use super::api_common::parse_json_body;
use super::{ApiResponse, StudioState, base64_decode, base64_encode, query_param, sanitize_id, validate_safe_rel_path};

const RENDER_DOC_PATH: &str = "media/materials/render.toml";
const TABLES_DOC_PATH: &str = "data/tables_patch.json";
const L10N_DOC_PATH: &str = "localization/en.toml";
const SCALING_DOC_PATH: &str = "data/enemy_scaling.toml";

pub(crate) fn pbr_channels(state: &StudioState, query: &str) -> ApiResponse {
    let stem = sanitize_id(&query_param(query, "stem").unwrap_or_default());
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let paths = [
        ("albedo", format!("textures/{stem}.png")),
        ("normal", format!("media/normals/{stem}_n.png")),
        ("orm", format!("media/orm/{stem}_orm.png")),
        ("emissive", format!("media/emissive/{stem}_e.png")),
    ];
    let mut map = BTreeMap::new();
    for (k, p) in paths {
        map.insert(k, layers.resolve_asset(&ws, &p).map(|_| p));
    }
    let materials_toml = layers.effective_docs().get(&format!("media/materials/{stem}.toml")).map(|(_, s)| s.clone());
    ApiResponse::ok_json(&json!({ "stem": stem, "channels": map, "materials_toml": materials_toml }))
}

pub(crate) fn pbr_generate(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let stem = sanitize_id(req["stem"].as_str().unwrap_or("material"));
    let layer_id = req["layer_id"].as_str().unwrap_or("user").to_string();
    let params: PbrGenParams = req.get("params").and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default();

    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(mut history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };

    let albedo_png = if let Some(b64) = req["albedo_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(400, &e),
        }
    } else if let Some(path_str) = req["path"].as_str() {
        let safe = match validate_safe_rel_path(path_str) {
            Ok(p) => p,
            Err(e) => return ApiResponse::error(400, &e),
        };
        match layers.read_effective_bytes(&ws, &safe) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(404, &e),
        }
    } else {
        return ApiResponse::error(400, "provide `path` or `albedo_base64`");
    };

    let generated = match generate_pbr_from_albedo_png(&stem, &albedo_png, &params) {
        Ok(g) => g,
        Err(e) => return ApiResponse::error(400, &e),
    };

    history.begin_transaction(format!("Generate PBR for {stem}")).ok();
    for (logical, kind, bytes, ch) in [
        (format!("media/normals/{stem}_n.png"), "pbr", &generated.normal_png, "normal"),
        (format!("media/orm/{stem}_orm.png"), "pbr", &generated.orm_png, "orm"),
        (format!("media/emissive/{stem}_e.png"), "pbr", &generated.emissive_png, "emissive"),
    ] {
        let mut meta = BTreeMap::new();
        meta.insert("width".into(), generated.width.to_string());
        meta.insert("height".into(), generated.height.to_string());
        meta.insert("pbr.channel".into(), ch.into());
        meta.insert("pbr.stem".into(), stem.clone());
        if let Ok(asset) = layers.stage_blob(&ws, &layer_id, &logical, kind, bytes, meta) {
            let _ = history.execute(&mut layers, StudioCommand::UpsertAsset { layer_id: layer_id.clone(), path: logical, new_asset: asset });
        }
    }
    let _ = history.execute(&mut layers, StudioCommand::SetStructuredDoc { layer_id: layer_id.clone(), path: format!("media/materials/{stem}.toml"), content: Some(generated.materials_toml.clone()) });
    let _ = history.commit_transaction();
    let _ = layers.save_to_workspace(&ws);

    ApiResponse::ok_json(&json!({
        "stem": stem,
        "width": generated.width,
        "height": generated.height,
        "normal_png_base64": base64_encode(&generated.normal_png),
        "orm_png_base64": base64_encode(&generated.orm_png),
        "emissive_png_base64": base64_encode(&generated.emissive_png),
        "materials_toml": generated.materials_toml
    }))
}

pub(crate) fn save_texture(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let path = match validate_safe_rel_path(req["path"].as_str().unwrap_or("")) {
        Ok(p) => p,
        Err(e) => return ApiResponse::error(400, &e),
    };
    let layer_id = req["layer_id"].as_str().unwrap_or("user").to_string();
    let png = match req["png_base64"].as_str() {
        Some(b64) => match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(400, &e),
        },
        None => return ApiResponse::error(400, "missing png_base64"),
    };
    let img = match image::load_from_memory_with_format(&png, image::ImageFormat::Png) {
        Ok(i) => i,
        Err(e) => return ApiResponse::error(400, &format!("invalid PNG: {e}")),
    };
    let mut meta = BTreeMap::new();
    meta.insert("width".into(), img.width().to_string());
    meta.insert("height".into(), img.height().to_string());
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(mut history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    let asset = match layers.stage_blob(&ws, &layer_id, &path, "texture", &png, meta) {
        Ok(a) => a,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Err(e) = history.execute(&mut layers, StudioCommand::UpsertAsset { layer_id, path: path.clone(), new_asset: asset }) {
        return ApiResponse::error(400, &e);
    }
    let _ = layers.save_to_workspace(&ws);
    ApiResponse::ok_json(&json!({ "ok": true, "path": path, "width": img.width(), "height": img.height() }))
}

pub(crate) fn area_preview(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let size = 12usize;
    let mut heights = Vec::with_capacity(size * size);
    let mut cells = Vec::with_capacity(size * size);
    for z in 0..size {
        for x in 0..size {
            let dist = ((x as f32 - 5.5).powi(2) + (z as f32 - 5.5).powi(2)).sqrt();
            let h = if dist < 2.2 {
                0.9
            } else if dist < 4.5 {
                0.35 + ((x + z) % 2) as f32 * 0.1
            } else {
                0.0
            };
            heights.push(h);
            let code = if dist > 5.8 {
                2
            } else if (x == 5 && z == 0) || (x == 11 && z == 6) {
                3
            } else {
                0
            };
            cells.push(code);
        }
    }
    let exits = json!([{ "x": 5, "z": 0, "target": "field_north" }, { "x": 11, "z": 6, "target": "town_gate" }]);
    let encounters = json!([{ "x0": 2, "z0": 7, "x1": 9, "z1": 10, "rate": 18 }]);
    let actors = json!([{ "name": "Hero", "x": 5.5, "y": 0.9, "z": 5.5, "kind": "player" }, { "name": "NPC_Guide", "x": 3.0, "y": 0.4, "z": 4.0, "kind": "npc" }]);
    ApiResponse::ok_json(
        &json!({ "name": "preview_area", "asset_count": ws.index.assets.len(), "grid_size": size, "heights": heights, "cells": cells, "exits": exits, "encounters": encounters, "actors": actors }),
    )
}

pub(crate) fn area_gltf() -> ApiResponse {
    let size = 8usize;
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for z in 0..=size {
        for x in 0..=size {
            let dist = ((x as f32 - 4.0).powi(2) + (z as f32 - 4.0).powi(2)).sqrt();
            let y = (3.5 - dist).max(0.0) * 0.3;
            positions.push([x as f32 - 4.0, y, z as f32 - 4.0]);
            uvs.push([x as f32 / size as f32, z as f32 / size as f32]);
        }
    }
    for z in 0..size {
        for x in 0..size {
            let a = (z * (size + 1) + x) as u32;
            let b = a + 1;
            let c = a + (size + 1) as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let nodes = vec![Node { name: "HeroSpawn".into(), translation: Some([0.0, 1.0, 0.0]), extras: json!({ "kind": "actor" }), children: Vec::new() }];
    let Some(bytes) = gltf::glb_with("preview_area", Geometry { positions: &positions, uvs: &uvs, colours: None }, &[Primitive { material: 0, indices }], &["terrain"], &nodes) else {
        return ApiResponse::error(500, "failed to generate glTF mesh");
    };
    ApiResponse::download("model/gltf-binary", "preview_area.glb", bytes)
}

pub(crate) fn get_render_overrides(state: &StudioState) -> ApiResponse {
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let doc = layers.effective_docs().get(RENDER_DOC_PATH).and_then(|(_, s)| RenderOverridesDoc::from_toml(s).ok()).unwrap_or_default();
    match doc.to_toml() {
        Ok(toml_text) => ApiResponse::ok_json(&json!({ "doc": doc, "toml": toml_text, "diff": doc.diff_against_default() })),
        Err(e) => ApiResponse::error(500, &e),
    }
}

pub(crate) fn save_render_overrides(state: &StudioState, body: &[u8]) -> ApiResponse {
    let doc = match parse_json_body::<RenderOverridesDoc>(body, "render overrides") {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    let text = match doc.to_toml() {
        Ok(t) => t,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Err(e) = persist_doc(state, RENDER_DOC_PATH, &text) {
        return ApiResponse::error(500, &e);
    }
    ApiResponse::ok_json(&json!({ "ok": true, "toml": text, "diff": doc.diff_against_default() }))
}

pub(crate) fn get_tables(state: &StudioState) -> ApiResponse {
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let patch: DataTablePatch = layers.effective_docs().get(TABLES_DOC_PATH).and_then(|(_, s)| serde_json::from_str(s).ok()).unwrap_or_else(|| {
        let mut p = DataTablePatch::new("enemies");
        p.set_field("slime", "hp", "24", "24");
        p.set_field("slime", "zenny", "12", "12");
        p.set_field("goblin", "hp", "60", "60");
        p
    });
    ApiResponse::ok_json(&json!({ "patch": patch, "diff": patch.diff_against_retail() }))
}

pub(crate) fn save_tables(state: &StudioState, body: &[u8]) -> ApiResponse {
    let patch = match parse_json_body::<DataTablePatch>(body, "DataTablePatch") {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let text = match serde_json::to_string_pretty(&patch) {
        Ok(t) => t,
        Err(e) => return ApiResponse::error(500, &e.to_string()),
    };
    if let Err(e) = persist_doc(state, TABLES_DOC_PATH, &text) {
        return ApiResponse::error(500, &e);
    }
    match patch.to_toml() {
        Ok(toml_text) => ApiResponse::ok_json(&json!({ "ok": true, "diff": patch.diff_against_retail(), "toml": toml_text })),
        Err(e) => ApiResponse::error(400, &e),
    }
}

pub(crate) fn get_localization(state: &StudioState) -> ApiResponse {
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let doc = layers.effective_docs().get(L10N_DOC_PATH).and_then(|(_, s)| LocalizationDoc::from_toml(s).ok()).unwrap_or_else(|| {
        let mut d = LocalizationDoc::default();
        d.strings.insert("ui.confirm".into(), "Confirm".into());
        d.game.insert("game.item.herb".into(), "Herb".into());
        d
    });
    match doc.to_toml() {
        Ok(toml_text) => ApiResponse::ok_json(&json!({ "doc": doc, "toml": toml_text, "diff": doc.diff_against(&LocalizationDoc::default()) })),
        Err(e) => ApiResponse::error(500, &e),
    }
}

pub(crate) fn save_localization(state: &StudioState, body: &[u8]) -> ApiResponse {
    let doc = match parse_json_body::<LocalizationDoc>(body, "LocalizationDoc") {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    if doc.schema != crate::workspace::WORKSPACE_SCHEMA {
        return ApiResponse::error(400, "localization schema must equal 1");
    }
    let text = match doc.to_toml() {
        Ok(t) => t,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Err(e) = persist_doc(state, L10N_DOC_PATH, &text) {
        return ApiResponse::error(500, &e);
    }
    ApiResponse::ok_json(&json!({ "ok": true, "toml": text, "diff": doc.diff_against(&LocalizationDoc::default()) }))
}

pub(crate) fn get_enemy_scaling(state: &StudioState) -> ApiResponse {
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let spec: EnemyScaleSpec = layers.effective_docs().get(SCALING_DOC_PATH).and_then(|(_, s)| toml::from_str(s).ok()).unwrap_or_default();
    ApiResponse::ok_json(&json!({ "spec": spec, "diff": spec.diff_against_retail() }))
}

pub(crate) fn save_enemy_scaling(state: &StudioState, body: &[u8]) -> ApiResponse {
    let spec = match parse_json_body::<EnemyScaleSpec>(body, "EnemyScaleSpec") {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let text = match spec.to_toml() {
        Ok(t) => t,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Err(e) = persist_doc(state, SCALING_DOC_PATH, &text) {
        return ApiResponse::error(500, &e);
    }
    ApiResponse::ok_json(&json!({ "ok": true, "toml": text, "diff": spec.diff_against_retail() }))
}

pub(crate) fn luau_template_route(query: &str) -> ApiResponse {
    let kind = match query_param(query, "kind").as_deref() {
        Some("render_lighting") => LuauTemplateKind::RenderLighting,
        Some("enemy_scaling") => LuauTemplateKind::EnemyScaling,
        Some("dev_station") => LuauTemplateKind::DevStation,
        _ => LuauTemplateKind::HookOverride,
    };
    let mod_id = sanitize_id(&query_param(query, "mod_id").unwrap_or_else(|| "demo.mod".into()));
    let (filename, source, diff) = luau_template(kind, &mod_id);
    ApiResponse::ok_json(&json!({ "filename": filename, "source": source, "diff": diff }))
}

pub(crate) fn luau_validate_route(body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source = req["source"].as_str().unwrap_or("");
    match validate_strict_luau(source) {
        Ok(warnings) => ApiResponse::ok_json(&json!({ "valid": true, "warnings": warnings })),
        Err(err) => ApiResponse::ok_json(&json!({ "valid": false, "error": err })),
    }
}

pub(crate) fn scaffold_route(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let kind = match req["kind"].as_str() {
        Some("new_game_module") => ScaffoldKind::NewGameModule,
        Some("new_sprite_content") => ScaffoldKind::NewSpriteContent,
        Some("new_lighting_preset") => ScaffoldKind::NewLightingPreset,
        Some("new_localization") => ScaffoldKind::NewLocalization,
        _ => ScaffoldKind::NewModPack,
    };
    let slug = req["slug"].as_str().unwrap_or("sample_mod");
    let title = req["title"].as_str().unwrap_or("Sample Mod");
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let root = ws.root.join("scaffolds");
    match scaffold_item(&root, kind, slug, title) {
        Ok(files) => {
            let list: Vec<String> = files.into_iter().map(|p| p.display().to_string()).collect();
            ApiResponse::ok_json(&json!({ "ok": true, "files": list }))
        }
        Err(err) => ApiResponse::error(400, &err),
    }
}

fn persist_doc(state: &StudioState, path: &str, content: &str) -> Result<(), String> {
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let mut layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let mut history = state.history.lock().map_err(|_| "history lock poisoned".to_string())?;
    history.execute(&mut layers, StudioCommand::SetStructuredDoc { layer_id: "user".into(), path: path.into(), content: Some(content.into()) })?;
    layers.save_to_workspace(&ws)
}

pub(crate) fn scaling_simulate(body: &[u8]) -> ApiResponse {
    let params: ScalingSimParams = if body.is_empty() {
        ScalingSimParams::default()
    } else {
        match parse_json_body::<ScalingSimParams>(body, "ScalingSimParams") {
            Ok(p) => p,
            Err(resp) => return resp,
        }
    };
    let report = simulate_curves(&params);
    ApiResponse::ok_json(&report)
}

pub(crate) fn l10n_validate(body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let text = req["text"].as_str().unwrap_or("");
    let baseline = req["baseline"].as_str();
    let max_cols = req["max_cols"].as_u64().map(|v| v as usize).unwrap_or(DEFAULT_TEXTBOX_COLS);
    let max_lines = req["max_lines"].as_u64().map(|v| v as usize).unwrap_or(DEFAULT_TEXTBOX_LINES);
    let report = validate_and_preview_text(text, baseline, max_cols, max_lines);
    ApiResponse::ok_json(&report)
}

pub(crate) fn l10n_export_pack(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
    let id = sanitize_id(req["id"].as_str().unwrap_or("localization-pack"));
    let name = req["name"].as_str().unwrap_or("Localization Pack");
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let out = ws.root.join("dist").join(format!("{id}.zip"));
    let mut opts = crate::pack::PackOptions::assets_default(&id, name, "1.0.0");
    opts.category = "localization".into();
    opts.textures = false;
    opts.localization = true;
    match crate::pack::export_layered_pack_zip(&ws, &layers, &out, &opts) {
        Ok(rep) => ApiResponse::ok_json(&json!({ "ok": true, "path": out.display().to_string(), "entries": rep.file_count, "total_bytes": rep.total_bytes, "schema": 1 })),
        Err(err) => ApiResponse::error(400, &err),
    }
}
