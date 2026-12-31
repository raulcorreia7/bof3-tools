//! C11 `engine_editor` ABI v1 contract, POD structs, and `EngineHost` trait seam.

use serde::{Deserialize, Serialize};

/// Version of the C11 `engine_editor` dynamic library ABI (`sdk/editor_ffi.h`).
pub const EDITOR_HOST_ABI_VERSION: u32 = 1;

/// Exact C11 symbol table exported by `libengine_editor_ffi.so` (ABI v1, 30 symbols).
pub const EDITOR_HOST_SYMBOLS: [&str; 30] = [
    "engine_editor_abi_version",
    "engine_editor_last_error",
    "engine_editor_attach",
    "engine_editor_create_standalone",
    "engine_editor_detach",
    "engine_editor_destroy",
    "engine_editor_host_handle",
    "engine_editor_set_play_state",
    "engine_editor_step_ticks",
    "engine_editor_rewind_to_tick",
    "engine_editor_step_back",
    "engine_editor_get_timeline",
    "engine_editor_list_prototypes_json",
    "engine_editor_stage_patch_prototype_json",
    "engine_editor_commit_prototypes",
    "engine_editor_export_prototypes_toml",
    "engine_editor_vfs_list_json",
    "engine_editor_vfs_read",
    "engine_editor_vfs_put_override",
    "engine_editor_vfs_clear_override",
    "engine_editor_export_override_pack",
    "engine_editor_get_camera",
    "engine_editor_set_camera_override",
    "engine_editor_query_domain_json",
    "engine_editor_exec_command",
    "engine_editor_luau_eval",
    "engine_editor_luau_reload_mod",
    "engine_editor_luau_take_rule_error",
    "engine_editor_cook_inspect_json",
    "engine_editor_cook_recook",
];

/// Supported runtime state domain names exposed by `EngineHost::get_state_json` / `set_state_json`.
pub const ENGINE_STATE_DOMAINS: [&str; 12] = ["party", "battle", "inventory", "scaling", "atmosphere", "flags", "dialogue", "shop", "encounters", "camera", "audio", "locale"];

/// Availability flags for live-edit capabilities.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct LiveEditCapabilities {
    pub set_component_json: bool,
    pub reload_asset: bool,
    pub trigger_feedback_cue: bool,
    pub list_subsystems: bool,
    pub select_subsystem: bool,
}

/// Availability flags for runtime-control capabilities.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct RuntimeControlCapabilities {
    pub exec_script: bool,
    pub spawn_entity: bool,
    pub destroy_entity: bool,
    pub load_scene: bool,
    pub get_state_json: bool,
    pub set_state_json: bool,
    pub set_time_scale: bool,
}

impl RuntimeControlCapabilities {
    pub const fn all_enabled() -> Self {
        Self { exec_script: true, spawn_entity: true, destroy_entity: true, load_scene: true, get_state_json: true, set_state_json: true, set_time_scale: true }
    }
}

/// Exact C11 `engine_editor_config_t` layout (56 bytes on 64-bit).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EditorHostConfigC {
    pub abi_version: u32,
    pub struct_size: u32,
    pub pack_path: *const core::ffi::c_char,
    pub game_module_path: *const core::ffi::c_char,
    pub fixed_dt: f64,
    pub rewind_capacity: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub rng_seed: u64,
}

impl EditorHostConfigC {
    pub const fn headless(width: u32, height: u32) -> Self {
        Self {
            abi_version: EDITOR_HOST_ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            pack_path: core::ptr::null(),
            game_module_path: core::ptr::null(),
            fixed_dt: 1.0 / 60.0,
            rewind_capacity: 120,
            viewport_width: width,
            viewport_height: height,
            rng_seed: 1,
        }
    }
}

/// Explicit play/pause/stop simulation lifecycle FSM.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayMode {
    #[default]
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

