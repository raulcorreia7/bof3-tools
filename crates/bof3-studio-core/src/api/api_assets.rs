//! Asset catalog, SHA-256 deduplication, non-destructive layers, undo/redo, search, workflows, and `.zip` export.

use std::collections::BTreeMap;

use bof3_studio_schema::{StudioHistoryResponse, StudioStatsResponse};
use serde_json::{Value, json};

use crate::pack::{PackOptions, export_layered_pack_zip};
use crate::studio::history::StudioCommand;
use crate::studio::palette::CommandPalette;
use crate::workflow::{WorkflowTask, chainner_template, comfyui_template};

use super::api_common::parse_json_body;
use super::{ApiResponse, StudioState, mime_for_path, query_param, sanitize_id, validate_safe_rel_path};

pub(crate) fn stats(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    let ds = ws.stats();
    let (layer_count, enabled_layers, layer_ops) = layers.summary_counts();
    ApiResponse::ok_json(&StudioStatsResponse {
        logical_assets: ds.logical_assets,
        unique_blobs: ds.unique_blobs,
        logical_bytes: ds.logical_bytes,
        stored_bytes: ds.stored_bytes,
        saved_bytes: ds.saved_bytes,
        layers: layer_count,
        enabled_layers,
        layer_ops,
        undo_len: history.undo_len(),
        redo_len: history.redo_len(),
        dirty: history.is_dirty(),
        engine_host: state.engine_host_kind.label().to_string(),
    })
}

pub(crate) fn list_assets(state: &StudioState, query: &str) -> ApiResponse {
    let kind_filter = query_param(query, "kind").unwrap_or_default().to_ascii_lowercase();
    let text_filter = query_param(query, "q").unwrap_or_default().to_ascii_lowercase();
    let limit = query_param(query, "limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(500).min(5000);
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let effective = layers.effective_assets(&ws);
    let mut out = Vec::new();
    for (path, resolved) in effective {
        if !kind_filter.is_empty() && resolved.asset.kind.to_ascii_lowercase() != kind_filter {
            continue;
        }
        if !text_filter.is_empty() && !path.to_ascii_lowercase().contains(&text_filter) {
            continue;
        }
        out.push(json!({
            "path": path,
            "kind": resolved.asset.kind,
            "sha256": resolved.asset.sha256,
            "bytes": resolved.asset.bytes,
            "source_layer": resolved.source_layer,
            "meta": resolved.asset.meta
        }));
        if out.len() >= limit {
            break;
        }
    }
    ApiResponse::ok_json(&out)
}

pub(crate) fn get_asset(state: &StudioState, query: &str) -> ApiResponse {
    let raw = query_param(query, "path").unwrap_or_default();
    let asset = match validate_safe_rel_path(&raw) {
        Ok(p) => p,
        Err(err) => return ApiResponse::error(400, &err),
    };
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    match layers.read_effective_bytes(&ws, &asset) {
        Ok(bytes) => ApiResponse::bytes(200, mime_for_path(&asset), bytes),
        Err(err) => ApiResponse::error(404, &err),
    }
}

pub(crate) fn get_asset_hex(state: &StudioState, query: &str) -> ApiResponse {
    let raw = query_param(query, "path").unwrap_or_default();
    let asset = match validate_safe_rel_path(&raw) {
        Ok(p) => p,
        Err(err) => return ApiResponse::error(400, &err),
    };
    let offset = query_param(query, "offset").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    let len = query_param(query, "len").and_then(|s| s.parse::<usize>().ok()).unwrap_or(512).clamp(16, 4096);
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let bytes = match layers.read_effective_bytes(&ws, &asset) {
        Ok(b) => b,
        Err(err) => return ApiResponse::error(404, &err),
    };
    let start = offset.min(bytes.len());
    let end = (start + len).min(bytes.len());
    let slice = &bytes[start..end];
    let mut lines = Vec::new();
    for (i, chunk) in slice.chunks(16).enumerate() {
        let addr = start + i * 16;
        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02X}")).collect();
        let ascii: String = chunk.iter().map(|&b| if (0x20..=0x7E).contains(&b) { b as char } else { '.' }).collect();
        lines.push(format!("{addr:08X}  {:<47}  |{ascii}|", hex.join(" ")));
    }
    let magic = if bytes.starts_with(b"\x89PNG") {
        "PNG image"
    } else if bytes.starts_with(b"RIFF") {
        "RIFF/WAVE"
    } else if bytes.starts_with(b"PK\x03\x04") {
        "ZIP/PK4 archive"
    } else if bytes.starts_with(b"VABp") {
        "PS1 VAB soundbank"
    } else if bytes.starts_with(b"pQES") {
        "PS1 SEQ sequence"
    } else {
        "binary / raw"
    };
    ApiResponse::ok_json(&json!({ "path": asset, "total_bytes": bytes.len(), "offset": start, "length": slice.len(), "magic": magic, "hex_dump": lines.join("\n") }))
}

pub(crate) fn dedup_groups(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let mut groups: BTreeMap<String, (u64, Vec<String>)> = BTreeMap::new();
    for rec in ws.index.assets.values() {
        let entry = groups.entry(rec.sha256.clone()).or_insert_with(|| (rec.bytes, Vec::new()));
        entry.1.push(rec.path.clone());
    }
    let mut list: Vec<Value> = groups
        .into_iter()
        .map(|(sha256, (bytes, paths))| {
            let saved = bytes.saturating_mul(paths.len().saturating_sub(1) as u64);
            json!({ "sha256": sha256, "bytes": bytes, "count": paths.len(), "saved_bytes": saved, "paths": paths })
        })
        .collect();
    list.sort_by(|a, b| b["count"].as_u64().cmp(&a["count"].as_u64()).then_with(|| b["saved_bytes"].as_u64().cmp(&a["saved_bytes"].as_u64())));
    list.truncate(100);
    ApiResponse::ok_json(&json!({ "stats": ws.stats(), "blobs": list }))
}

