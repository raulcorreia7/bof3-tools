//! Structured editor endpoints: PBR/brightmap generation, texture save, 3D area + glTF,
//! render overrides, data tables, localization, enemy scaling, `--!strict` Luau, and scaffolding.

use std::collections::BTreeMap;
use std::net::TcpStream;

use bof3_formats::gltf::{self, Geometry, Node, Primitive};
use serde_json::{Value, json};

use crate::studio::editors::{DataTablePatch, EnemyScaleSpec, LocalizationDoc, LuauTemplateKind, RenderOverridesDoc, luau_template, validate_strict_luau};
use crate::studio::history::StudioCommand;
use crate::studio::l10n_workbench::{DEFAULT_TEXTBOX_COLS, DEFAULT_TEXTBOX_LINES, validate_and_preview_text};
use crate::studio::pbr::{PbrGenParams, generate_pbr_from_albedo_png};
use crate::studio::scaffold::{ScaffoldKind, scaffold_item};
use crate::studio::scaling_sim::{ScalingSimParams, simulate_curves};

use super::{ServerState, base64_decode, base64_encode, query_param, sanitize_id, validate_safe_rel_path, write_download, write_error, write_json};

const RENDER_DOC_PATH: &str = "media/materials/render.toml";
const TABLES_DOC_PATH: &str = "data/tables_patch.json";
const L10N_DOC_PATH: &str = "localization/en.toml";
const SCALING_DOC_PATH: &str = "data/enemy_scaling.toml";

pub(crate) fn pbr_channels(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let stem = sanitize_id(&query_param(query, "stem").unwrap_or_default());
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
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
    write_json(stream, "200 OK", &json!({ "stem": stem, "channels": map, "materials_toml": materials_toml }))
}

pub(crate) fn pbr_generate(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let stem = sanitize_id(req["stem"].as_str().unwrap_or("material"));
    let layer_id = req["layer_id"].as_str().unwrap_or("user").to_string();
    let params: PbrGenParams = req.get("params").and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default();

    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let mut layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let mut history = state.history.lock().map_err(|_| "history lock poisoned".to_string())?;

    let albedo_png = if let Some(b64) = req["albedo_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        }
    } else if let Some(path_str) = req["path"].as_str() {
        let safe = match validate_safe_rel_path(path_str) {
            Ok(p) => p,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        };
        match layers.read_effective_bytes(&ws, &safe) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "404 Not Found", &e),
        }
    } else {
        return write_error(stream, "400 Bad Request", "provide `path` or `albedo_base64`");
    };

    let generated = match generate_pbr_from_albedo_png(&stem, &albedo_png, &params) {
        Ok(g) => g,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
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
        if let Ok(asset) = layers.put_in_layer(&ws, &layer_id, &logical, kind, bytes, meta) {
            let _ = history.execute(&mut layers, StudioCommand::UpsertAsset { layer_id: layer_id.clone(), path: logical, new_asset: asset });
        }
    }
    let _ = history.execute(&mut layers, StudioCommand::SetStructuredDoc { layer_id: layer_id.clone(), path: format!("media/materials/{stem}.toml"), content: Some(generated.materials_toml.clone()) });
    let _ = history.commit_transaction();
    let _ = layers.save_to_workspace(&ws);

    write_json(
        stream,
        "200 OK",
        &json!({
            "stem": stem,
            "width": generated.width,
            "height": generated.height,
            "normal_png_base64": base64_encode(&generated.normal_png),
            "orm_png_base64": base64_encode(&generated.orm_png),
            "emissive_png_base64": base64_encode(&generated.emissive_png),
            "materials_toml": generated.materials_toml
        }),
    )
}

