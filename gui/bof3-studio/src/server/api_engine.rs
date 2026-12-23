//! Live `EngineHost` viewport, ECS hierarchy/inspector, metrics, and DevConsole API routes.

use std::io::Cursor;
use std::net::TcpStream;

use image::{ImageBuffer, ImageFormat, Rgba};
use serde_json::{Value, json};

use crate::engine_host::{HostInputState, LogEntry, PlayMode};

use super::{ServerState, query_param, write_error, write_json, write_response};

pub(crate) fn status(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    let (live_edit, runtime_control) = host.capabilities();
    write_json(
        stream,
        "200 OK",
        &json!({
            "backend": state.engine_host_kind.label(),
            "mode": host.mode(),
            "time_scale": host.time_scale(),
            "metrics": host.poll_metrics(),
            "capabilities": {
                "live_edit": live_edit,
                "runtime_control": runtime_control
            }
        }),
    )
}

pub(crate) fn set_mode(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    let res = match req["action"].as_str().unwrap_or("") {
        "play" => host.set_mode(PlayMode::Playing).map(|_| ()),
        "pause" => host.set_mode(PlayMode::Paused).map(|_| ()),
        "stop" => host.set_mode(PlayMode::Stopped).map(|_| ()),
        "step" => host.step_frame(),
        "hot_reload" => host.hot_reload(),
        "tick" => host.tick(req["dt"].as_f64().unwrap_or(1.0 / 60.0)),
        other => Err(format!("unknown engine action: {other}")),
    };
    if let Err(err) = res {
        return write_error(stream, "400 Bad Request", &err);
    }
    state.invalidate_frame_cache();
    write_json(stream, "200 OK", &json!({ "mode": host.mode(), "metrics": host.poll_metrics() }))
}

pub(crate) fn set_input(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let input: HostInputState = match serde_json::from_slice(body) {
        Ok(i) => i,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid input state: {e}")),
    };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    host.set_input(input);
    state.invalidate_frame_cache();
    write_json(stream, "200 OK", &json!({ "ok": true }))
}

pub(crate) fn frame_png(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let w = query_param(query, "w").and_then(|s| s.parse::<u32>().ok()).unwrap_or(320).clamp(32, 640);
    let h = query_param(query, "h").and_then(|s| s.parse::<u32>().ok()).unwrap_or(180).clamp(32, 360);
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    if host.mode() == PlayMode::Playing {
        let _ = host.tick(1.0 / 30.0);
    }
    let m = host.poll_metrics();
    let mut fc = state.frame_cache.lock().map_err(|_| "frame cache lock poisoned".to_string())?;
    let sig = (host.mode() as u8, m.frame_index, m.hot_reload_count, m.entity_count, w, h, fc.revision);
    if fc.last_sig == Some(sig) && !fc.png_bytes.is_empty() {
        return write_response(stream, "200 OK", "image/png", &fc.png_bytes);
    }
    let needed = (w as usize) * (h as usize) * 4;
    if fc.rgba_buf.len() != needed {
        fc.rgba_buf.resize(needed, 0);
    }
    if let Err(err) = host.render_rgba(w, h, &mut fc.rgba_buf) {
        return write_error(stream, "500 Internal Server Error", &err);
    }
    let cache = &mut *fc;
    let buf: ImageBuffer<Rgba<u8>, &[u8]> = ImageBuffer::from_raw(w, h, cache.rgba_buf.as_slice()).ok_or_else(|| "invalid framebuffer size".to_string())?;
    cache.png_bytes.clear();
    let mut png = Cursor::new(&mut cache.png_bytes);
    buf.write_to(&mut png, ImageFormat::Png).map_err(|e| format!("encode frame PNG: {e}"))?;
    cache.last_sig = Some(sig);
    write_response(stream, "200 OK", "image/png", &cache.png_bytes)
}

