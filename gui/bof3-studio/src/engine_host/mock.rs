//! Deterministic offline software host for tests, previews, and standalone editing.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Value, json};

use super::abi::{EngineHost, HostInputState, HostMetrics, LogEntry, LogLevel, PlayMode};

/// Deterministic offline software host for tests, previews, and standalone editing without a C++ runtime.
pub struct MockEngineHost {
    mode: PlayMode,
    input: HostInputState,
    metrics: HostMetrics,
    entities: BTreeMap<u64, Value>,
    next_entity_id: u64,
    logs: VecDeque<LogEntry>,
    max_logs: usize,
    cursor_x: f32,
    cursor_y: f32,
    subsystems: Vec<MockSubsystem>,
    last_reloaded_asset: Option<String>,
    feedback_cues: Vec<(String, f32, u32)>,
}

struct MockSubsystem {
    kind: &'static str,
    active: String,
    available: Vec<&'static str>,
}

impl Default for MockEngineHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MockEngineHost {
    pub fn new() -> Self {
        let mut entities = BTreeMap::new();
        entities.insert(1, json!({ "id": 1, "name": "Camera", "kind": "camera", "x": 0.0, "y": 0.0, "z": 10.0, "active": true }));
        entities.insert(2, json!({ "id": 2, "name": "Hero", "kind": "actor", "x": 0.0, "y": 0.0, "z": 0.0, "hp": 120, "active": true }));
        entities.insert(3, json!({ "id": 3, "name": "SunLight", "kind": "light", "intensity": 1.0, "azimuth_deg": 135.0, "active": true }));
        let mut metrics = HostMetrics::new();
        metrics.entity_count = entities.len() as u32;
        let subsystems = vec![
            MockSubsystem { kind: "renderer", active: "software".to_string(), available: vec!["software", "sdl_gpu", "null"] },
            MockSubsystem { kind: "audio", active: "null".to_string(), available: vec!["miniaudio", "null"] },
            MockSubsystem { kind: "ui", active: "document".to_string(), available: vec!["document", "null"] },
            MockSubsystem { kind: "input", active: "null".to_string(), available: vec!["sdl3", "null"] },
            MockSubsystem { kind: "physics", active: "box3d".to_string(), available: vec!["box3d", "null"] },
        ];
        Self {
            mode: PlayMode::Stopped,
            input: HostInputState::default(),
            metrics,
            entities,
            next_entity_id: 4,
            logs: VecDeque::with_capacity(64),
            max_logs: 512,
            cursor_x: 0.5,
            cursor_y: 0.5,
            subsystems,
            last_reloaded_asset: None,
            feedback_cues: Vec::new(),
        }
    }

    fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        if self.logs.len() >= self.max_logs {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry { level, message: message.into() });
    }

    fn advance(&mut self, dt_seconds: f64) {
        let clamped_dt = dt_seconds.clamp(0.0, 0.25) as f32;
        self.cursor_x = (self.cursor_x + self.input.left_x * clamped_dt * 0.8).clamp(0.05, 0.95);
        self.cursor_y = (self.cursor_y + self.input.left_y * clamped_dt * 0.8).clamp(0.05, 0.95);
        self.metrics.frame_index = self.metrics.frame_index.saturating_add(1);
        self.metrics.frame_time_ms = clamped_dt * 1000.0;
        self.metrics.fps = if clamped_dt > f32::EPSILON { 1.0 / clamped_dt } else { 0.0 };
        self.metrics.draw_calls = 4 + self.entities.len() as u32;
        self.metrics.entity_count = self.entities.len() as u32;
        if let Some(hero) = self.entities.get_mut(&2)
            && let Some(obj) = hero.as_object_mut()
        {
            obj.insert("x".into(), json!((self.cursor_x - 0.5) * 100.0));
            obj.insert("y".into(), json!((self.cursor_y - 0.5) * 100.0));
        }
    }
}

