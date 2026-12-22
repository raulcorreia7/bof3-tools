//! Modern replacement registry, `dev/` overlay sync, `.pk4` v2 export, RML validation,
//! modern `--!strict` Luau prototypes, and Save Schema v2 HTTP API handlers.

use std::collections::BTreeMap;
use std::net::TcpStream;

use serde_json::{Value, json};

use crate::pack::{PackOptionsV2, export_pk4_v2};
use crate::save_v2::{demo_save_v2, inspect_save_v2, patch_save_v2};
use crate::studio::dev_sync::sync_to_dev_overlay;
use crate::studio::modern_validators::{ModernLuauKind, modern_luau_template, validate_rml};
use crate::studio::placeholder::{PLACEHOLDER_CELL_SIZE, PLACEHOLDER_SIZE, flat_normal_png, missing_texture_png};
use crate::studio::substitutions::{FallbackChain, PbrCompanions, SubstitutionEntry, SubstitutionKind};

use super::{ServerState, base64_decode, base64_encode, query_param, sanitize_id, validate_safe_rel_path, write_error, write_json, write_response};

pub(crate) fn workspace_mode(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    let cache = state.asset_cache.lock().map_err(|_| "cache lock poisoned".to_string())?;
    let mode = state.workspace_mode_unlocked(&ws);
    write_json(
        stream,
        "200 OK",
        &json!({
            "mode": mode,
            "disc_attached": state.disc_dir.is_some(),
            "substitution_count": subs.entries.len(),
            "workspace_root": ws.root.display().to_string(),
            "cache": cache.metrics(),
        }),
    )
}

pub(crate) fn list_substitutions(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let kind = query_param(query, "kind").and_then(|s| if s.is_empty() { None } else { SubstitutionKind::from_label(&s) });
    let subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    let entries: Vec<&SubstitutionEntry> = subs.list(kind);
    write_json(stream, "200 OK", &json!({ "schema": subs.schema, "count": entries.len(), "entries": entries }))
}

pub(crate) fn register_substitution(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let id = req["id"].as_str().unwrap_or("").trim().to_string();
    let Some(kind) = req["kind"].as_str().and_then(SubstitutionKind::from_label) else {
        return write_error(stream, "400 Bad Request", "invalid or missing substitution kind");
    };
    let path = match validate_safe_rel_path(req["path"].as_str().unwrap_or("")) {
        Ok(p) => p,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    let replaces = req["replaces"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

    let mut ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let bytes = if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        }
    } else if let Some(text) = req["content"].as_str() {
        text.as_bytes().to_vec()
    } else if let Ok(existing) = ws.read_asset(&path) {
        existing
    } else {
        return write_error(stream, "400 Bad Request", "provide `data_base64`, `content`, or an existing workspace `path`");
    };

    let mut entry = match SubstitutionEntry::from_bytes(&id, kind, &path, replaces, &bytes) {
        Ok(e) => e,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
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
        return write_error(stream, "400 Bad Request", &err);
    }

    let _ = ws.put_asset(&path, kind.label(), &bytes, None, None, entry.meta.clone());
    let _ = ws.save();
    let mut subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    if let Err(err) = subs.register(entry.clone()) {
        return write_error(stream, "400 Bad Request", &err);
    }
    if let Err(err) = subs.save_to_workspace(&ws) {
        return write_error(stream, "500 Internal Server Error", &err);
    }
    if let Ok(mut cache) = state.asset_cache.lock() {
        cache.invalidate_path(&path);
    }
    write_json(stream, "200 OK", &json!({ "ok": true, "entry": entry }))
}

pub(crate) fn remove_substitution(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let id = req["id"].as_str().unwrap_or("");
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let mut subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    let removed_path = subs.get(id).map(|e| e.path.clone());
    let removed = subs.remove(id);
    if removed {
        subs.save_to_workspace(&ws)?;
        if let Some(p) = removed_path
            && let Ok(mut cache) = state.asset_cache.lock()
        {
            cache.invalidate_path(&p);
        }
    }
    write_json(stream, "200 OK", &json!({ "ok": true, "removed": removed, "remaining": subs.entries.len() }))
}

pub(crate) fn dev_sync(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    let report = match sync_to_dev_overlay(&ws, &layers, &subs, host.as_mut()) {
        Ok(r) => r,
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    if let Ok(mut cache) = state.asset_cache.lock() {
        for p in &report.reloaded_paths {
            cache.invalidate_path(p);
        }
    }
    state.invalidate_frame_cache();
    write_json(stream, "200 OK", &report)
}

pub(crate) fn export_pk4_v2_route(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let opts: PackOptionsV2 = if body.is_empty() {
        PackOptionsV2::default_for("custom-pack", "Custom BOF3 Pack", "1.0.0")
    } else {
        match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid PackOptionsV2: {e}")),
        }
    };
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    let layers = state.layers.lock().map_err(|_| "layers lock poisoned".to_string())?;
    let subs = state.substitutions.lock().map_err(|_| "substitutions lock poisoned".to_string())?;
    let safe_id = sanitize_id(&opts.id);
    let out = ws.root.join("dist").join(format!("{safe_id}-v2.pk4"));
    match export_pk4_v2(&ws, &layers, &subs, &out, &opts) {
        Ok(report) => write_json(stream, "200 OK", &json!({ "path": out.display().to_string(), "report": report })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn rml_validate_route(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let source = req["source"].as_str().unwrap_or("");
    write_json(stream, "200 OK", &validate_rml(source))
}

pub(crate) fn save_v2_inspect_route(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = if body.is_empty() {
        json!({ "demo": true })
    } else {
        match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
        }
    };
    let bytes = if req["demo"].as_bool() == Some(true) {
        demo_save_v2()
    } else if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        }
    } else {
        demo_save_v2()
    };
    let expected_mods: Vec<String> = req["expected_mods"].as_array().map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    match inspect_save_v2(&bytes, &expected_mods) {
        Ok(report) => write_json(stream, "200 OK", &json!({ "report": report, "data_base64": base64_encode(&bytes) })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn save_v2_patch_route(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let bytes = if let Some(b64) = req["data_base64"].as_str() {
        match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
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
        Err(e) => return write_error(stream, "400 Bad Request", &e),
    };
    let report = inspect_save_v2(&patched, &expected_mods)?;
    write_json(stream, "200 OK", &json!({ "ok": true, "report": report, "data_base64": base64_encode(&patched) }))
}

pub(crate) fn luau_modern_template_route(stream: &mut TcpStream, query: &str) -> Result<(), String> {
    let kind = ModernLuauKind::from_label(&query_param(query, "kind").unwrap_or_default());
    let mod_id = sanitize_id(&query_param(query, "mod_id").unwrap_or_else(|| "demo.mod".into()));
    let proto_id = sanitize_id(&query_param(query, "id").unwrap_or_else(|| "custom".into()));
    let (path, source, summary) = modern_luau_template(kind, &mod_id, &proto_id);
    write_json(stream, "200 OK", &json!({ "path": path, "source": source, "summary": summary }))
}

pub(crate) fn placeholder_texture_route(stream: &mut TcpStream, query: &str) -> Result<(), String> {
    let kind = query_param(query, "kind").unwrap_or_default();
    let png = if kind == "normal" { flat_normal_png(PLACEHOLDER_SIZE) } else { missing_texture_png(PLACEHOLDER_SIZE, PLACEHOLDER_CELL_SIZE) };
    match png {
        Some(bytes) => write_response(stream, "200 OK", "image/png", &bytes),
        None => write_error(stream, "500 Internal Server Error", "failed to encode placeholder texture"),
    }
}
