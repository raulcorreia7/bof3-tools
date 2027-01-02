//! Modern replacement registry, `dev/` overlay sync, `.zip` v2 export, RML validation,
//! modern `--!strict` Luau prototypes, and Save Schema v2 API handlers.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::pack::{PackOptionsV2, export_pack_v2};
use crate::save_v2::{demo_save_v2, inspect_save_v2, patch_save_v2};
use crate::studio::dev_sync::sync_to_dev_overlay;
use crate::studio::modern_validators::{ModernLuauKind, modern_luau_template, validate_rml};
use crate::studio::placeholder::{PLACEHOLDER_CELL_SIZE, PLACEHOLDER_SIZE, flat_normal_png, missing_texture_png};
use crate::studio::substitutions::{FallbackChain, PbrCompanions, SubstitutionEntry, SubstitutionKind};

use super::api_common::parse_json_body;
use super::{ApiResponse, StudioState, base64_decode, base64_encode, query_param, sanitize_id, validate_safe_rel_path};

pub(crate) fn workspace_mode(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    let Ok(cache) = state.asset_cache.lock() else { return ApiResponse::error(500, "cache lock poisoned") };
    let mode = state.workspace_mode_unlocked(&ws);
    ApiResponse::ok_json(&json!({
        "mode": mode,
        "disc_attached": state.disc_dir.is_some(),
        "substitution_count": subs.entries.len(),
        "workspace_root": ws.root.display().to_string(),
        "cache": cache.metrics(),
    }))
}

