//! High-performance Axum 0.8 HTTP + binary WebSocket (`B3FR`) + SSE Studio router
//! and standalone local server (`bof3-edit serve`).

use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Bytes, to_bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Request, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::serve::ListenerExt;
use futures_util::{SinkExt, StreamExt, stream};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::api::{ApiRequest, ApiResponse, MAX_BODY_BYTES, ServeOptions, StudioState, mime_for_path, query_param, routes, validate_safe_rel_path};
use crate::engine_host::{HostInputState, LogEntry, PlayMode};
use crate::workspace::Workspace;

/// Mountable Axum sub-router exposing all `/api/v1/studio/*` REST endpoints,
/// the binary WebSocket engine frame stream (`/engine/ws`), and the SSE telemetry/log stream (`/engine/events`).
pub fn studio_api_router(state: Arc<StudioState>) -> Router {
    Router::new().route("/engine/ws", get(engine_ws_upgrade)).route("/engine/events", get(engine_sse_events)).route("/{*rest}", any(dispatch_studio_rest)).with_state(state)
}

/// Complete standalone Axum router used by `bof3-edit serve`: mounts `/api/v1/health`,
/// `/api/v1/capabilities`, `/api/v1/studio/*`, and optional canonicalized `--static-dir`.
pub fn standalone_router(state: Arc<StudioState>) -> Router {
    let studio_nested = studio_api_router(Arc::clone(&state));
    Router::new()
        .route("/api/v1/health", get(health_handler))
        .route("/api/v1/capabilities", get(capabilities_handler))
        .route("/", get(static_index_handler))
        .route("/{*path}", get(static_file_handler))
        .with_state(state)
        .nest("/api/v1/studio", studio_nested)
        .layer(middleware::from_fn(isolate_headers))
}

/// Serves the Studio API and optional static Svelte bundle on `bind`.
pub fn serve(workspace: Workspace, bind: &str, open_browser: bool) -> Result<(), String> {
    serve_with_options(workspace, ServeOptions { bind: bind.to_string(), open_browser, ..ServeOptions::default() })
}

/// Serves the Studio API with an optional retail disc overlay directory.
pub fn serve_with_disc(workspace: Workspace, bind: &str, open_browser: bool, disc_dir: Option<std::path::PathBuf>) -> Result<(), String> {
    serve_with_options(workspace, ServeOptions { bind: bind.to_string(), open_browser, disc_dir, ..ServeOptions::default() })
}

