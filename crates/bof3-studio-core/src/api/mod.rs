//! Transport-agnostic headless Studio API core (`StudioState`, `ApiRequest`, `ApiResponse`,
//! `FramePacket`, and all 52 Studio authoring routes with zero `TcpStream` coupling).

pub(crate) mod api_assets;
pub(crate) mod api_common;
pub(crate) mod api_editors;
pub(crate) mod api_engine;
pub(crate) mod api_media;
pub(crate) mod api_substitutions;
pub(crate) mod api_update;
pub mod routes;

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::json;

use crate::data_dir::DataDirLayout;
use crate::engine_host::{EngineHost, EngineHostFactory, EngineHostKind, PlayMode};
use crate::studio::cache::StudioAssetCache;
use crate::studio::history::CommandHistory;
use crate::studio::layers::LayerStack;
use crate::studio::substitutions::SubstitutionRegistry;
use crate::workspace::Workspace;

/// Maximum accepted HTTP request body size (16 MiB).
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// Binary WebSocket frame magic header (`B3FR` + 12-byte little-endian metadata = 16 bytes).
pub const FRAME_MAGIC: [u8; 4] = *b"B3FR";
pub const FRAME_FORMAT_RGBA8: u8 = 0;
pub const FRAME_FORMAT_PNG: u8 = 1;

/// Preallocated RGBA scratch buffer plus dirty-revision cached PNG frame for zero-churn viewport serving.
#[derive(Default)]
pub struct FrameRenderCache {
    pub rgba_buf: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub revision: u64,
    pub last_sig: Option<(u8, u64, u32, u32, u32, u32, u64)>,
}

/// Compact binary frame packet for WebSocket `B3FR` streaming (raw RGBA8 or PNG).
#[derive(Clone, Debug)]
pub struct FramePacket {
    pub width: u16,
    pub height: u16,
    pub frame_index: u32,
    pub mode: u8,
    pub format: u8,
    pub signature: (u8, u64, u32, u32, u32, u32, u64),
    pub payload: Vec<u8>,
}

impl FramePacket {
    /// Encodes the 16-byte little-endian `B3FR` wire header followed by pixel payload bytes.
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.payload.len());
        out.extend_from_slice(&FRAME_MAGIC);
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.frame_index.to_le_bytes());
        out.push(self.format);
        out.push(self.mode);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&self.payload);
        out
    }
}

/// Shared headless Studio state protecting the workspace, layer stack, substitutions, cache, and host.
pub struct StudioState {
    pub workspace: Mutex<Workspace>,
    pub layers: Mutex<LayerStack>,
    pub substitutions: Mutex<SubstitutionRegistry>,
    pub asset_cache: Mutex<StudioAssetCache>,
    pub frame_cache: Mutex<FrameRenderCache>,
    pub history: Mutex<CommandHistory>,
    pub engine_host: Mutex<Box<dyn EngineHost + Send>>,
    pub engine_host_kind: EngineHostKind,
    pub memcard: Mutex<Option<(String, Vec<u8>)>>,
    pub media_dir: Option<PathBuf>,
    pub disc_dir: Option<PathBuf>,
    pub static_dir: Option<PathBuf>,
    pub data_layout: Option<DataDirLayout>,
    pub bind_addr: String,
}

/// Configuration for launching the local Studio HTTP server.
#[derive(Clone, Debug, Default)]
pub struct ServeOptions {
    pub bind: String,
    pub open_browser: bool,
    pub data_dir: Option<PathBuf>,
    pub disc_dir: Option<PathBuf>,
    pub mods_dir: Option<PathBuf>,
    pub saves_dir: Option<PathBuf>,
    pub vfs_dir: Option<PathBuf>,
    pub slices_dir: Option<PathBuf>,
    pub static_dir: Option<PathBuf>,
}

