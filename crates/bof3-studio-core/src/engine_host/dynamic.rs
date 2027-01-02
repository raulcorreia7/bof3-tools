// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Optional dynamic loader for `libengine_editor_ffi.so` (`sdk/editor_ffi.h` ABI v1).
//!
//! Enabled behind `--features editor-ffi` on Unix targets so the default build carries zero
//! `unsafe` code and zero mandatory C++ dependencies.

use std::path::Path;

use super::abi::PlayMode;
#[cfg(all(feature = "editor-ffi", unix))]
use super::abi::{EditorHostConfigC, EngineHost, HostInputState, HostMetrics, LiveEditCapabilities, LogEntry, LogLevel, RuntimeControlCapabilities};
use crate::{Error, Result};
#[cfg(all(feature = "editor-ffi", unix))]
use bof3_openbof_ffi::editor_host::{DynamicEditorLibrary, ENGINE_EDITOR_PLAY_PAUSED, ENGINE_EDITOR_PLAY_RUNNING, ENGINE_EDITOR_PLAY_STOPPED, EngineEditorConfig};

/// Optional dynamic loader for `libengine_editor_ffi.so` (C11 `engine_editor_*` ABI v1).
pub struct Dynamic {
    mode: PlayMode,
    #[cfg(all(feature = "editor-ffi", unix))]
    time_scale: f64,
    #[cfg(all(feature = "editor-ffi", unix))]
    hot_reload_count: u32,
    #[cfg(all(feature = "editor-ffi", unix))]
    lib: DynamicEditorLibrary,
}

impl Dynamic {
    /// Loads `libengine_editor_ffi.so` with default standalone configuration (`320x240`).
    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn load(path: &Path) -> Result<Self> {
        Self::load_with_config(path, &EditorHostConfigC::headless(320, 240))
    }

