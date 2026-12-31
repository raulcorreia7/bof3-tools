//! C11 `engine_editor` ABI v1 types, symbol tables, and dynamic loader for `libengine_editor_ffi.so`.
//!
//! Aligned directly to `sdk/editor_ffi.h` (ABI v1): binds the 30 `engine_editor_*` symbols
//! and optionally resolves `engine_editor_render_rgba` via `dlsym` when present.

use std::path::Path;

/// Version of the C11 `engine_editor` dynamic library ABI (`ENGINE_EDITOR_ABI_VERSION`).
pub const ENGINE_EDITOR_ABI_VERSION: u32 = 1;

/// Exact C11 ABI v1 symbol table exported by `libengine_editor_ffi.so` (30 symbols).
pub const REQUIRED_ENGINE_EDITOR_SYMBOLS: [&str; 30] = [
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

/// Optional additive RGBA framebuffer render symbol resolved via `dlsym` when present.
pub const OPTIONAL_RENDER_RGBA_SYMBOL: &str = "engine_editor_render_rgba";

pub const ENGINE_EDITOR_OK: i32 = 0;
pub const ENGINE_EDITOR_INVALID_ARGUMENT: i32 = 1;
pub const ENGINE_EDITOR_ABI_MISMATCH: i32 = 2;
pub const ENGINE_EDITOR_THREAD_ERROR: i32 = 3;
pub const ENGINE_EDITOR_NOT_FOUND: i32 = 4;
pub const ENGINE_EDITOR_BUFFER_TOO_SMALL: i32 = 5;
pub const ENGINE_EDITOR_INVALID_STATE: i32 = 6;
pub const ENGINE_EDITOR_PARSE_ERROR: i32 = 7;
pub const ENGINE_EDITOR_SCRIPT_ERROR: i32 = 8;
pub const ENGINE_EDITOR_IO_ERROR: i32 = 9;
pub const ENGINE_EDITOR_INTERNAL_ERROR: i32 = 10;

pub const ENGINE_EDITOR_PLAY_STOPPED: u32 = 0;
pub const ENGINE_EDITOR_PLAY_PAUSED: u32 = 1;
pub const ENGINE_EDITOR_PLAY_RUNNING: u32 = 2;

/// Exact C11 `engine_editor_config_t` layout (56 bytes on 64-bit).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EngineEditorConfig {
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

impl EngineEditorConfig {
    pub const fn standalone(width: u32, height: u32) -> Self {
        Self {
            abi_version: ENGINE_EDITOR_ABI_VERSION,
            struct_size: core::mem::size_of::<Self>() as u32,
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

/// Exact C11 `engine_editor_timeline_t` layout (64 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineEditorTimeline {
    pub struct_size: u32,
    pub play_state: u32,
    pub current_tick: u64,
    pub oldest_tick: u64,
    pub latest_tick: u64,
    pub snapshot_count: u64,
    pub snapshot_capacity: u64,
    pub compressed_bytes: u64,
    pub has_snapshots: u8,
    pub reserved: [u8; 7],
}

impl EngineEditorTimeline {
    pub const fn zeroed() -> Self {
        Self {
            struct_size: core::mem::size_of::<Self>() as u32,
            play_state: ENGINE_EDITOR_PLAY_STOPPED,
            current_tick: 0,
            oldest_tick: 0,
            latest_tick: 0,
            snapshot_count: 0,
            snapshot_capacity: 0,
            compressed_bytes: 0,
            has_snapshots: 0,
            reserved: [0; 7],
        }
    }
}

/// Exact C11 `engine_editor_camera_t` layout (80 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineEditorCamera {
    pub struct_size: u32,
    pub reserved: u32,
    pub target: [f32; 3],
    pub angles: [f32; 3],
    pub rotation: [f32; 4],
    pub distance: f32,
    pub focal_length: f32,
    pub near_plane: f32,
    pub far_plane: f32,
    pub cut_epoch: u64,
    pub allow_widescreen: u8,
    pub active: u8,
    pub override_enabled: u8,
    pub reserved_flags: [u8; 5],
}

impl EngineEditorCamera {
    pub const fn zeroed() -> Self {
        Self {
            struct_size: core::mem::size_of::<Self>() as u32,
            reserved: 0,
            target: [0.0; 3],
            angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            distance: 0.0,
            focal_length: 0.0,
            near_plane: 0.1,
            far_plane: 1000.0,
            cut_epoch: 0,
            allow_widescreen: 0,
            active: 0,
            override_enabled: 0,
            reserved_flags: [0; 5],
        }
    }
}

#[cfg(unix)]
struct EngineEditorVTable {
    abi_version: unsafe extern "C" fn() -> u32,
    last_error: unsafe extern "C" fn(*const core::ffi::c_void) -> *const core::ffi::c_char,
    create_standalone: unsafe extern "C" fn(*const EngineEditorConfig, *mut *mut core::ffi::c_void) -> i32,
    destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
    set_play_state: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    step_ticks: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> i32,
    rewind_to_tick: unsafe extern "C" fn(*mut core::ffi::c_void, u64, *mut u64) -> i32,
    step_back: unsafe extern "C" fn(*mut core::ffi::c_void, *mut u64) -> i32,
    get_timeline: unsafe extern "C" fn(*const core::ffi::c_void, *mut EngineEditorTimeline) -> i32,
    list_prototypes_json: unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    stage_patch_prototype_json: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char, *const core::ffi::c_char) -> i32,
    commit_prototypes: unsafe extern "C" fn(*mut core::ffi::c_void) -> i32,
    export_prototypes_toml: unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    vfs_list_json: unsafe extern "C" fn(*const core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    vfs_read: unsafe extern "C" fn(*const core::ffi::c_void, *const core::ffi::c_char, *mut u8, usize, *mut usize) -> i32,
    vfs_put_override: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const u8, usize) -> i32,
    vfs_clear_override: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char) -> i32,
    export_override_pack: unsafe extern "C" fn(*const core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char, *const core::ffi::c_char, *const core::ffi::c_char) -> i32,
    get_camera: unsafe extern "C" fn(*const core::ffi::c_void, *mut EngineEditorCamera) -> i32,
    set_camera_override: unsafe extern "C" fn(*mut core::ffi::c_void, *const EngineEditorCamera) -> i32,
    query_domain_json: unsafe extern "C" fn(*const core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    exec_command: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    luau_eval: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char, *const core::ffi::c_char) -> i32,
    luau_reload_mod: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char, *const core::ffi::c_char) -> i32,
    luau_take_rule_error: unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    cook_inspect_json: unsafe extern "C" fn(*const core::ffi::c_void, *mut core::ffi::c_char, usize, *mut usize) -> i32,
    cook_recook: unsafe extern "C" fn(*mut core::ffi::c_void, *const core::ffi::c_char) -> i32,
    render_rgba: Option<unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, usize, *mut u32, *mut u32) -> i32>,
}