impl EngineHost for MockEngineHost {
    fn mode(&self) -> PlayMode {
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode, String> {
        let prev = self.mode;
        let next = self.mode.transition_to(mode)?;
        if prev != next {
            if next == PlayMode::Stopped {
                self.metrics.frame_index = 0;
                self.cursor_x = 0.5;
                self.cursor_y = 0.5;
            }
            self.push_log(LogLevel::Info, format!("mode: {} -> {}", prev.label(), next.label()));
        }
        Ok(next)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<(), String> {
        if self.mode == PlayMode::Playing {
            self.advance(dt_seconds);
        }
        Ok(())
    }

    fn step_frame(&mut self) -> Result<(), String> {
        if self.mode == PlayMode::Playing {
            self.mode.transition_to(PlayMode::Paused)?;
        }
        self.advance(1.0 / 60.0);
        self.push_log(LogLevel::Info, format!("stepped to frame {}", self.metrics.frame_index));
        Ok(())
    }

    fn hot_reload(&mut self) -> Result<(), String> {
        self.metrics.hot_reload_count = self.metrics.hot_reload_count.saturating_add(1);
        self.push_log(LogLevel::Info, format!("hot reload #{} complete", self.metrics.hot_reload_count));
        Ok(())
    }

    fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String> {
        let needed = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4)).ok_or_else(|| "viewport dimensions overflow".to_string())?;
        if out_rgba.len() < needed {
            return Err(format!("viewport buffer too small: {} < {needed}", out_rgba.len()));
        }
        let cx = (self.cursor_x * width as f32) as i32;
        let cy = (self.cursor_y * height as f32) as i32;
        let pulse = (self.metrics.frame_index % 64) as u8;
        let button_tint = if self.input.buttons_mask != 0 { 48u8 } else { 0u8 };
        let w = width as usize;
        let h = height as usize;
        for y in 0..h {
            let row_base = y * w * 4;
            let grid_y = y % 16 == 0;
            for x in 0..w {
                let off = row_base + x * 4;
                let dx = x as i32 - cx;
                let dy = y as i32 - cy;
                let on_marker = dx * dx + dy * dy <= 64;
                if on_marker {
                    out_rgba[off] = 240u8.saturating_sub(button_tint);
                    out_rgba[off + 1] = 180u8.saturating_add(button_tint);
                    out_rgba[off + 2] = 64u8;
                    out_rgba[off + 3] = 255;
                } else if grid_y || x % 16 == 0 {
                    out_rgba[off] = 48;
                    out_rgba[off + 1] = 54;
                    out_rgba[off + 2] = 68;
                    out_rgba[off + 3] = 255;
                } else {
                    out_rgba[off] = 24u8.saturating_add(pulse / 4);
                    out_rgba[off + 1] = 28;
                    out_rgba[off + 2] = 38;
                    out_rgba[off + 3] = 255;
                }
            }
        }
        Ok(())
    }

    fn set_input(&mut self, input: HostInputState) {
        self.input = input;
    }

    fn exec_command(&mut self, command: &str) -> Result<String, String> {
        let trimmed = command.trim();
        self.push_log(LogLevel::Command, format!("> {trimmed}"));
        let mut parts = trimmed.split_whitespace();
        let reply = match parts.next() {
            None => String::new(),
            Some("help") => "commands: help, status, reload, spawn <name>, clear".to_string(),
            Some("status") => format!("mode={} frame={} entities={} reloads={}", self.mode.label(), self.metrics.frame_index, self.entities.len(), self.metrics.hot_reload_count),
            Some("reload") => {
                self.hot_reload()?;
                format!("reloaded (#{})", self.metrics.hot_reload_count)
            }
            Some("spawn") => {
                let name = parts.next().unwrap_or("Entity");
                let id = self.next_entity_id;
                self.next_entity_id = self.next_entity_id.saturating_add(1);
                self.entities.insert(id, json!({ "id": id, "name": name, "kind": "custom", "active": true }));
                self.metrics.entity_count = self.entities.len() as u32;
                format!("spawned entity {id} ({name})")
            }
            Some("clear") => {
                self.logs.clear();
                "console cleared".to_string()
            }
            Some(other) => {
                let err = format!("unknown command: {other}");
                self.push_log(LogLevel::Error, err.clone());
                return Err(err);
            }
        };
        if !reply.is_empty() {
            self.push_log(LogLevel::Info, reply.clone());
        }
        Ok(reply)
    }

