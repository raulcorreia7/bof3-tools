//! Narrow `EngineHost` seam enabling Unity-style integrated player and editor execution.
//!
//! Provides:
//! 1. The exact C11 `editor_host` ABI v1 contract (`openbof_editor_*`) and optional dynamic loader
//!    behind `--features editor-ffi` (zero mandatory C++ dependency).
//! 2. `ExternalDevProcessHost` for launching and hot-reload syncing an external Dev-Mode process.
//! 3. `MockEngineHost` for deterministic 100% offline unit tests, live RGBA viewport preview,
//!    input injection, JSON hierarchy/inspector round-trips, and DevConsole command streaming.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::pack::{PackOptions, SyncReport, sync_to_dev_mods_dir};
use crate::studio::layers::LayerStack;
use crate::workspace::Workspace;

/// Version of the sibling C11 `editor_host` dynamic library ABI.
pub const EDITOR_HOST_ABI_VERSION: u32 = 1;

/// Exact C11 symbol table exported by compatible dynamic editor host shared libraries (ABI v1).
pub const EDITOR_HOST_SYMBOLS: [&str; 16] = [
    "openbof_editor_abi_version",
    "openbof_editor_create",
    "openbof_editor_destroy",
    "openbof_editor_set_mode",
    "openbof_editor_get_mode",
    "openbof_editor_tick",
    "openbof_editor_step_frame",
    "openbof_editor_hot_reload",
    "openbof_editor_render_rgba",
    "openbof_editor_set_input",
    "openbof_editor_exec_command",
    "openbof_editor_list_entities_json",
    "openbof_editor_get_entity_json",
    "openbof_editor_set_entity_json",
    "openbof_editor_poll_metrics",
    "openbof_editor_drain_logs",
];

/// Exact C11 `openbof_editor_config_t` layout (88 bytes on 64-bit).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EditorHostConfigC {
    pub abi_version: u32,
    pub struct_size: u32,
    pub width: u32,
    pub height: u32,
    pub flags: u32,
    pub reserved: u32,
    pub game_module_path: *const core::ffi::c_char,
    pub shader_dir: *const core::ffi::c_char,
    pub asset_dirs: *const *const core::ffi::c_char,
    pub asset_dir_count: usize,
    pub mod_dirs: *const *const core::ffi::c_char,
    pub mod_dir_count: usize,
    pub profile_dir: *const core::ffi::c_char,
    pub fixed_dt_sec: f64,
}

impl EditorHostConfigC {
    pub const fn headless(width: u32, height: u32) -> Self {
        Self {
            abi_version: EDITOR_HOST_ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            width,
            height,
            flags: 1u32 << 1, // OPENBOF_EDITOR_CONFIG_FLAG_HEADLESS
            reserved: 0,
            game_module_path: core::ptr::null(),
            shader_dir: core::ptr::null(),
            asset_dirs: core::ptr::null(),
            asset_dir_count: 0,
            mod_dirs: core::ptr::null(),
            mod_dir_count: 0,
            profile_dir: core::ptr::null(),
            fixed_dt_sec: 1.0 / 60.0,
        }
    }
}

/// Exact C11 `openbof_editor_input_t` layout (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorHostInputC {
    pub held_mask: u32,
    pub pressed_mask: u32,
    pub move_x: f32,
    pub move_y: f32,
}

/// Exact C11 `openbof_editor_metrics_t` layout (72 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorHostMetricsC {
    pub frame_time_ms: f64,
    pub avg_frame_time_ms: f64,
    pub tick_count: u64,
    pub entity_count: u64,
    pub memory_bytes: u64,
    pub hot_reload_count: u64,
    pub game_reload_generation: u64,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub mode: u32,
    pub reserved: u32,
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
}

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
        Self { mode: PlayMode::Stopped, input: HostInputState::default(), metrics, entities, next_entity_id: 4, logs: VecDeque::with_capacity(64), max_logs: 512, cursor_x: 0.5, cursor_y: 0.5 }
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
}

/// Launches an external Dev-Mode executable and hot-reloads by syncing layered mod outputs.
pub struct ExternalDevProcessHost {
    executable: PathBuf,
    extra_args: Vec<String>,
    workspace_root: PathBuf,
    mods_root: PathBuf,
    options: PackOptions,
    child: Option<Child>,
    mode: PlayMode,
    metrics: HostMetrics,
    logs: VecDeque<LogEntry>,
}