#[cfg(unix)]
fn read_c_query_string(mut call: impl FnMut(*mut core::ffi::c_char, usize, *mut usize) -> i32, op: &str) -> Result<String, String> {
    let mut needed: usize = 0;
    let rc = call(core::ptr::null_mut(), 0, &mut needed);
    if rc != ENGINE_EDITOR_OK && rc != ENGINE_EDITOR_BUFFER_TOO_SMALL {
        return Err(format!("{op} query failed with status {rc}"));
    }
    if needed == 0 {
        return Ok(String::new());
    }
    let mut buf = vec![0u8; needed];
    let mut written: usize = 0;
    let rc = call(buf.as_mut_ptr().cast(), buf.len(), &mut written);
    if rc != ENGINE_EDITOR_OK {
        return Err(format!("{op} read failed with status {rc}"));
    }
    if let Some(nul) = buf.iter().position(|&b| b == 0) {
        buf.truncate(nul);
    }
    String::from_utf8(buf).map_err(|_| format!("{op} returned invalid UTF-8"))
}

/// Owned raw FFI session that lives exclusively on its dedicated owner OS thread
/// to satisfy `sdk/editor_ffi.h` single-thread affinity (`ENGINE_EDITOR_THREAD_ERROR`).
#[cfg(unix)]
struct RawEditorSession {
    lib_handle: *mut core::ffi::c_void,
    session_ptr: *mut core::ffi::c_void,
    vt: Option<EngineEditorVTable>,
}