pub(crate) fn get_layers(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let diff = layers.diff_against_base(&ws);
    ApiResponse::ok_json(&json!({ "stack": &*layers, "diff": diff }))
}

pub(crate) fn mutate_layers(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let action = req["action"].as_str().unwrap_or("");
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(mut history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    let result = match action {
        "add" => {
            let id = sanitize_id(req["id"].as_str().unwrap_or("layer"));
            let name = req["name"].as_str().unwrap_or(&id).to_string();
            layers.add_layer(id, name)
        }
        "remove" => {
            let id = req["id"].as_str().unwrap_or("");
            if layers.remove_layer(id) { Ok(()) } else { Err(format!("unknown layer: {id}")) }
        }
        "toggle" => {
            let id = req["id"].as_str().unwrap_or("").to_string();
            let enabled = req["enabled"].as_bool().unwrap_or(true);
            history.execute(&mut layers, StudioCommand::SetLayerEnabled { layer_id: id, enabled })
        }
        "reorder" => {
            let from = req["from"].as_u64().unwrap_or(0) as usize;
            let to = req["to"].as_u64().unwrap_or(0) as usize;
            history.execute(&mut layers, StudioCommand::ReorderLayer { from_index: from, to_index: to })
        }
        "delete_asset" => {
            let layer_id = req["layer_id"].as_str().unwrap_or("user").to_string();
            match validate_safe_rel_path(req["path"].as_str().unwrap_or("")) {
                Ok(path) => history.execute(&mut layers, StudioCommand::DeleteAsset { layer_id, path }),
                Err(err) => Err(err),
            }
        }
        other => Err(format!("unknown layer action: {other}")),
    };
    if let Err(err) = result {
        return ApiResponse::error(400, &err);
    }
    let _ = layers.save_to_workspace(&ws);
    ApiResponse::ok_json(&json!({ "ok": true, "diff": layers.diff_against_base(&ws) }))
}

pub(crate) fn get_history(state: &StudioState) -> ApiResponse {
    let Ok(history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    ApiResponse::ok_json(&StudioHistoryResponse { dirty: history.is_dirty(), undo: history.undo_labels(), redo: history.redo_labels() })
}

pub(crate) fn history_undo(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(mut history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    match history.undo(&mut layers) {
        Ok(label) => {
            let _ = layers.save_to_workspace(&ws);
            ApiResponse::ok_json(&json!({ "undone": label, "undo_len": history.undo_len(), "redo_len": history.redo_len() }))
        }
        Err(err) => ApiResponse::error(400, &err),
    }
}

pub(crate) fn history_redo(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(mut history) = state.history.lock() else { return ApiResponse::error(500, "history lock poisoned") };
    match history.redo(&mut layers) {
        Ok(label) => {
            let _ = layers.save_to_workspace(&ws);
            ApiResponse::ok_json(&json!({ "redone": label, "undo_len": history.undo_len(), "redo_len": history.redo_len() }))
        }
        Err(err) => ApiResponse::error(400, &err),
    }
}

pub(crate) fn search(state: &StudioState, query: &str) -> ApiResponse {
    let q = query_param(query, "q").unwrap_or_default();
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let hits: Vec<Value> =
        CommandPalette::search_workspace(&q, &ws, &layers, 50).into_iter().map(|h| json!({ "path": h.path, "source_layer": h.source_layer, "kind": h.kind, "score": h.score })).collect();
    ApiResponse::ok_json(&hits)
}

pub(crate) fn palette(query: &str) -> ApiResponse {
    let q = query_param(query, "q").unwrap_or_default();
    let pal = CommandPalette::new();
    let items: Vec<Value> = pal.filter(&q).into_iter().map(|e| json!({ "title": e.title, "category": e.category, "shortcut": e.shortcut, "shortcut_aliases": e.shortcut_aliases() })).collect();
    ApiResponse::ok_json(&items)
}

pub(crate) fn workflow(query: &str) -> ApiResponse {
    let tool = query_param(query, "tool").unwrap_or_else(|| "comfyui".into());
    let task = match query_param(query, "task").as_deref() {
        Some("pbr_maps") => WorkflowTask::PbrMaps,
        Some("frame_interpolate") => WorkflowTask::FrameInterpolate,
        Some("portrait_redraw") => WorkflowTask::PortraitRedraw,
        _ => WorkflowTask::Upscale,
    };
    let input = query_param(query, "input").unwrap_or_else(|| "input.png".into());
    let value = if tool == "chainner" { chainner_template(task, "assets/", "out/", "model.pth") } else { comfyui_template(task, &input, 4, "4x-AnimeSharp.pth") };
    ApiResponse::ok_json(&value)
}

pub(crate) fn export_pack_route(state: &StudioState, query: &str) -> ApiResponse {
    let id = sanitize_id(&query_param(query, "id").unwrap_or_else(|| "custom-pack".into()));
    let name = query_param(query, "name").unwrap_or_else(|| "Custom BOF3 Pack".into());
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let out = ws.root.join("dist").join(format!("{id}.zip"));
    let opts = PackOptions::assets_default(&id, &name, "1.0.0");
    match export_layered_pack_zip(&ws, &layers, &out, &opts) {
        Ok(report) => ApiResponse::ok_json(&json!({ "path": out.display().to_string(), "entries": report.file_count, "total_bytes": report.total_bytes, "schema": 1 })),
        Err(err) => ApiResponse::error(400, &err),
    }
}