impl ExternalDevProcessHost {
    pub fn new(executable: PathBuf, extra_args: Vec<String>, workspace_root: PathBuf, mods_root: PathBuf, options: PackOptions) -> Self {
        Self { executable, extra_args, workspace_root, mods_root, options, child: None, mode: PlayMode::Stopped, metrics: HostMetrics::new(), logs: VecDeque::with_capacity(64) }
    }

    pub fn sync_layers(&mut self, ws: &Workspace, stack: &LayerStack) -> Result<SyncReport, String> {
        let report = sync_to_dev_mods_dir(ws, stack, &self.mods_root, &self.options)?;
        self.metrics.hot_reload_count = self.metrics.hot_reload_count.saturating_add(1);
        self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("synced {} files ({} stale removed) to {}", report.written_files, report.removed_stale_files, report.target_dir) });
        Ok(report)
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ExternalDevProcessHost {
    fn drop(&mut self) {
        self.stop_child();
    }
}

impl EngineHost for ExternalDevProcessHost {
    fn mode(&self) -> PlayMode {
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode, String> {
        let next = self.mode.transition_to(mode)?;
        match next {
            PlayMode::Playing if self.child.is_none() => {
                let child =
                    Command::new(&self.executable).args(&self.extra_args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("spawn {}: {e}", self.executable.display()))?;
                self.child = Some(child);
                self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("started external dev host: {}", self.executable.display()) });
            }
            PlayMode::Stopped => {
                self.stop_child();
            }
            _ => {}
        }
        Ok(next)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<(), String> {
        if let Some(child) = self.child.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            self.child = None;
            self.mode = PlayMode::Stopped;
            self.logs.push_back(LogEntry { level: LogLevel::Warn, message: format!("external dev host exited: {status}") });
        }
        if self.mode == PlayMode::Playing {
            self.metrics.frame_index = self.metrics.frame_index.saturating_add(1);
            self.metrics.frame_time_ms = (dt_seconds as f32) * 1000.0;
        }
        Ok(())
    }

    fn step_frame(&mut self) -> Result<(), String> {
        Err("single-frame stepping requires an in-process editor_host library".to_string())
    }

    fn hot_reload(&mut self) -> Result<(), String> {
        let ws = Workspace::open_or_create(&self.workspace_root)?;
        let stack = LayerStack::load_from_workspace(&ws)?;
        let _ = self.sync_layers(&ws, &stack)?;
        Ok(())
    }

    fn render_rgba(&mut self, _width: u32, _height: u32, _out_rgba: &mut [u8]) -> Result<(), String> {
        Err("external dev process renders in its own OS window".to_string())
    }

    fn set_input(&mut self, _input: HostInputState) {}

    fn exec_command(&mut self, command: &str) -> Result<String, String> {
        if command.trim() == "reload" {
            self.hot_reload()?;
            return Ok(format!("hot-reload sync #{}", self.metrics.hot_reload_count));
        }
        Err("external dev process only supports 'reload' over this adapter".to_string())
    }

    fn list_entities_json(&self) -> Result<String, String> {
        Ok("[]".to_string())
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String, String> {
        Err(format!("entity inspection unavailable for external process (id {entity_id})"))
    }

    fn set_entity_json(&mut self, entity_id: u64, _json: &str) -> Result<(), String> {
        Err(format!("entity mutation unavailable for external process (id {entity_id})"))
    }

    fn poll_metrics(&self) -> HostMetrics {
        self.metrics
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        out.extend(self.logs.drain(..));
    }
}

