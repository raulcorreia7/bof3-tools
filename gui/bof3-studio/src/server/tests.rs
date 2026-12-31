//! Integration tests covering all 13 Studio workspaces and REST endpoints over loopback `127.0.0.1:0`.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

use image::{ImageBuffer, ImageFormat, Rgba};
use serde_json::{Value, json};

use crate::workspace::Workspace;

use super::{ServerState, base64_encode, handle_connection, validate_safe_rel_path};

fn send_http(state: &Arc<ServerState>, method: &str, target: &str, body: Option<&[u8]>) -> (String, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let st = Arc::clone(state);
    let srv = thread::spawn(move || {
        let (sock, _) = listener.accept().expect("accept");
        handle_connection(sock, &st).expect("handle");
    });
    let mut client = TcpStream::connect(addr).expect("connect");
    let payload = body.unwrap_or(&[]);
    let req = format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len());
    client.write_all(req.as_bytes()).expect("write head");
    if !payload.is_empty() {
        client.write_all(payload).expect("write body");
    }
    let mut resp = Vec::new();
    client.read_to_end(&mut resp).expect("read resp");
    srv.join().expect("join");

    let split = resp.windows(4).position(|w| w == b"\r\n\r\n").expect("http header separator");
    let head = String::from_utf8_lossy(&resp[..split]).into_owned();
    let content = resp[split + 4..].to_vec();
    (head, content)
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