    /// Loads `libengine_editor_ffi.so` and creates a standalone editor session.
    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn load_with_config(path: &Path, config: &EditorHostConfigC) -> Result<Self> {
        let mapped = EngineEditorConfig {
            abi_version: config.abi_version,
            struct_size: core::mem::size_of::<EngineEditorConfig>() as u32,
            pack_path: config.pack_path,
            game_module_path: config.game_module_path,
            fixed_dt: config.fixed_dt,
            rewind_capacity: config.rewind_capacity,
            viewport_width: config.viewport_width,
            viewport_height: config.viewport_height,
            rng_seed: config.rng_seed,
        };
        let lib = DynamicEditorLibrary::load_with_config(path, &mapped)?;
        Ok(Self { mode: PlayMode::Stopped, time_scale: 1.0, hot_reload_count: 0, lib })
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn live_edit_capabilities(&self) -> LiveEditCapabilities {
        LiveEditCapabilities { set_component_json: true, reload_asset: true, trigger_feedback_cue: false, list_subsystems: true, select_subsystem: false }
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn runtime_control_capabilities(&self) -> RuntimeControlCapabilities {
        RuntimeControlCapabilities { exec_script: true, spawn_entity: false, destroy_entity: false, load_scene: false, get_state_json: true, set_state_json: true, set_time_scale: false }
    }

    #[cfg(not(all(feature = "editor-ffi", unix)))]
    pub fn load(path: &Path) -> Result<Self> {
        Err(Error::EngineHost(format!("dynamic engine_editor loading ({}) requires building with --features editor-ffi on Unix", path.display())))
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    pub fn has_render_rgba(&self) -> bool {
        self.lib.has_render_rgba()
    }

    pub fn mode(&self) -> PlayMode {
        self.mode
    }
}

#[cfg(all(feature = "editor-ffi", unix))]
impl EngineHost for Dynamic {
    fn mode(&self) -> PlayMode {
        if let Ok(tl) = self.lib.get_timeline() {
            return match tl.play_state {
                ENGINE_EDITOR_PLAY_RUNNING => PlayMode::Playing,
                ENGINE_EDITOR_PLAY_PAUSED => PlayMode::Paused,
                _ => PlayMode::Stopped,
            };
        }
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode> {
        let state = match mode {
            PlayMode::Stopped => ENGINE_EDITOR_PLAY_STOPPED,
            PlayMode::Paused => ENGINE_EDITOR_PLAY_PAUSED,
            PlayMode::Playing => ENGINE_EDITOR_PLAY_RUNNING,
        };
        self.lib.set_play_state(state)?;
        self.mode = mode;
        Ok(mode)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<()> {
        let ticks = ((dt_seconds * 60.0 * self.time_scale).round() as u32).max(1);
        Ok(self.lib.step_ticks(ticks)?)
    }

    fn step_frame(&mut self) -> Result<()> {
        self.lib.set_play_state(ENGINE_EDITOR_PLAY_PAUSED)?;
        self.lib.step_ticks(1)?;
        self.mode = PlayMode::Paused;
        Ok(())
    }

    fn hot_reload(&mut self) -> Result<()> {
        self.lib.commit_prototypes()?;
        self.hot_reload_count = self.hot_reload_count.saturating_add(1);
        Ok(())
    }

    fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<()> {
        if self.lib.has_render_rgba() {
            return Ok(self.lib.render_rgba(width, height, out_rgba)?);
        }
        // Deterministic fallback frame when `libengine_editor_ffi.so` is headless without RGBA readback.
        let tick = self.lib.get_timeline().map(|t| t.current_tick).unwrap_or(0);
        for (idx, px) in out_rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (idx as u32) % width.max(1);
            let y = (idx as u32) / width.max(1);
            px[0] = ((x.wrapping_add(tick as u32)) & 0x3F) as u8 + 16;
            px[1] = ((y & 0x3F) as u8) + 24;
            px[2] = 48;
            px[3] = 255;
        }
        Ok(())
    }

    fn set_input(&mut self, _input: HostInputState) {}

    fn exec_command(&mut self, command: &str) -> Result<String> {
        Ok(self.lib.exec_command(command)?)
    }

    fn list_entities_json(&self) -> Result<String> {
        Ok(self.lib.list_prototypes_json()?)
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String> {
        Ok(self.lib.query_domain_json(&format!("entity:{entity_id}"))?)
    }

    fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<()> {
        self.lib.stage_patch_prototype_json("entity", &entity_id.to_string(), json)?;
        Ok(self.lib.commit_prototypes()?)
    }

    fn poll_metrics(&self) -> HostMetrics {
        let mut out = HostMetrics::new();
        if let Ok(tl) = self.lib.get_timeline() {
            out.frame_index = tl.current_tick;
            out.heap_bytes = tl.compressed_bytes;
            out.frame_time_ms = 16.6667;
            out.fps = 60.0;
        }
        out.hot_reload_count = self.hot_reload_count;
        out
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        if let Ok(err) = self.lib.luau_take_rule_error()
            && !err.trim().is_empty()
        {
            out.push(LogEntry { level: LogLevel::Error, message: err });
        }
    }

    fn set_component_json(&mut self, entity_id: u64, component_name: &str, component_json: &str) -> Result<()> {
        self.lib.stage_patch_prototype_json(component_name, &entity_id.to_string(), component_json)?;
        Ok(self.lib.commit_prototypes()?)
    }

    fn reload_asset(&mut self, logical_path: &str) -> Result<()> {
        self.lib.cook_recook(logical_path)?;
        self.hot_reload_count = self.hot_reload_count.saturating_add(1);
        Ok(())
    }

    fn trigger_feedback_cue(&mut self, cue_name: &str, _intensity: f32, _duration_ms: u32) -> Result<()> {
        self.lib.exec_command(&format!("cue {cue_name}")).map(|_| ()).map_err(Error::from)
    }

    fn list_subsystems_json(&self) -> Result<String> {
        Ok(self.lib.cook_inspect_json()?)
    }

    fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<()> {
        self.lib.exec_command(&format!("subsystem {kind} {backend_name}")).map(|_| ()).map_err(Error::from)
    }

    fn exec_script(&mut self, luau_source: &str) -> Result<String> {
        self.lib.luau_eval("studio", "console.luau", luau_source)?;
        Ok(r#"{"ok":true}"#.to_string())
    }

    fn spawn_entity(&mut self, prefab_json: &str) -> Result<u64> {
        let reply = self.lib.exec_command(&format!("spawn {prefab_json}"))?;
        reply.trim().parse::<u64>().map_err(|_| Error::EngineHost(format!("unexpected spawn reply: {reply}")))
    }

    fn destroy_entity(&mut self, entity_id: u64) -> Result<()> {
        self.lib.exec_command(&format!("destroy {entity_id}")).map(|_| ()).map_err(Error::from)
    }

    fn load_scene(&mut self, scene_spec_json: &str) -> Result<()> {
        self.lib.exec_command(&format!("scene {scene_spec_json}")).map(|_| ()).map_err(Error::from)
    }

    fn get_state_json(&self, domain: &str) -> Result<String> {
        Ok(self.lib.query_domain_json(domain)?)
    }

    fn set_state_json(&mut self, domain: &str, patch_json: &str) -> Result<()> {
        self.lib.stage_patch_prototype_json(domain, "default", patch_json)?;
        Ok(self.lib.commit_prototypes()?)
    }

    fn set_time_scale(&mut self, time_scale: f64) -> Result<()> {
        if !time_scale.is_finite() || !(0.25..=4.0).contains(&time_scale) {
            return Err(Error::Invalid(format!("time_scale ({time_scale}) must be within [0.25, 4.0]")));
        }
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
