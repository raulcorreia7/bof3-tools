//! Optional dynamic loader for a C11 `editor_host` ABI v1 shared library.
//!
//! Enabled behind `--features editor-ffi` on Unix targets so the default build carries zero
//! `unsafe` code and zero mandatory C++ dependencies.

use std::path::Path;

use super::abi::PlayMode;
#[cfg(all(feature = "editor-ffi", unix))]
use super::abi::{EDITOR_HOST_ABI_VERSION, EditorHostConfigC, EditorHostInputC, EditorHostMetricsC, EngineHost, HostInputState, HostMetrics, LogEntry, LogLevel};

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

// SAFETY: only opaque pointers owned uniquely by `DynamicEditorHost` exist behind `editor-ffi`.
// Keeping `!Send`/`!Sync` is fine unless needed; server wraps host behind `Mutex` if built with FFI.
#[cfg(all(feature = "editor-ffi", unix))]
unsafe impl Send for DynamicEditorHost {}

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

        // SAFETY: each resolved symbol matches its exact C11 editor_host ABI v1 signature.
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
                list_entities_json: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve("openbof_editor_list_entities_json")?),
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