#[test]
fn http_api_serves_all_ten_studios_and_guards_traversal() {
    let dir = std::env::temp_dir().join(format!("bof3-studio-srv-full-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut ws = Workspace::open_or_create(&dir).expect("open ws");
    let png = synthetic_png();
    ws.put_asset("textures/test.png", "texture", &png, None, None, BTreeMap::new()).expect("put png");
    ws.put_asset("textures/dup.png", "texture", &png, None, None, BTreeMap::new()).expect("put dup");
    ws.save().expect("save");
    let state = Arc::new(ServerState::from_workspace(ws, "127.0.0.1:0".into(), None));

    // UI shell.
    let (h, b) = send_http(&state, "GET", "/", None);
    assert!(h.contains("200 OK"));
    let html = String::from_utf8_lossy(&b);
    assert!(html.contains("BOF3 Studio"));
    assert!(html.contains("Patch Component"));
    assert!(html.contains("Subsystem Switcher"));
    assert!(html.contains("Reload Asset"));
    assert!(html.contains("Trigger Cue"));
    assert!(html.contains("Play-In-Editor Viewport &amp; Warp Bar"));
    assert!(html.contains("Interactive Multi-Formula Scaling Curve Simulator"));
    assert!(html.contains("Full-Game Localization Workbench"));
    assert!(html.contains("update-banner"));

    // 1. Catalog, stats, dedup, traversal guard.
    let (h, b) = send_http(&state, "GET", "/api/stats", None);
    assert!(h.contains("200 OK"));
    let stats: Value = serde_json::from_slice(&b).expect("stats json");
    assert_eq!(stats["logical_assets"], 2);
    assert_eq!(stats["unique_blobs"], 1);

    let (h, _) = send_http(&state, "GET", "/api/asset?path=../secret", None);
    assert!(h.contains("400 Bad Request"));

    let (h, b) = send_http(&state, "GET", "/api/asset/hex?path=textures/test.png", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("PNG image"));

    // 2. PBR & brightmap generation.
    let pbr_req = json!({ "stem": "test_gem", "path": "textures/test.png" }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/pbr/generate", Some(pbr_req.as_bytes()));
    assert!(h.contains("200 OK"));
    let pbr_resp: Value = serde_json::from_slice(&b).expect("pbr json");
    assert!(pbr_resp["materials_toml"].as_str().expect("toml").contains("schema = 1"));

    // 3. 3D Area preview & glTF .glb export.
    let (h, b) = send_http(&state, "GET", "/api/area/gltf", None);
    assert!(h.contains("200 OK"));
    assert!(b.starts_with(b"glTF"));

    // 4 & 5. Data tables, enemy scaling, localization, render overrides.
    let (h, _) = send_http(&state, "GET", "/api/tables", None);
    assert!(h.contains("200 OK"));
    let (h, _) = send_http(&state, "GET", "/api/localization", None);
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/render-overrides", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("weather_kind"));

    // 7. Disc media inspection via synthetic CD-DA upload.
    let cdda = vec![0u8; 400];
    let med_req = json!({ "name": "track.cdda", "data_base64": base64_encode(&cdda) }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/media/inspect", Some(med_req.as_bytes()));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("44100"));

    // 8. Save / Memory Card demo + patch + export.
    let (h, _) = send_http(&state, "POST", "/api/save/demo", None);
    assert!(h.contains("200 OK"));
    let patch_req = json!({ "block": 1, "patch": { "zenny": 7777, "recalculate_checksums": true } }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/save/patch", Some(patch_req.as_bytes()));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("7777"));
    let (h, b) = send_http(&state, "GET", "/api/save/export", None);
    assert!(h.contains("200 OK"));
    assert_eq!(b.len(), 128 * 1024);

    // 9. --!strict Luau validation.
    let lua_ok = json!({ "source": "--!strict\nlocal function f()\n  return 1\nend\nreturn f" }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/luau/validate", Some(lua_ok.as_bytes()));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"valid\":true"));

    // 10. Live Engine viewport, step, command, and PNG frame.
    let (h, _) = send_http(&state, "POST", "/api/engine/mode", Some(br#"{"action":"step"}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/engine/frame?w=64&h=64", None);
    assert!(h.contains("200 OK"));
    assert!(b.starts_with(b"\x89PNG"));
    let (h, b) = send_http(&state, "POST", "/api/engine/command", Some(br#"{"command":"spawn Dragon"}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("Dragon"));

    // 10b. Bidirectional live-edit endpoints.
    let (h, _) = send_http(&state, "POST", "/api/engine/component", Some(br#"{"id":2,"component":"Transform","data":{"position":[3,4,5]}}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/engine/entity?id=2", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("Transform"));
    let (h, _) = send_http(&state, "POST", "/api/engine/reload-asset", Some(br#"{"path":"textures/hero.png"}"#));
    assert!(h.contains("200 OK"));
    let (h, _) = send_http(&state, "POST", "/api/engine/feedback-cue", Some(br#"{"cue":"battle.hit","intensity":0.7,"duration_ms":100}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/engine/subsystems", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"renderer\""));
    let (h, _) = send_http(&state, "POST", "/api/engine/subsystem", Some(br#"{"kind":"renderer","backend":"sdl_gpu"}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/engine/subsystems", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains(r#""active":"sdl_gpu""#));

    // Export schema = 1 .pk4 archive.
    let (h, b) = send_http(&state, "POST", "/api/export-pk4?id=smoke&name=Smoke", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"schema\":1"));

    // Undo works on history entries created during PBR generation.
    let (h, _) = send_http(&state, "POST", "/api/history/undo", None);
    assert!(h.contains("200 OK"));

    // 11. Modern replacements, standalone mode, dev/ sync, .pk4 v2, RML validation, modern Luau, Save v2.
    let (h, b) = send_http(&state, "GET", "/api/workspace/mode", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"standalone\""));

    let rml_req = json!({ "source": "<rml><body id=\"r\"><button id=\"ok\" nav-down=\"ok\">OK</button></body></rml>" }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/rml/validate", Some(rml_req.as_bytes()));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"valid\":true"));

    let (h, b) = send_http(&state, "GET", "/api/luau/modern-template?kind=boss_phase&id=dragon", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("BossPhaseGraph"));

    let reg_req = json!({
        "id": "ui.hud",
        "kind": "ui_screen",
        "path": "ui/hud.rml",
        "replaces": "legacy.hud",
        "content": "<rml><body id=\"r\"/></rml>"
    })
    .to_string();
    let (h, b) = send_http(&state, "POST", "/api/substitutions/register", Some(reg_req.as_bytes()));
    assert!(h.contains("200 OK"), "{}", String::from_utf8_lossy(&b));

    let (h, b) = send_http(&state, "GET", "/api/substitutions", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("ui.hud"));

    let (h, b) = send_http(&state, "POST", "/api/dev/sync", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("reloaded_paths"));

    let pk4v2_req = json!({ "id": "modern-smoke", "name": "Modern Smoke", "version": "1.0.0", "engine_compat": ">=0.8.0", "capabilities": ["assets", "modern_ui"] }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/pack/v2", Some(pk4v2_req.as_bytes()));
    assert!(h.contains("200 OK"), "{}", String::from_utf8_lossy(&b));
    assert!(String::from_utf8_lossy(&b).contains("archive_sha256"));

    let (h, b) = send_http(&state, "POST", "/api/save-v2/inspect", Some(br#"{"demo":true}"#));
    assert!(h.contains("200 OK"));
    let sv2: Value = serde_json::from_slice(&b).expect("sv2 json");
    assert_eq!(sv2["report"]["valid_sha256"], true);
    let patch_v2 = json!({ "data_base64": sv2["data_base64"], "upserts": { "party.zenny": "42000" } }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/save-v2/patch", Some(patch_v2.as_bytes()));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("42000"));

    let (h, b) = send_http(&state, "POST", "/api/substitutions/remove", Some(br#"{"id":"ui.hud"}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"removed\":true"));

    // Verify dirty-revision frame cache returns identical PNG bytes without error.
    let (h, png1) = send_http(&state, "GET", "/api/engine/frame?w=64&h=64", None);
    assert!(h.contains("200 OK"));
    let (h, png2) = send_http(&state, "GET", "/api/engine/frame?w=64&h=64", None);
    assert!(h.contains("200 OK"));
    assert_eq!(png1, png2);

    // 12. Full runtime-control, scaling simulator, localization workbench, and update routes.
    let (h, b) = send_http(&state, "GET", "/api/engine/state?domain=party", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("Ryu"));
    let (h, _) = send_http(&state, "POST", "/api/engine/state", Some(br#"{"domain":"party","patch":{"zenny":54321}}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "GET", "/api/engine/state?domain=party", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("54321"));

    let (h, b) = send_http(&state, "POST", "/api/engine/entity/spawn", Some(br#"{"prefab":{"name":"Goo","kind":"enemy"}}"#));
    assert!(h.contains("200 OK"));
    let sp: Value = serde_json::from_slice(&b).expect("spawn json");
    let spawned_id = sp["id"].as_u64().expect("spawned id");
    let dup_req = json!({ "id": spawned_id }).to_string();
    let (h, b) = send_http(&state, "POST", "/api/engine/entity/duplicate", Some(dup_req.as_bytes()));
    assert!(h.contains("200 OK"));
    let dup_id = serde_json::from_slice::<Value>(&b).expect("dup json")["id"].as_u64().expect("dup id");
    let (h, _) = send_http(&state, "POST", "/api/engine/entity/destroy", Some(json!({ "id": dup_id }).to_string().as_bytes()));
    assert!(h.contains("200 OK"));
    let (h, _) = send_http(&state, "POST", "/api/engine/entity/destroy", Some(dup_req.as_bytes()));
    assert!(h.contains("200 OK"));

    let (h, _) = send_http(&state, "POST", "/api/engine/scene", Some(br#"{"mode":"battle","scene":"test_arena","encounter_id":12}"#));
    assert!(h.contains("200 OK"));
    let (h, _) = send_http(&state, "POST", "/api/engine/time-scale", Some(br#"{"time_scale":2.0}"#));
    assert!(h.contains("200 OK"));
    let (h, b) = send_http(&state, "POST", "/api/engine/script", Some(br#"{"source":"--!strict\nprint(\"hi\")\nreturn 7"}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("hi"));

    let (h, b) = send_http(&state, "POST", "/api/scaling/simulate", Some(br#"{"formula":"overdrive","dragon_trials_tier":4,"overdrive_boost":true}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("Overdrive"));

    let (h, b) = send_http(&state, "POST", "/api/l10n/validate", Some(br#"{"text":"Hello {name:Ryu}!{wait}Ready?","baseline":"Hi {name:Ryu}!","max_cols":24,"max_lines":2}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"valid\":true"));
    let (h, b) = send_http(&state, "POST", "/api/l10n/export-pk4", Some(br#"{"id":"l10n-smoke","name":"L10n Smoke"}"#));
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("\"schema\":1"));

    let (h, b) = send_http(&state, "GET", "/api/update/status", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("current_version"));

    // 13. Unified /api/v1/{health,capabilities,studio/*} contract.
    let (h, b) = send_http(&state, "GET", "/api/v1/health", None);
    assert!(h.contains("200 OK"));
    assert!(h.contains("X-Content-Type-Options: nosniff"));
    assert!(h.contains("Cross-Origin-Opener-Policy: same-origin"));
    let health: Value = serde_json::from_slice(&b).expect("health json");
    assert_eq!(health["ok"], true);
    assert_eq!(health["studio"], true);

    let (h, b) = send_http(&state, "GET", "/api/v1/capabilities", None);
    assert!(h.contains("200 OK"));
    let caps: Value = serde_json::from_slice(&b).expect("capabilities json");
    assert_eq!(caps["schema"], 1);
    assert_eq!(caps["studio"], true);
    assert_eq!(caps["workspaces"].as_array().map(Vec::len), Some(13));

    let (h, b) = send_http(&state, "GET", "/api/v1/studio/stats", None);
    assert!(h.contains("200 OK"));
    assert!(String::from_utf8_lossy(&b).contains("logical_assets"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn static_dir_serves_frontend_and_blocks_traversal() {
    let dir = std::env::temp_dir().join(format!("bof3-studio-static-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let static_root = dir.join("dist");
    std::fs::create_dir_all(static_root.join("assets")).expect("mkdir static");
    std::fs::write(static_root.join("index.html"), "<!doctype html><title>Unified</title>").expect("write html");
    std::fs::write(static_root.join("assets/app.js"), "export const ok = 1;").expect("write js");

    let ws = Workspace::open_or_create(&dir.join("ws")).expect("workspace");
    let state = Arc::new(ServerState::from_workspace_with_options(ws, "127.0.0.1:0".into(), None, None, Some(static_root)));

    let (h, b) = send_http(&state, "GET", "/", None);
    assert!(h.contains("200 OK"));
    assert!(h.contains("text/html"));
    assert!(String::from_utf8_lossy(&b).contains("Unified"));

    let (h, b) = send_http(&state, "GET", "/assets/app.js", None);
    assert!(h.contains("200 OK"));
    assert!(h.contains("text/javascript"));
    assert!(String::from_utf8_lossy(&b).contains("export const ok = 1;"));

    let (h, _) = send_http(&state, "GET", "/../../etc/passwd", None);
    assert!(h.contains("400 Bad Request") || h.contains("403 Forbidden"));

    let _ = std::fs::remove_dir_all(&dir);
}