pub(crate) fn list_entities(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.list_entities_json() {
        Ok(text) => write_response(stream, "200 OK", "application/json", text.as_bytes()),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn get_entity(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let id = query_param(query, "id").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.get_entity_json(id) {
        Ok(text) => write_response(stream, "200 OK", "application/json", text.as_bytes()),
        Err(err) => write_error(stream, "404 Not Found", &err),
    }
}

pub(crate) fn set_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let id = req["id"].as_u64().unwrap_or(0);
    let json_text = if let Some(s) = req["json"].as_str() { s.to_string() } else { req["data"].to_string() };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.set_entity_json(id, &json_text) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "id": id }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn set_component(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let id = req["id"].as_u64().unwrap_or(0);
    let component = req["component"].as_str().unwrap_or("");
    let json_text = if let Some(s) = req["json"].as_str() { s.to_string() } else { req["data"].to_string() };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.set_component_json(id, component, &json_text) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "id": id, "component": component }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn reload_asset(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let path = req["path"].as_str().unwrap_or("");
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.reload_asset(path) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "path": path }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn trigger_feedback_cue(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let cue = req["cue"].as_str().unwrap_or("");
    let intensity = req["intensity"].as_f64().unwrap_or(0.5) as f32;
    let duration_ms = req["duration_ms"].as_u64().unwrap_or(100).min(u32::MAX as u64) as u32;
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.trigger_feedback_cue(cue, intensity, duration_ms) {
        Ok(()) => write_json(stream, "200 OK", &json!({ "ok": true, "cue": cue, "intensity": intensity, "duration_ms": duration_ms })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn list_subsystems(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.list_subsystems_json() {
        Ok(text) => write_response(stream, "200 OK", "application/json", text.as_bytes()),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn select_subsystem(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let kind = req["kind"].as_str().unwrap_or("");
    let backend = req["backend"].as_str().unwrap_or("");
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.select_subsystem(kind, backend) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "kind": kind, "backend": backend }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn exec_command(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let cmd = req["command"].as_str().unwrap_or("");
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.exec_command(cmd) {
        Ok(reply) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "reply": reply }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn drain_logs(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    let mut entries: Vec<LogEntry> = Vec::new();
    host.drain_logs(&mut entries);
    write_json(stream, "200 OK", &entries)
}

pub(crate) fn get_state(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let domain = query_param(query, "domain").unwrap_or_else(|| "all".to_string());
    let host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.get_state_json(&domain) {
        Ok(text) => write_response(stream, "200 OK", "application/json", text.as_bytes()),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn set_state(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let domain = req["domain"].as_str().unwrap_or("");
    let patch_text = if let Some(s) = req["json"].as_str() { s.to_string() } else { req["patch"].to_string() };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.set_state_json(domain, &patch_text) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "domain": domain }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn load_scene(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let spec_text = if let Some(s) = req["spec"].as_str() { s.to_string() } else { req.to_string() };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.load_scene(&spec_text) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "metrics": host.poll_metrics() }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn exec_script(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let source = req["source"].as_str().unwrap_or("");
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.exec_script(source) {
        Ok(output) => {
            state.invalidate_frame_cache();
            let parsed_out: Value = serde_json::from_str(&output).unwrap_or_else(|_| json!({ "raw": output }));
            let mut logs: Vec<LogEntry> = Vec::new();
            host.drain_logs(&mut logs);
            write_json(stream, "200 OK", &json!({ "ok": true, "result": parsed_out, "logs": logs }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn spawn_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let prefab_text = if let Some(s) = req["json"].as_str() {
        s.to_string()
    } else if let Some(p) = req.get("prefab") {
        p.to_string()
    } else {
        req.to_string()
    };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.spawn_entity(&prefab_text) {
        Ok(id) => {
            state.invalidate_frame_cache();
            let entity_json = host.get_entity_json(id).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
            write_json(stream, "200 OK", &json!({ "ok": true, "id": id, "entity": entity_json, "metrics": host.poll_metrics() }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn destroy_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let Some(id) = req["id"].as_u64() else {
        return write_error(stream, "400 Bad Request", "missing numeric entity id");
    };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.destroy_entity(id) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "id": id, "metrics": host.poll_metrics() }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn duplicate_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let Some(id) = req["id"].as_u64() else {
        return write_error(stream, "400 Bad Request", "missing numeric entity id");
    };
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    let mut clone_val: Value = match host.get_entity_json(id).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
        Ok(v) => v,
        Err(err) => return write_error(stream, "404 Not Found", &err),
    };
    if let Some(obj) = clone_val.as_object_mut() {
        obj.remove("id");
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("Entity").to_string();
        obj.insert("name".into(), json!(format!("{name}_copy")));
        let x = obj.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        obj.insert("x".into(), json!(x + 8.0));
    }
    match host.spawn_entity(&clone_val.to_string()) {
        Ok(new_id) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "source_id": id, "id": new_id, "metrics": host.poll_metrics() }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn set_time_scale(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let scale = req["time_scale"].as_f64().unwrap_or(1.0);
    let mut host = state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
    match host.set_time_scale(scale) {
        Ok(()) => {
            state.invalidate_frame_cache();
            write_json(stream, "200 OK", &json!({ "ok": true, "time_scale": scale }))
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}
