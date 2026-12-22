//! Zero-dependency, offline HTML/CSS shell for the 10-panel BOF3 Studio web UI.

use super::ui_script::STUDIO_JS;

const STUDIO_HTML_HEAD: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>BOF3 Studio</title>
<style>
:root{
  --bg:#0f1219;--panel:#161b26;--card:#1c2331;--line:#2a3347;
  --fg:#e6ecf5;--muted:#8f9db5;--acc:#e6b856;--cyan:#4fb7d9;
  --ok:#55c488;--bad:#e06c75;--warn:#e5a84b;--mono:ui-monospace,SFMono-Regular,Consolas,monospace;
}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:13px/1.45 system-ui,-apple-system,sans-serif;display:grid;grid-template-rows:46px 1fr;height:100vh;overflow:hidden}
header{display:flex;align-items:center;gap:10px;padding:0 12px;background:var(--panel);border-bottom:1px solid var(--line)}
header h1{margin:0;font-size:15px;letter-spacing:.03em;white-space:nowrap}
header .badge{color:var(--acc);font-size:11px;font-weight:600;border:1px solid #59461e;background:#261f11;padding:2px 6px;border-radius:4px}
header .spacer{flex:1}
.btn-group{display:flex;gap:4px;align-items:center}
.shell{display:grid;grid-template-columns:196px 1fr 290px;min-height:0}
nav{background:var(--panel);border-right:1px solid var(--line);padding:8px;overflow:auto;display:flex;flex-direction:column;gap:3px}
nav button{text-align:left;background:transparent;border:1px solid transparent;color:var(--muted);padding:7px 9px;border-radius:6px;font-size:12px;display:flex;gap:6px;align-items:center}
nav button:hover{background:var(--card);color:var(--fg)}
nav button.active{background:#232c40;border-color:#3a4866;color:var(--acc);font-weight:600}
main{overflow:auto;padding:12px;min-width:0}
aside.right{background:var(--panel);border-left:1px solid var(--line);padding:10px;overflow:auto;display:flex;flex-direction:column;gap:10px}
.pane{display:none}.pane.active{display:block}
.card{background:var(--panel);border:1px solid var(--line);border-radius:8px;padding:10px;margin-bottom:10px}
aside.right .card{background:var(--card);margin-bottom:0}
.card h2,.card h3{margin:0 0 8px;font-size:13px;color:var(--fg);display:flex;justify-content:space-between;align-items:center}
.row{display:flex;gap:6px;align-items:center;flex-wrap:wrap}
.grid2{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.grid3{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}
.grid4{display:grid;grid-template-columns:repeat(4,1fr);gap:8px}
.grid5{display:grid;grid-template-columns:repeat(5,1fr);gap:6px}
button,select,input,textarea{background:#222a3a;color:var(--fg);border:1px solid var(--line);border-radius:5px;padding:5px 8px;font:inherit;font-size:12px}
button{cursor:pointer;white-space:nowrap}button:hover{border-color:#445473}
button.primary{background:var(--acc);color:#14171f;border-color:var(--acc);font-weight:600}
button.cyan{background:#183a47;border-color:var(--cyan);color:#bfeaf8}
button.danger{background:#3a1d22;border-color:#7a333c;color:#f5b7bd}
textarea{font-family:var(--mono);width:100%;resize:vertical}
canvas{background:#0b0e14;border:1px solid var(--line);border-radius:6px;image-rendering:pixelated;display:block}
pre{background:#0b0e14;border:1px solid var(--line);border-radius:5px;padding:8px;overflow:auto;max-height:220px;font:11px/1.4 var(--mono);margin:0}
table{width:100%;border-collapse:collapse;font-size:12px}
th,td{border-bottom:1px solid var(--line);padding:4px 6px;text-align:left}
th{color:var(--muted);font-weight:600;position:sticky;top:0;background:var(--panel)}
.muted{color:var(--muted);font-size:11px}
.ok{color:var(--ok)}.bad{color:var(--bad)}.warn{color:var(--warn)}.mono{font-family:var(--mono)}
.list{max-height:260px;overflow:auto;display:flex;flex-direction:column;gap:2px}
.item{padding:5px 7px;border-radius:4px;cursor:pointer;display:flex;justify-content:space-between;gap:6px;font-size:12px}
.item:hover,.item.active{background:#252f44}
.swatch{width:18px;height:18px;border:1px solid var(--line);border-radius:3px;cursor:pointer;display:inline-block}
.swatch.sel{outline:2px solid var(--acc)}
.slot-card{border:1px solid var(--line);background:#121722;border-radius:6px;padding:6px;cursor:pointer;font-size:11px}
.slot-card.bof3{border-color:var(--acc)}
.slot-card.active{background:#232d42}
.dlg-box{background:linear-gradient(180deg,#1a2f6e,#0d173a);border:2px solid #d6deef;border-radius:6px;padding:12px;font-family:var(--mono);min-height:64px;color:#fff;box-shadow:0 4px 18px rgba(0,0,0,.4)}
.modal-bg{position:fixed;inset:0;background:rgba(0,0,0,.6);display:none;align-items:flex-start;justify-content:center;padding-top:90px;z-index:50}
.modal-bg.open{display:flex}
.modal{width:560px;max-width:92vw;background:var(--panel);border:1px solid #3f4e6d;border-radius:10px;padding:12px;box-shadow:0 16px 48px rgba(0,0,0,.6)}
.layer-row{display:flex;align-items:center;gap:6px;padding:4px 6px;border:1px solid var(--line);border-radius:5px;background:#141a26;font-size:12px}
label.chk{display:inline-flex;align-items:center;gap:4px;font-size:11px;color:var(--muted);cursor:pointer}
.pbr-box canvas{width:100%;height:120px}
</style>
</head>
<body>
<header>
  <h1>BOF3 Studio <span class="badge">schema 1</span></h1>
  <div id="top-stats" class="muted">Loading workspace...</div>
  <div class="spacer"></div>
  <div class="btn-group">
    <button id="btn-undo" title="Undo (Ctrl+Z)">Undo</button>
    <button id="btn-redo" title="Redo (Ctrl+Y)">Redo</button>
    <button id="btn-play" class="cyan">Play</button>
    <button id="btn-pause">Pause</button>
    <button id="btn-stop">Stop</button>
    <button id="btn-step">Step</button>
    <button id="btn-reload">Hot Reload</button>
    <button id="btn-palette">Ctrl+K</button>
  </div>
</header>
<div class="shell">
  <nav id="studio-nav">
    <button class="active" data-tab="catalog">1. Catalog &amp; Dedup</button>
    <button data-tab="sprite">2. 2D Sprite &amp; PBR</button>
    <button data-tab="area">3. 3D Area Viewport</button>
    <button data-tab="tables">4. Data Tables</button>
    <button data-tab="l10n">5. Text &amp; L10n</button>
    <button data-tab="lighting">6. Lighting &amp; Weather</button>
    <button data-tab="media">7. Audio &amp; Media</button>
    <button data-tab="save">8. Save / MemCard</button>
    <button data-tab="script">9. Luau &amp; Hex</button>
    <button data-tab="engine">10. Live Engine</button>
    <button data-tab="modern">11. Modern &amp; .pk4 v2</button>
  </nav>
  <main>
    <section class="pane active" id="pane-catalog">
      <div class="grid2">
        <div class="card">
          <h2><span>Game Catalog &amp; Asset Tree</span><span id="asset-count" class="muted">0</span></h2>
          <div class="row" style="margin-bottom:6px">
            <input id="cat-filter" placeholder="Filter path..." style="flex:1" />
            <select id="cat-kind">
              <option value="">All kinds</option>
              <option value="texture">texture</option>
              <option value="pbr">pbr</option>
              <option value="audio">audio</option>
              <option value="sprite">sprite</option>
              <option value="raw">raw</option>
            </select>
            <button id="cat-refresh">Refresh</button>
          </div>
          <div id="cat-list" class="list"></div>
        </div>
        <div class="card">
          <h2><span>SHA-256 Deduplication Inspector</span><span id="dedup-savings" class="ok">0 B saved</span></h2>
          <div id="dedup-summary" class="muted" style="margin-bottom:6px"></div>
          <div style="max-height:260px;overflow:auto">
            <table><thead><tr><th>Digest</th><th>Refs</th><th>Size</th><th>Saved</th></tr></thead><tbody id="dedup-body"></tbody></table>
          </div>
        </div>
      </div>
      <div class="card">
        <h3><span>One-Click Scaffolding</span></h3>
        <div class="row">
          <select id="scaf-kind">
            <option value="new_mod_pack">New Mod Pack</option>
            <option value="new_game_module">New Game Module</option>
            <option value="new_sprite_content">New Sprite Content</option>
            <option value="new_lighting_preset">New Lighting Preset</option>
            <option value="new_localization">New Localization</option>
          </select>
          <input id="scaf-slug" value="my_mod" placeholder="slug [a-z0-9._-]" />
          <input id="scaf-title" value="My Mod" placeholder="Title" />
          <button id="scaf-btn" class="primary">Scaffold</button>
          <span id="scaf-out" class="muted"></span>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-sprite">
      <div class="card">
        <h2>
          <span id="spr-title">2D Texture / Sprite / PBR Studio</span>
          <div class="row">
            <label class="chk"><input type="checkbox" id="spr-onion" /> Onion</label>
            <label class="chk"><input type="checkbox" id="spr-paint" /> Paint</label>
            <button id="spr-anim">Play Anim</button>
            <button id="spr-zoom-out">-</button>
            <button id="spr-zoom-in">+</button>
            <button id="spr-save" class="primary">Save Layer</button>
            <button id="spr-dl">PNG</button>
          </div>
        </h2>
        <div class="grid2">
          <div>
            <canvas id="spr-canvas" width="420" height="280" style="width:100%"></canvas>
            <div class="row" style="margin-top:6px">
              <span class="muted">CLUT:</span>
              <div id="clut-bar" class="row"></div>
              <input type="color" id="spr-color" value="#e6b856" title="Brush color" />
              <span id="spr-meta" class="muted"></span>
            </div>
          </div>
          <div>
            <div class="row" style="margin-bottom:6px">
              <input id="pbr-stem" value="hero" placeholder="material stem" style="flex:1" />
              <button id="pbr-gen" class="cyan">Generate _n / _orm / _e</button>
            </div>
            <div class="grid3" style="margin-bottom:6px">
              <label class="muted">Normal<input id="pbr-norm" type="number" step="0.1" value="1.8" style="width:100%" /></label>
              <label class="muted">Rough<input id="pbr-rough" type="number" step="0.05" value="0.62" style="width:100%" /></label>
              <label class="muted">Emissive<input id="pbr-em" type="number" step="0.1" value="1.0" style="width:100%" /></label>
            </div>
            <div class="grid3 pbr-box">
              <div><div class="muted">Normal (_n)</div><canvas id="cv-n" width="128" height="128"></canvas></div>
              <div><div class="muted">ORM (_orm)</div><canvas id="cv-orm" width="128" height="128"></canvas></div>
              <div><div class="muted">Brightmap (_e)</div><canvas id="cv-e" width="128" height="128"></canvas></div>
            </div>
            <pre id="pbr-toml" style="margin-top:6px;max-height:92px">Click Generate to produce materials.toml (schema = 1).</pre>
          </div>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-area">
      <div class="card">
        <h2>
          <span>3D / Multi-Angle Area Viewport</span>
          <div class="row">
            <button data-cam="orbit" class="cam-btn primary">Orbit 3D</button>
            <button data-cam="iso" class="cam-btn">Isometric</button>
            <button data-cam="top" class="cam-btn">Top-Down</button>
            <button data-cam="side" class="cam-btn">Side</button>
            <button data-cam="game" class="cam-btn">Game Cam</button>
            <button id="area-glb" class="cyan">Export .glb</button>
          </div>
        </h2>
        <canvas id="area-canvas" width="760" height="360" style="width:100%"></canvas>
        <div class="row" style="margin-top:8px">
          <label class="chk"><input type="checkbox" id="lay-heights" checked /> Heights</label>
          <label class="chk"><input type="checkbox" id="lay-cells" checked /> Cell Codes</label>
          <label class="chk"><input type="checkbox" id="lay-grid" checked /> Battle Grid</label>
          <label class="chk"><input type="checkbox" id="lay-exits" checked /> Exits</label>
          <label class="chk"><input type="checkbox" id="lay-enc" checked /> Encounters</label>
          <label class="chk"><input type="checkbox" id="lay-actors" checked /> Actors</label>
          <span class="muted" id="area-info">Drag canvas to orbit, wheel to zoom.</span>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-tables">
      <div class="grid2">
        <div class="card">
          <h2><span>Data Table Patch</span><button id="tbl-save" class="primary">Save Patch</button></h2>
          <table><thead><tr><th>Record</th><th>Field</th><th>Retail</th><th>Mod Value</th></tr></thead><tbody id="tbl-body"></tbody></table>
          <div class="row" style="margin-top:6px">
            <input id="tbl-rec" placeholder="record_id" style="width:90px" />
            <input id="tbl-fld" placeholder="field" style="width:80px" />
            <input id="tbl-ret" placeholder="retail" style="width:70px" />
            <input id="tbl-new" placeholder="new" style="width:70px" />
            <button id="tbl-add">Add</button>
          </div>
          <pre id="tbl-diff" style="margin-top:6px;max-height:110px">No diff vs retail yet.</pre>
        </div>
        <div class="card">
          <h2><span>Enemy Scaling Spec (schema = 1)</span><button id="scl-save" class="primary">Validate &amp; Save</button></h2>
          <div class="grid2">
            <label class="muted">Band Offset<input id="scl-band" type="number" value="0" style="width:100%" /></label>
            <label class="muted">HP Scale<input id="scl-hp" type="number" step="0.1" value="1.0" style="width:100%" /></label>
            <label class="muted">AP Scale<input id="scl-ap" type="number" step="0.1" value="1.0" style="width:100%" /></label>
            <label class="muted">Power Scale<input id="scl-pwr" type="number" step="0.1" value="1.0" style="width:100%" /></label>
            <label class="muted">Defense Scale<input id="scl-def" type="number" step="0.1" value="1.0" style="width:100%" /></label>
            <label class="muted">EXP Scale<input id="scl-exp" type="number" step="0.1" value="1.0" style="width:100%" /></label>
          </div>
          <pre id="scl-out" style="margin-top:8px;max-height:140px"></pre>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-l10n">
      <div class="card">
        <h2><span>Text, Dialogue &amp; Localization (schema = 1)</span><button id="l10n-save" class="primary">Save TOML</button></h2>
        <div class="grid2">
          <div>
            <div class="row" style="margin-bottom:6px">
              <select id="l10n-sec"><option value="strings">strings</option><option value="game">game</option><option value="master">master</option><option value="area">area</option></select>
              <input id="l10n-key" placeholder="key" style="flex:1" />
              <input id="l10n-val" placeholder="text" style="flex:1" />
              <button id="l10n-add">Set</button>
            </div>
            <div class="dlg-box" id="dlg-preview">Select or edit a string to preview inside a PS1-style dialogue window.</div>
          </div>
          <div>
            <pre id="l10n-toml" style="max-height:240px"></pre>
          </div>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-lighting">
      <div class="card">
        <h2><span>Lighting, Atmosphere, Reflections &amp; Weather (render.toml)</span><button id="ren-save" class="primary">Save render.toml</button></h2>
        <div class="grid2">
          <div>
            <div class="grid2">
              <label class="muted">Fog Density<input id="ren-fog" type="range" min="0" max="1" step="0.02" value="0" style="width:100%" /></label>
              <label class="muted">Solar Azimuth<input id="ren-sun" type="range" min="0" max="360" step="1" value="135" style="width:100%" /></label>
              <label class="muted">Daylight Phase<input id="ren-day" type="range" min="0" max="1" step="0.02" value="0.5" style="width:100%" /></label>
              <label class="muted">AO Strength<input id="ren-ao" type="range" min="0" max="2" step="0.05" value="1" style="width:100%" /></label>
              <label class="muted">Rim Strength<input id="ren-rim" type="range" min="0" max="2" step="0.05" value="1" style="width:100%" /></label>
              <label class="muted">Shadow Strength<input id="ren-shd" type="range" min="0" max="2" step="0.05" value="1" style="width:100%" /></label>
              <label class="muted">Weather
                <select id="ren-wx" style="width:100%"><option>clear</option><option>rain</option><option>snow</option><option>fog</option><option>storm</option><option>dust</option></select>
              </label>
              <label class="muted">Weather Intensity<input id="ren-wxi" type="range" min="0" max="1" step="0.05" value="0" style="width:100%" /></label>
              <label class="muted">Planar Reflection<input id="ren-refl" type="range" min="0" max="1" step="0.05" value="0" style="width:100%" /></label>
              <label class="muted">Contact Shadow<input id="ren-csh" type="range" min="0" max="1" step="0.05" value="0.5" style="width:100%" /></label>
            </div>
            <div id="sky-swatch" style="height:44px;border-radius:6px;border:1px solid var(--line);margin-top:8px"></div>
          </div>
          <div>
            <pre id="ren-toml" style="max-height:280px"></pre>
            <div id="ren-diff" class="muted" style="margin-top:6px"></div>
          </div>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-media">
      <div class="grid2">
        <div class="card">
          <h2><span>Audio &amp; Disc Media Browser</span><button id="med-refresh">Refresh</button></h2>
          <div class="row" style="margin-bottom:6px">
            <input type="file" id="med-file" accept=".xa,.str,.cdda,.cda,.wav" />
            <button id="med-inspect" class="cyan">Inspect File</button>
            <button id="med-wav">Export WAV</button>
          </div>
          <div id="med-list" class="list"></div>
        </div>
        <div class="card">
          <h2><span>Media Header Inspection</span></h2>
          <pre id="med-out" style="max-height:260px">Select or upload a .xa, .str, .cdda, or .wav file.</pre>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-save">
      <div class="card">
        <h2>
          <span>Save / Memory Card Studio (.mcr / .mcd / .srm)</span>
          <div class="row">
            <input type="file" id="sav-file" accept=".mcr,.mcd,.srm" />
            <button id="sav-demo" class="cyan">Load Demo Card</button>
            <button id="sav-export" class="primary">Export Card</button>
          </div>
        </h2>
        <div id="sav-meta" class="muted" style="margin-bottom:6px">No memory card loaded.</div>
        <div id="sav-grid" class="grid5" style="margin-bottom:10px"></div>
        <div id="sav-editor" class="grid2">
          <div>
            <div class="grid3">
              <label class="muted">Summary Lv<input id="sav-lv" type="number" style="width:100%" /></label>
              <label class="muted">Zenny<input id="sav-zenny" type="number" style="width:100%" /></label>
              <label class="muted">Area ID<input id="sav-area" type="number" style="width:100%" /></label>
              <label class="muted">Playtime Frames<input id="sav-time" type="number" style="width:100%" /></label>
              <label class="muted">Char0 HP<input id="sav-hp" type="number" style="width:100%" /></label>
              <label class="muted">Char0 AP<input id="sav-ap" type="number" style="width:100%" /></label>
            </div>
            <div class="row" style="margin-top:8px">
              <button id="sav-apply" class="primary">Apply Patch &amp; Recalc Checksums</button>
            </div>
          </div>
          <pre id="sav-out" style="max-height:180px">Select a BoF3 slot block to inspect party stats and checksums.</pre>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-script">
      <div class="grid2">
        <div class="card">
          <h2><span>--!strict Luau Editor &amp; Validator</span><button id="lua-val" class="primary">Validate</button></h2>
          <div class="row" style="margin-bottom:6px">
            <select id="lua-kind">
              <option value="hook_override">Hook Override</option>
              <option value="render_lighting">Render Lighting</option>
              <option value="enemy_scaling">Enemy Scaling</option>
              <option value="dev_station">Dev Station</option>
            </select>
            <button id="lua-load">Load Template</button>
            <span id="lua-status" class="muted"></span>
          </div>
          <textarea id="lua-src" rows="12">--!strict&#10;return {}</textarea>
        </div>
        <div class="card">
          <h2><span>Universal Hex / Decoded Inspector</span><button id="hex-go">Read</button></h2>
          <div class="row" style="margin-bottom:6px">
            <input id="hex-path" placeholder="asset path (e.g. textures/test.png)" style="flex:1" />
            <input id="hex-off" type="number" value="0" style="width:72px" />
          </div>
          <div id="hex-magic" class="muted" style="margin-bottom:4px"></div>
          <pre id="hex-out" style="max-height:240px">Enter any workspace asset path to inspect hex bytes.</pre>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-engine">
      <div class="grid2">
        <div class="card">
          <h2><span>Live Engine Viewport</span><span id="eng-status" class="muted">Stopped</span></h2>
          <img id="eng-frame" alt="Live engine viewport" style="width:100%;height:220px;object-fit:contain;background:#0b0e14;border:1px solid var(--line);border-radius:6px;image-rendering:pixelated" />
          <div id="eng-metrics" class="muted mono" style="margin-top:6px"></div>
          <div class="row" style="margin-top:6px">
            <input id="eng-cmd" placeholder="DevConsole command (help, status, spawn Boss, reload)" style="flex:1" />
            <button id="eng-run" class="cyan">Run</button>
          </div>
          <pre id="eng-logs" style="margin-top:6px;max-height:110px"></pre>
        </div>
        <div class="card">
          <h2><span>ECS Hierarchy &amp; JSON Inspector</span><button id="eng-ent-refresh">Refresh</button></h2>
          <div id="eng-ents" class="list" style="max-height:130px;margin-bottom:6px"></div>
          <textarea id="eng-ent-json" rows="7">{}</textarea>
          <button id="eng-ent-save" class="primary" style="margin-top:6px">Apply Entity JSON</button>
          <div class="row" style="margin-top:8px">
            <input id="eng-comp-name" value="Transform" placeholder="Component" style="width:120px" />
            <input id="eng-comp-json" value='{"position":[0,0,0]}' placeholder='{"field":value}' style="flex:1" />
            <button id="eng-comp-patch" class="cyan">Patch Component</button>
          </div>
        </div>
      </div>
      <div class="grid3">
        <div class="card">
          <h3><span>Subsystem Switcher</span><button id="eng-sub-refresh">Refresh</button></h3>
          <div id="eng-subsystems" style="display:flex;flex-direction:column;gap:5px"></div>
        </div>
        <div class="card">
          <h3><span>Asset Reload</span></h3>
          <div class="row">
            <input id="eng-asset-path" value="textures/hero.png" placeholder="logical path or *" style="flex:1" />
            <button id="eng-asset-reload" class="cyan">Reload Asset</button>
          </div>
          <div id="eng-live-status" class="muted" style="margin-top:6px"></div>
        </div>
        <div class="card">
          <h3><span>Haptic / Feedback Cue Preview</span></h3>
          <div class="row" style="margin-bottom:5px">
            <input id="eng-cue-name" value="battle.hit" placeholder="cue name" style="flex:1" />
            <input id="eng-cue-dur" type="number" min="0" value="120" style="width:72px" title="duration ms" />
          </div>
          <div class="row">
            <input id="eng-cue-int" type="number" min="0" max="1" step="0.05" value="0.75" style="width:72px" title="intensity" />
            <button id="eng-cue-send" class="primary">Trigger Cue</button>
          </div>
        </div>
      </div>
    </section>

    <section class="pane" id="pane-modern">
      <div class="grid2">
        <div class="card">
          <h2><span>Modern Replacements &amp; Substitutions</span><span id="mod-ws-mode" class="badge">standalone</span></h2>
          <div class="grid2" style="margin-bottom:6px">
            <input id="sub-id" placeholder="id (e.g. tex.hero)" />
            <select id="sub-kind">
              <option value="texture">texture</option>
              <option value="sprite">sprite</option>
              <option value="rig2d">rig2d</option>
              <option value="mesh3d">mesh3d</option>
              <option value="particle">particle</option>
              <option value="audio">audio</option>
              <option value="video">video</option>
              <option value="ui_screen">ui_screen (.rml)</option>
              <option value="ui_theme">ui_theme (.rcss)</option>
              <option value="luau_prototype">luau_prototype</option>
            </select>
            <input id="sub-path" placeholder="path (e.g. ui/hud.rml)" />
            <input id="sub-replaces" placeholder="replaces legacy id (optional)" />
          </div>
          <textarea id="sub-content" rows="3" placeholder="Inline text/JSON/RML/Luau content (optional if path exists)"></textarea>
          <div class="row" style="margin-top:6px">
            <button id="sub-register" class="primary">Register</button>
            <button id="sub-refresh">Refresh</button>
            <button id="dev-sync-btn" class="cyan">Sync to dev/ Overlay</button>
          </div>
          <div id="sub-list" class="list" style="max-height:140px;margin-top:6px"></div>
        </div>
        <div class="card">
          <h2><span>Export .pk4 v2 (schema = 2)</span><button id="pk4v2-export" class="primary">Export .pk4 v2</button></h2>
          <div class="grid2" style="margin-bottom:6px">
            <input id="pk4v2-id" value="modern-pack" placeholder="pack id" />
            <input id="pk4v2-name" value="Modern BOF3 Pack" placeholder="pack name" />
            <input id="pk4v2-ver" value="1.0.0" placeholder="version" />
            <input id="pk4v2-compat" value=">=0.8.0" placeholder="engine_compat" />
            <input id="pk4v2-deps" placeholder="dependencies (comma-sep)" />
            <input id="pk4v2-caps" value="assets,modern_ui" placeholder="capabilities (comma-sep)" />
          </div>
          <pre id="pk4v2-out" style="max-height:150px">Click Export .pk4 v2 or Sync to dev/ Overlay.</pre>
        </div>
      </div>
      <div class="grid2">
        <div class="card">
          <h2><span>RML/RCSS Validator &amp; Modern Luau Prototypes</span></h2>
          <div class="row" style="margin-bottom:6px">
            <select id="mlua-kind">
              <option value="affix">AffixPrototype</option>
              <option value="spell">SpellPrototype</option>
              <option value="boss_phase">BossPhaseGraph</option>
              <option value="run_mode">RunMode</option>
              <option value="character">CustomCharacter</option>
              <option value="item">CustomItem</option>
              <option value="area">CustomArea</option>
            </select>
            <input id="mlua-id" value="storm" placeholder="proto id" style="width:96px" />
            <button id="mlua-load">Load Luau</button>
            <button id="rml-val" class="cyan">Validate RML</button>
          </div>
          <textarea id="rml-src" rows="5">&lt;rml&gt;&lt;body id="root"&gt;&lt;button id="ok" nav-down="cancel"&gt;OK&lt;/button&gt;&lt;button id="cancel" nav-up="ok"/&gt;&lt;/body&gt;&lt;/rml&gt;</textarea>
          <pre id="rml-out" style="margin-top:6px;max-height:90px"></pre>
        </div>
        <div class="card">
          <h2><span>Save Schema v2 Inspector &amp; Editor</span><div class="row"><button id="sv2-demo" class="cyan">Load Demo v2</button><button id="sv2-patch" class="primary">Patch Record</button></div></h2>
          <div class="row" style="margin-bottom:6px">
            <input id="sv2-key" value="party.zenny" placeholder="record key" style="flex:1" />
            <input id="sv2-val" value="50000" placeholder="value" style="width:110px" />
          </div>
          <pre id="sv2-out" style="max-height:175px">Click Load Demo v2 to inspect Save Schema v2 envelope and SHA-256.</pre>
        </div>
      </div>
    </section>
  </main>

  <aside class="right">
    <div class="card">
      <h3><span>Layer Stack</span><button id="lay-add-btn">+ Layer</button></h3>
      <div id="layer-stack" style="display:flex;flex-direction:column;gap:4px"></div>
    </div>
    <div class="card">
      <h3><span>Undo / Redo History</span><span id="hist-dirty" class="muted">clean</span></h3>
      <pre id="hist-out" style="max-height:95px">No edits yet.</pre>
    </div>
    <div class="card">
      <h3><span>Workflows (ComfyUI / chaiNNer)</span></h3>
      <div class="row" style="margin-bottom:6px">
        <select id="wf-kind" style="flex:1">
          <option value="upscale">Upscale (4x)</option>
          <option value="pbr_maps">PBR Maps</option>
          <option value="frame_interpolate">Frame Interp</option>
          <option value="portrait_redraw">Portrait Redraw</option>
        </select>
        <button id="wf-comfy">Comfy</button>
        <button id="wf-chn">chaiNNer</button>
      </div>
      <pre id="wf-out" style="max-height:105px">Select a template.</pre>
    </div>
    <div class="card">
      <h3><span>Export Mod Pack (.pk4)</span></h3>
      <input id="pack-id" value="custom-pack" placeholder="mod id" style="width:100%;margin-bottom:5px" />
      <input id="pack-name" value="Custom BOF3 Pack" placeholder="mod name" style="width:100%;margin-bottom:6px" />
      <button id="export-btn" class="primary" style="width:100%">Export schema=1 .pk4</button>
      <div id="pack-out" class="muted" style="margin-top:5px"></div>
    </div>
  </aside>
</div>

<div class="modal-bg" id="palette-bg">
  <div class="modal">
    <input id="palette-q" placeholder="Type a command or search assets..." style="width:100%;margin-bottom:8px" />
    <div id="palette-list" class="list" style="max-height:280px"></div>
  </div>
</div>
<script>
"##;

const STUDIO_HTML_TAIL: &str = "\n</script>\n</body>\n</html>\n";

/// Builds the complete offline single-file HTML document for BOF3 Studio.
pub(crate) fn render_index_html() -> String {
    let mut out = String::with_capacity(STUDIO_HTML_HEAD.len() + STUDIO_JS.len() + STUDIO_HTML_TAIL.len());
    out.push_str(STUDIO_HTML_HEAD);
    out.push_str(STUDIO_JS);
    out.push_str(STUDIO_HTML_TAIL);
    out
}