pub(crate) fn list_substitutions(state: &StudioState, query: &str) -> ApiResponse {
    let kind = query_param(query, "kind").and_then(|s| if s.is_empty() { None } else { SubstitutionKind::from_label(&s) });
    let Ok(subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    let entries: Vec<&SubstitutionEntry> = subs.list(kind);
    ApiResponse::ok_json(&json!({ "schema": subs.schema, "count": entries.len(), "entries": entries }))
}

pub(crate) fn register_substitution(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let id = req["id"].as_str().unwrap_or("").trim().to_string();
    let Some(kind) = req["kind"].as_str().and_then(SubstitutionKind::from_label) else {
        return ApiResponse::error(400, "invalid or missing substitution kind");
    };
    let path = match validate_safe_rel_path(req["path"].as_str().unwrap_or("")) {
        Ok(p) => p,
        Err(e) => return ApiResponse::error(400, &e),
    };
    let replaces = req["replaces"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

    let Ok(mut ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let bytes = if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(400, &e),
        }
    } else if let Some(text) = req["content"].as_str() {
        text.as_bytes().to_vec()
    } else if let Ok(existing) = ws.read_asset(&path) {
        existing
    } else {
        return ApiResponse::error(400, "provide `data_base64`, `content`, or an existing workspace `path`");
    };

    let mut entry = match SubstitutionEntry::from_bytes(&id, kind, &path, replaces, &bytes) {
        Ok(e) => e,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Some(comp) = req.get("companions") {
        entry.companions = PbrCompanions {
            normal: comp["normal"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            orm: comp["orm"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            emissive: comp["emissive"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
        };
    }
    if let Some(fb) = req.get("fallback") {
        let preferred = fb["preferred"].as_str().unwrap_or(&path).to_string();
        let fallbacks = fb["fallbacks"].as_array().map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        entry.fallback = FallbackChain { preferred, fallbacks };
    }
    if let Some(meta) = req.get("meta").and_then(Value::as_object) {
        for (k, v) in meta {
            if let Some(s) = v.as_str() {
                entry.meta.insert(k.clone(), s.to_string());
            }
        }
    }
    if let Err(err) = entry.validate() {
        return ApiResponse::error(400, &err);
    }

    let _ = ws.put_asset(&path, kind.label(), &bytes, None, None, entry.meta.clone());
    let _ = ws.save();
    let Ok(mut subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    if let Err(err) = subs.register(entry.clone()) {
        return ApiResponse::error(400, &err);
    }
    if let Err(err) = subs.save_to_workspace(&ws) {
        return ApiResponse::error(500, &err);
    }
    if let Ok(mut cache) = state.asset_cache.lock() {
        cache.invalidate_path(&path);
    }
    ApiResponse::ok_json(&json!({ "ok": true, "entry": entry }))
}

pub(crate) fn remove_substitution(state: &StudioState, body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let id = req["id"].as_str().unwrap_or("");
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(mut subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    let removed_path = subs.get(id).map(|e| e.path.clone());
    let removed = subs.remove(id);
    if removed {
        if let Err(err) = subs.save_to_workspace(&ws) {
            return ApiResponse::error(500, &err);
        }
        if let Some(p) = removed_path
            && let Ok(mut cache) = state.asset_cache.lock()
        {
            cache.invalidate_path(&p);
        }
    }
    ApiResponse::ok_json(&json!({ "ok": true, "removed": removed, "remaining": subs.entries.len() }))
}

pub(crate) fn dev_sync(state: &StudioState) -> ApiResponse {
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    let Ok(mut host) = state.engine_host.lock() else { return ApiResponse::error(500, "engine host lock poisoned") };
    let report = match sync_to_dev_overlay(&ws, &layers, &subs, host.as_mut()) {
        Ok(r) => r,
        Err(e) => return ApiResponse::error(400, &e),
    };
    if let Ok(mut cache) = state.asset_cache.lock() {
        for p in &report.reloaded_paths {
            cache.invalidate_path(p);
        }
    }
    state.invalidate_frame_cache();
    ApiResponse::ok_json(&report)
}

pub(crate) fn export_pack_v2_route(state: &StudioState, body: &[u8]) -> ApiResponse {
    let opts: PackOptionsV2 = if body.is_empty() {
        PackOptionsV2::default_for("custom-pack", "Custom BOF3 Pack", "1.0.0")
    } else {
        match parse_json_body::<PackOptionsV2>(body, "PackOptionsV2") {
            Ok(v) => v,
            Err(resp) => return resp,
        }
    };
    let Ok(ws) = state.workspace.lock() else { return ApiResponse::error(500, "workspace lock poisoned") };
    let Ok(layers) = state.layers.lock() else { return ApiResponse::error(500, "layers lock poisoned") };
    let Ok(subs) = state.substitutions.lock() else { return ApiResponse::error(500, "substitutions lock poisoned") };
    let safe_id = sanitize_id(&opts.id);
    let out = ws.root.join("dist").join(format!("{safe_id}-v2.zip"));
    match export_pack_v2(&ws, &layers, &subs, &out, &opts) {
        Ok(report) => ApiResponse::ok_json(&json!({ "path": out.display().to_string(), "report": report })),
        Err(err) => ApiResponse::error(400, &err),
    }
}

pub(crate) fn rml_validate_route(body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source = req["source"].as_str().unwrap_or("");
    ApiResponse::ok_json(&validate_rml(source))
}

pub(crate) fn save_v2_inspect_route(body: &[u8]) -> ApiResponse {
    let req: Value = if body.is_empty() {
        json!({ "demo": true })
    } else {
        match parse_json_body::<Value>(body, "JSON") {
            Ok(v) => v,
            Err(resp) => return resp,
        }
    };
    let bytes = if req["demo"].as_bool() == Some(true) {
        demo_save_v2()
    } else if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(400, &e),
        }
    } else {
        demo_save_v2()
    };
    let expected_mods: Vec<String> = req["expected_mods"].as_array().map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    match inspect_save_v2(&bytes, &expected_mods) {
        Ok(report) => ApiResponse::ok_json(&json!({ "report": report, "data_base64": base64_encode(&bytes) })),
        Err(err) => ApiResponse::error(400, &err),
    }
}

pub(crate) fn save_v2_patch_route(body: &[u8]) -> ApiResponse {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let bytes = if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return ApiResponse::error(400, &e),
        }
    } else {
        demo_save_v2()
    };
    let mut upserts = BTreeMap::new();
    if let Some(obj) = req["upserts"].as_object() {
        for (k, v) in obj {
            let text = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
            upserts.insert(k.clone(), text);
        }
    }
    let removals: Vec<String> = req["removals"].as_array().map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let mods = req.get("mods").and_then(Value::as_array).map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect());
    let expected_mods: Vec<String> = req["expected_mods"].as_array().map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let patched = match patch_save_v2(&bytes, &upserts, &removals, mods) {
        Ok(p) => p,
        Err(e) => return ApiResponse::error(400, &e),
    };
    match inspect_save_v2(&patched, &expected_mods) {
        Ok(report) => ApiResponse::ok_json(&json!({ "ok": true, "report": report, "data_base64": base64_encode(&patched) })),
        Err(err) => ApiResponse::error(400, &err),
    }
}

pub(crate) fn luau_modern_template_route(query: &str) -> ApiResponse {
    let kind = ModernLuauKind::from_label(&query_param(query, "kind").unwrap_or_default());
    let mod_id = sanitize_id(&query_param(query, "mod_id").unwrap_or_else(|| "demo.mod".into()));
    let proto_id = sanitize_id(&query_param(query, "id").unwrap_or_else(|| "custom".into()));
    let (path, source, summary) = modern_luau_template(kind, &mod_id, &proto_id);
    ApiResponse::ok_json(&json!({ "path": path, "source": source, "summary": summary }))
}

pub(crate) fn placeholder_texture_route(query: &str) -> ApiResponse {
    let kind = query_param(query, "kind").unwrap_or_default();
    let png = if kind == "normal" { flat_normal_png(PLACEHOLDER_SIZE) } else { missing_texture_png(PLACEHOLDER_SIZE, PLACEHOLDER_CELL_SIZE) };
    match png {
        Some(bytes) => ApiResponse::bytes(200, "image/png", bytes),
        None => ApiResponse::error(500, "failed to encode placeholder texture"),
    }
}