pub(crate) fn save_texture(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let path = match validate_safe_rel_path(req["path"].as_str().unwrap_or("")) {
        Ok(p) => p,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    let layer_id = req["layer_id"].as_str().unwrap_or("user").to_string();
    let png = match req["png_base64"].as_str() {
        Some(b64) => match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        },
        None => return write_error(stream, "400 Bad Request", "missing png_base64"),
    };
    let img = match image::load_from_memory_with_format(&png, image::ImageFormat::Png) {
        Ok(i) => i,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid PNG: {e}")),
    };
    let mut meta = BTreeMap::new();
    meta.insert("width".into(), img.width().to_string());
    meta.insert("height".into(), img.height().to_string());
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let mut layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let mut history = state.history.lock().map_err(|_| "history lock poisoned".to_string())?;
    let asset = match layers.put_in_layer(&ws, &layer_id, &path, "texture", &png, meta) {
        Ok(a) => a,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    let _ = history.execute(&mut layers, StudioCommand::UpsertAsset { layer_id, path: path.clone(), new_asset: asset });
    let _ = layers.save_to_workspace(&ws);
    write_json(stream, "200 OK", &json!({ "ok": true, "path": path, "width": img.width(), "height": img.height() }))
}

pub(crate) fn area_preview(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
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
    write_json(
        stream,
        "200 OK",
        &json!({ "name": "preview_area", "asset_count": ws.index.assets.len(), "grid_size": size, "heights": heights, "cells": cells, "exits": exits, "encounters": encounters, "actors": actors }),
    )
}

pub(crate) fn area_gltf(stream: &mut TcpStream) -> Result<(), String> {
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
    let bytes = gltf::glb_with("preview_area", Geometry { positions: &positions, uvs: &uvs, colours: None }, &[Primitive { material: 0, indices }], &["terrain"], &nodes)
        .ok_or_else(|| "failed to generate glTF mesh".to_string())?;
    write_download(stream, "model/gltf-binary", "preview_area.glb", &bytes)
}

pub(crate) fn get_render_overrides(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let doc = layers.effective_docs().get(RENDER_DOC_PATH).and_then(|(_, s)| RenderOverridesDoc::from_toml(s).ok()).unwrap_or_default();
    write_json(stream, "200 OK", &json!({ "doc": doc, "toml": doc.to_toml()?, "diff": doc.diff_against_default() }))
}

pub(crate) fn save_render_overrides(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let doc: RenderOverridesDoc = match serde_json::from_slice(body) {
        Ok(d) => d,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid render overrides: {e}")),
    };
    let text = match doc.to_toml() {
        Ok(t) => t,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    persist_doc(state, RENDER_DOC_PATH, &text)?;
    write_json(stream, "200 OK", &json!({ "ok": true, "toml": text, "diff": doc.diff_against_default() }))
}

pub(crate) fn get_tables(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let patch: DataTablePatch = layers.effective_docs().get(TABLES_DOC_PATH).and_then(|(_, s)| serde_json::from_str(s).ok()).unwrap_or_else(|| {
        let mut p = DataTablePatch::new("enemies");
        p.set_field("slime", "hp", "24", "24");
        p.set_field("slime", "zenny", "12", "12");
        p.set_field("goblin", "hp", "60", "60");
        p
    });
    write_json(stream, "200 OK", &json!({ "patch": patch, "diff": patch.diff_against_retail() }))
}

pub(crate) fn save_tables(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let patch: DataTablePatch = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid DataTablePatch: {e}")),
    };
    let text = serde_json::to_string_pretty(&patch).map_err(|e| e.to_string())?;
    persist_doc(state, TABLES_DOC_PATH, &text)?;
    write_json(stream, "200 OK", &json!({ "ok": true, "diff": patch.diff_against_retail(), "toml": patch.to_toml()? }))
}

pub(crate) fn get_localization(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let doc = layers.effective_docs().get(L10N_DOC_PATH).and_then(|(_, s)| LocalizationDoc::from_toml(s).ok()).unwrap_or_else(|| {
        let mut d = LocalizationDoc::default();
        d.strings.insert("ui.confirm".into(), "Confirm".into());
        d.game.insert("game.item.herb".into(), "Herb".into());
        d
    });
    write_json(stream, "200 OK", &json!({ "doc": doc, "toml": doc.to_toml()?, "diff": doc.diff_against(&LocalizationDoc::default()) }))
}

pub(crate) fn save_localization(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let doc: LocalizationDoc = match serde_json::from_slice(body) {
        Ok(d) => d,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid LocalizationDoc: {e}")),
    };
    if doc.schema != crate::workspace::WORKSPACE_SCHEMA {
        return write_error(stream, "400 Bad Request", "localization schema must equal 1");
    }
    let text = doc.to_toml()?;
    persist_doc(state, L10N_DOC_PATH, &text)?;
    write_json(stream, "200 OK", &json!({ "ok": true, "toml": text, "diff": doc.diff_against(&LocalizationDoc::default()) }))
}

pub(crate) fn get_enemy_scaling(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let spec: EnemyScaleSpec = layers.effective_docs().get(SCALING_DOC_PATH).and_then(|(_, s)| toml::from_str(s).ok()).unwrap_or_default();
    write_json(stream, "200 OK", &json!({ "spec": spec, "diff": spec.diff_against_retail() }))
}

pub(crate) fn save_enemy_scaling(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let spec: EnemyScaleSpec = match serde_json::from_slice(body) {
        Ok(s) => s,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid EnemyScaleSpec: {e}")),
    };
    let text = match spec.to_toml() {
        Ok(t) => t,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    persist_doc(state, SCALING_DOC_PATH, &text)?;
    write_json(stream, "200 OK", &json!({ "ok": true, "toml": text, "diff": spec.diff_against_retail() }))
}

pub(crate) fn luau_template_route(stream: &mut TcpStream, query: &str) -> Result<(), String> {
    let kind = match query_param(query, "kind").as_deref() {
        Some("render_lighting") => LuauTemplateKind::RenderLighting,
        Some("enemy_scaling") => LuauTemplateKind::EnemyScaling,
        Some("dev_station") => LuauTemplateKind::DevStation,
        _ => LuauTemplateKind::HookOverride,
    };
    let mod_id = sanitize_id(&query_param(query, "mod_id").unwrap_or_else(|| "demo.mod".into()));
    let (filename, source, diff) = luau_template(kind, &mod_id);
    write_json(stream, "200 OK", &json!({ "filename": filename, "source": source, "diff": diff }))
}

pub(crate) fn luau_validate_route(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let source = req["source"].as_str().unwrap_or("");
    match validate_strict_luau(source) {
        Ok(warnings) => write_json(stream, "200 OK", &json!({ "valid": true, "warnings": warnings })),
        Err(err) => write_json(stream, "200 OK", &json!({ "valid": false, "error": err })),
    }
}

pub(crate) fn scaffold_route(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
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
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let root = ws.root.join("scaffolds");
    match scaffold_item(&root, kind, slug, title) {
        Ok(files) => {
            let list: Vec<String> = files.into_iter().map(|p| p.display().to_string()).collect();
            write_json(stream, "200 OK", &json!({ "ok": true, "files": list }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

fn persist_doc(state: &ServerState, path: &str, content: &str) -> Result<(), String> {
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let mut layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let mut history = state.history.lock().map_err(|_| "history lock poisoned".to_string())?;
    history.execute(&mut layers, StudioCommand::SetStructuredDoc { layer_id: "user".into(), path: path.into(), content: Some(content.into()) })?;
    layers.save_to_workspace(&ws)
}

pub(crate) fn scaling_simulate(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let params: ScalingSimParams = if body.is_empty() {
        ScalingSimParams::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid ScalingSimParams: {e}")),
        }
    };
    let report = simulate_curves(&params);
    write_json(stream, "200 OK", &report)
}

pub(crate) fn l10n_validate(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let text = req["text"].as_str().unwrap_or("");
    let baseline = req["baseline"].as_str();
    let max_cols = req["max_cols"].as_u64().map(|v| v as usize).unwrap_or(DEFAULT_TEXTBOX_COLS);
    let max_lines = req["max_lines"].as_u64().map(|v| v as usize).unwrap_or(DEFAULT_TEXTBOX_LINES);
    let report = validate_and_preview_text(text, baseline, max_cols, max_lines);
    write_json(stream, "200 OK", &report)
}

pub(crate) fn l10n_export_pk4(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
    let id = sanitize_id(req["id"].as_str().unwrap_or("localization-pack"));
    let name = req["name"].as_str().unwrap_or("Localization Pack");
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let out = ws.root.join("dist").join(format!("{id}.pk4"));
    let mut opts = crate::pack::PackOptions::assets_default(&id, name, "1.0.0");
    opts.category = "localization".into();
    opts.textures = false;
    opts.localization = true;
    match crate::pack::export_layered_pack_pk4(&ws, &layers, &out, &opts) {
        Ok(rep) => write_json(stream, "200 OK", &json!({ "ok": true, "path": out.display().to_string(), "entries": rep.file_count, "total_bytes": rep.total_bytes, "schema": 1 })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}
