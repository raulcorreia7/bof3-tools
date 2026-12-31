//! Potato-fast, zero-dependency local HTTP Studio server and embedded Canvas2D/3D Artist UI.
//!
//! Works on any OS with zero GPU/Vulkan requirement: artists open the printed `http://127.0.0.1:<port>`
//! URL in any browser to access all 13 Studio workspaces backed by a deduplicated `schema = 1`
//! `Workspace`, non-destructive `LayerStack`, transactional `CommandHistory`, and swappable
//! `EngineHost`.

mod api_assets;
mod api_common;
mod api_editors;
mod api_engine;
mod api_media;
mod api_substitutions;
mod api_update;
mod routes;
#[cfg(test)]
mod tests;
mod ui;
mod ui_script;
mod ui_systems_js;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;

use crate::engine_host::{EngineHost, EngineHostFactory, EngineHostKind};
use crate::studio::cache::StudioAssetCache;
use crate::studio::history::CommandHistory;
use crate::studio::layers::LayerStack;
use crate::studio::substitutions::SubstitutionRegistry;
use crate::workspace::Workspace;

/// Maximum accepted HTTP request body size (16 MiB).
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;

/// Preallocated RGBA scratch buffer plus dirty-revision cached PNG frame for zero-churn viewport serving.
#[derive(Default)]
pub struct FrameRenderCache {
    pub rgba_buf: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub revision: u64,
    pub last_sig: Option<(u8, u64, u32, u32, u32, u32, u64)>,
}

/// Shared server state protecting the open workspace, layer stack, substitutions, cache, and host.
pub struct ServerState {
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
    pub bind_addr: String,
}

/// Configuration for launching the local Studio HTTP server.
#[derive(Clone, Debug, Default)]
pub struct ServeOptions {
    pub bind: String,
    pub open_browser: bool,
    pub disc_dir: Option<PathBuf>,
    pub static_dir: Option<PathBuf>,
}

impl ServerState {
    /// Builds server state from an open workspace, loading `layers.json`, `substitutions.json`,
    /// and auto-connecting the engine host. Works standalone with zero PS1 disc required.
    pub fn from_workspace(workspace: Workspace, bind_addr: String, media_dir: Option<PathBuf>) -> Self {
        Self::from_workspace_with_options(workspace, bind_addr, media_dir, None, None)
    }

    /// Builds server state with an optional retail disc directory attached for overlay inspection.
    pub fn from_workspace_with_disc(workspace: Workspace, bind_addr: String, media_dir: Option<PathBuf>, disc_dir: Option<PathBuf>) -> Self {
        Self::from_workspace_with_options(workspace, bind_addr, media_dir, disc_dir, None)
    }

    /// Builds server state with optional retail disc and static Svelte frontend directories.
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
            bind_addr,
        }
    }

    /// Returns `"retail_disc"` when a disc overlay is attached or imported assets exist; else `"standalone"`.
    pub(crate) fn workspace_mode_unlocked(&self, ws: &Workspace) -> &'static str {
        if self.disc_dir.is_some() || ws.index.assets.values().any(|a| a.source_archive.is_some()) { "retail_disc" } else { "standalone" }
    }

    /// Marks the cached live viewport PNG dirty so the next frame request re-renders and re-encodes.
    pub(crate) fn invalidate_frame_cache(&self) {
        if let Ok(mut fc) = self.frame_cache.lock() {
            fc.revision = fc.revision.saturating_add(1);
        }
    }
}

/// Parsed HTTP/1.1 request passed to route handlers.
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub body: Vec<u8>,
}

/// Serves the Studio web UI and JSON API on `bind` (for example `127.0.0.1:0`).
pub fn serve(workspace: Workspace, bind: &str, open_browser: bool) -> Result<(), String> {
    serve_with_options(workspace, ServeOptions { bind: bind.to_string(), open_browser, disc_dir: None, static_dir: None })
}

/// Serves the Studio web UI and JSON API with an optional retail disc overlay directory.
pub fn serve_with_disc(workspace: Workspace, bind: &str, open_browser: bool, disc_dir: Option<PathBuf>) -> Result<(), String> {
    serve_with_options(workspace, ServeOptions { bind: bind.to_string(), open_browser, disc_dir, static_dir: None })
}

/// Serves the Studio web UI (optional `--static-dir` Svelte bundle) and JSON API.
pub fn serve_with_options(workspace: Workspace, opts: ServeOptions) -> Result<(), String> {
    let listener = TcpListener::bind(&opts.bind).map_err(|e| format!("bind {}: {e}", opts.bind))?;
    let local_addr = listener.local_addr().map_err(|e| format!("local_addr: {e}"))?;
    let url = format!("http://{local_addr}");
    let mode = if opts.disc_dir.is_some() { "retail_disc" } else { "standalone" };
    println!("BOF3 Studio running at {url} (mode: {mode}, workspace: {})", workspace.root.display());
    if opts.open_browser {
        open_url(&url);
    }
    let state = Arc::new(ServerState::from_workspace_with_options(workspace, local_addr.to_string(), None, opts.disc_dir, opts.static_dir));
    for stream in listener.incoming().flatten() {
        let st = Arc::clone(&state);
        thread::spawn(move || {
            let _ = handle_connection(stream, &st);
        });
    }
    Ok(())
}