/// Runs the multi-threaded Tokio + Axum Studio server until Ctrl-C / SIGTERM.
pub fn serve_with_options(workspace: Workspace, mut opts: ServeOptions) -> Result<(), String> {
    let data_layout = opts.resolve_data_dir();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| format!("build Tokio runtime: {e}"))?;
    rt.block_on(async move {
        let listener = TcpListener::bind(&opts.bind).await.map_err(|e| format!("bind {}: {e}", opts.bind))?;
        let local_addr = listener.local_addr().map_err(|e| format!("local_addr: {e}"))?;
        let url = format!("http://{local_addr}");
        let mode = if opts.disc_dir.is_some() { "retail_disc" } else { "standalone" };
        println!("BOF3 Studio running at {url} (mode: {mode}, workspace: {})", workspace.root.display());
        if opts.open_browser {
            open_url(&url);
        }
        let state = Arc::new(StudioState::from_workspace_with_options(workspace, local_addr.to_string(), None, opts.disc_dir, opts.static_dir).with_data_dirs(data_layout));
        let app = standalone_router(state);
        let listener = listener.tap_io(|socket| {
            let _ = socket.set_nodelay(true);
        });
        axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await.map_err(|e| format!("serve: {e}"))
    })
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {},
                _ = tokio::signal::ctrl_c() => {},
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn to_axum_response(resp: ApiResponse) -> Response {
    let status = StatusCode::from_u16(resp.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut out = (status, resp.body).into_response();
    let headers = out.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(resp.content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if let Some(disp) = resp.content_disposition
        && let Ok(val) = HeaderValue::from_str(&disp)
    {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }
    out
}

async fn health_handler(State(state): State<Arc<StudioState>>) -> Response {
    to_axum_response(routes::dispatch(&state, &ApiRequest::get("/api/v1/health")))
}

async fn capabilities_handler(State(state): State<Arc<StudioState>>) -> Response {
    to_axum_response(routes::dispatch(&state, &ApiRequest::get("/api/v1/capabilities")))
}

async fn dispatch_studio_rest(State(state): State<Arc<StudioState>>, AxumPath(rest): AxumPath<String>, request: Request) -> Response {
    let method = request.method().as_str().to_string();
    let query = request.uri().query().unwrap_or("").to_string();
    let body = match to_bytes(request.into_body(), MAX_BODY_BYTES).await {
        Ok(b) => b.to_vec(),
        Err(_) => return to_axum_response(ApiResponse::error(413, "request body exceeds maximum size")),
    };
    let req = ApiRequest { method, path: format!("/api/{rest}"), query, body };
    match tokio::task::spawn_blocking(move || routes::dispatch(&state, &req)).await {
        Ok(resp) => to_axum_response(resp),
        Err(_) => to_axum_response(ApiResponse::error(500, "studio worker panicked")),
    }
}

async fn engine_ws_upgrade(ws: WebSocketUpgrade, State(state): State<Arc<StudioState>>, uri: Uri) -> Response {
    let query = uri.query().unwrap_or("");
    let init_w = query_param(query, "w").and_then(|s| s.parse::<u32>().ok()).unwrap_or(320).clamp(32, 640);
    let init_h = query_param(query, "h").and_then(|s| s.parse::<u32>().ok()).unwrap_or(180).clamp(32, 360);
    let hz = query_param(query, "hz").and_then(|s| s.parse::<u64>().ok()).unwrap_or(30).clamp(5, 60);
    ws.on_upgrade(move |socket| handle_engine_ws(socket, state, init_w, init_h, hz))
}

async fn handle_engine_ws(socket: WebSocket, state: Arc<StudioState>, mut width: u32, mut height: u32, hz: u64) {
    let (mut sender, mut receiver) = socket.split();
    let mut ticker = tokio::time::interval(Duration::from_millis((1000 / hz).max(16)));
    let mut last_sig = None;

    // Immediately emit an initial frame so clients render on connect without advancing simulation state.
    if let Ok(Ok(packet)) = tokio::task::spawn_blocking({
        let st = Arc::clone(&state);
        move || st.render_frame_rgba_packet(width, height, false)
    })
    .await
    {
        last_sig = Some(packet.signature);
        if sender.send(Message::Binary(Bytes::from(packet.to_wire_bytes()))).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let st = Arc::clone(&state);
                let w = width;
                let h = height;
                let Ok(Ok(packet)) = tokio::task::spawn_blocking(move || st.render_frame_rgba_packet(w, h, true)).await else {
                    continue;
                };
                if last_sig == Some(packet.signature) {
                    continue;
                }
                last_sig = Some(packet.signature);
                if sender.send(Message::Binary(Bytes::from(packet.to_wire_bytes()))).await.is_err() {
                    break;
                }
            }
            incoming = receiver.next() => {
                let Some(Ok(msg)) = incoming else { break };
                match msg {
                    Message::Text(text) => {
                        if let Ok(cmd) = serde_json::from_str::<Value>(&text) {
                            match cmd["op"].as_str().unwrap_or("") {
                                "resize" => {
                                    width = cmd["w"].as_u64().map(|v| v as u32).unwrap_or(width).clamp(32, 640);
                                    height = cmd["h"].as_u64().map(|v| v as u32).unwrap_or(height).clamp(32, 360);
                                    last_sig = None;
                                }
                                "mode" => {
                                    let action = cmd["action"].as_str().unwrap_or("").to_string();
                                    let st = Arc::clone(&state);
                                    let _ = tokio::task::spawn_blocking(move || {
                                        if let Ok(mut host) = st.engine_host.lock() {
                                            let _ = match action.as_str() {
                                                "play" => host.set_mode(PlayMode::Playing).map(|_| ()),
                                                "pause" => host.set_mode(PlayMode::Paused).map(|_| ()),
                                                "stop" => host.set_mode(PlayMode::Stopped).map(|_| ()),
                                                "step" => host.step_frame(),
                                                "hot_reload" => host.hot_reload(),
                                                _ => Ok(()),
                                            };
                                            st.invalidate_frame_cache();
                                        }
                                    }).await;
                                    last_sig = None;
                                }
                                "input" => {
                                    if let Ok(input) = serde_json::from_value::<HostInputState>(cmd["state"].clone()) {
                                        let st = Arc::clone(&state);
                                        let _ = tokio::task::spawn_blocking(move || {
                                            if let Ok(mut host) = st.engine_host.lock() {
                                                host.set_input(input);
                                                st.invalidate_frame_cache();
                                            }
                                        }).await;
                                        last_sig = None;
                                    }
                                }
                                "replay" => {
                                    let frames = cmd["frames"].as_u64().unwrap_or(1).clamp(1, 300);
                                    for _ in 0..frames {
                                        let st = Arc::clone(&state);
                                        let w = width;
                                        let h = height;
                                        let Ok(Ok(packet)) = tokio::task::spawn_blocking(move || {
                                            if let Ok(mut host) = st.engine_host.lock() {
                                                let _ = host.step_frame();
                                                st.invalidate_frame_cache();
                                            }
                                            st.render_frame_rgba_packet(w, h, false)
                                        })
                                        .await
                                        else {
                                            break;
                                        };
                                        last_sig = Some(packet.signature);
                                        if sender.send(Message::Binary(Bytes::from(packet.to_wire_bytes()))).await.is_err() {
                                            return;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Message::Close(_) => break,
                    Message::Ping(payload) => {
                        if sender.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn engine_sse_events(State(state): State<Arc<StudioState>>) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let stream = stream::unfold(state, |st| async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let payload = tokio::task::spawn_blocking({
            let st_inner = Arc::clone(&st);
            move || {
                let Ok(mut host) = st_inner.engine_host.lock() else {
                    return json!({ "error": "lock poisoned" }).to_string();
                };
                let mut logs: Vec<LogEntry> = Vec::new();
                host.drain_logs(&mut logs);
                json!({
                    "mode": host.mode(),
                    "metrics": host.poll_metrics(),
                    "logs": logs
                })
                .to_string()
            }
        })
        .await
        .unwrap_or_else(|_| "{}".to_string());
        Some((Ok(Event::default().event("telemetry").data(payload)), st))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn static_index_handler(State(state): State<Arc<StudioState>>) -> Response {
    if let Some(dir) = state.static_dir.clone() {
        serve_static_path(dir, "index.html").await
    } else {
        let html = "<!doctype html><meta charset=\"utf-8\"><title>BOF3 Studio API</title>\
            <body style=\"font-family:system-ui,sans-serif;background:#0e1116;color:#e6edf3;padding:2rem\">\
            <h1>BOF3 Studio API Ready</h1>\
            <p>Pass <code>--static-dir &lt;DIST&gt;</code> to serve the unified Svelte 5 Studio UI, \
            or connect the Studio frontend to <code>/api/v1/capabilities</code> and <code>/api/v1/studio/*</code>.</p>\
            </body>";
        to_axum_response(ApiResponse::bytes(200, "text/html; charset=utf-8", html.as_bytes().to_vec()))
    }
}

async fn static_file_handler(State(state): State<Arc<StudioState>>, AxumPath(path): AxumPath<String>) -> Response {
    let Some(dir) = state.static_dir.clone() else {
        return to_axum_response(ApiResponse::error(404, "static UI not configured; pass --static-dir"));
    };
    serve_static_path(dir, &path).await
}

async fn serve_static_path(static_dir: std::path::PathBuf, raw_path: &str) -> Response {
    let raw = raw_path.to_string();
    let result = tokio::task::spawn_blocking(move || read_static_asset(&static_dir, &raw)).await;
    match result {
        Ok(resp) => to_axum_response(resp),
        Err(_) => to_axum_response(ApiResponse::error(500, "static asset worker failed")),
    }
}

fn read_static_asset(static_dir: &Path, raw_path: &str) -> ApiResponse {
    let trimmed = raw_path.trim_start_matches('/');
    let rel = if trimmed.is_empty() { "index.html" } else { trimmed };
    let safe_rel = match validate_safe_rel_path(rel) {
        Ok(p) => p,
        Err(msg) => return ApiResponse::error(400, &msg),
    };
    let Ok(root) = std::fs::canonicalize(static_dir) else {
        return ApiResponse::error(404, "static root unavailable");
    };
    let Ok(canonical) = std::fs::canonicalize(root.join(&safe_rel)) else {
        return ApiResponse::error(404, "static asset not found");
    };
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return ApiResponse::error(403, "path escapes static root");
    }
    match std::fs::read(&canonical) {
        Ok(bytes) => ApiResponse::bytes(200, mime_for_path(&safe_rel), bytes),
        Err(e) => ApiResponse::error(500, &format!("read static asset: {e}")),
    }
}

fn is_trustworthy_origin(request: &Request) -> bool {
    if request.uri().scheme_str().is_some_and(|s| s.eq_ignore_ascii_case("https")) {
        return true;
    }
    if request.headers().get("x-forwarded-proto").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).is_some_and(|p| p.trim().eq_ignore_ascii_case("https")) {
        return true;
    }
    let Some(raw_host) = request.headers().get(header::HOST).and_then(|v| v.to_str().ok()).or_else(|| request.uri().host()) else {
        return true;
    };
    let host = if let Some(rest) = raw_host.trim().strip_prefix('[') { rest.split(']').next().unwrap_or("") } else { raw_host.trim().split(':').next().unwrap_or("") };
    let lower = host.trim().to_ascii_lowercase();
    lower == "localhost" || lower.ends_with(".localhost") || lower == "::1" || lower.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

async fn isolate_headers(request: Request, next: Next) -> Response {
    let trustworthy = is_trustworthy_origin(&request);
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    if trustworthy {
        headers.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
        headers.insert("cross-origin-embedder-policy", HeaderValue::from_static("require-corp"));
        headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    } else {
        headers.insert("cross-origin-resource-policy", HeaderValue::from_static("cross-origin"));
    }
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{FRAME_FORMAT_RGBA8, FRAME_MAGIC, base64_encode};
    use axum::body::Body;
    use image::{ImageBuffer, ImageFormat, Rgba};
    use std::collections::BTreeMap;
    use std::io::Cursor;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tower::ServiceExt;

    async fn send_req(app: &Router, method: &str, uri: &str, body: Option<&[u8]>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(uri);
        if body.is_some() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        let req = builder.body(Body::from(body.unwrap_or(&[]).to_vec())).expect("build request");
        let resp = app.clone().oneshot(req).await.expect("oneshot");
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = to_bytes(resp.into_body(), MAX_BODY_BYTES).await.expect("read body").to_vec();
        (status, headers, bytes)
    }

    fn synthetic_png() -> Vec<u8> {
        let mut img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                let px = if x == 4 && y == 4 { Rgba([255, 40, 20, 255]) } else { Rgba([100, 120, 140, 255]) };
                img.put_pixel(x, y, px);
            }
        }
        let mut cursor = Cursor::new(Vec::new());
        img.write_to(&mut cursor, ImageFormat::Png).expect("encode png");
        cursor.into_inner()
    }

    #[test]
    fn path_traversal_validator_blocks_escapes() {
        assert!(validate_safe_rel_path("../secret").is_err());
        assert!(validate_safe_rel_path("textures/../../etc/passwd").is_err());
        assert!(validate_safe_rel_path("/etc/passwd").is_err());
        assert!(validate_safe_rel_path("a\\b.png").is_err());
        assert!(validate_safe_rel_path("C:/windows/win.ini").is_err());
        assert_eq!(validate_safe_rel_path("textures/hero.png").expect("valid"), "textures/hero.png");
    }

    #[tokio::test]
    async fn axum_router_serves_all_studio_routes_and_guards_traversal() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-axum-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("open ws");
        let png = synthetic_png();
        ws.put_asset("textures/test.png", "texture", &png, None, None, BTreeMap::new()).expect("put png");
        ws.put_asset("textures/dup.png", "texture", &png, None, None, BTreeMap::new()).expect("put dup");
        ws.save().expect("save");
        let state = Arc::new(StudioState::from_workspace(ws, "127.0.0.1:0".into(), None));
        let app = standalone_router(Arc::clone(&state));

        // Health & capabilities
        let (status, headers, b) = send_req(&app, "GET", "/api/v1/health", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["cross-origin-opener-policy"], "same-origin");
        let health: Value = serde_json::from_slice(&b).expect("health");
        assert_eq!(health["ok"], true);
        assert_eq!(health["studio"], true);

        let (status, _, b) = send_req(&app, "GET", "/api/v1/capabilities", None).await;
        assert_eq!(status, StatusCode::OK);
        let caps: Value = serde_json::from_slice(&b).expect("caps");
        assert_eq!(caps["schema"], 1);
        assert_eq!(caps["binary_ws"], true);
        assert_eq!(caps["workspaces"].as_array().map(Vec::len), Some(13));

        // Stats, dedup, traversal guard, hex
        let (status, _, b) = send_req(&app, "GET", "/api/v1/studio/stats", None).await;
        assert_eq!(status, StatusCode::OK);
        let stats: Value = serde_json::from_slice(&b).expect("stats");
        assert_eq!(stats["logical_assets"], 2);
        assert_eq!(stats["unique_blobs"], 1);

        let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/asset?path=../secret", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _, b) = send_req(&app, "GET", "/api/v1/studio/asset/hex?path=textures/test.png", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("PNG image"));

        // PBR, glTF, render overrides, scaling sim, media, save, substitutions, engine
        let pbr_req = json!({ "stem": "test_gem", "path": "textures/test.png" }).to_string();
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/pbr/generate", Some(pbr_req.as_bytes())).await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, b) = send_req(&app, "GET", "/api/v1/studio/area/gltf", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(b.starts_with(b"glTF"));

        let (status, _, b) = send_req(&app, "POST", "/api/v1/studio/scaling/simulate", Some(br#"{"formula":"overdrive","dragon_trials_tier":4,"overdrive_boost":true}"#)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Overdrive"));

        let cdda = vec![0u8; 400];
        let med_req = json!({ "name": "track.cdda", "data_base64": base64_encode(&cdda) }).to_string();
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/media/inspect", Some(med_req.as_bytes())).await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/save/demo", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, b) = send_req(&app, "GET", "/api/v1/studio/save/export", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(b.len(), 128 * 1024);

        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/engine/mode", Some(br#"{"action":"step"}"#)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, b) = send_req(&app, "GET", "/api/v1/studio/engine/frame?w=64&h=64", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(b.starts_with(b"\x89PNG"));

        let (status, _, _) = send_req(&app, "GET", "/api/stats", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _, b) = send_req(&app, "POST", "/api/v1/studio/export-pack?id=smoke-pack", None).await;
        assert_eq!(status, StatusCode::OK);
        let export_json: Value = serde_json::from_slice(&b).expect("export json");
        let export_path = export_json["path"].as_str().expect("export path");
        assert!(export_path.ends_with("smoke-pack.zip"), "expected .zip export path, got {export_path}");
        assert!(std::fs::read(export_path).expect("read exported zip").starts_with(b"PK\x03\x04"));

        // Verify raw RGBA binary frame packet (zero PNG overhead)
        let pkt = state.render_frame_rgba_packet(64, 64, false).expect("rgba packet");
        let wire = pkt.to_wire_bytes();
        assert_eq!(&wire[0..4], &FRAME_MAGIC);
        assert_eq!(u16::from_le_bytes([wire[4], wire[5]]), 64);
        assert_eq!(u16::from_le_bytes([wire[6], wire[7]]), 64);
        assert_eq!(wire[12], FRAME_FORMAT_RGBA8);
        assert_eq!(wire.len(), 16 + 64 * 64 * 4);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn static_dir_serves_frontend_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-static-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let static_root = dir.join("dist");
        std::fs::create_dir_all(static_root.join("assets")).expect("mkdir static");
        std::fs::write(static_root.join("index.html"), "<!doctype html><title>Unified</title>").expect("write html");
        std::fs::write(static_root.join("assets/app.js"), "export const ok = 1;").expect("write js");

        let ws = Workspace::open_or_create(&dir.join("ws")).expect("workspace");
        let state = Arc::new(StudioState::from_workspace_with_options(ws, "127.0.0.1:0".into(), None, None, Some(static_root)));
        let app = standalone_router(state);

        let (status, headers, b) = send_req(&app, "GET", "/", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
        assert!(String::from_utf8_lossy(&b).contains("Unified"));

        let (status, _, b) = send_req(&app, "GET", "/assets/app.js", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(String::from_utf8_lossy(&b), "export const ok = 1;");

        let (status, _, _) = send_req(&app, "GET", "/../../etc/passwd", None).await;
        assert!(matches!(status, StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn benchmark_axum_stats_and_b3fr_vs_png_frame() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ws = Workspace::open_or_create(&dir).expect("ws");
        let state = Arc::new(StudioState::from_workspace(ws, "127.0.0.1:0".into(), None));
        let app = standalone_router(Arc::clone(&state));

        let iters = 200u32;
        let mut latencies_us = Vec::with_capacity(iters as usize);
        let t0 = Instant::now();
        for _ in 0..iters {
            let s = Instant::now();
            let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/stats", None).await;
            assert_eq!(status, StatusCode::OK);
            latencies_us.push(s.elapsed().as_micros());
        }
        let total_s = t0.elapsed().as_secs_f64();
        latencies_us.sort_unstable();
        let p50 = latencies_us[latencies_us.len() / 2];
        let p99 = latencies_us[(latencies_us.len() * 99) / 100];
        let rps = f64::from(iters) / total_s;

        // Compare raw B3FR RGBA8 packet vs PNG encoding on 320x180 dirty frames.
        let frame_iters = 30u32;
        let t_rgba = Instant::now();
        let mut rgba_bytes = 0usize;
        for _ in 0..frame_iters {
            state.invalidate_frame_cache();
            let pkt = state.render_frame_rgba_packet(320, 180, false).expect("rgba");
            rgba_bytes = pkt.to_wire_bytes().len();
        }
        let rgba_ms = t_rgba.elapsed().as_secs_f64() * 1000.0 / f64::from(frame_iters);

        let t_png = Instant::now();
        let mut png_bytes = 0usize;
        for _ in 0..frame_iters {
            state.invalidate_frame_cache();
            let resp = routes::dispatch(&state, &ApiRequest::get("/api/v1/studio/engine/frame?w=320&h=180"));
            assert_eq!(resp.status, 200);
            png_bytes = resp.body.len();
        }
        let png_ms = t_png.elapsed().as_secs_f64() * 1000.0 / f64::from(frame_iters);

        eprintln!(
            "[BENCH bof3-studio-core] /api/v1/studio/stats: {rps:.0} req/s (p50={p50}us, p99={p99}us) | 320x180 dirty frame: B3FR RGBA={rgba_ms:.3}ms ({rgba_bytes}B) vs PNG={png_ms:.3}ms ({png_bytes}B)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn engine_ws_streams_b3fr_binary_rgba_frame_over_loopback() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ws = Workspace::open_or_create(&dir).expect("ws");
        let state = Arc::new(StudioState::from_workspace(ws, "127.0.0.1:0".into(), None));
        let app = standalone_router(state);

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        let upgrade = format!(
            "GET /api/v1/studio/engine/ws?w=64&h=64&hz=30 HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(upgrade.as_bytes()).await.expect("send upgrade");

        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut tmp).await.expect("read upgrade resp");
            assert!(n > 0, "unexpected EOF waiting for 101");
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = String::from_utf8_lossy(&buf[..header_end]);
        assert!(head.contains("101 Switching Protocols"), "unexpected WS response: {head}");

        // Parse first server-to-client WebSocket binary frame (unmasked, opcode 0x82).
        let mut frame = buf[header_end..].to_vec();
        while frame.len() < 4 {
            let n = stream.read(&mut tmp).await.expect("read ws header");
            assert!(n > 0);
            frame.extend_from_slice(&tmp[..n]);
        }
        assert_eq!(frame[0], 0x82, "expected FIN binary frame opcode 0x82");
        let len_byte = frame[1] & 0x7F;
        let (payload_offset, payload_len) = if len_byte == 126 {
            (4usize, u16::from_be_bytes([frame[2], frame[3]]) as usize)
        } else if len_byte == 127 {
            while frame.len() < 10 {
                let n = stream.read(&mut tmp).await.expect("read ws len64");
                assert!(n > 0);
                frame.extend_from_slice(&tmp[..n]);
            }
            (10usize, u64::from_be_bytes(frame[2..10].try_into().unwrap()) as usize)
        } else {
            (2usize, len_byte as usize)
        };
        let expected_len = 16 + 64 * 64 * 4;
        assert_eq!(payload_len, expected_len);
        while frame.len() < payload_offset + payload_len {
            let n = stream.read(&mut tmp).await.expect("read ws payload");
            assert!(n > 0);
            frame.extend_from_slice(&tmp[..n]);
        }
        let payload = &frame[payload_offset..payload_offset + payload_len];
        assert_eq!(&payload[0..4], &FRAME_MAGIC);
        assert_eq!(u16::from_le_bytes([payload[4], payload[5]]), 64);
        assert_eq!(u16::from_le_bytes([payload[6], payload[7]]), 64);
        assert_eq!(payload[12], FRAME_FORMAT_RGBA8);

        server_task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn engine_frame_get_is_idempotent_and_pbr_texture_undo_reverts_cleanly() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-wave2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("ws");
        let png = synthetic_png();
        ws.put_asset("textures/base.png", "texture", &png, None, None, BTreeMap::new()).expect("put base");
        ws.save().expect("save");
        let state = Arc::new(StudioState::from_workspace(ws, "127.0.0.1:0".into(), None));
        let app = standalone_router(Arc::clone(&state));

        // 1) GET /api/v1/studio/engine/frame must NEVER advance simulation ticks even while Playing.
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/engine/mode", Some(br#"{"action":"play"}"#)).await;
        assert_eq!(status, StatusCode::OK);
        let (_, _, b0) = send_req(&app, "GET", "/api/v1/studio/engine/status", None).await;
        let st0: Value = serde_json::from_slice(&b0).expect("status 0");
        let tick0 = st0["metrics"]["frame_index"].as_u64().unwrap_or(0);

        let (s1, _, _) = send_req(&app, "GET", "/api/v1/studio/engine/frame?w=64&h=64", None).await;
        let (s2, _, _) = send_req(&app, "GET", "/api/v1/studio/engine/frame?w=64&h=64", None).await;
        assert_eq!(s1, StatusCode::OK);
        assert_eq!(s2, StatusCode::OK);
        let (_, _, b1) = send_req(&app, "GET", "/api/v1/studio/engine/status", None).await;
        let st1: Value = serde_json::from_slice(&b1).expect("status 1");
        assert_eq!(st1["metrics"]["frame_index"].as_u64().unwrap_or(999), tick0, "GET /engine/frame must not mutate simulation ticks");

        // 2) save_texture followed by Undo must revert the added texture cleanly.
        let save_req = json!({ "path": "textures/painted.png", "png_base64": base64_encode(&png) }).to_string();
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/texture", Some(save_req.as_bytes())).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/asset?path=textures/painted.png", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/history/undo", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/asset?path=textures/painted.png", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "Undo must remove texture created by save_texture");

        // 3) pbr_generate followed by Undo must revert all generated channels cleanly.
        let pbr_req = json!({ "stem": "undo_gem", "path": "textures/base.png" }).to_string();
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/pbr/generate", Some(pbr_req.as_bytes())).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/asset?path=media/normals/undo_gem_n.png", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "POST", "/api/v1/studio/history/undo", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send_req(&app, "GET", "/api/v1/studio/asset?path=media/normals/undo_gem_n.png", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "Undo must remove PBR normal map created by pbr_generate");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn live_openbof3_stage3_http_and_b3fr_ws_e2e() {
        let Ok(lib_path) = std::env::var("ENGINE_EDITOR_FFI_LIB") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("bof3-studio-core-stage3-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ws = Workspace::open_or_create(&dir).expect("ws");
        let host = crate::engine_host::DynamicEditorHost::load(Path::new(&lib_path)).expect("load live libengine_editor_ffi.so");
        assert!(host.has_render_rgba(), "expected Stage 3 libengine_editor_ffi.so to export engine_editor_render_rgba");

        let mut state = StudioState::from_workspace(ws, "127.0.0.1:0".into(), None);
        state.engine_host = std::sync::Mutex::new(Box::new(host));
        state.engine_host_kind = crate::engine_host::EngineHostKind::DynamicFfi;
        let state = Arc::new(state);
        let app = standalone_router(Arc::clone(&state));

        // 1) Health & Capabilities report live dynamic_ffi backend.
        let (st, _, body) = send_req(&app, "GET", "/api/v1/health", None).await;
        assert_eq!(st, StatusCode::OK);
        let health: Value = serde_json::from_slice(&body).expect("health json");
        assert_eq!(health["engine"], "dynamic_ffi");

        let (st, _, body) = send_req(&app, "GET", "/api/v1/capabilities", None).await;
        assert_eq!(st, StatusCode::OK);
        let caps: Value = serde_json::from_slice(&body).expect("caps json");
        assert_eq!(caps["engine_backend"], "dynamic_ffi");
        assert_eq!(caps["binary_ws"], true);
        assert_eq!(caps["sse_events"], true);

        // 2) Live PIE Play / Step (Paused) / Stop over multi-threaded HTTP dispatch.
        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/engine/mode", Some(br#"{"action":"play"}"#)).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/engine/mode", Some(br#"{"action":"step"}"#)).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, body) = send_req(&app, "GET", "/api/v1/studio/engine/status", None).await;
        assert_eq!(st, StatusCode::OK);
        let status_json: Value = serde_json::from_slice(&body).expect("engine status");
        assert_eq!(status_json["mode"], "paused");
        assert!(status_json["metrics"]["frame_index"].as_u64().unwrap_or(0) >= 1);

        // 3) Entities / Prototypes, Console command, Luau eval, and Undo/Redo round trip.
        let (st, _, body) = send_req(&app, "GET", "/api/v1/studio/engine/entities", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(!body.is_empty());

        let (st, _, body) = send_req(&app, "POST", "/api/v1/studio/engine/command", Some(br#"{"command":"help"}"#)).await;
        assert!(st == StatusCode::OK || st == StatusCode::BAD_REQUEST, "unexpected command status {st}");
        assert!(!String::from_utf8_lossy(&body).contains("THREAD_ERROR"));

        let png = synthetic_png();
        let save_req = json!({ "path": "textures/stage3_e2e.png", "png_base64": base64_encode(&png) }).to_string();
        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/texture", Some(save_req.as_bytes())).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/history/undo", None).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/history/redo", None).await;
        assert_eq!(st, StatusCode::OK);

        // 4) Live B3FR binary WebSocket viewport streaming from real engine_editor_render_rgba.
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let ws_app = app.clone();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, ws_app).await;
        });

        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        let upgrade = format!(
            "GET /api/v1/studio/engine/ws?w=64&h=64&hz=30 HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(upgrade.as_bytes()).await.expect("send upgrade");
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut tmp).await.expect("read upgrade");
            assert!(n > 0);
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        assert!(String::from_utf8_lossy(&buf[..header_end]).contains("101 Switching Protocols"));

        let mut frame = buf[header_end..].to_vec();
        while frame.len() < 4 {
            let n = stream.read(&mut tmp).await.expect("read ws hdr");
            assert!(n > 0);
            frame.extend_from_slice(&tmp[..n]);
        }
        assert_eq!(frame[0], 0x82);
        let len_byte = frame[1] & 0x7F;
        let (payload_offset, payload_len) = if len_byte == 126 { (4usize, u16::from_be_bytes([frame[2], frame[3]]) as usize) } else { (2usize, len_byte as usize) };
        assert_eq!(payload_len, 16 + 64 * 64 * 4);
        while frame.len() < payload_offset + payload_len {
            let n = stream.read(&mut tmp).await.expect("read ws payload");
            assert!(n > 0);
            frame.extend_from_slice(&tmp[..n]);
        }
        let payload = &frame[payload_offset..payload_offset + payload_len];
        assert_eq!(&payload[0..4], &FRAME_MAGIC);
        assert_eq!(u16::from_le_bytes([payload[4], payload[5]]), 64);
        assert_eq!(u16::from_le_bytes([payload[6], payload[7]]), 64);
        assert_eq!(payload[12], FRAME_FORMAT_RGBA8);
        assert!(payload[16..].iter().any(|&b| b != 0), "expected non-zero live RGBA pixels from engine_editor_render_rgba");

        // 5) 8-way concurrent multi-threaded stress: zero THREAD_ERROR, zero deadlocks.
        let mut tasks = Vec::new();
        for i in 0..8 {
            let app_c = app.clone();
            tasks.push(tokio::spawn(async move {
                let path = match i % 3 {
                    0 => "/api/v1/studio/engine/status",
                    1 => "/api/v1/studio/engine/entities",
                    _ => "/api/v1/studio/engine/frame?w=64&h=64",
                };
                let (s, _, _) = send_req(&app_c, "GET", path, None).await;
                assert_eq!(s, StatusCode::OK, "concurrent request {i} ({path}) failed");
            }));
        }
        for t in tasks {
            t.await.expect("join concurrent task");
        }

        let (st, _, _) = send_req(&app, "POST", "/api/v1/studio/engine/mode", Some(br#"{"action":"stop"}"#)).await;
        assert_eq!(st, StatusCode::OK);
        server_task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