#[cfg(unix)]
struct OwnedEditorConfig {
    pack_path: Option<std::ffi::CString>,
    game_module_path: Option<std::ffi::CString>,
    fixed_dt: f64,
    rewind_capacity: u32,
    viewport_width: u32,
    viewport_height: u32,
    rng_seed: u64,
}

#[cfg(unix)]
impl RawEditorSession {
    fn open(path: &Path, owned: &OwnedEditorConfig) -> Result<Self, String> {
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
            return Err(format!("failed to load engine editor FFI library: {}", path.display()));
        }

        let resolve_required = |sym: &str| -> Result<*mut c_void, String> {
            let c_sym = CString::new(sym).map_err(|_| format!("invalid symbol: {sym}"))?;
            // SAFETY: `lib_handle` is valid and `c_sym` is NUL-terminated.
            let ptr = unsafe { dlsym(lib_handle, c_sym.as_ptr()) };
            if ptr.is_null() {
                // SAFETY: closes handle before returning error.
                unsafe {
                    let _ = dlclose(lib_handle);
                }
                return Err(format!("engine editor FFI library missing required ABI v1 symbol: {sym}"));
            }
            Ok(ptr)
        };

        let resolve_optional = |sym: &str| -> Option<*mut c_void> {
            let c_sym = CString::new(sym).ok()?;
            // SAFETY: `lib_handle` is valid and `c_sym` is NUL-terminated.
            let ptr = unsafe { dlsym(lib_handle, c_sym.as_ptr()) };
            if ptr.is_null() { None } else { Some(ptr) }
        };