impl ServeOptions {
    /// Auto-discovers subdirectories under `data_dir` (or `BOF3_DATA_DIR` when unset)
    /// without overwriting explicit CLI options, returning the resolved layout if any.
    pub fn resolve_data_dir(&mut self) -> Option<DataDirLayout> {
        let mut layout = match self.data_dir.as_deref() {
            Some(root) => DataDirLayout::discover(root),
            None => DataDirLayout::from_env()?,
        };
        if self.disc_dir.is_none() {
            self.disc_dir = layout.disc_dir.clone();
        } else {
            layout.disc_dir = self.disc_dir.clone();
        }
        if self.mods_dir.is_none() {
            self.mods_dir = layout.mods_dir.clone();
        } else {
            layout.mods_dir = self.mods_dir.clone();
        }
        if self.saves_dir.is_none() {
            self.saves_dir = layout.saves_dir.clone();
        } else {
            layout.saves_dir = self.saves_dir.clone();
        }
        if self.vfs_dir.is_none() {
            self.vfs_dir = layout.vfs_dir.clone();
        } else {
            layout.vfs_dir = self.vfs_dir.clone();
        }
        if self.slices_dir.is_none() {
            self.slices_dir = layout.slices_dir.clone();
        } else {
            layout.slices_dir = self.slices_dir.clone();
        }
        Some(layout)
    }
}

impl StudioState {
    /// Builds Studio state from an open workspace, loading `layers.json`, `substitutions.json`,
    /// and auto-connecting the engine host. Works standalone with zero PS1 disc required.
    pub fn from_workspace(workspace: Workspace, bind_addr: String, media_dir: Option<PathBuf>) -> Self {
        Self::from_workspace_with_options(workspace, bind_addr, media_dir, None, None)
    }

    /// Builds Studio state with an optional retail disc directory attached for overlay inspection.
    pub fn from_workspace_with_disc(workspace: Workspace, bind_addr: String, media_dir: Option<PathBuf>, disc_dir: Option<PathBuf>) -> Self {
        Self::from_workspace_with_options(workspace, bind_addr, media_dir, disc_dir, None)
    }

    /// Builds Studio state with optional retail disc and static Svelte frontend directories.
    pub fn from_workspace_with_options(workspace: Workspace, bind_addr: String, media_dir: Option<PathBuf>, disc_dir: Option<PathBuf>, static_dir: Option<PathBuf>) -> Self {
        let layers = LayerStack::load_from_workspace(&workspace).unwrap_or_default();
        let substitutions = SubstitutionRegistry::load_from_workspace(&workspace).unwrap_or_default();
        let mods_root = workspace.root.join("mods");
        let (engine_host_kind, engine_host) = EngineHostFactory::auto_connect(Some(workspace.root.clone()), Some(mods_root));
        Self {
            workspace: Mutex::new(workspace),
            layers: Mutex::new(layers),
            substitutions: Mutex::new(substitutions),
            asset_cache: Mutex::new(StudioAssetCache::default()),
            frame_cache: Mutex::new(FrameRenderCache::default()),
            history: Mutex::new(CommandHistory::default()),
            engine_host: Mutex::new(engine_host),
            engine_host_kind,
            memcard: Mutex::new(None),
            media_dir,
            disc_dir,
            static_dir,
            data_layout: None,
            bind_addr,
        }
    }

    /// Attaches a resolved `--data-dir` / `BOF3_DATA_DIR` layout to this Studio state.
    pub fn with_data_dirs(mut self, data_layout: Option<DataDirLayout>) -> Self {
        if self.disc_dir.is_none() {
            self.disc_dir = data_layout.as_ref().and_then(|d| d.disc_dir.clone());
        }
        self.data_layout = data_layout;
        self
    }

    /// Returns `"retail_disc"` when a disc overlay is attached or imported assets exist; else `"standalone"`.
    pub(crate) fn workspace_mode_unlocked(&self, ws: &Workspace) -> &'static str {
        if self.disc_dir.is_some() || ws.index.assets.values().any(|a| a.source_archive.is_some()) { "retail_disc" } else { "standalone" }
    }

    /// Marks the cached live viewport frame dirty so the next request re-renders.
    pub fn invalidate_frame_cache(&self) {
        if let Ok(mut fc) = self.frame_cache.lock() {
            fc.revision = fc.revision.saturating_add(1);
        }
    }

    /// Renders a raw RGBA8 binary frame packet directly from `EngineHost` without PNG encoding overhead.
    /// When `advance_tick` is true and the host is in `PlayMode::Playing`, advances one fixed 1/60s tick first.
    pub fn render_frame_rgba_packet(&self, width: u32, height: u32, advance_tick: bool) -> Result<FramePacket, String> {
        let w = width.clamp(32, 640);
        let h = height.clamp(32, 360);
        let mut host = self.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())?;
        if advance_tick && host.mode() == PlayMode::Playing {
            let _ = host.tick(1.0 / 60.0);
        }
        let m = host.poll_metrics();
        let mode = host.mode() as u8;
        let mut fc = self.frame_cache.lock().map_err(|_| "frame cache lock poisoned".to_string())?;
        let sig = (mode, m.frame_index, m.hot_reload_count, m.entity_count, w, h, fc.revision);
        let needed = (w as usize) * (h as usize) * 4;
        if fc.last_sig != Some(sig) || fc.rgba_buf.len() != needed {
            if fc.rgba_buf.len() != needed {
                fc.rgba_buf.resize(needed, 0);
            }
            host.render_rgba(w, h, &mut fc.rgba_buf)?;
            fc.png_bytes.clear();
            fc.last_sig = Some(sig);
        }
        Ok(FramePacket { width: w as u16, height: h as u16, frame_index: m.frame_index as u32, mode, format: FRAME_FORMAT_RGBA8, signature: sig, payload: fc.rgba_buf.clone() })
    }
}