/// Handles one HTTP/1.1 request against `state` and writes the response.
pub fn handle_connection(mut stream: TcpStream, state: &ServerState) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let Some(req) = read_request(&mut stream)? else {
        return Ok(());
    };
    routes::dispatch(&mut stream, state, &req)
}

fn read_header_block(stream: &mut TcpStream) -> Result<Option<(Vec<u8>, usize)>, String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    loop {
        if buf.len() > MAX_HEADER_BYTES {
            return Err("HTTP headers exceeded maximum size".into());
        }
        match stream.read(&mut tmp) {
            Ok(0) => return Ok(None),
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    return Ok(Some((buf, pos + 4)));
                }
            }
            Err(e) => return Err(format!("read request: {e}")),
        }
    }
}

fn parse_request_head(head_bytes: &[u8]) -> Result<(String, String, String, usize), String> {
    let head = String::from_utf8_lossy(head_bytes);
    let mut lines = head.lines();
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let content_length = lines
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
        })
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(format!("request body too large: {content_length} > {MAX_BODY_BYTES}"));
    }
    Ok((method, path.to_string(), query.to_string(), content_length))
}

fn read_body_bytes(stream: &mut TcpStream, initial: &[u8], content_length: usize) -> Result<Vec<u8>, String> {
    let mut body = initial.to_vec();
    let mut tmp = [0u8; 4096];
    while body.len() < content_length {
        let take = (content_length - body.len()).min(tmp.len());
        match stream.read(&mut tmp[..take]) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(e) => return Err(format!("read request body: {e}")),
        }
    }
    body.truncate(content_length);
    Ok(body)
}

fn read_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, String> {
    let Some((buf, header_end)) = read_header_block(stream)? else {
        return Ok(None);
    };
    let (method, path, query, content_length) = parse_request_head(&buf[..header_end])?;
    let body = read_body_bytes(stream, &buf[header_end..], content_length)?;
    Ok(Some(HttpRequest { method, path, query, body }))
}

pub(crate) fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\n\
         Cross-Origin-Embedder-Policy: require-corp\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(body).map_err(|e| e.to_string())
}

pub(crate) fn mime_for_path(rel_path: &str) -> &'static str {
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

pub(crate) fn serve_static_asset(stream: &mut TcpStream, static_dir: &Path, raw_path: &str) -> Result<(), String> {
    let trimmed = raw_path.trim_start_matches('/');
    let rel = if trimmed.is_empty() { "index.html" } else { trimmed };
    let safe_rel = match validate_safe_rel_path(rel) {
        Ok(p) => p,
        Err(msg) => return write_error(stream, "400 Bad Request", &msg),
    };
    let root = match std::fs::canonicalize(static_dir) {
        Ok(p) => p,
        Err(_) => return write_error(stream, "404 Not Found", "static root unavailable"),
    };
    let candidate = root.join(&safe_rel);
    let canonical = match std::fs::canonicalize(&candidate) {
        Ok(p) => p,
        Err(_) => return write_error(stream, "404 Not Found", "static asset not found"),
    };
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return write_error(stream, "403 Forbidden", "path escapes static root");
    }
    let bytes = std::fs::read(&canonical).map_err(|e| format!("read static asset: {e}"))?;
    write_response(stream, "200 OK", mime_for_path(&safe_rel), &bytes)
}

pub(crate) fn write_download(stream: &mut TcpStream, content_type: &str, filename: &str, body: &[u8]) -> Result<(), String> {
    let safe_name: String = filename.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Disposition: attachment; filename=\"{safe_name}\"\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(body).map_err(|e| e.to_string())
}

pub(crate) fn write_json<T: Serialize>(stream: &mut TcpStream, status: &str, value: &T) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|e| format!("serialize JSON: {e}"))?;
    write_response(stream, status, "application/json", &body)
}

pub(crate) fn write_error(stream: &mut TcpStream, status: &str, message: &str) -> Result<(), String> {
    write_json(stream, status, &json!({ "error": message }))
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
pub(crate) fn validate_safe_rel_path(raw: &str) -> Result<String, String> {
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

pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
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

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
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

fn open_url(url: &str) {
    #[cfg(target_os = "linux")]
    let cmd = ("xdg-open", [url]);
    #[cfg(target_os = "macos")]
    let cmd = ("open", [url]);
    #[cfg(target_os = "windows")]
    let cmd = ("cmd", ["/c", "start", "", url]);
    let _ = std::process::Command::new(cmd.0).args(cmd.1).spawn();
}

/// Ensures the default workspace directory path is derived safely outside the read-only disc.
pub fn default_workspace_dir(disc: Option<&PathBuf>) -> PathBuf {
    disc.and_then(|d| d.parent()).map(|p| p.join("bof3-studio-workspace")).unwrap_or_else(|| PathBuf::from("bof3-studio-workspace"))
}
