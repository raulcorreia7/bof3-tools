//! Optional dynamic loader for a C11 `editor_host` ABI v1 shared library.
//!
//! Enabled behind `--features editor-ffi` on Unix targets so the default build carries zero
//! `unsafe` code and zero mandatory C++ dependencies. Delegates loading and optional `dlsym`
//! resolution for the 5 additive live-edit symbols and 7 additive runtime-control symbols to
//! `bof3-openbof-ffi`.

use std::path::Path;

use super::abi::PlayMode;
#[cfg(all(feature = "editor-ffi", unix))]
use super::abi::{EditorHostConfigC, EngineHost, HostInputState, HostMetrics, LiveEditCapabilities, LogEntry, LogLevel, RuntimeControlCapabilities};
#[cfg(all(feature = "editor-ffi", unix))]
use bof3_openbof_ffi::editor_host::{DynamicEditorLibrary, EDITOR_RELOAD_ALL, OpenbofEditorConfig, OpenbofEditorInput};

/// Optional dynamic loader for a C11 `editor_host` ABI v1 shared library.
pub struct DynamicEditorHost {
    mode: PlayMode,
    #[cfg(all(feature = "editor-ffi", unix))]
    time_scale: f64,
    #[cfg(all(feature = "editor-ffi", unix))]
    lib: DynamicEditorLibrary,
}