    fn list_entities_json(&self) -> Result<String, String> {
        let list: Vec<&Value> = self.entities.values().collect();
        serde_json::to_string(&list).map_err(|e| format!("encode entities JSON: {e}"))
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String, String> {
        let val = self.entities.get(&entity_id).ok_or_else(|| format!("unknown entity id: {entity_id}"))?;
        serde_json::to_string_pretty(val).map_err(|e| format!("encode entity JSON: {e}"))
    }

    fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<(), String> {
        if !self.entities.contains_key(&entity_id) {
            return Err(format!("unknown entity id: {entity_id}"));
        }
        let parsed: Value = serde_json::from_str(json).map_err(|e| format!("invalid entity JSON: {e}"))?;
        self.entities.insert(entity_id, parsed);
        self.push_log(LogLevel::Info, format!("updated entity {entity_id}"));
        Ok(())
    }

    fn poll_metrics(&self) -> HostMetrics {
        self.metrics
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        out.extend(self.logs.drain(..));
    }

    fn set_component_json(&mut self, entity_id: u64, component_name: &str, component_json: &str) -> Result<(), String> {
        if component_name.trim().is_empty() {
            return Err("component name cannot be empty".to_string());
        }
        let patch: Value = serde_json::from_str(component_json).map_err(|e| format!("invalid component JSON: {e}"))?;
        if !patch.is_object() {
            return Err("component JSON payload must be an object".to_string());
        }
        let entity = self.entities.get_mut(&entity_id).ok_or_else(|| format!("unknown entity id: {entity_id}"))?;
        let obj = entity.as_object_mut().ok_or_else(|| format!("entity {entity_id} is not an object"))?;
        let components = obj.entry("components".to_string()).or_insert_with(|| json!({}));
        let comp_map = components.as_object_mut().ok_or_else(|| "entity components field is not an object".to_string())?;
        comp_map.insert(component_name.to_string(), patch);
        self.push_log(LogLevel::Info, format!("patched component {component_name} on entity {entity_id}"));
        Ok(())
    }

    fn reload_asset(&mut self, logical_path: &str) -> Result<(), String> {
        let trimmed = logical_path.trim();
        let valid = trimmed == "*" || (!trimmed.is_empty() && !trimmed.starts_with('/') && !trimmed.contains('\\') && !trimmed.split('/').any(|seg| seg == ".."));
        if !valid {
            return Err(format!("invalid logical asset path: {logical_path}"));
        }
        self.metrics.hot_reload_count = self.metrics.hot_reload_count.saturating_add(1);
        self.last_reloaded_asset = Some(trimmed.to_string());
        self.push_log(LogLevel::Info, format!("reload asset: {trimmed}"));
        Ok(())
    }

    fn trigger_feedback_cue(&mut self, cue_name: &str, intensity: f32, duration_ms: u32) -> Result<(), String> {
        let trimmed = cue_name.trim();
        if trimmed.is_empty() {
            return Err("feedback cue name cannot be empty".to_string());
        }
        if !intensity.is_finite() || !(0.0..=1.0).contains(&intensity) {
            return Err(format!("feedback cue intensity must be within [0.0, 1.0]: {intensity}"));
        }
        self.feedback_cues.push((trimmed.to_string(), intensity, duration_ms));
        self.push_log(LogLevel::Info, format!("feedback cue: {trimmed} intensity={intensity:.2} duration={duration_ms}ms"));
        Ok(())
    }

    fn list_subsystems_json(&self) -> Result<String, String> {
        let list: Vec<Value> = self.subsystems.iter().map(|s| json!({ "kind": s.kind, "active": s.active, "available": s.available })).collect();
        serde_json::to_string(&list).map_err(|e| format!("encode subsystems JSON: {e}"))
    }

    fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<(), String> {
        let slot = self.subsystems.iter_mut().find(|s| s.kind == kind).ok_or_else(|| format!("unknown subsystem kind: {kind}"))?;
        if !slot.available.contains(&backend_name) {
            return Err(format!("unsupported backend '{backend_name}' for subsystem '{kind}'"));
        }
        slot.active = backend_name.to_string();
        self.push_log(LogLevel::Info, format!("subsystem {kind} -> {backend_name}"));
        Ok(())
    }
}
