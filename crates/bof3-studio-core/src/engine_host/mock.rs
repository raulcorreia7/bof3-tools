//! Deterministic offline software host for tests, previews, and standalone editing.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value, json};

use crate::studio::editors::validate_strict_luau;

use super::abi::{ENGINE_STATE_DOMAINS, EngineHost, HostInputState, HostMetrics, LiveEditCapabilities, LogEntry, LogLevel, PlayMode, RuntimeControlCapabilities};

/// Deterministic offline software host for tests, previews, and standalone editing without a C++ runtime.
pub struct MockEngineHost {
    mode: PlayMode,
    time_scale: f64,
    active_scene: String,
    active_mode_name: String,
    input: HostInputState,
    metrics: HostMetrics,
    entities: BTreeMap<u64, Value>,
    next_entity_id: u64,
    logs: VecDeque<LogEntry>,
    max_logs: usize,
    cursor_x: f32,
    cursor_y: f32,
    subsystems: Vec<MockSubsystem>,
    domains: BTreeMap<String, Value>,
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

fn default_domains() -> BTreeMap<String, Value> {
    let mut d = BTreeMap::new();
    d.insert(
        "party".into(),
        json!({
            "zenny": 1200,
            "formation": "normal",
            "active_members": [0, 1, 2],
            "members": [
                { "id": 0, "name": "Ryu", "level": 12, "hp": 120, "max_hp": 120, "ap": 42, "max_ap": 42, "pwr": 26, "def": 18, "agl": 16, "int": 14, "weapon": "Broad Sword", "armor": "Leather Mail", "dragon_genes": ["Flame", "Frost", "Thunder"] },
                { "id": 1, "name": "Nina", "level": 11, "hp": 82, "max_hp": 82, "ap": 76, "max_ap": 76, "pwr": 14, "def": 13, "agl": 19, "int": 28, "weapon": "Glass Rod", "armor": "Silk Robe", "dragon_genes": [] },
                { "id": 2, "name": "Rei", "level": 13, "hp": 108, "max_hp": 108, "ap": 54, "max_ap": 54, "pwr": 28, "def": 16, "agl": 26, "int": 18, "weapon": "Iron Knuckle", "armor": "Bandit Vest", "dragon_genes": [] }
            ]
        }),
    );
    d.insert(
        "battle".into(),
        json!({
            "active": false,
            "encounter_id": 1,
            "turn": 0,
            "phase": "idle",
            "tier": "normal",
            "enemies": [
                { "id": 101, "name": "Eye Goo", "hp": 28, "max_hp": 28, "pwr": 9, "def": 4, "tier": "normal" },
                { "id": 102, "name": "Goo King", "hp": 160, "max_hp": 160, "pwr": 22, "def": 11, "tier": "mini_boss" }
            ]
        }),
    );
    d.insert(
        "inventory".into(),
        json!({
            "items": [
                { "id": "herb", "name": "Herb", "kind": "consumable", "qty": 9 },
                { "id": "wisdom_fruit", "name": "Wisdom Fruit", "kind": "consumable", "qty": 2 },
                { "id": "ammonia", "name": "Ammonia", "kind": "consumable", "qty": 1 }
            ],
            "key_items": ["Camp Kit", "Dragon Tear"],
            "dragon_genes": ["Flame", "Frost", "Thunder", "Shadow", "Radiance", "Force", "Eldritch"]
        }),
    );
    d.insert(
        "scaling".into(),
        json!({
            "formula": "balanced",
            "overdrive_boost": false,
            "enemy_pack_scaling": false,
            "boss_scaling_mode": "tiered_bosses",
            "dragon_trials_tier": 0,
            "band_offset": 0,
            "hp_scale": 1.0,
            "ap_scale": 1.0,
            "power_scale": 1.0,
            "defense_scale": 1.0,
            "agility_scale": 1.0,
            "intelligence_scale": 1.0,
            "exp_scale": 1.0
        }),
    );
    d.insert(
        "atmosphere".into(),
        json!({
            "fog_density": 0.0,
            "fog_color_rgb": [0.65, 0.72, 0.85],
            "solar_azimuth_deg": 135.0,
            "daylight_phase": 0.5,
            "ao_strength": 1.0,
            "rim_strength": 1.0,
            "shadow_strength": 1.0,
            "weather_kind": "clear",
            "weather_intensity": 0.0,
            "planar_reflection_strength": 0.0,
            "contact_shadow_strength": 0.5,
            "bloom_strength": 0.15,
            "vignette_strength": 0.1,
            "crt_scanlines": false
        }),
    );
    d.insert(
        "flags".into(),
        json!({
            "story.prologue_done": true,
            "story.wyndia_gate_open": false,
            "story.dragon_shrine_unlocked": false,
            "party.camp_available": true,
            "shop.discount_active": false
        }),
    );
    d.insert(
        "dialogue".into(),
        json!({
            "active_id": "cedar_woods_intro",
            "speaker": "Rei",
            "lines": [
                "Keep your eyes open, kid.{wait}",
                "Something strange is stirring past the cedar gate.{nl}Ready when you are."
            ],
            "choices": ["Let's go!", "Wait a moment"],
            "flag_on_complete": "story.wyndia_gate_open"
        }),
    );
    d.insert(
        "shop".into(),
        json!({
            "shop_id": "wyndia_general",
            "name": "Wyndia General Store",
            "currency": "zenny",
            "buy_multiplier": 1.0,
            "sell_multiplier": 0.5,
            "stock": [
                { "item_id": "herb", "name": "Herb", "price": 10 },
                { "item_id": "antidote", "name": "Antidote", "price": 16 },
                { "item_id": "broad_sword", "name": "Broad Sword", "price": 240 },
                { "item_id": "leather_mail", "name": "Leather Mail", "price": 180 }
            ]
        }),
    );
    d.insert(
        "encounters".into(),
        json!({
            "rate": 18,
            "entries": [
                { "id": 1, "name": "Cedar Path Patrol", "tier": "normal", "area_id": 1, "base_level": 5, "enemies": ["Eye Goo", "Ripper"] },
                { "id": 12, "name": "Nue Den Ambush", "tier": "mini_boss", "area_id": 4, "base_level": 14, "enemies": ["Nue"] },
                { "id": 30, "name": "Stallion Sanctum", "tier": "major_boss", "area_id": 18, "base_level": 28, "enemies": ["Stallion"] },
                { "id": 56, "name": "Archmage Trial", "tier": "super_boss", "area_id": 42, "base_level": 48, "enemies": ["Archmage"] }
            ]
        }),
    );
    d.insert("camera".into(), json!({ "mode": "game", "yaw_deg": 0.0, "pitch_deg": 32.0, "zoom": 1.0, "shake": 0.0 }));
    d.insert("audio".into(), json!({ "master_volume": 0.85, "bgm_volume": 0.75, "sfx_volume": 0.9, "bgm_track": "field_morning", "muted": false }));
    d.insert("locale".into(), json!({ "active": "en", "available": ["en", "pt-BR", "ja", "es", "fr"], "font": "unicode_default" }));
    d
}

fn deep_merge(dst: &mut Value, patch: &Value) {
    match (dst, patch) {
        (Value::Object(dst_map), Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                match dst_map.get_mut(k) {
                    Some(existing) if existing.is_object() && v.is_object() => deep_merge(existing, v),
                    _ => {
                        dst_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (dst_slot, new_val) => {
            *dst_slot = new_val.clone();
        }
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
            time_scale: 1.0,
            active_scene: "cedar_woods".to_string(),
            active_mode_name: "field".to_string(),
            input: HostInputState::default(),
            metrics,
            entities,
            next_entity_id: 4,
            logs: VecDeque::with_capacity(64),
            max_logs: 512,
            cursor_x: 0.5,
            cursor_y: 0.5,
            subsystems,
            domains: default_domains(),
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
        let clamped_dt = (dt_seconds.clamp(0.0, 0.25) * self.time_scale) as f32;
        self.cursor_x = (self.cursor_x + self.input.left_x * clamped_dt * 0.8).clamp(0.05, 0.95);
        self.cursor_y = (self.cursor_y + self.input.left_y * clamped_dt * 0.8).clamp(0.05, 0.95);
        self.metrics.frame_index = self.metrics.frame_index.saturating_add(1);
        self.metrics.frame_time_ms = clamped_dt * 1000.0;
        self.metrics.fps = if dt_seconds > f64::EPSILON { (1.0 / dt_seconds.clamp(0.001, 0.25)) as f32 } else { 0.0 };
        self.metrics.draw_calls = 4 + self.entities.len() as u32;
        self.metrics.entity_count = self.entities.len() as u32;
        if let Some(hero) = self.entities.get_mut(&2)
            && let Some(obj) = hero.as_object_mut()
        {
            obj.insert("x".into(), json!((self.cursor_x - 0.5) * 100.0));
            obj.insert("y".into(), json!((self.cursor_y - 0.5) * 100.0));
        }
    }

    fn atmosphere_colors(&self) -> ([u8; 3], [u8; 3], f32, String) {
        let atmo = self.domains.get("atmosphere");
        let daylight = atmo.and_then(|v| v.get("daylight_phase")).and_then(Value::as_f64).unwrap_or(0.5) as f32;
        let weather = atmo.and_then(|v| v.get("weather_kind")).and_then(Value::as_str).unwrap_or("clear").to_string();
        let weather_i = atmo.and_then(|v| v.get("weather_intensity")).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let (br, bg, bb) = match self.active_mode_name.as_str() {
            "battle" => (46.0, 22.0, 30.0),
            "camp" => (38.0, 30.0, 20.0),
            "shop" => (24.0, 36.0, 44.0),
            "dialogue" => (20.0, 28.0, 52.0),
            "title" => (14.0, 18.0, 34.0),
            _ => (18.0 + daylight * 24.0, 22.0 + daylight * 34.0, 36.0 + daylight * 42.0),
        };
        let bg_rgb = [br.clamp(0.0, 255.0) as u8, bg.clamp(0.0, 255.0) as u8, bb.clamp(0.0, 255.0) as u8];
        let grid_rgb = [bg_rgb[0].saturating_add(24), bg_rgb[1].saturating_add(26), bg_rgb[2].saturating_add(30)];
        (bg_rgb, grid_rgb, weather_i, weather)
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
        self.push_log(LogLevel::Info, format!("stepped to frame {} ({:.2}x)", self.metrics.frame_index, self.time_scale));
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
        let (bg_rgb, grid_rgb, weather_i, weather) = self.atmosphere_colors();
        let w = width as usize;
        let h = height as usize;
        let ent_markers: Vec<(i32, i32, [u8; 3])> = self
            .entities
            .values()
            .filter_map(|e| {
                let id = e.get("id").and_then(Value::as_u64)?;
                if id == 2 {
                    return None;
                }
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("entity");
                if kind == "camera" || kind == "light" {
                    return None;
                }
                let ex = e.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let ey = e.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let px = ((0.5 + ex / 100.0).clamp(0.06, 0.94) * w as f32) as i32;
                let py = ((0.5 + ey / 100.0).clamp(0.06, 0.94) * h as f32) as i32;
                let color = match kind {
                    "enemy" | "boss" => [224, 92, 102],
                    "npc" => [85, 196, 136],
                    _ => [79, 183, 217],
                };
                Some((px, py, color))
            })
            .collect();

        for y in 0..h {
            let row_base = y * w * 4;
            let grid_y = y % 16 == 0;
            for x in 0..w {
                let off = row_base + x * 4;
                let dx = x as i32 - cx;
                let dy = y as i32 - cy;
                let on_hero = dx * dx + dy * dy <= 64;
                if on_hero {
                    out_rgba[off] = 240u8.saturating_sub(button_tint);
                    out_rgba[off + 1] = 180u8.saturating_add(button_tint);
                    out_rgba[off + 2] = 64u8;
                    out_rgba[off + 3] = 255;
                } else if let Some((_, _, col)) = ent_markers.iter().find(|(ex, ey, _)| {
                    let mdx = x as i32 - *ex;
                    let mdy = y as i32 - *ey;
                    mdx * mdx + mdy * mdy <= 30
                }) {
                    out_rgba[off] = col[0];
                    out_rgba[off + 1] = col[1];
                    out_rgba[off + 2] = col[2];
                    out_rgba[off + 3] = 255;
                } else if weather_i > 0.05 && weather == "rain" && (x + y * 2 + (self.metrics.frame_index as usize) * 3).is_multiple_of(37) {
                    out_rgba[off] = 160;
                    out_rgba[off + 1] = 200;
                    out_rgba[off + 2] = 240;
                    out_rgba[off + 3] = 255;
                } else if weather_i > 0.05 && weather == "snow" && (x * 5 + y * 3 + (self.metrics.frame_index as usize)).is_multiple_of(97) {
                    out_rgba[off] = 235;
                    out_rgba[off + 1] = 242;
                    out_rgba[off + 2] = 252;
                    out_rgba[off + 3] = 255;
                } else if grid_y || x % 16 == 0 {
                    out_rgba[off] = grid_rgb[0];
                    out_rgba[off + 1] = grid_rgb[1];
                    out_rgba[off + 2] = grid_rgb[2];
                    out_rgba[off + 3] = 255;
                } else {
                    out_rgba[off] = bg_rgb[0].saturating_add(pulse / 8);
                    out_rgba[off + 1] = bg_rgb[1];
                    out_rgba[off + 2] = bg_rgb[2];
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
            Some("help") => "commands: help, status, reload, spawn <name>, destroy <id>, warp <mode>, clear".to_string(),
            Some("status") => format!(
                "mode={} scene={}({}) scale={:.2}x frame={} entities={} reloads={}",
                self.mode.label(),
                self.active_scene,
                self.active_mode_name,
                self.time_scale,
                self.metrics.frame_index,
                self.entities.len(),
                self.metrics.hot_reload_count
            ),
            Some("reload") => {
                self.hot_reload()?;
                format!("reloaded (#{})", self.metrics.hot_reload_count)
            }
            Some("spawn") => {
                let name = parts.next().unwrap_or("Entity");
                let id = self.spawn_entity(&json!({ "name": name, "kind": "custom" }).to_string())?;
                format!("spawned entity {id} ({name})")
            }
            Some("destroy") => {
                let id: u64 = parts.next().ok_or_else(|| "usage: destroy <id>".to_string())?.parse().map_err(|_| "invalid entity id".to_string())?;
                self.destroy_entity(id)?;
                format!("destroyed entity {id}")
            }
            Some("warp") => {
                let target = parts.next().unwrap_or("field");
                self.load_scene(&json!({ "mode": target, "scene": target }).to_string())?;
                format!("warped to {target}")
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

    fn exec_script(&mut self, luau_source: &str) -> Result<String, String> {
        let warnings = validate_strict_luau(luau_source)?;
        let mut printed = Vec::new();
        let mut returned = None;
        for line in luau_source.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("print(").and_then(|s| s.strip_suffix(')')) {
                let clean = rest.trim().trim_matches('"').trim_matches('\'');
                printed.push(clean.to_string());
                self.push_log(LogLevel::Info, format!("[luau] {clean}"));
            } else if let Some(expr) = t.strip_prefix("return ") {
                returned = Some(expr.trim().to_string());
            }
        }
        self.push_log(LogLevel::Info, format!("[luau] executed {} line(s) ({} warning(s))", luau_source.lines().count(), warnings.len()));
        serde_json::to_string(&json!({
            "ok": true,
            "valid": true,
            "warnings": warnings,
            "output": printed,
            "return": returned,
            "backend": "mock"
        }))
        .map_err(|e| format!("encode script output JSON: {e}"))
    }

    fn spawn_entity(&mut self, prefab_json: &str) -> Result<u64, String> {
        let mut parsed: Value = if prefab_json.trim().is_empty() { json!({}) } else { serde_json::from_str(prefab_json).map_err(|e| format!("invalid prefab JSON: {e}"))? };
        let obj = parsed.as_object_mut().ok_or_else(|| "prefab JSON must be an object".to_string())?;
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.saturating_add(1);
        obj.insert("id".into(), json!(id));
        obj.entry("name".to_string()).or_insert_with(|| json!(format!("Entity_{id}")));
        obj.entry("kind".to_string()).or_insert_with(|| json!("custom"));
        obj.entry("x".to_string()).or_insert_with(|| json!(0.0));
        obj.entry("y".to_string()).or_insert_with(|| json!(0.0));
        obj.entry("z".to_string()).or_insert_with(|| json!(0.0));
        obj.entry("active".to_string()).or_insert_with(|| json!(true));
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("Entity").to_string();
        self.entities.insert(id, parsed);
        self.metrics.entity_count = self.entities.len() as u32;
        self.push_log(LogLevel::Info, format!("spawned entity {id} ({name})"));
        Ok(id)
    }

    fn destroy_entity(&mut self, entity_id: u64) -> Result<(), String> {
        if self.entities.remove(&entity_id).is_none() {
            return Err(format!("unknown entity id: {entity_id}"));
        }
        self.metrics.entity_count = self.entities.len() as u32;
        self.push_log(LogLevel::Info, format!("destroyed entity {entity_id}"));
        Ok(())
    }

    fn load_scene(&mut self, scene_spec_json: &str) -> Result<(), String> {
        let spec: Value = serde_json::from_str(scene_spec_json).map_err(|e| format!("invalid scene spec JSON: {e}"))?;
        let mode_name = spec.get("mode").and_then(Value::as_str).unwrap_or("field");
        let allowed = ["field", "battle", "camp", "shop", "dialogue", "title", "world_map"];
        if !allowed.contains(&mode_name) {
            return Err(format!("unknown scene mode: {mode_name}"));
        }
        let scene_name = spec.get("scene").and_then(Value::as_str).unwrap_or(mode_name);
        self.active_mode_name = mode_name.to_string();
        self.active_scene = scene_name.to_string();
        if let Some(battle) = self.domains.get_mut("battle").and_then(Value::as_object_mut) {
            battle.insert("active".into(), json!(mode_name == "battle"));
            if let Some(enc_id) = spec.get("encounter_id").and_then(Value::as_u64) {
                battle.insert("encounter_id".into(), json!(enc_id));
            }
            battle.insert("phase".into(), json!(if mode_name == "battle" { "player_turn" } else { "idle" }));
        }
        if let Some(atmo_patch) = spec.get("atmosphere")
            && let Some(atmo) = self.domains.get_mut("atmosphere")
        {
            deep_merge(atmo, atmo_patch);
        }
        if mode_name == "battle" {
            let has_enemy = self.entities.values().any(|e| matches!(e.get("kind").and_then(Value::as_str), Some("enemy" | "boss")));
            if !has_enemy {
                let _ = self.spawn_entity(&json!({ "name": "BattleEnemy", "kind": "enemy", "x": 22.0, "y": -6.0, "hp": 120 }).to_string());
            }
        }
        self.push_log(LogLevel::Info, format!("loaded scene '{scene_name}' (mode={mode_name})"));
        Ok(())
    }

    fn get_state_json(&self, domain: &str) -> Result<String, String> {
        let trimmed = domain.trim();
        if trimmed == "*" || trimmed == "all" {
            let mut root = Map::new();
            root.insert("active_scene".into(), json!(self.active_scene));
            root.insert("active_mode".into(), json!(self.active_mode_name));
            root.insert("time_scale".into(), json!(self.time_scale));
            for (k, v) in &self.domains {
                root.insert(k.clone(), v.clone());
            }
            return serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| format!("encode state JSON: {e}"));
        }
        let val = self.domains.get(trimmed).ok_or_else(|| format!("unknown state domain: {trimmed} (expected one of {})", ENGINE_STATE_DOMAINS.join(", ")))?;
        serde_json::to_string_pretty(val).map_err(|e| format!("encode domain JSON: {e}"))
    }

    fn set_state_json(&mut self, domain: &str, patch_json: &str) -> Result<(), String> {
        let trimmed = domain.trim();
        let slot = self.domains.get_mut(trimmed).ok_or_else(|| format!("unknown state domain: {trimmed}"))?;
        let patch: Value = serde_json::from_str(patch_json).map_err(|e| format!("invalid patch JSON for {trimmed}: {e}"))?;
        if !patch.is_object() {
            return Err(format!("patch JSON for {trimmed} must be an object"));
        }
        deep_merge(slot, &patch);
        self.push_log(LogLevel::Info, format!("patched state domain '{trimmed}'"));
        Ok(())
    }

    fn set_time_scale(&mut self, time_scale: f64) -> Result<(), String> {
        if !time_scale.is_finite() || !(0.25..=4.0).contains(&time_scale) {
            return Err(format!("time_scale ({time_scale}) must be within [0.25, 4.0]"));
        }
        self.time_scale = time_scale;
        self.push_log(LogLevel::Info, format!("time_scale -> {time_scale:.2}x"));
        Ok(())
    }

    fn time_scale(&self) -> f64 {
        self.time_scale
    }

    fn capabilities(&self) -> (LiveEditCapabilities, RuntimeControlCapabilities) {
        (LiveEditCapabilities { set_component_json: true, reload_asset: true, trigger_feedback_cue: true, list_subsystems: true, select_subsystem: true }, RuntimeControlCapabilities::all_enabled())
    }
}