/// Transport-agnostic request passed into `api::routes::dispatch`.
#[derive(Clone, Debug)]
pub struct ApiRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub body: Vec<u8>,
}

impl ApiRequest {
    pub fn get(target: &str) -> Self {
        Self::new("GET", target, Vec::new())
    }

    pub fn post(target: &str, body: Vec<u8>) -> Self {
        Self::new("POST", target, body)
    }

    pub fn new(method: &str, target: &str, body: Vec<u8>) -> Self {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Self { method: method.to_string(), path: path.to_string(), query: query.to_string(), body }
    }
}

/// Transport-agnostic response produced by Studio API route handlers.
#[derive(Clone, Debug)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub content_disposition: Option<String>,
    pub body: Vec<u8>,
}

impl ApiResponse {
    pub fn bytes(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self { status, content_type, content_disposition: None, body }
    }

    pub fn json<T: Serialize>(status: u16, value: &T) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self::bytes(status, "application/json", body),
            Err(e) => Self::error(500, &format!("serialize JSON: {e}")),
        }
    }

    pub fn ok_json<T: Serialize>(value: &T) -> Self {
        Self::json(200, value)
    }

    pub fn error(status: u16, message: &str) -> Self {
        let body = serde_json::to_vec(&json!({ "error": message })).unwrap_or_else(|_| b"{\"error\":\"internal error\"}".to_vec());
        Self::bytes(status, "application/json", body)
    }

    pub fn download(content_type: &'static str, filename: &str, body: Vec<u8>) -> Self {
        let safe_name: String = filename.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
        Self { status: 200, content_type, content_disposition: Some(format!("attachment; filename=\"{safe_name}\"")), body }
    }
}

pub fn mime_for_path(rel_path: &str) -> &'static str {
    match Path::new(rel_path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "toml" | "luau" | "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "woff2" => "font/woff2",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "glb" => "model/gltf-binary",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

pub(crate) fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        if k == key {
            return Some(url_decode(v));
        }
    }
    None
}

pub(crate) fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if cleaned.is_empty() { "custom-pack".into() } else { cleaned }
}

/// Strictly validates a relative logical or filesystem path against traversal escapes.
pub fn validate_safe_rel_path(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("empty path".into());
    }
    if raw.contains('\0') || raw.contains('\\') {
        return Err("invalid path separator or NUL byte".into());
    }
    if raw.starts_with('/') || (raw.len() >= 2 && raw.as_bytes()[1] == b':') {
        return Err("absolute paths are forbidden".into());
    }
    let path = Path::new(raw);
    let mut parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str().ok_or_else(|| "non-UTF-8 path segment".to_string())?;
                if s.is_empty() {
                    continue;
                }
                parts.push(s);
            }
            Component::CurDir => continue,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err("path traversal is forbidden".into()),
        }
    }
    if parts.is_empty() {
        return Err("empty normalized path".into());
    }
    Ok(parts.join("/"))
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 character".into()),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Ensures the default workspace directory path is derived safely outside the read-only disc.
pub fn default_workspace_dir(disc: Option<&PathBuf>) -> PathBuf {
    disc.and_then(|d| d.parent()).map(|p| p.join("bof3-studio-workspace")).unwrap_or_else(|| PathBuf::from("bof3-studio-workspace"))
}
