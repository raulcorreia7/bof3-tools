//! Live `EngineHost` viewport, ECS hierarchy/inspector, metrics, and DevConsole API routes.

use std::io::Cursor;
use std::net::TcpStream;

use image::{ImageBuffer, ImageFormat, Rgba};
use serde_json::{Value, json};

use crate::engine_host::{HostInputState, LogEntry, PlayMode};

use super::api_common::{engine_json_mutation, engine_raw_json, json_field_text, lock_engine, ok_value, parse_json_body};
use super::{ServerState, query_param, write_error, write_json, write_response};

pub(crate) fn status(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let host = lock_engine(state)?;
    let (live_edit, runtime_control) = host.capabilities();
    write_json(
        stream,
        "200 OK",
        &json!({
            "backend": state.engine_host_kind.label(),
            "mode": host.mode(),
            "time_scale": host.time_scale(),
            "metrics": host.poll_metrics(),
            "capabilities": { "live_edit": live_edit, "runtime_control": runtime_control }
        }),
    )
}

pub(crate) fn set_mode(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        match req["action"].as_str().unwrap_or("") {
            "play" => host.set_mode(PlayMode::Playing).map(|_| ()),
            "pause" => host.set_mode(PlayMode::Paused).map(|_| ()),
            "stop" => host.set_mode(PlayMode::Stopped).map(|_| ()),
            "step" => host.step_frame(),
            "hot_reload" => host.hot_reload(),
            "tick" => host.tick(req["dt"].as_f64().unwrap_or(1.0 / 60.0)),
            other => Err(format!("unknown engine action: {other}")),
        }?;
        Ok(json!({ "mode": host.mode(), "metrics": host.poll_metrics() }))
    })
}

pub(crate) fn set_input(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let Some(input) = parse_json_body::<HostInputState>(stream, body, "input state")? else {
        return Ok(());
    };
    lock_engine(state)?.set_input(input);
    state.invalidate_frame_cache();
    write_json(stream, "200 OK", &ok_value())
}

pub(crate) fn frame_png(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let w = query_param(query, "w").and_then(|s| s.parse::<u32>().ok()).unwrap_or(320).clamp(32, 640);
    let h = query_param(query, "h").and_then(|s| s.parse::<u32>().ok()).unwrap_or(180).clamp(32, 360);
    let mut host = lock_engine(state)?;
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
    engine_raw_json(stream, state, false, |host| host.list_entities_json())
}

pub(crate) fn get_entity(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let id = query_param(query, "id").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    engine_raw_json(stream, state, true, |host| host.get_entity_json(id))
}

pub(crate) fn set_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let id = req["id"].as_u64().unwrap_or(0);
        host.set_entity_json(id, &json_field_text(req, "json", "data"))?;
        Ok(json!({ "ok": true, "id": id }))
    })
}

pub(crate) fn set_component(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let id = req["id"].as_u64().unwrap_or(0);
        let component = req["component"].as_str().unwrap_or("");
        host.set_component_json(id, component, &json_field_text(req, "json", "data"))?;
        Ok(json!({ "ok": true, "id": id, "component": component }))
    })
}

pub(crate) fn reload_asset(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let path = req["path"].as_str().unwrap_or("");
        host.reload_asset(path)?;
        Ok(json!({ "ok": true, "path": path }))
    })
}

pub(crate) fn trigger_feedback_cue(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, false, |host, req| {
        let cue = req["cue"].as_str().unwrap_or("");
        let intensity = req["intensity"].as_f64().unwrap_or(0.5) as f32;
        let duration_ms = req["duration_ms"].as_u64().unwrap_or(100).min(u32::MAX as u64) as u32;
        host.trigger_feedback_cue(cue, intensity, duration_ms)?;
        Ok(json!({ "ok": true, "cue": cue, "intensity": intensity, "duration_ms": duration_ms }))
    })
}

pub(crate) fn list_subsystems(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    engine_raw_json(stream, state, false, |host| host.list_subsystems_json())
}

pub(crate) fn select_subsystem(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let kind = req["kind"].as_str().unwrap_or("");
        let backend = req["backend"].as_str().unwrap_or("");
        host.select_subsystem(kind, backend)?;
        Ok(json!({ "ok": true, "kind": kind, "backend": backend }))
    })
}

pub(crate) fn exec_command(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let reply = host.exec_command(req["command"].as_str().unwrap_or(""))?;
        Ok(json!({ "ok": true, "reply": reply }))
    })
}

pub(crate) fn drain_logs(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let mut entries: Vec<LogEntry> = Vec::new();
    lock_engine(state)?.drain_logs(&mut entries);
    write_json(stream, "200 OK", &entries)
}

pub(crate) fn get_state(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let domain = query_param(query, "domain").unwrap_or_else(|| "all".to_string());
    engine_raw_json(stream, state, false, |host| host.get_state_json(&domain))
}

pub(crate) fn set_state(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let domain = req["domain"].as_str().unwrap_or("");
        host.set_state_json(domain, &json_field_text(req, "json", "patch"))?;
        Ok(json!({ "ok": true, "domain": domain }))
    })
}

pub(crate) fn load_scene(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let spec_text = req["spec"].as_str().map(str::to_string).unwrap_or_else(|| req.to_string());
        host.load_scene(&spec_text)?;
        Ok(json!({ "ok": true, "metrics": host.poll_metrics() }))
    })
}

pub(crate) fn exec_script(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let output = host.exec_script(req["source"].as_str().unwrap_or(""))?;
        let parsed_out: Value = serde_json::from_str(&output).unwrap_or_else(|_| json!({ "raw": output }));
        let mut logs: Vec<LogEntry> = Vec::new();
        host.drain_logs(&mut logs);
        Ok(json!({ "ok": true, "result": parsed_out, "logs": logs }))
    })
}

pub(crate) fn spawn_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let prefab_text = req["json"].as_str().map(str::to_string).or_else(|| req.get("prefab").map(Value::to_string)).unwrap_or_else(|| req.to_string());
        let id = host.spawn_entity(&prefab_text)?;
        let entity_json = host.get_entity_json(id).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
        Ok(json!({ "ok": true, "id": id, "entity": entity_json, "metrics": host.poll_metrics() }))
    })
}

pub(crate) fn destroy_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    engine_json_mutation(stream, state, body, true, |host, req| {
        let id = req["id"].as_u64().ok_or_else(|| "missing numeric entity id".to_string())?;
        host.destroy_entity(id)?;
        Ok(json!({ "ok": true, "id": id, "metrics": host.poll_metrics() }))
    })
}

pub(crate) fn duplicate_entity(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let Some(req) = parse_json_body::<Value>(stream, body, "JSON")? else {
        return Ok(());
    };
    let Some(id) = req["id"].as_u64() else {
        return write_error(stream, "400 Bad Request", "missing numeric entity id");
    };
    let mut host = lock_engine(state)?;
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
    engine_json_mutation(stream, state, body, true, |host, req| {
        let scale = req["time_scale"].as_f64().unwrap_or(1.0);
        host.set_time_scale(scale)?;
        Ok(json!({ "ok": true, "time_scale": scale }))
    })
}