        // SAFETY: each resolved symbol matches its exact C11 `sdk/editor_ffi.h` signature.
        let vt = unsafe {
            EngineEditorVTable {
                abi_version: core::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> u32>(resolve_required("engine_editor_abi_version")?),
                last_error: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void) -> *const c_char>(resolve_required("engine_editor_last_error")?),
                create_standalone: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const EngineEditorConfig, *mut *mut c_void) -> i32>(resolve_required("engine_editor_create_standalone")?),
                destroy: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void)>(resolve_required("engine_editor_destroy")?),
                set_play_state: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve_required("engine_editor_set_play_state")?),
                step_ticks: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32) -> i32>(resolve_required("engine_editor_step_ticks")?),
                rewind_to_tick: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u64, *mut u64) -> i32>(resolve_required("engine_editor_rewind_to_tick")?),
                step_back: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut u64) -> i32>(resolve_required("engine_editor_step_back")?),
                get_timeline: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut EngineEditorTimeline) -> i32>(resolve_required("engine_editor_get_timeline")?),
                list_prototypes_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_list_prototypes_json",
                )?),
                stage_patch_prototype_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> i32>(resolve_required(
                    "engine_editor_stage_patch_prototype_json",
                )?),
                commit_prototypes: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void) -> i32>(resolve_required("engine_editor_commit_prototypes")?),
                export_prototypes_toml: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_export_prototypes_toml",
                )?),
                vfs_list_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_vfs_list_json",
                )?),
                vfs_read: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *const c_char, *mut u8, usize, *mut usize) -> i32>(resolve_required("engine_editor_vfs_read")?),
                vfs_put_override: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const u8, usize) -> i32>(resolve_required("engine_editor_vfs_put_override")?),
                vfs_clear_override: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char) -> i32>(resolve_required("engine_editor_vfs_clear_override")?),
                export_override_pack: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *const c_char, *const c_char) -> i32>(resolve_required(
                    "engine_editor_export_override_pack",
                )?),
                get_camera: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut EngineEditorCamera) -> i32>(resolve_required("engine_editor_get_camera")?),
                set_camera_override: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const EngineEditorCamera) -> i32>(resolve_required("engine_editor_set_camera_override")?),
                query_domain_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_query_domain_json",
                )?),
                exec_command: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_exec_command",
                )?),
                luau_eval: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> i32>(resolve_required("engine_editor_luau_eval")?),
                luau_reload_mod: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32>(resolve_required("engine_editor_luau_reload_mod")?),
                luau_take_rule_error: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_luau_take_rule_error",
                )?),
                cook_inspect_json: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, *mut c_char, usize, *mut usize) -> i32>(resolve_required(
                    "engine_editor_cook_inspect_json",
                )?),
                cook_recook: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *const c_char) -> i32>(resolve_required("engine_editor_cook_recook")?),
                render_rgba: resolve_optional(OPTIONAL_RENDER_RGBA_SYMBOL)
                    .map(|p| core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut u8, usize, *mut u32, *mut u32) -> i32>(p)),
            }
        };

        // SAFETY: `abi_version` was just resolved from the loaded library.
        let found_abi = unsafe { (vt.abi_version)() };
        if found_abi != ENGINE_EDITOR_ABI_VERSION {
            // SAFETY: closes handle on ABI mismatch.
            unsafe {
                let _ = dlclose(lib_handle);
            }
            return Err(format!("engine editor ABI version mismatch: expected {ENGINE_EDITOR_ABI_VERSION}, got {found_abi}"));
        }

        let cfg = EngineEditorConfig {
            abi_version: ENGINE_EDITOR_ABI_VERSION,
            struct_size: core::mem::size_of::<EngineEditorConfig>() as u32,
            pack_path: owned.pack_path.as_deref().map_or(core::ptr::null(), std::ffi::CStr::as_ptr),
            game_module_path: owned.game_module_path.as_deref().map_or(core::ptr::null(), std::ffi::CStr::as_ptr),
            fixed_dt: owned.fixed_dt,
            rewind_capacity: owned.rewind_capacity,
            viewport_width: owned.viewport_width,
            viewport_height: owned.viewport_height,
            rng_seed: owned.rng_seed,
        };
        let mut session_ptr: *mut c_void = core::ptr::null_mut();
        // SAFETY: `cfg` and `session_ptr` point to valid initialized stack storage on owner thread.
        let rc = unsafe { (vt.create_standalone)(&cfg, &mut session_ptr) };
        if rc != ENGINE_EDITOR_OK || session_ptr.is_null() {
            // SAFETY: closes handle when creation fails.
            unsafe {
                let _ = dlclose(lib_handle);
            }
            return Err(format!("engine_editor_create_standalone failed with status {rc}"));
        }
        Ok(Self { lib_handle, session_ptr, vt: Some(vt) })
    }

    fn last_error(&self) -> String {
        let Some(vt) = &self.vt else {
            return String::new();
        };
        // SAFETY: `session_ptr` is valid on this owner thread.
        let ptr = unsafe { (vt.last_error)(self.session_ptr) };
        if ptr.is_null() {
            return String::new();
        }
        // SAFETY: non-null NUL-terminated string from C11 FFI.
        unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }
}

#[cfg(unix)]
impl Drop for RawEditorSession {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn dlclose(handle: *mut core::ffi::c_void) -> i32;
        }
        if let Some(vt) = self.vt.take()
            && !self.session_ptr.is_null()
        {
            // SAFETY: `session_ptr` was created on this exact owner thread.
            unsafe { (vt.destroy)(self.session_ptr) };
            self.session_ptr = core::ptr::null_mut();
        }
        if !self.lib_handle.is_null() {
            // SAFETY: `lib_handle` was opened by `dlopen` on this exact owner thread.
            unsafe {
                let _ = dlclose(self.lib_handle);
            }
            self.lib_handle = core::ptr::null_mut();
        }
    }
}

#[cfg(unix)]
type EditorJob = Box<dyn FnOnce(&mut RawEditorSession) + Send>;

/// Safe dynamic wrapper around a loaded `libengine_editor_ffi.so` shared library.
///
/// All C11 FFI calls and session teardown run on a single pinned owner OS thread so
/// multi-threaded Tokio/Axum callers never trigger `ENGINE_EDITOR_THREAD_ERROR`.
pub struct DynamicEditorLibrary {
    #[cfg(unix)]
    tx: Option<std::sync::mpsc::Sender<EditorJob>>,
    #[cfg(unix)]
    worker: Option<std::thread::JoinHandle<()>>,
    #[cfg(unix)]
    has_render_rgba: bool,
}