impl PlayMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Playing => "Playing",
            Self::Paused => "Paused",
        }
    }

    pub const fn can_transition(self, next: Self) -> bool {
        match (self, next) {
            (Self::Stopped, Self::Stopped | Self::Playing | Self::Paused) => true,
            (Self::Playing, Self::Playing | Self::Paused | Self::Stopped) => true,
            (Self::Paused, Self::Paused | Self::Playing | Self::Stopped) => true,
        }
    }

    pub fn transition_to(&mut self, next: Self) -> Result<Self, String> {
        if !self.can_transition(next) {
            return Err(format!("illegal play mode transition: {:?} -> {:?}", self, next));
        }
        *self = next;
        Ok(next)
    }
}

/// C11-compatible live profiler snapshot (`abi_version = 1`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct HostMetrics {
    pub abi_version: u32,
    pub struct_size: u32,
    pub frame_index: u64,
    pub frame_time_ms: f32,
    pub fps: f32,
    pub draw_calls: u32,
    pub entity_count: u32,
    pub heap_bytes: u64,
    pub hot_reload_count: u32,
    pub reserved: u32,
}

impl HostMetrics {
    pub const fn new() -> Self {
        Self {
            abi_version: EDITOR_HOST_ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            frame_index: 0,
            frame_time_ms: 0.0,
            fps: 0.0,
            draw_calls: 0,
            entity_count: 0,
            heap_bytes: 0,
            hot_reload_count: 0,
            reserved: 0,
        }
    }
}

/// C11-compatible gamepad and stick state injected into the embedded host viewport.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct HostInputState {
    pub buttons_mask: u32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Command,
}

impl LogLevel {
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERR ",
            Self::Command => "CMD ",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
}

/// Narrow swappable seam implemented by dynamic C11 hosts, external Dev-Mode processes, and mocks.
pub trait EngineHost {
    fn mode(&self) -> PlayMode;
    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode, String>;
    fn tick(&mut self, dt_seconds: f64) -> Result<(), String>;
    fn step_frame(&mut self) -> Result<(), String>;
    fn hot_reload(&mut self) -> Result<(), String>;
    /// Renders an RGBA8888 frame into the caller-owned buffer (`width * height * 4` bytes).
    fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String>;
    fn set_input(&mut self, input: HostInputState);
    fn exec_command(&mut self, command: &str) -> Result<String, String>;
    fn list_entities_json(&self) -> Result<String, String>;
    fn get_entity_json(&self, entity_id: u64) -> Result<String, String>;
    fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<(), String>;
    fn poll_metrics(&self) -> HostMetrics;
    fn drain_logs(&mut self, out: &mut Vec<LogEntry>);
    fn set_component_json(&mut self, entity_id: u64, component_name: &str, component_json: &str) -> Result<(), String>;
    fn reload_asset(&mut self, logical_path: &str) -> Result<(), String>;
    fn trigger_feedback_cue(&mut self, cue_name: &str, intensity: f32, duration_ms: u32) -> Result<(), String>;
    fn list_subsystems_json(&self) -> Result<String, String>;
    fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<(), String>;
    fn exec_script(&mut self, luau_source: &str) -> Result<String, String>;
    fn spawn_entity(&mut self, prefab_json: &str) -> Result<u64, String>;
    fn destroy_entity(&mut self, entity_id: u64) -> Result<(), String>;
    fn load_scene(&mut self, scene_spec_json: &str) -> Result<(), String>;
    fn get_state_json(&self, domain: &str) -> Result<String, String>;
    fn set_state_json(&mut self, domain: &str, patch_json: &str) -> Result<(), String>;
    fn set_time_scale(&mut self, time_scale: f64) -> Result<(), String>;
    fn time_scale(&self) -> f64 {
        1.0
    }
    fn capabilities(&self) -> (LiveEditCapabilities, RuntimeControlCapabilities) {
        (LiveEditCapabilities::default(), RuntimeControlCapabilities::default())
    }
}