#[cfg(all(feature = "editor-ffi", unix))]
struct EditorHostVTable {
    abi_version: unsafe extern "C" fn() -> u32,
    create: unsafe extern "C" fn(*const EditorHostConfigC, *mut *mut core::ffi::c_void) -> i32,
    destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
    set_mode: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    get_mode: unsafe extern "C" fn(*const core::ffi::c_void, *mut u32) -> i32,
    tick: unsafe extern "C" fn(*mut core::ffi::c_void, f64) -> i32,
    step_frame: unsafe extern "C" fn(*mut core::ffi::c_void) -> i32,
    hot_reload: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    render_rgba: unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, usize, *mut u32, *mut u32) -> i32,
    set_input: unsafe extern "C" fn(*mut core::ffi::c_void, *const EditorHostInputC) -> i32,
    exec_command: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    list_entities_json: unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    get_entity_json: unsafe extern "C" fn(*const core::ffi::c_void, u64, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    set_entity_json: unsafe extern "C" fn(*mut core::ffi::c_void, u64, *const core::ffi::c_char) -> i32,
    poll_metrics: unsafe extern "C" fn(*const core::ffi::c_void, *mut EditorHostMetricsC) -> i32,
    drain_logs: unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
}

#[cfg(all(feature = "editor-ffi", unix))]
const EDITOR_STATUS_OK: i32 = 0;

#[cfg(all(feature = "editor-ffi", unix))]
const EDITOR_RELOAD_ALL: u32 = 0x0F;

#[cfg(all(feature = "editor-ffi", unix))]
fn read_c_query_string(mut call: impl FnMut(*mut core::ffi::c_char, usize, *mut usize) -> i32, op: &str) -> Result<String, String> {
    let mut needed: usize = 0;
    let rc = call(core::ptr::null_mut(), 0, &mut needed);
    if rc != EDITOR_STATUS_OK {
        return Err(format!("{op} query failed with status {rc}"));
    }
    if needed == 0 {
        return Ok(String::new());
    }
    let mut buf = vec![0u8; needed];
    let mut written: usize = 0;
    let rc = call(buf.as_mut_ptr().cast(), buf.len(), &mut written);
    if rc != EDITOR_STATUS_OK {
        return Err(format!("{op} read failed with status {rc}"));
    }
    if let Some(nul) = buf.iter().position(|&b| b == 0) {
        buf.truncate(nul);
    }
    String::from_utf8(buf).map_err(|_| format!("{op} returned invalid UTF-8"))
}

/// Optional dynamic loader for a C11 `editor_host` ABI v1 shared library.
pub struct DynamicEditorHost {
    mode: PlayMode,
    #[cfg(all(feature = "editor-ffi", unix))]
    lib_handle: *mut core::ffi::c_void,
    #[cfg(all(feature = "editor-ffi", unix))]
    host_ptr: *mut core::ffi::c_void,
    #[cfg(all(feature = "editor-ffi", unix))]
    vt: Option<EditorHostVTable>,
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
        use std::ffi::{CString, c_char, c_void};
        const RTLD_NOW: i32 = 2;

        unsafe extern "C" {
            fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
            fn dlclose(handle: *mut c_void) -> i32;
        }

