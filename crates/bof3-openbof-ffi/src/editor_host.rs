//! C11 `editor_host` ABI v1 types, symbol tables, and optional dynamic loader.
//!
//! Resolves the 16 required ABI v1 symbols and optionally resolves the 5 additive
//! bidirectional live-edit symbols plus the 7 additive runtime-control symbols via
//! `dlsym` so older `libopenbof_editor_host` shared libraries continue to load cleanly.

use std::path::Path;

/// Version of the C11 `editor_host` dynamic library ABI.
pub const EDITOR_HOST_ABI_VERSION: u32 = 1;

/// Required C11 ABI v1 symbol table (16 symbols).
pub const REQUIRED_EDITOR_HOST_SYMBOLS: [&str; 16] = [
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

/// Optional additive live-edit C11 symbols resolved via `dlsym` when present.
pub const OPTIONAL_LIVE_EDIT_SYMBOLS: [&str; 5] =
    ["openbof_editor_set_component_json", "openbof_editor_reload_asset", "openbof_editor_trigger_feedback_cue", "openbof_editor_list_subsystems", "openbof_editor_select_subsystem"];

/// Optional additive runtime-control C11 symbols resolved via `dlsym` when present.
pub const OPTIONAL_RUNTIME_CONTROL_SYMBOLS: [&str; 7] = [
    "openbof_editor_exec_script",
    "openbof_editor_spawn_entity",
    "openbof_editor_destroy_entity",
    "openbof_editor_load_scene",
    "openbof_editor_get_state_json",
    "openbof_editor_set_state_json",
    "openbof_editor_set_time_scale",
];

pub const EDITOR_STATUS_OK: i32 = 0;
pub const EDITOR_STATUS_INVALID_ARGUMENT: i32 = 1;
pub const EDITOR_STATUS_NOT_READY: i32 = 2;
pub const EDITOR_STATUS_BUFFER_TOO_SMALL: i32 = 3;
pub const EDITOR_STATUS_INVALID_TRANSITION: i32 = 4;
pub const EDITOR_STATUS_LOAD_FAILED: i32 = 5;
pub const EDITOR_STATUS_INTERNAL_ERROR: i32 = 6;
pub const EDITOR_STATUS_NOT_FOUND: i32 = 7;

pub const EDITOR_RELOAD_ALL: u32 = 0x0F;

/// Exact C11 `openbof_editor_config_t` layout (88 bytes on 64-bit).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OpenbofEditorConfig {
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

impl OpenbofEditorConfig {
    pub const fn headless(width: u32, height: u32) -> Self {
        Self {
            abi_version: EDITOR_HOST_ABI_VERSION,
            struct_size: core::mem::size_of::<Self>() as u32,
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
pub struct OpenbofEditorInput {
    pub held_mask: u32,
    pub pressed_mask: u32,
    pub move_x: f32,
    pub move_y: f32,
}

/// Exact C11 `openbof_editor_metrics_t` layout (72 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OpenbofEditorMetrics {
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

/// Tracks which optional additive live-edit symbols were exported by the loaded library.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LiveEditCapabilities {
    pub set_component_json: bool,
    pub reload_asset: bool,
    pub trigger_feedback_cue: bool,
    pub list_subsystems: bool,
    pub select_subsystem: bool,
}

impl LiveEditCapabilities {
    pub const fn any(self) -> bool {
        self.set_component_json || self.reload_asset || self.trigger_feedback_cue || self.list_subsystems || self.select_subsystem
    }

    pub const fn all(self) -> bool {
        self.set_component_json && self.reload_asset && self.trigger_feedback_cue && self.list_subsystems && self.select_subsystem
    }
}

/// Tracks which optional additive runtime-control symbols were exported by the loaded library.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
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
    pub const fn any(self) -> bool {
        self.exec_script || self.spawn_entity || self.destroy_entity || self.load_scene || self.get_state_json || self.set_state_json || self.set_time_scale
    }

    pub const fn all(self) -> bool {
        self.exec_script && self.spawn_entity && self.destroy_entity && self.load_scene && self.get_state_json && self.set_state_json && self.set_time_scale
    }
}

#[cfg(unix)]
struct EditorHostVTable {
    abi_version: unsafe extern "C" fn() -> u32,
    create: unsafe extern "C" fn(*const OpenbofEditorConfig, *mut *mut core::ffi::c_void) -> i32,
    destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
    set_mode: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    get_mode: unsafe extern "C" fn(*const core::ffi::c_void, *mut u32) -> i32,
    tick: unsafe extern "C" fn(*mut core::ffi::c_void, f64) -> i32,
    step_frame: unsafe extern "C" fn(*mut core::ffi::c_void) -> i32,
    hot_reload: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    render_rgba: unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, usize, *mut u32, *mut u32) -> i32,
    set_input: unsafe extern "C" fn(*mut core::ffi::c_void, *const OpenbofEditorInput) -> i32,
    exec_command: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    list_entities_json: unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    get_entity_json: unsafe extern "C" fn(*const core::ffi::c_void, u64, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    set_entity_json: unsafe extern "C" fn(*mut core::ffi::c_void, u64, *const core::ffi::c_char) -> i32,
    poll_metrics: unsafe extern "C" fn(*const core::ffi::c_void, *mut OpenbofEditorMetrics) -> i32,
    drain_logs: unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    // Optional additive live-edit symbols (None on older ABI v1 libraries).
    set_component_json: Option<unsafe extern "C" fn(*mut core::ffi::c_void, u64, *const core::ffi::c_char, *const core::ffi::c_char) -> i32>,
    reload_asset: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char) -> i32>,
    trigger_feedback_cue: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, f32, u32) -> i32>,
    list_subsystems: Option<unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32>,
    select_subsystem: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char) -> i32>,
    // Optional additive runtime-control symbols (None on older ABI v1 libraries).
    exec_script: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32>,
    spawn_entity: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *mut u64) -> i32>,
    destroy_entity: Option<unsafe extern "C" fn(*mut core::ffi::c_void, u64) -> i32>,
    load_scene: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char) -> i32>,
    get_state_json: Option<unsafe extern "C" fn(*const core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32>,
    set_state_json: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char) -> i32>,
    set_time_scale: Option<unsafe extern "C" fn(*mut core::ffi::c_void, f64) -> i32>,
}

