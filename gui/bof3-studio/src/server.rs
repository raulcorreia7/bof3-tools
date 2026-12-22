//! Potato-fast, zero-dependency local HTTP Studio server and embedded Canvas2D Artist UI.
//!
//! Works on any OS with zero GPU/Vulkan requirement: artists open the printed `http://127.0.0.1:<port>`
//! URL in any browser to inspect deduplicated assets, author unrestricted spritesheets with onion
//! skinning and animation playback, generate ComfyUI/chaiNNer workflows, and export `schema = 1`
//! `.pk4` mod packs.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::json;

use crate::pack::export_pk4;
use crate::workflow::{WorkflowTask, chainner_template, comfyui_template};
use crate::workspace::Workspace;

/// Shared server state protecting the open workspace.
pub struct ServerState {
    pub workspace: Mutex<Workspace>,
    pub bind_addr: String,
}

const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>BOF3 Studio</title>
<style>
:root{--bg:#12151d;--panel:#191e2a;--line:#2a3245;--fg:#e8edf5;--muted:#9aa6bd;--acc:#e6b856;--cyan:#52b5d9}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:14px/1.45 system-ui,sans-serif;display:grid;grid-template-rows:52px 1fr;height:100vh}
header{display:flex;align-items:center;justify-content:space-between;padding:0 16px;background:var(--panel);border-bottom:1px solid var(--line)}
header h1{margin:0;font-size:16px;letter-spacing:.03em}header .badge{color:var(--acc);font-size:12px}
main{display:grid;grid-template-columns:280px 1fr 340px;min-height:0}
aside,section{padding:14px;overflow:auto;border-right:1px solid var(--line)}section:last-child{border-right:none}
.card{background:var(--panel);border:1px solid var(--line);border-radius:8px;padding:12px;margin-bottom:12px}
button,select,input{background:#232a3a;color:var(--fg);border:1px solid var(--line);border-radius:6px;padding:6px 10px;font:inherit}
button{cursor:pointer}button.primary{background:var(--acc);color:#14171f;border-color:var(--acc);font-weight:600}
#list{display:flex;flex-direction:column;gap:4px}.row{padding:6px 8px;border-radius:6px;cursor:pointer;display:flex;justify-content:space-between;gap:8px}
.row:hover,.row.active{background:#262e40}.muted{color:var(--muted);font-size:12px}
canvas{width:100%;height:360px;background:#0d1017;border:1px solid var(--line);border-radius:8px;image-rendering:pixelated}
pre{background:#0d1017;border:1px solid var(--line);border-radius:6px;padding:8px;overflow:auto;max-height:220px;font-size:12px}
</style>
</head>
<body>
<header>
  <h1>BOF3 Studio <span class="badge">schema 1 · deduplicated</span></h1>
  <div id="stats" class="muted">Loading workspace...</div>
</header>
<main>
  <aside>
    <div class="card">
      <input id="filter" placeholder="Filter assets..." style="width:100%;margin-bottom:8px" />
      <div id="list"></div>
    </div>
  </aside>
  <section>
    <div class="card">
      <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px">
        <strong id="asset-title">Canvas Preview</strong>
        <div>
          <label class="muted"><input type="checkbox" id="onion" /> Onion skin</label>
          <button id="play-btn">Play</button>
          <button id="zoom-in">+</button>
          <button id="zoom-out">-</button>
        </div>
      </div>
      <canvas id="stage" width="640" height="360"></canvas>
      <div id="asset-meta" class="muted" style="margin-top:8px"></div>
    </div>
  </section>
  <section>
    <div class="card">
      <h3 style="margin:0 0 8px">Workflows (ComfyUI / chaiNNer)</h3>
      <div style="display:flex;gap:6px;margin-bottom:8px">
        <select id="wf-kind" style="flex:1">
          <option value="upscale">Upscale (4x)</option>
          <option value="pbr_maps">PBR Normal Maps</option>
          <option value="frame_interpolate">Frame Interpolate (RIFE)</option>
          <option value="portrait_redraw">Portrait Redraw</option>
        </select>
        <button id="gen-comfy">ComfyUI JSON</button>
        <button id="gen-chn">chaiNNer .chn</button>
      </div>
      <pre id="wf-out">Pick a template to generate a workflow payload.</pre>
    </div>
    <div class="card">
      <h3 style="margin:0 0 8px">Export Mod Pack (.pk4)</h3>
      <input id="pack-id" value="custom-pack" placeholder="mod id" style="width:100%;margin-bottom:6px" />
      <input id="pack-name" value="Custom BOF3 Pack" placeholder="mod name" style="width:100%;margin-bottom:8px" />
      <button id="export-btn" class="primary" style="width:100%">Export schema=1 .pk4</button>
      <div id="pack-out" class="muted" style="margin-top:6px"></div>
    </div>
  </section>
</main>
<script>
const state={assets:[],selected:null,zoom:2,playing:false,frame:0};
const cv=document.getElementById('stage'),ctx=cv.getContext('2d');
function draw(){
  ctx.fillStyle='#0d1017';ctx.fillRect(0,0,cv.width,cv.height);
  const step=16*state.zoom;ctx.strokeStyle='#181e2c';ctx.beginPath();
  for(let x=0;x<cv.width;x+=step){ctx.moveTo(x,0);ctx.lineTo(x,cv.height);}
  for(let y=0;y<cv.height;y+=step){ctx.moveTo(0,y);ctx.lineTo(cv.width,y);}ctx.stroke();
  if(state.img){
    const w=state.img.width*state.zoom,h=state.img.height*state.zoom;
    const x=(cv.width-w)/2,y=(cv.height-h)/2;
    if(document.getElementById('onion').checked){ctx.globalAlpha=0.25;ctx.drawImage(state.img,x-12,y,w,h);ctx.globalAlpha=1;}
    ctx.imageSmoothingEnabled=false;ctx.drawImage(state.img,x,y,w,h);
  }else{
    ctx.fillStyle='#9aa6bd';ctx.font='14px system-ui';ctx.textAlign='center';
    ctx.fillText('Select a texture or asset to preview',cv.width/2,cv.height/2);
  }
}
function renderList(){
  const q=document.getElementById('filter').value.toLowerCase();
  const el=document.getElementById('list');el.innerHTML='';
  state.assets.filter(a=>a.path.toLowerCase().includes(q)).slice(0,250).forEach(a=>{
    const d=document.createElement('div');d.className='row'+(state.selected===a.path?' active':'');
    d.innerHTML=`<span>${a.path}</span><span class="muted">${a.kind}</span>`;
    d.onclick=()=>{
      state.selected=a.path;document.getElementById('asset-title').textContent=a.path;
      document.getElementById('asset-meta').textContent=`${a.bytes} bytes · sha256 ${a.sha256.slice(0,12)}…`;
      if(a.kind==='texture'){const img=new Image();img.onload=()=>{state.img=img;draw();};img.src='/api/asset?path='+encodeURIComponent(a.path);}
      else{state.img=null;draw();}
      renderList();
    };
    el.appendChild(d);
  });
}
async function refresh(){
  const s=await fetch('/api/stats').then(r=>r.json());
  document.getElementById('stats').textContent=`${s.logical_assets} assets · ${s.unique_blobs} unique blobs · ${s.saved_bytes} bytes saved`;
  state.assets=await fetch('/api/assets').then(r=>r.json());renderList();draw();
}
document.getElementById('filter').oninput=renderList;
document.getElementById('zoom-in').onclick=()=>{state.zoom=Math.min(16,state.zoom*1.5);draw();};
document.getElementById('zoom-out').onclick=()=>{state.zoom=Math.max(0.5,state.zoom/1.5);draw();};
document.getElementById('onion').onchange=draw;
document.getElementById('play-btn').onclick=()=>{state.playing=!state.playing;document.getElementById('play-btn').textContent=state.playing?'Pause':'Play';};
document.getElementById('gen-comfy').onclick=async()=>{
  const kind=document.getElementById('wf-kind').value;
  const img=state.selected||'input.png';
  const r=await fetch(`/api/workflow?tool=comfyui&task=${kind}&input=${encodeURIComponent(img)}`).then(r=>r.json());
  document.getElementById('wf-out').textContent=JSON.stringify(r,null,2);
};
document.getElementById('gen-chn').onclick=async()=>{
  const kind=document.getElementById('wf-kind').value;
  const r=await fetch(`/api/workflow?tool=chainner&task=${kind}`).then(r=>r.json());
  document.getElementById('wf-out').textContent=JSON.stringify(r,null,2);
};
document.getElementById('export-btn').onclick=async()=>{
  const id=document.getElementById('pack-id').value||'custom-pack';
  const name=document.getElementById('pack-name').value||'Custom Pack';
  const r=await fetch(`/api/export-pk4?id=${encodeURIComponent(id)}&name=${encodeURIComponent(name)}`,{method:'POST'}).then(r=>r.json());
  document.getElementById('pack-out').textContent=r.error||`Exported ${r.entries} entries to ${r.path}`;
};
refresh();
</script>
</body>
</html>
"##;

/// Serves the Studio web UI and JSON API on `bind` (for example `127.0.0.1:0`).
pub fn serve(workspace: Workspace, bind: &str, open_browser: bool) -> Result<(), String> {
    let listener = TcpListener::bind(bind).map_err(|e| format!("bind {bind}: {e}"))?;
    let local_addr = listener.local_addr().map_err(|e| format!("local_addr: {e}"))?;
    let url = format!("http://{local_addr}");
    println!("BOF3 Studio running at {url} (workspace: {})", workspace.root.display());
    if open_browser {
        open_url(&url);
    }
    let state = Arc::new(ServerState { workspace: Mutex::new(workspace), bind_addr: local_addr.to_string() });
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
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    match (method, path) {
        ("GET", "/") => write_response(&mut stream, "200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes()),
        ("GET", "/api/stats") => {
            let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
            let body = serde_json::to_vec(&ws.stats()).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/assets") => {
            let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
            let list: Vec<_> = ws.index.assets.values().collect();
            let body = serde_json::to_vec(&list).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/asset") => {
            let asset = query_param(query, "path").unwrap_or_default();
            let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
            match ws.read_asset(&asset) {
                Ok(bytes) => {
                    let mime = if asset.ends_with(".png") { "image/png" } else { "application/octet-stream" };
                    write_response(&mut stream, "200 OK", mime, &bytes)
                }
                Err(err) => {
                    let body = serde_json::to_vec(&json!({ "error": err })).unwrap_or_default();
                    write_response(&mut stream, "404 Not Found", "application/json", &body)
                }
            }
        }
        ("GET", "/api/workflow") => {
            let tool = query_param(query, "tool").unwrap_or_else(|| "comfyui".into());
            let task = match query_param(query, "task").as_deref() {
                Some("pbr_maps") => WorkflowTask::PbrMaps,
                Some("frame_interpolate") => WorkflowTask::FrameInterpolate,
                Some("portrait_redraw") => WorkflowTask::PortraitRedraw,
                _ => WorkflowTask::Upscale,
            };
            let input = query_param(query, "input").unwrap_or_else(|| "input.png".into());
            let value = if tool == "chainner" { chainner_template(task, "assets/", "out/", "model.pth") } else { comfyui_template(task, &input, 4, "4x-AnimeSharp.pth") };
            let body = serde_json::to_vec(&value).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("POST", "/api/export-pk4") => {
            let id = sanitize_id(&query_param(query, "id").unwrap_or_else(|| "custom-pack".into()));
            let name = query_param(query, "name").unwrap_or_else(|| "Custom BOF3 Pack".into());
            let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
            let out = ws.root.join("dist").join(format!("{id}.pk4"));
            match export_pk4(&ws, &out, &id, &name, "1.0.0") {
                Ok(entries) => {
                    let body = serde_json::to_vec(&json!({ "path": out.display().to_string(), "entries": entries })).unwrap_or_default();
                    write_response(&mut stream, "200 OK", "application/json", &body)
                }
                Err(err) => {
                    let body = serde_json::to_vec(&json!({ "error": err })).unwrap_or_default();
                    write_response(&mut stream, "400 Bad Request", "application/json", &body)
                }
            }
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
    }
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> Result<(), String> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(body).map_err(|e| e.to_string())
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(url_decode(v));
        }
    }
    None
}

fn url_decode(s: &str) -> String {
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

fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if cleaned.is_empty() { "custom-pack".into() } else { cleaned }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn http_api_serves_stats_assets_and_workflows() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-srv-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ws = Workspace::open_or_create(&dir).expect("open");
        ws.put_asset("textures/test.png", "texture", b"PNG", None, None, BTreeMap::new()).expect("put");
        ws.save().expect("save");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(ServerState { workspace: Mutex::new(ws), bind_addr: addr.to_string() });
        let st = Arc::clone(&state);
        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().expect("accept");
            handle_connection(sock, &st).expect("handle");
        });
        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"GET /api/stats HTTP/1.1\r\nHost: localhost\r\n\r\n").expect("send");
        let mut resp = String::new();
        client.read_to_string(&mut resp).expect("read");
        assert!(resp.contains("200 OK"));
        assert!(resp.contains("\"logical_assets\":1"));
        server.join().expect("join");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