impl DynamicEditorLibrary {
    /// Opens `path` with standalone default configuration (`320x240`).
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_with_config(path, &EngineEditorConfig::standalone(320, 240))
    }

    #[cfg(unix)]
    pub fn load_with_config(path: &Path, config: &EngineEditorConfig) -> Result<Self, String> {
        let owned_path = path.to_path_buf();
        let owned_cfg = OwnedEditorConfig {
            pack_path: if config.pack_path.is_null() {
                None
            } else {
                // SAFETY: caller passed a valid NUL-terminated `pack_path` or null.
                Some(unsafe { std::ffi::CStr::from_ptr(config.pack_path) }.to_owned())
            },
            game_module_path: if config.game_module_path.is_null() {
                None
            } else {
                // SAFETY: caller passed a valid NUL-terminated `game_module_path` or null.
                Some(unsafe { std::ffi::CStr::from_ptr(config.game_module_path) }.to_owned())
            },
            fixed_dt: config.fixed_dt,
            rewind_capacity: config.rewind_capacity,
            viewport_width: config.viewport_width,
            viewport_height: config.viewport_height,
            rng_seed: config.rng_seed,
        };

        let (tx, rx) = std::sync::mpsc::channel::<EditorJob>();
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<bool, String>>(1);

        let worker = std::thread::Builder::new()
            .name("openbof-editor-ffi".to_string())
            .spawn(move || {
                match RawEditorSession::open(&owned_path, &owned_cfg) {
                    Ok(mut session) => {
                        let has_rgba = session.vt.as_ref().is_some_and(|vt| vt.render_rgba.is_some());
                        let _ = init_tx.send(Ok(has_rgba));
                        while let Ok(job) = rx.recv() {
                            job(&mut session);
                        }
                        // `session` drops here on the exact owner thread.
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                    }
                }
            })
            .map_err(|e| format!("spawn openbof-editor-ffi owner thread: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(has_render_rgba)) => Ok(Self { tx: Some(tx), worker: Some(worker), has_render_rgba }),
            Ok(Err(err)) => {
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                let _ = worker.join();
                Err("openbof-editor-ffi owner thread exited during initialization".to_string())
            }
        }
    }

    #[cfg(not(unix))]
    pub fn load_with_config(path: &Path, _config: &EngineEditorConfig) -> Result<Self, String> {
        Err(format!("dynamic engine_editor loading ({}) is supported on unix hosts", path.display()))
    }

    #[cfg(unix)]
    fn call<T: Send + 'static>(&self, f: impl FnOnce(&mut RawEditorSession) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        let tx = self.tx.as_ref().ok_or_else(|| "engine editor session closed".to_string())?;
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        tx.send(Box::new(move |session| {
            let _ = reply_tx.send(f(session));
        }))
        .map_err(|_| "openbof-editor-ffi owner thread disconnected".to_string())?;
        reply_rx.recv().map_err(|_| "openbof-editor-ffi owner thread closed reply channel".to_string())?
    }

    #[cfg(unix)]
    pub fn has_render_rgba(&self) -> bool {
        self.has_render_rgba
    }

    #[cfg(not(unix))]
    pub fn has_render_rgba(&self) -> bool {
        false
    }

    #[cfg(unix)]
    pub fn last_error(&self) -> String {
        self.call(|s| Ok(s.last_error())).unwrap_or_default()
    }

    #[cfg(unix)]
    pub fn set_play_state(&mut self, state: u32) -> Result<(), String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.set_play_state)(s.session_ptr, state) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_set_play_state({state}) failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn step_ticks(&mut self, tick_count: u32) -> Result<(), String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.step_ticks)(s.session_ptr, tick_count) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_step_ticks({tick_count}) failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn rewind_to_tick(&mut self, target_tick: u64) -> Result<u64, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let mut restored = 0u64;
            let rc = unsafe { (vt.rewind_to_tick)(s.session_ptr, target_tick, &mut restored) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_rewind_to_tick({target_tick}) failed ({rc}): {}", s.last_error()));
            }
            Ok(restored)
        })
    }

    #[cfg(unix)]
    pub fn step_back(&mut self) -> Result<u64, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let mut restored = 0u64;
            let rc = unsafe { (vt.step_back)(s.session_ptr, &mut restored) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_step_back failed ({rc}): {}", s.last_error()));
            }
            Ok(restored)
        })
    }

    #[cfg(unix)]
    pub fn get_timeline(&self) -> Result<EngineEditorTimeline, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let mut tl = EngineEditorTimeline::zeroed();
            let rc = unsafe { (vt.get_timeline)(s.session_ptr, &mut tl) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_get_timeline failed ({rc}): {}", s.last_error()));
            }
            Ok(tl)
        })
    }

    #[cfg(unix)]
    pub fn list_prototypes_json(&self) -> Result<String, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.list_prototypes_json;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, buf, cap, written) }, "engine_editor_list_prototypes_json")
        })
    }

    #[cfg(unix)]
    pub fn stage_patch_prototype_json(&mut self, category: &str, id: &str, patch_json: &str) -> Result<(), String> {
        let c_cat = std::ffi::CString::new(category).map_err(|_| "invalid category".to_string())?;
        let c_id = std::ffi::CString::new(id).map_err(|_| "invalid prototype id".to_string())?;
        let c_patch = std::ffi::CString::new(patch_json).map_err(|_| "invalid patch JSON".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.stage_patch_prototype_json)(s.session_ptr, c_cat.as_ptr(), c_id.as_ptr(), c_patch.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_stage_patch_prototype_json failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn commit_prototypes(&mut self) -> Result<(), String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.commit_prototypes)(s.session_ptr) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_commit_prototypes failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn export_prototypes_toml(&self) -> Result<String, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.export_prototypes_toml;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, buf, cap, written) }, "engine_editor_export_prototypes_toml")
        })
    }

    #[cfg(unix)]
    pub fn vfs_list_json(&self, directory: &str) -> Result<String, String> {
        let c_dir = std::ffi::CString::new(directory).map_err(|_| "invalid directory".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.vfs_list_json;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, c_dir.as_ptr(), buf, cap, written) }, "engine_editor_vfs_list_json")
        })
    }

    #[cfg(unix)]
    pub fn vfs_read(&self, path: &str) -> Result<Vec<u8>, String> {
        let c_path = std::ffi::CString::new(path).map_err(|_| "invalid VFS path".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let mut needed: usize = 0;
            let rc = unsafe { (vt.vfs_read)(s.session_ptr, c_path.as_ptr(), core::ptr::null_mut(), 0, &mut needed) };
            if rc != ENGINE_EDITOR_OK && rc != ENGINE_EDITOR_BUFFER_TOO_SMALL {
                return Err(format!("engine_editor_vfs_read query failed ({rc}): {}", s.last_error()));
            }
            let mut buf = vec![0u8; needed];
            let mut written: usize = 0;
            let rc = unsafe { (vt.vfs_read)(s.session_ptr, c_path.as_ptr(), buf.as_mut_ptr(), buf.len(), &mut written) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_vfs_read failed ({rc}): {}", s.last_error()));
            }
            buf.truncate(written);
            Ok(buf)
        })
    }

    #[cfg(unix)]
    pub fn vfs_put_override(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let c_path = std::ffi::CString::new(path).map_err(|_| "invalid VFS path".to_string())?;
        let owned = bytes.to_vec();
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.vfs_put_override)(s.session_ptr, c_path.as_ptr(), owned.as_ptr(), owned.len()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_vfs_put_override failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn vfs_clear_override(&mut self, path: &str) -> Result<(), String> {
        let c_path = std::ffi::CString::new(path).map_err(|_| "invalid VFS path".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.vfs_clear_override)(s.session_ptr, c_path.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_vfs_clear_override failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn export_override_pack(&self, pack_id: &str, pack_name: &str, pack_version: &str, out_zip_path: &str) -> Result<(), String> {
        let c_id = std::ffi::CString::new(pack_id).map_err(|_| "invalid pack_id".to_string())?;
        let c_name = std::ffi::CString::new(pack_name).map_err(|_| "invalid pack_name".to_string())?;
        let c_ver = std::ffi::CString::new(pack_version).map_err(|_| "invalid pack_version".to_string())?;
        let c_out = std::ffi::CString::new(out_zip_path).map_err(|_| "invalid out_zip_path".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.export_override_pack)(s.session_ptr, c_id.as_ptr(), c_name.as_ptr(), c_ver.as_ptr(), c_out.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_export_override_pack failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn get_camera(&self) -> Result<EngineEditorCamera, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let mut cam = EngineEditorCamera::zeroed();
            let rc = unsafe { (vt.get_camera)(s.session_ptr, &mut cam) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_get_camera failed ({rc}): {}", s.last_error()));
            }
            Ok(cam)
        })
    }

    #[cfg(unix)]
    pub fn set_camera_override(&mut self, camera: &EngineEditorCamera) -> Result<(), String> {
        let cam = *camera;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.set_camera_override)(s.session_ptr, &cam) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_set_camera_override failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn query_domain_json(&self, domain_name: &str) -> Result<String, String> {
        let c_domain = std::ffi::CString::new(domain_name).map_err(|_| "invalid domain name".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.query_domain_json;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, c_domain.as_ptr(), buf, cap, written) }, "engine_editor_query_domain_json")
        })
    }

    #[cfg(unix)]
    pub fn exec_command(&mut self, command_line: &str) -> Result<String, String> {
        let c_cmd = std::ffi::CString::new(command_line).map_err(|_| "invalid console command".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.exec_command;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, c_cmd.as_ptr(), buf, cap, written) }, "engine_editor_exec_command")
        })
    }

    #[cfg(unix)]
    pub fn luau_eval(&mut self, mod_id: &str, chunk_name: &str, source: &str) -> Result<(), String> {
        let c_mod = std::ffi::CString::new(mod_id).map_err(|_| "invalid mod_id".to_string())?;
        let c_chunk = std::ffi::CString::new(chunk_name).map_err(|_| "invalid chunk_name".to_string())?;
        let c_src = std::ffi::CString::new(source).map_err(|_| "invalid Luau source".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.luau_eval)(s.session_ptr, c_mod.as_ptr(), c_chunk.as_ptr(), c_src.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_luau_eval failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn luau_reload_mod(&mut self, mod_id: &str, source: &str) -> Result<(), String> {
        let c_mod = std::ffi::CString::new(mod_id).map_err(|_| "invalid mod_id".to_string())?;
        let c_src = std::ffi::CString::new(source).map_err(|_| "invalid Luau source".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.luau_reload_mod)(s.session_ptr, c_mod.as_ptr(), c_src.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_luau_reload_mod failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn luau_take_rule_error(&mut self) -> Result<String, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.luau_take_rule_error;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, buf, cap, written) }, "engine_editor_luau_take_rule_error")
        })
    }

    #[cfg(unix)]
    pub fn cook_inspect_json(&self) -> Result<String, String> {
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let ptr = s.session_ptr;
            let func = vt.cook_inspect_json;
            read_c_query_string(|buf, cap, written| unsafe { func(ptr, buf, cap, written) }, "engine_editor_cook_inspect_json")
        })
    }

    #[cfg(unix)]
    pub fn cook_recook(&mut self, virtual_path: &str) -> Result<(), String> {
        let c_path = std::ffi::CString::new(virtual_path).map_err(|_| "invalid virtual_path".to_string())?;
        self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let rc = unsafe { (vt.cook_recook)(s.session_ptr, c_path.as_ptr()) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_cook_recook failed ({rc}): {}", s.last_error()));
            }
            Ok(())
        })
    }

    #[cfg(unix)]
    pub fn render_rgba(&mut self, width: u32, height: u32, out_rgba: &mut [u8]) -> Result<(), String> {
        let expected = out_rgba.len();
        let pixels = self.call(move |s| {
            let vt = s.vt.as_ref().ok_or_else(|| "engine editor not loaded".to_string())?;
            let func = vt.render_rgba.ok_or_else(|| "engine_editor_render_rgba not exported by loaded library".to_string())?;
            let mut buf = vec![0u8; expected];
            let mut out_w = width;
            let mut out_h = height;
            let rc = unsafe { func(s.session_ptr, buf.as_mut_ptr(), buf.len(), &mut out_w, &mut out_h) };
            if rc != ENGINE_EDITOR_OK {
                return Err(format!("engine_editor_render_rgba failed ({rc}) for {out_w}x{out_h}: {}", s.last_error()));
            }
            Ok(buf)
        })?;
        out_rgba.copy_from_slice(&pixels);
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for DynamicEditorLibrary {
    fn drop(&mut self) {
        // Closing `tx` ends the owner thread loop, which drops `RawEditorSession`
        // (`engine_editor_destroy` + `dlclose`) on the exact owner OS thread.
        drop(self.tx.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_editor_abi_contract_and_pod_layouts_match_c11_header() {
        assert_eq!(ENGINE_EDITOR_ABI_VERSION, 1);
        assert_eq!(REQUIRED_ENGINE_EDITOR_SYMBOLS.len(), 30);
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_abi_version"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_create_standalone"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_get_timeline"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_list_prototypes_json"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_vfs_list_json"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_query_domain_json"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_luau_eval"));
        assert!(REQUIRED_ENGINE_EDITOR_SYMBOLS.contains(&"engine_editor_cook_recook"));
        assert_eq!(OPTIONAL_RENDER_RGBA_SYMBOL, "engine_editor_render_rgba");

        assert_eq!(core::mem::size_of::<EngineEditorTimeline>(), 64);
        assert_eq!(core::mem::offset_of!(EngineEditorTimeline, play_state), 4);
        assert_eq!(core::mem::offset_of!(EngineEditorTimeline, current_tick), 8);
        assert_eq!(core::mem::offset_of!(EngineEditorTimeline, has_snapshots), 56);

        assert_eq!(core::mem::size_of::<EngineEditorCamera>(), 80);
        assert_eq!(core::mem::offset_of!(EngineEditorCamera, target), 8);
        assert_eq!(core::mem::offset_of!(EngineEditorCamera, rotation), 32);
        assert_eq!(core::mem::offset_of!(EngineEditorCamera, cut_epoch), 64);
        assert_eq!(core::mem::offset_of!(EngineEditorCamera, override_enabled), 74);

        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(core::mem::size_of::<EngineEditorConfig>(), 56);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, abi_version), 0);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, struct_size), 4);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, pack_path), 8);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, game_module_path), 16);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, fixed_dt), 24);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, rewind_capacity), 32);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, viewport_width), 36);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, viewport_height), 40);
            assert_eq!(core::mem::offset_of!(EngineEditorConfig, rng_seed), 48);
        }
    }

    #[cfg(unix)]
    #[test]
    fn live_engine_editor_ffi_library_smoke() {
        let Ok(lib_path) = std::env::var("ENGINE_EDITOR_FFI_LIB") else {
            return;
        };
        let mut lib = DynamicEditorLibrary::load(Path::new(&lib_path)).expect("load libengine_editor_ffi");
        let tl = lib.get_timeline().expect("timeline");
        assert_eq!(tl.play_state, ENGINE_EDITOR_PLAY_STOPPED);
        lib.set_play_state(ENGINE_EDITOR_PLAY_PAUSED).expect("pause");
        lib.step_ticks(2).expect("step 2");
        let tl2 = lib.get_timeline().expect("timeline after step");
        assert!(tl2.current_tick >= tl.current_tick + 2);
        let protos = lib.list_prototypes_json().expect("list prototypes");
        assert!(!protos.is_empty());
        let cook = lib.cook_inspect_json().expect("cook inspect");
        assert!(!cook.is_empty());
        if lib.has_render_rgba() {
            let mut rgba = vec![0u8; 64 * 64 * 4];
            lib.render_rgba(64, 64, &mut rgba).expect("render_rgba");
            assert!(rgba.iter().any(|&b| b != 0), "expected non-zero RGBA pixels");
        }
        // Prove owner-thread pinning: moving `lib` to a different OS thread must succeed with zero THREAD_ERROR.
        std::thread::spawn(move || {
            let tl3 = lib.get_timeline().expect("timeline from worker thread");
            assert!(tl3.current_tick >= tl2.current_tick);
            let _ = lib.list_prototypes_json().expect("prototypes from worker thread");
        })
        .join()
        .expect("join worker thread");
    }
}