        let c_path = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "invalid library path".to_string())?;
        // SAFETY: `c_path` is a valid NUL-terminated string; handle is closed on error or in Drop.
        let lib_handle = unsafe { dlopen(c_path.as_ptr(), RTLD_NOW) };
        if lib_handle.is_null() {
            return Err(format!("failed to load editor host library: {}", path.display()));
        }

        let resolve = |sym: &str| -> Result<*mut c_void, String> {
            let c_sym = CString::new(sym).map_err(|_| format!("invalid symbol: {sym}"))?;
            // SAFETY: `lib_handle` is valid and `c_sym` is NUL-terminated.
            let ptr = unsafe { dlsym(lib_handle, c_sym.as_ptr()) };
            if ptr.is_null() {
                // SAFETY: closes the handle acquired above before returning error.
                unsafe {
                    let _ = dlclose(lib_handle);
                }
                return Err(format!("editor host library missing required ABI v1 symbol: {sym}"));
            }
            Ok(ptr)
        };

        // SAFETY: each resolved symbol matches its exact C11 declaration in openbof/editor_host.h.
        let vt = unsafe {
            EditorHostVTable {
                abi_version: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> u32>(resolve("openbof_editor_abi_version")?),
                create: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const EditorHostConfigC, *mut *mut c_void) -> i32>(resolve("openbof_editor_create")?),
                destroy: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void)>(resolve("openbof_editor_destroy")?),
                set_mode: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve("openbof_editor_set_mode")?),
                get_mode: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut u32) -> i32>(resolve("openbof_editor_get_mode")?),
                tick: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, f64) -> i32>(resolve("openbof_editor_tick")?),
                step_frame: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void) -> i32>(resolve("openbof_editor_step_frame")?),
                hot_reload: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve("openbof_editor_hot_reload")?),
                render_rgba: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut u8, usize, *mut u32, *mut u32) -> i32>(resolve("openbof_editor_render_rgba")?),
                set_input: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const EditorHostInputC) -> i32>(resolve("openbof_editor_set_input")?),
                exec_command: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(resolve("openbof_editor_exec_command")?),
                list_entities_json: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve("openbof_editor_list_entities_json")?),
                get_entity_json: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, u64, *mut c_char, usize, *mut usize) -> i32>(resolve("openbof_editor_get_entity_json")?),
                set_entity_json: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u64, *const c_char) -> i32>(resolve("openbof_editor_set_entity_json")?),
                poll_metrics: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut EditorHostMetricsC) -> i32>(resolve("openbof_editor_poll_metrics")?),
                drain_logs: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut c_char, usize, *mut usize) -> i32>(resolve("openbof_editor_drain_logs")?),
            }
        };

        // SAFETY: `abi_version` was just resolved from the loaded library.
        let found_abi = unsafe { (vt.abi_version)() };
        if found_abi != EDITOR_HOST_ABI_VERSION {
            // SAFETY: closes handle on ABI mismatch.
            unsafe {
                let _ = dlclose(lib_handle);
            }
            return Err(format!("editor host ABI version mismatch: expected {EDITOR_HOST_ABI_VERSION}, got {found_abi}"));
        }

        let mut host_ptr: *mut c_void = core::ptr::null_mut();
        // SAFETY: `config` and `host_ptr` point to valid initialized stack storage.
        let rc = unsafe { (vt.create)(config, &mut host_ptr) };
        if rc != EDITOR_STATUS_OK || host_ptr.is_null() {
            // SAFETY: closes handle when creation fails.
            unsafe {
                let _ = dlclose(lib_handle);
            }
            return Err(format!("openbof_editor_create failed with status {rc}"));
        }
        Ok(Self { mode: PlayMode::Stopped, lib_handle, host_ptr, vt: Some(vt) })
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
        if let Some(vt) = &self.vt {
            let mut raw_mode = 0u32;
            // SAFETY: `host_ptr` and `raw_mode` are valid.
            if unsafe { (vt.get_mode)(self.host_ptr, &mut raw_mode) } == EDITOR_STATUS_OK {
                return match raw_mode {
                    1 => PlayMode::Playing,
                    2 | 3 => PlayMode::Paused,
                    _ => PlayMode::Stopped,
                };
            }
        }
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid for the lifetime of `self`.
        let rc = unsafe { (vt.set_mode)(self.host_ptr, mode as u32) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_mode({mode:?}) failed with status {rc}"));
        }
        self.mode = mode;
        Ok(mode)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid for the lifetime of `self`.
        let rc = unsafe { (vt.tick)(self.host_ptr, dt_seconds) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_tick failed with status {rc}"));
        }
        Ok(())
    }

    fn step_frame(&mut self) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid for the lifetime of `self`.
        let rc = unsafe { (vt.step_frame)(self.host_ptr) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_step_frame failed with status {rc}"));
        }
        self.mode = PlayMode::Paused;
        Ok(())
    }

    fn hot_reload(&mut self) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid for the lifetime of `self`.
        let rc = unsafe { (vt.hot_reload)(self.host_ptr, EDITOR_RELOAD_ALL) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_hot_reload failed with status {rc}"));
        }
        Ok(())
    }

    fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let mut out_w = width;
        let mut out_h = height;
        // SAFETY: `host_ptr` and `out_rgba` are valid for `out_rgba.len()` bytes.
        let rc = unsafe { (vt.render_rgba)(self.host_ptr, out_rgba.as_mut_ptr(), out_rgba.len(), &mut out_w, &mut out_h) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_render_rgba failed with status {rc} (viewport {out_w}x{out_h})"));
        }
        Ok(())
    }

    fn set_input(&mut self, input: HostInputState) {
        if let Some(vt) = &self.vt {
            let raw = EditorHostInputC { held_mask: input.buttons_mask, pressed_mask: 0, move_x: input.left_x, move_y: input.left_y };
            // SAFETY: `host_ptr` and `raw` are valid.
            let _ = unsafe { (vt.set_input)(self.host_ptr, &raw) };
        }
    }

    fn exec_command(&mut self, command: &str) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let c_cmd = std::ffi::CString::new(command).map_err(|_| "invalid console command".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.exec_command;
        // SAFETY: `host_ptr` and `c_cmd` remain live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, c_cmd.as_ptr(), buf, cap, written) }, "openbof_editor_exec_command")
    }

    fn list_entities_json(&self) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.list_entities_json;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, buf, cap, written) }, "openbof_editor_list_entities_json")
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.get_entity_json;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, entity_id, buf, cap, written) }, "openbof_editor_get_entity_json")
    }

    fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let c_json = std::ffi::CString::new(json).map_err(|_| "invalid entity JSON".to_string())?;
        // SAFETY: `host_ptr` and `c_json` are valid.
        let rc = unsafe { (vt.set_entity_json)(self.host_ptr, entity_id, c_json.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_entity_json failed with status {rc}"));
        }
        Ok(())
    }

    fn poll_metrics(&self) -> HostMetrics {
        let mut out = HostMetrics::new();
        if let Some(vt) = &self.vt {
            let mut raw = EditorHostMetricsC::default();
            // SAFETY: `host_ptr` and `raw` are valid.
            if unsafe { (vt.poll_metrics)(self.host_ptr, &mut raw) } == EDITOR_STATUS_OK {
                out.frame_index = raw.tick_count;
                out.frame_time_ms = raw.frame_time_ms as f32;
                out.fps = if raw.frame_time_ms > 0.0 { (1000.0 / raw.frame_time_ms) as f32 } else { 0.0 };
                out.entity_count = raw.entity_count as u32;
                out.heap_bytes = raw.memory_bytes;
                out.hot_reload_count = raw.hot_reload_count as u32;
            }
        }
        out
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        let Some(vt) = &self.vt else { return };
        let host_ptr = self.host_ptr;
        let func = vt.drain_logs;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        if let Ok(text) = read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, buf, cap, written) }, "openbof_editor_drain_logs") {
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                out.push(LogEntry { level: LogLevel::Info, message: line.to_string() });
            }
        }
    }
}