impl DynamicEditorHost {
    /// Loads a compatible C11 `editor_host` ABI v1 shared library with default headless config.
    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_with_config(path, &EditorHostConfigC::headless(320, 240))
    }

    /// Loads a compatible C11 `editor_host` ABI v1 shared library and creates a host instance.
    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn load_with_config(path: &Path, config: &EditorHostConfigC) -> Result<Self, String> {
        let mapped = OpenbofEditorConfig {
            abi_version: config.abi_version,
            struct_size: core::mem::size_of::<OpenbofEditorConfig>() as u32,
            width: config.width,
            height: config.height,
            flags: config.flags,
            reserved: config.reserved,
            game_module_path: config.game_module_path,
            shader_dir: config.shader_dir,
            asset_dirs: config.asset_dirs,
            asset_dir_count: config.asset_dir_count,
            mod_dirs: config.mod_dirs,
            mod_dir_count: config.mod_dir_count,
            profile_dir: config.profile_dir,
            fixed_dt_sec: config.fixed_dt_sec,
        };
        let lib = DynamicEditorLibrary::load_with_config(path, &mapped)?;
        Ok(Self { mode: PlayMode::Stopped, time_scale: 1.0, lib })
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn live_edit_capabilities(&self) -> LiveEditCapabilities {
        let caps = self.lib.live_edit_capabilities();
        LiveEditCapabilities {
            set_component_json: caps.set_component_json,
            reload_asset: caps.reload_asset,
            trigger_feedback_cue: caps.trigger_feedback_cue,
            list_subsystems: caps.list_subsystems,
            select_subsystem: caps.select_subsystem,
        }
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn runtime_control_capabilities(&self) -> RuntimeControlCapabilities {
        let caps = self.lib.runtime_control_capabilities();
        RuntimeControlCapabilities {
            exec_script: caps.exec_script,
            spawn_entity: caps.spawn_entity,
            destroy_entity: caps.destroy_entity,
            load_scene: caps.load_scene,
            get_state_json: caps.get_state_json,
            set_state_json: caps.set_state_json,
            set_time_scale: caps.set_time_scale,
        }
    }

    #[cfg(not(all(feature = "editor-ffi", unix)))]
    pub fn load(path: &Path) -> Result<Self, String> {
        Err(format!("dynamic editor_host loading ({}) requires building with --features editor-ffi on Unix", path.display()))
    }

    pub fn mode(&self) -> PlayMode {
        self.mode
    }
}

#[cfg(all(feature = "editor-ffi", unix))]
impl EngineHost for DynamicEditorHost {
    fn mode(&self) -> PlayMode {
        if let Ok(raw_mode) = self.lib.get_mode_raw() {
            return match raw_mode {
                1 => PlayMode::Playing,
                2 | 3 => PlayMode::Paused,
                _ => PlayMode::Stopped,
            };
        }
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode, String> {
        self.lib.set_mode_raw(mode as u32)?;
        self.mode = mode;
        Ok(mode)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<(), String> {
        self.lib.tick(dt_seconds)
    }

    fn step_frame(&mut self) -> Result<(), String> {
        self.lib.step_frame()?;
        self.mode = PlayMode::Paused;
        Ok(())
    }

    fn hot_reload(&mut self) -> Result<(), String> {
        self.lib.hot_reload(EDITOR_RELOAD_ALL)
    }

    fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String> {
        self.lib.render_rgba(width, height, out_rgba)
    }

    fn set_input(&mut self, input: HostInputState) {
        let raw = OpenbofEditorInput { held_mask: input.buttons_mask, pressed_mask: 0, move_x: input.left_x, move_y: input.left_y };
        self.lib.set_input(&raw);
    }

    fn exec_command(&mut self, command: &str) -> Result<String, String> {
        self.lib.exec_command(command)
    }

    fn list_entities_json(&self) -> Result<String, String> {
        self.lib.list_entities_json()
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String, String> {
        self.lib.get_entity_json(entity_id)
    }

    fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<(), String> {
        self.lib.set_entity_json(entity_id, json)
    }

    fn poll_metrics(&self) -> HostMetrics {
        let mut out = HostMetrics::new();
        if let Ok(raw) = self.lib.poll_metrics() {
            out.frame_index = raw.tick_count;
            out.frame_time_ms = raw.frame_time_ms as f32;
            out.fps = if raw.frame_time_ms > 0.0 { (1000.0 / raw.frame_time_ms) as f32 } else { 0.0 };
            out.entity_count = raw.entity_count as u32;
            out.heap_bytes = raw.memory_bytes;
            out.hot_reload_count = raw.hot_reload_count as u32;
        }
        out
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        if let Ok(text) = self.lib.drain_logs() {
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                out.push(LogEntry { level: LogLevel::Info, message: line.to_string() });
            }
        }
    }

    fn set_component_json(&mut self, entity_id: u64, component_name: &str, component_json: &str) -> Result<(), String> {
        self.lib.set_component_json(entity_id, component_name, component_json)
    }

    fn reload_asset(&mut self, logical_path: &str) -> Result<(), String> {
        self.lib.reload_asset(logical_path)
    }

    fn trigger_feedback_cue(&mut self, cue_name: &str, intensity: f32, duration_ms: u32) -> Result<(), String> {
        self.lib.trigger_feedback_cue(cue_name, intensity, duration_ms)
    }

    fn list_subsystems_json(&self) -> Result<String, String> {
        self.lib.list_subsystems_json()
    }

    fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<(), String> {
        self.lib.select_subsystem(kind, backend_name)
    }

    fn exec_script(&mut self, luau_source: &str) -> Result<String, String> {
        self.lib.exec_script(luau_source)
    }

    fn spawn_entity(&mut self, prefab_json: &str) -> Result<u64, String> {
        self.lib.spawn_entity(prefab_json)
    }

    fn destroy_entity(&mut self, entity_id: u64) -> Result<(), String> {
        self.lib.destroy_entity(entity_id)
    }

    fn load_scene(&mut self, scene_spec_json: &str) -> Result<(), String> {
        self.lib.load_scene(scene_spec_json)
    }

    fn get_state_json(&self, domain: &str) -> Result<String, String> {
        self.lib.get_state_json(domain)
    }

    fn set_state_json(&mut self, domain: &str, patch_json: &str) -> Result<(), String> {
        self.lib.set_state_json(domain, patch_json)
    }

    fn set_time_scale(&mut self, time_scale: f64) -> Result<(), String> {
        if !time_scale.is_finite() || !(0.25..=4.0).contains(&time_scale) {
            return Err(format!("time_scale ({time_scale}) must be within [0.25, 4.0]"));
        }
        self.lib.set_time_scale(time_scale)?;
        self.time_scale = time_scale;
        Ok(())
    }

    fn time_scale(&self) -> f64 {
        self.time_scale
    }

    fn capabilities(&self) -> (LiveEditCapabilities, RuntimeControlCapabilities) {
        (self.live_edit_capabilities(), self.runtime_control_capabilities())
    }
}