#[cfg(unix)]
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

/// Safe dynamic wrapper around a loaded `libopenbof_editor_host` shared library.
pub struct DynamicEditorLibrary {
    #[cfg(unix)]
    lib_handle: *mut core::ffi::c_void,
    #[cfg(unix)]
    host_ptr: *mut core::ffi::c_void,
    #[cfg(unix)]
    vt: Option<EditorHostVTable>,
}

// SAFETY: opaque pointers are uniquely owned by `DynamicEditorLibrary`.
#[cfg(unix)]
unsafe impl Send for DynamicEditorLibrary {}

impl DynamicEditorLibrary {
    /// Opens `path` with headless default configuration (`320x240`).
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_with_config(path, &OpenbofEditorConfig::headless(320, 240))
    }

    #[cfg(unix)]
    pub fn load_with_config(path: &Path, config: &OpenbofEditorConfig) -> Result<Self, String> {
        use std::ffi::{CString, c_char, c_void};
        const RTLD_NOW: i32 = 2;

        unsafe extern "C" {
            fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
            fn dlclose(handle: *mut c_void) -> i32;
        }

        let c_path = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "invalid library path".to_string())?;
        // SAFETY: `c_path` is NUL-terminated; handle is closed on error or in Drop.
        let lib_handle = unsafe { dlopen(c_path.as_ptr(), RTLD_NOW) };
        if lib_handle.is_null() {
            return Err(format!("failed to load editor host library: {}", path.display()));
        }

        let resolve_required = |sym: &str| -> Result<*mut c_void, String> {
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

        let resolve_optional = |sym: &str| -> Option<*mut c_void> {
            let c_sym = CString::new(sym).ok()?;
            // SAFETY: `lib_handle` is valid and `c_sym` is NUL-terminated.
            let ptr = unsafe { dlsym(lib_handle, c_sym.as_ptr()) };
            if ptr.is_null() { None } else { Some(ptr) }
        };

        // SAFETY: each resolved symbol matches its exact C11 editor_host ABI signature.
        let vt = unsafe {
            EditorHostVTable {
                abi_version: core::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> u32>(resolve_required("openbof_editor_abi_version")?),
                create: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const OpenbofEditorConfig, *mut *mut c_void) -> i32>(resolve_required("openbof_editor_create")?),
                destroy: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void)>(resolve_required("openbof_editor_destroy")?),
                set_mode: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve_required("openbof_editor_set_mode")?),
                get_mode: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut u32) -> i32>(resolve_required("openbof_editor_get_mode")?),
                tick: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, f64) -> i32>(resolve_required("openbof_editor_tick")?),
                step_frame: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void) -> i32>(resolve_required("openbof_editor_step_frame")?),
                hot_reload: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve_required("openbof_editor_hot_reload")?),
                render_rgba: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut u8, usize, *mut u32, *mut u32) -> i32>(resolve_required("openbof_editor_render_rgba")?),
                set_input: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const OpenbofEditorInput) -> i32>(resolve_required("openbof_editor_set_input")?),
                exec_command: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "openbof_editor_exec_command",
                )?),
                list_entities_json: core::mem::transmute::<*const c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "openbof_editor_list_entities_json",
                )?),
                get_entity_json: unsafe_transmute_ptr(resolve_required("openbof_editor_get_entity_json")?),
                set_entity_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u64, *const c_char) -> i32>(resolve_required("openbof_editor_set_entity_json")?),
                poll_metrics: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut OpenbofEditorMetrics) -> i32>(resolve_required("openbof_editor_poll_metrics")?),
                drain_logs: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required("openbof_editor_drain_logs")?),
                set_component_json: resolve_optional("openbof_editor_set_component_json")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u64, *const c_char, *const c_char) -> i32>(p)),
                reload_asset: resolve_optional("openbof_editor_reload_asset").map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char) -> i32>(p)),
                trigger_feedback_cue: resolve_optional("openbof_editor_trigger_feedback_cue")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, f32, u32) -> i32>(p)),
                list_subsystems: resolve_optional("openbof_editor_list_subsystems")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(p)),
                select_subsystem: resolve_optional("openbof_editor_select_subsystem")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32>(p)),
                exec_script: resolve_optional("openbof_editor_exec_script")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(p)),
                spawn_entity: resolve_optional("openbof_editor_spawn_entity").map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *mut u64) -> i32>(p)),
                destroy_entity: resolve_optional("openbof_editor_destroy_entity").map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u64) -> i32>(p)),
                load_scene: resolve_optional("openbof_editor_load_scene").map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char) -> i32>(p)),
                get_state_json: resolve_optional("openbof_editor_get_state_json")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(p)),
                set_state_json: resolve_optional("openbof_editor_set_state_json")
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32>(p)),
                set_time_scale: resolve_optional("openbof_editor_set_time_scale").map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, f64) -> i32>(p)),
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
        Ok(Self { lib_handle, host_ptr, vt: Some(vt) })
    }

    #[cfg(not(unix))]
    pub fn load_with_config(path: &Path, _config: &OpenbofEditorConfig) -> Result<Self, String> {
        Err(format!("dynamic editor_host loading ({}) is supported on unix hosts", path.display()))
    }

    #[cfg(unix)]
    pub fn live_edit_capabilities(&self) -> LiveEditCapabilities {
        let Some(vt) = &self.vt else { return LiveEditCapabilities::default() };
        LiveEditCapabilities {
            set_component_json: vt.set_component_json.is_some(),
            reload_asset: vt.reload_asset.is_some(),
            trigger_feedback_cue: vt.trigger_feedback_cue.is_some(),
            list_subsystems: vt.list_subsystems.is_some(),
            select_subsystem: vt.select_subsystem.is_some(),
        }
    }

    #[cfg(not(unix))]
    pub fn live_edit_capabilities(&self) -> LiveEditCapabilities {
        LiveEditCapabilities::default()
    }

    #[cfg(unix)]
    pub fn runtime_control_capabilities(&self) -> RuntimeControlCapabilities {
        let Some(vt) = &self.vt else { return RuntimeControlCapabilities::default() };
        RuntimeControlCapabilities {
            exec_script: vt.exec_script.is_some(),
            spawn_entity: vt.spawn_entity.is_some(),
            destroy_entity: vt.destroy_entity.is_some(),
            load_scene: vt.load_scene.is_some(),
            get_state_json: vt.get_state_json.is_some(),
            set_state_json: vt.set_state_json.is_some(),
            set_time_scale: vt.set_time_scale.is_some(),
        }
    }

    #[cfg(not(unix))]
    pub fn runtime_control_capabilities(&self) -> RuntimeControlCapabilities {
        RuntimeControlCapabilities::default()
    }

    #[cfg(unix)]
    pub fn get_mode_raw(&self) -> Result<u32, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let mut raw_mode = 0u32;
        // SAFETY: `host_ptr` and `raw_mode` are valid.
        let rc = unsafe { (vt.get_mode)(self.host_ptr, &mut raw_mode) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_get_mode failed with status {rc}"));
        }
        Ok(raw_mode)
    }

    #[cfg(unix)]
    pub fn set_mode_raw(&mut self, mode: u32) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { (vt.set_mode)(self.host_ptr, mode) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_mode({mode}) failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn tick(&mut self, dt_seconds: f64) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { (vt.tick)(self.host_ptr, dt_seconds) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_tick failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn step_frame(&mut self) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { (vt.step_frame)(self.host_ptr) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_step_frame failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn hot_reload(&mut self, flags: u32) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { (vt.hot_reload)(self.host_ptr, flags) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_hot_reload failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String> {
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

    #[cfg(unix)]
    pub fn set_input(&mut self, input: &OpenbofEditorInput) {
        if let Some(vt) = &self.vt {
            // SAFETY: `host_ptr` and `input` are valid.
            let _ = unsafe { (vt.set_input)(self.host_ptr, input) };
        }
    }

    #[cfg(unix)]
    pub fn exec_command(&mut self, command: &str) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let c_cmd = std::ffi::CString::new(command).map_err(|_| "invalid console command".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.exec_command;
        // SAFETY: `host_ptr` and `c_cmd` remain live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, c_cmd.as_ptr(), buf, cap, written) }, "openbof_editor_exec_command")
    }

    #[cfg(unix)]
    pub fn list_entities_json(&self) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.list_entities_json;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, buf, cap, written) }, "openbof_editor_list_entities_json")
    }

    #[cfg(unix)]
    pub fn get_entity_json(&self, entity_id: u64) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.get_entity_json;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, entity_id, buf, cap, written) }, "openbof_editor_get_entity_json")
    }

    #[cfg(unix)]
    pub fn set_entity_json(&mut self, entity_id: u64, json: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let c_json = std::ffi::CString::new(json).map_err(|_| "invalid entity JSON".to_string())?;
        // SAFETY: `host_ptr` and `c_json` are valid.
        let rc = unsafe { (vt.set_entity_json)(self.host_ptr, entity_id, c_json.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_entity_json failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn poll_metrics(&self) -> Result<OpenbofEditorMetrics, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let mut raw = OpenbofEditorMetrics::default();
        // SAFETY: `host_ptr` and `raw` are valid.
        let rc = unsafe { (vt.poll_metrics)(self.host_ptr, &mut raw) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_poll_metrics failed with status {rc}"));
        }
        Ok(raw)
    }

    #[cfg(unix)]
    pub fn drain_logs(&mut self) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let host_ptr = self.host_ptr;
        let func = vt.drain_logs;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, buf, cap, written) }, "openbof_editor_drain_logs")
    }

    #[cfg(unix)]
    pub fn set_component_json(&mut self, entity_id: u64, component_name: &str, component_json: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.set_component_json.ok_or_else(|| "openbof_editor_set_component_json not supported by loaded editor_host library".to_string())?;
        let c_name = std::ffi::CString::new(component_name).map_err(|_| "invalid component name".to_string())?;
        let c_json = std::ffi::CString::new(component_json).map_err(|_| "invalid component JSON".to_string())?;
        // SAFETY: `host_ptr`, `c_name`, and `c_json` are valid.
        let rc = unsafe { func(self.host_ptr, entity_id, c_name.as_ptr(), c_json.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_component_json failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn reload_asset(&mut self, logical_path: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.reload_asset.ok_or_else(|| "openbof_editor_reload_asset not supported by loaded editor_host library".to_string())?;
        let c_path = std::ffi::CString::new(logical_path).map_err(|_| "invalid asset path".to_string())?;
        // SAFETY: `host_ptr` and `c_path` are valid.
        let rc = unsafe { func(self.host_ptr, c_path.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_reload_asset failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn trigger_feedback_cue(&mut self, cue_name: &str, intensity: f32, duration_ms: u32) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.trigger_feedback_cue.ok_or_else(|| "openbof_editor_trigger_feedback_cue not supported by loaded editor_host library".to_string())?;
        let c_name = std::ffi::CString::new(cue_name).map_err(|_| "invalid feedback cue name".to_string())?;
        // SAFETY: `host_ptr` and `c_name` are valid.
        let rc = unsafe { func(self.host_ptr, c_name.as_ptr(), intensity, duration_ms) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_trigger_feedback_cue failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn list_subsystems_json(&self) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.list_subsystems.ok_or_else(|| "openbof_editor_list_subsystems not supported by loaded editor_host library".to_string())?;
        let host_ptr = self.host_ptr;
        // SAFETY: `host_ptr` remains live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, buf, cap, written) }, "openbof_editor_list_subsystems")
    }

    #[cfg(unix)]
    pub fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.select_subsystem.ok_or_else(|| "openbof_editor_select_subsystem not supported by loaded editor_host library".to_string())?;
        let c_kind = std::ffi::CString::new(kind).map_err(|_| "invalid subsystem kind".to_string())?;
        let c_backend = std::ffi::CString::new(backend_name).map_err(|_| "invalid backend name".to_string())?;
        // SAFETY: `host_ptr`, `c_kind`, and `c_backend` are valid.
        let rc = unsafe { func(self.host_ptr, c_kind.as_ptr(), c_backend.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_select_subsystem failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn exec_script(&mut self, luau_source: &str) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.exec_script.ok_or_else(|| "openbof_editor_exec_script not supported by loaded editor_host library".to_string())?;
        let c_src = std::ffi::CString::new(luau_source).map_err(|_| "invalid Luau source".to_string())?;
        let host_ptr = self.host_ptr;
        // SAFETY: `host_ptr` and `c_src` remain live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, c_src.as_ptr(), buf, cap, written) }, "openbof_editor_exec_script")
    }

    #[cfg(unix)]
    pub fn spawn_entity(&mut self, prefab_json: &str) -> Result<u64, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.spawn_entity.ok_or_else(|| "openbof_editor_spawn_entity not supported by loaded editor_host library".to_string())?;
        let c_prefab = std::ffi::CString::new(prefab_json).map_err(|_| "invalid prefab JSON".to_string())?;
        let mut out_id: u64 = 0;
        // SAFETY: `host_ptr`, `c_prefab`, and `out_id` are valid.
        let rc = unsafe { func(self.host_ptr, c_prefab.as_ptr(), &mut out_id) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_spawn_entity failed with status {rc}"));
        }
        Ok(out_id)
    }

    #[cfg(unix)]
    pub fn destroy_entity(&mut self, entity_id: u64) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.destroy_entity.ok_or_else(|| "openbof_editor_destroy_entity not supported by loaded editor_host library".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { func(self.host_ptr, entity_id) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_destroy_entity failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn load_scene(&mut self, scene_spec_json: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.load_scene.ok_or_else(|| "openbof_editor_load_scene not supported by loaded editor_host library".to_string())?;
        let c_spec = std::ffi::CString::new(scene_spec_json).map_err(|_| "invalid scene spec JSON".to_string())?;
        // SAFETY: `host_ptr` and `c_spec` are valid.
        let rc = unsafe { func(self.host_ptr, c_spec.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_load_scene failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn get_state_json(&self, domain: &str) -> Result<String, String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.get_state_json.ok_or_else(|| "openbof_editor_get_state_json not supported by loaded editor_host library".to_string())?;
        let c_domain = std::ffi::CString::new(domain).map_err(|_| "invalid state domain".to_string())?;
        let host_ptr = self.host_ptr;
        // SAFETY: `host_ptr` and `c_domain` remain live for the duration of the call.
        read_c_query_string(|buf, cap, written| unsafe { func(host_ptr, c_domain.as_ptr(), buf, cap, written) }, "openbof_editor_get_state_json")
    }

    #[cfg(unix)]
    pub fn set_state_json(&mut self, domain: &str, patch_json: &str) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.set_state_json.ok_or_else(|| "openbof_editor_set_state_json not supported by loaded editor_host library".to_string())?;
        let c_domain = std::ffi::CString::new(domain).map_err(|_| "invalid state domain".to_string())?;
        let c_patch = std::ffi::CString::new(patch_json).map_err(|_| "invalid state patch JSON".to_string())?;
        // SAFETY: `host_ptr`, `c_domain`, and `c_patch` are valid.
        let rc = unsafe { func(self.host_ptr, c_domain.as_ptr(), c_patch.as_ptr()) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_state_json failed with status {rc}"));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub fn set_time_scale(&mut self, time_scale: f64) -> Result<(), String> {
        let vt = self.vt.as_ref().ok_or_else(|| "editor host not loaded".to_string())?;
        let func = vt.set_time_scale.ok_or_else(|| "openbof_editor_set_time_scale not supported by loaded editor_host library".to_string())?;
        // SAFETY: `host_ptr` is valid.
        let rc = unsafe { func(self.host_ptr, time_scale) };
        if rc != EDITOR_STATUS_OK {
            return Err(format!("openbof_editor_set_time_scale failed with status {rc}"));
        }
        Ok(())
    }
}

#[cfg(unix)]
unsafe fn unsafe_transmute_ptr(ptr: *mut core::ffi::c_void) -> unsafe extern "C" fn(*const core::ffi::c_void, u64, *mut core::ffi::c_char, usize, *mut usize) -> i32 {
    // SAFETY: caller guarantees `ptr` came from `dlsym("openbof_editor_get_entity_json")`.
    unsafe { core::mem::transmute::<*mut core::ffi::c_void, unsafe extern "C" fn(*const core::ffi::c_void, u64, *mut core::ffi::c_char, usize, *mut usize) -> i32>(ptr) }
}

#[cfg(unix)]
impl Drop for DynamicEditorLibrary {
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
            // SAFETY: `lib_handle` was opened by `dlopen` in `load_with_config`.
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

    #[test]
    fn editor_host_abi_contract_and_symbol_tables() {
        assert_eq!(EDITOR_HOST_ABI_VERSION, 1);
        assert_eq!(REQUIRED_EDITOR_HOST_SYMBOLS.len(), 16);
        assert_eq!(OPTIONAL_LIVE_EDIT_SYMBOLS.len(), 5);
        assert!(OPTIONAL_LIVE_EDIT_SYMBOLS.contains(&"openbof_editor_set_component_json"));
        assert!(OPTIONAL_LIVE_EDIT_SYMBOLS.contains(&"openbof_editor_reload_asset"));
        assert!(OPTIONAL_LIVE_EDIT_SYMBOLS.contains(&"openbof_editor_trigger_feedback_cue"));
        assert!(OPTIONAL_LIVE_EDIT_SYMBOLS.contains(&"openbof_editor_list_subsystems"));
        assert!(OPTIONAL_LIVE_EDIT_SYMBOLS.contains(&"openbof_editor_select_subsystem"));

        assert_eq!(core::mem::size_of::<OpenbofEditorInput>(), 16);
        assert_eq!(core::mem::size_of::<OpenbofEditorMetrics>(), 72);
        assert_eq!(core::mem::offset_of!(OpenbofEditorMetrics, tick_count), 16);
        assert_eq!(core::mem::offset_of!(OpenbofEditorMetrics, mode), 64);
        assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, abi_version), 0);
        assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, struct_size), 4);
        assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, width), 8);
        assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, height), 12);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(core::mem::size_of::<OpenbofEditorConfig>(), 88);
            assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, game_module_path), 24);
            assert_eq!(core::mem::offset_of!(OpenbofEditorConfig, fixed_dt_sec), 80);
        }

        let caps = LiveEditCapabilities::default();
        assert!(!caps.any());
        assert!(!caps.all());

        assert_eq!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.len(), 7);
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_exec_script"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_spawn_entity"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_destroy_entity"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_load_scene"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_get_state_json"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_set_state_json"));
        assert!(OPTIONAL_RUNTIME_CONTROL_SYMBOLS.contains(&"openbof_editor_set_time_scale"));
        let rcaps = RuntimeControlCapabilities::default();
        assert!(!rcaps.any());
        assert!(!rcaps.all());
    }

    #[cfg(unix)]
    #[test]
    fn live_editor_host_optional_live_edit_round_trip() {
        let Ok(lib_path) = std::env::var("OPENBOF_EDITOR_HOST_LIB") else {
            return;
        };
        let mut lib = DynamicEditorLibrary::load(Path::new(&lib_path)).expect("load editor_host library");
        assert!(lib.live_edit_capabilities().all(), "expected all 5 live-edit symbols");

        let spawned = lib.exec_command("spawn").expect("spawn entity");
        let entity_id: u64 = spawned.trim().parse().expect("entity id");
        lib.set_component_json(entity_id, "Transform", r#"{"position":[5,6,7]}"#).expect("patch Transform");
        let ent = lib.get_entity_json(entity_id).expect("get entity");
        assert!(ent.contains("[5,6,7]"), "unexpected entity JSON: {ent}");

        let before = lib.poll_metrics().expect("metrics before");
        lib.reload_asset("textures/hero.png").expect("reload asset");
        let after = lib.poll_metrics().expect("metrics after");
        assert!(after.hot_reload_count > before.hot_reload_count);

        lib.trigger_feedback_cue("battle.hit", 0.65, 90).expect("trigger feedback cue");
        let subs = lib.list_subsystems_json().expect("list subsystems");
        assert!(subs.contains("\"renderer\""));
        lib.select_subsystem("renderer", "sdl_gpu").expect("select renderer");
        let subs_after = lib.list_subsystems_json().expect("list subsystems after");
        assert!(subs_after.contains(r#""active":"sdl_gpu""#));
        let logs = lib.drain_logs().expect("drain logs");
        assert!(logs.contains("battle.hit"));

        if lib.runtime_control_capabilities().all() {
            let sid = lib.spawn_entity(r#"{"name":"TestSlime","kind":"enemy"}"#).expect("spawn_entity");
            assert_ne!(sid, entity_id);
            lib.destroy_entity(sid).expect("destroy_entity");
            lib.set_time_scale(2.0).expect("set_time_scale");
            let state = lib.get_state_json("party").expect("get_state_json");
            assert!(!state.is_empty());
            lib.set_state_json("atmosphere", r#"{"fog_density":0.1}"#).expect("set_state_json");
            lib.load_scene(r#"{"mode":"field","area_id":1}"#).expect("load_scene");
            let out = lib.exec_script("return 1 + 1").expect("exec_script");
            assert!(!out.is_empty());
        }
    }
}