#[cfg(all(feature = "editor-ffi", unix))]
impl Drop for DynamicEditorHost {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn dlclose(handle: *mut core::ffi::c_void) -> i32;
        }
        if let Some(vt) = self.vt.take()
            && !self.host_ptr.is_null()
        {
            // SAFETY: `host_ptr` came from `openbof_editor_create` in the still-loaded library.
            unsafe { (vt.destroy)(self.host_ptr) };
            self.host_ptr = core::ptr::null_mut();
        }
        if !self.lib_handle.is_null() {
            // SAFETY: `lib_handle` was opened by `dlopen` in `load`.
            unsafe {
                let _ = dlclose(self.lib_handle);
            }
            self.lib_handle = core::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn editor_host_abi_contract_has_exact_16_symbols_and_layout() {
        assert_eq!(EDITOR_HOST_ABI_VERSION, 1);
        assert_eq!(EDITOR_HOST_SYMBOLS.len(), 16);
        assert!(EDITOR_HOST_SYMBOLS.contains(&"openbof_editor_abi_version"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"openbof_editor_get_mode"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"openbof_editor_create"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"openbof_editor_render_rgba"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"openbof_editor_drain_logs"));

        assert_eq!(std::mem::size_of::<EditorHostInputC>(), 16);
        assert_eq!(std::mem::size_of::<EditorHostMetricsC>(), 72);
        assert_eq!(std::mem::offset_of!(EditorHostMetricsC, tick_count), 16);
        assert_eq!(std::mem::offset_of!(EditorHostMetricsC, mode), 64);
        assert_eq!(std::mem::offset_of!(EditorHostConfigC, abi_version), 0);
        assert_eq!(std::mem::offset_of!(EditorHostConfigC, struct_size), 4);
        assert_eq!(std::mem::offset_of!(EditorHostConfigC, width), 8);
        assert_eq!(std::mem::offset_of!(EditorHostConfigC, height), 12);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<EditorHostConfigC>(), 88);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, game_module_path), 24);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, fixed_dt_sec), 80);
        }

        let metrics = HostMetrics::new();
        assert_eq!(metrics.abi_version, 1);
        assert_eq!(metrics.struct_size as usize, std::mem::size_of::<HostMetrics>());
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    #[test]
    fn live_editor_host_shared_library_round_trip() {
        let Ok(lib_path) = std::env::var("OPENBOF_EDITOR_HOST_LIB") else {
            return;
        };
        let mut host = DynamicEditorHost::load(Path::new(&lib_path)).expect("load live editor_host library");
        assert_eq!(EngineHost::mode(&host), PlayMode::Stopped);
        host.set_mode(PlayMode::Playing).expect("enter playing");
        host.set_input(HostInputState { buttons_mask: 1, left_x: 0.5, left_y: -0.25, right_x: 0.0, right_y: 0.0 });
        host.tick(1.0 / 60.0).expect("tick");
        host.step_frame().expect("step_frame");
        assert_eq!(EngineHost::mode(&host), PlayMode::Paused);

        let mut rgba = vec![0u8; 320 * 240 * 4];
        host.render_rgba(320, 240, &mut rgba).expect("render_rgba");
        let _ = host.exec_command("help").expect("exec_command");
        let entities = host.list_entities_json().expect("list_entities_json");
        assert!(entities.starts_with('['));
        let metrics = host.poll_metrics();
        assert!(metrics.frame_index >= 2);
        let mut logs = Vec::new();
        host.drain_logs(&mut logs);
        host.set_mode(PlayMode::Stopped).expect("return to edit");
    }

    #[test]
    fn mock_host_lifecycle_viewport_input_entities_and_console_round_trip() {
        let mut host = MockEngineHost::new();
        assert_eq!(host.mode(), PlayMode::Stopped);
        host.set_mode(PlayMode::Playing).expect("play");
        host.set_input(HostInputState { buttons_mask: 1, left_x: 1.0, left_y: -0.5, right_x: 0.0, right_y: 0.0 });
        host.tick(1.0 / 60.0).expect("tick");
        assert_eq!(host.poll_metrics().frame_index, 1);

        let mut rgba = vec![0u8; 64 * 64 * 4];
        host.render_rgba(64, 64, &mut rgba).expect("render");
        assert_eq!(rgba[3], 255);

        host.step_frame().expect("step");
        assert_eq!(host.mode(), PlayMode::Paused);
        assert_eq!(host.poll_metrics().frame_index, 2);

        let list = host.list_entities_json().expect("list");
        assert!(list.contains("Hero"));
        let hero_json = host.get_entity_json(2).expect("get hero");
        let mut hero: Value = serde_json::from_str(&hero_json).expect("parse");
        hero["hp"] = json!(999);
        host.set_entity_json(2, &hero.to_string()).expect("set hero");
        assert!(host.get_entity_json(2).expect("get updated").contains("999"));

        assert!(host.exec_command("spawn Boss").expect("spawn").contains("spawned entity 4"));
        assert_eq!(host.poll_metrics().entity_count, 4);
        assert!(host.exec_command("reload").expect("reload").contains("#1"));
        let mut drained = Vec::new();
        host.drain_logs(&mut drained);
        assert!(!drained.is_empty());

        host.set_mode(PlayMode::Stopped).expect("stop");
        assert_eq!(host.poll_metrics().frame_index, 0);
    }

    #[test]
    fn external_dev_host_syncs_layered_workspace() {
        let base = std::env::temp_dir().join(format!("bof3-studio-exthost-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ws_dir = base.join("ws");
        let mods_dir = base.join("mods");
        let ws = Workspace::open_or_create(&ws_dir).expect("ws");
        let mut stack = LayerStack::default();
        stack.put_in_layer(&ws, "user", "textures/test.png", "texture", b"PNG", BTreeMap::new()).expect("put");
        stack.save_to_workspace(&ws).expect("save stack");

        let mut ext = ExternalDevProcessHost::new(PathBuf::from("nonexistent-dev-bin"), Vec::new(), ws_dir, mods_dir.clone(), PackOptions::assets_default("demo.ext", "Demo Ext", "1.0.0"));
        ext.hot_reload().expect("hot reload sync");
        assert_eq!(ext.poll_metrics().hot_reload_count, 1);
        assert!(mods_dir.join("demo.ext/textures/test.png").is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
