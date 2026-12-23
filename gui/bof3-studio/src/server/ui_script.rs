//! Embedded zero-dependency client script powering all 10 BOF3 Studio web UI panels.

pub(crate) const STUDIO_JS: &str = r##"
const $=id=>document.getElementById(id);
const S={assets:[],sel:null,img:null,zoom:4,anim:false,frame:0,color:'#e6b856',area:null,cam:'orbit',yaw:0.65,pitch:0.55,azoom:1,drag:null,tables:null,l10n:null,render:null,scaling:null,memBlock:1,entId:null,engTimer:null};
const CLUT=['#0f1219','#ffffff','#e6b856','#4fb7d9','#e06c75','#55c488','#98c379','#c678dd','#d19a66','#61afef','#3a4866','#7c8fa8'];

async function api(url,opt){const r=await fetch(url,opt);const ct=r.headers.get('content-type')||'';return ct.includes('json')?r.json():r;}
function setTab(t){
  document.querySelectorAll('#studio-nav button').forEach(b=>b.classList.toggle('active',b.dataset.tab===t));
  document.querySelectorAll('.pane').forEach(p=>p.classList.toggle('active',p.id==='pane-'+t));
  if(t==='area')drawArea();
  if(t==='engine')refreshEngine(true);
  if(t==='modern')refreshModern();
}
document.querySelectorAll('#studio-nav button').forEach(b=>b.onclick=()=>setTab(b.dataset.tab));

async function refreshGlobal(){
  const s=await api('/api/stats');
  $('top-stats').textContent=`${s.logical_assets} assets | ${s.unique_blobs} blobs | ${s.saved_bytes} B saved | ${s.layers} layers | host:${s.engine_host}`;
  $('hist-dirty').textContent=s.dirty?'modified':'clean';
  $('hist-dirty').className=s.dirty?'warn':'ok';
  refreshLayers();refreshHistory();
}

async function refreshCatalog(){
  const q=$('cat-filter').value,k=$('cat-kind').value;
  S.assets=await api(`/api/assets?q=${encodeURIComponent(q)}&kind=${encodeURIComponent(k)}&limit=300`);
  $('asset-count').textContent=S.assets.length;
  const el=$('cat-list');el.innerHTML='';
  S.assets.forEach(a=>{
    const d=document.createElement('div');d.className='item'+(S.sel===a.path?' active':'');
    d.innerHTML=`<span class="mono">${a.path}</span><span class="muted">${a.kind} [${a.source_layer}]</span>`;
    d.onclick=()=>{
      S.sel=a.path;$('hex-path').value=a.path;
      const base=a.path.split('/').pop().replace(/\.png$/i,'');$('pbr-stem').value=base||'hero';
      if(a.kind==='texture'||a.kind==='pbr'){loadSprite(a.path);setTab('sprite');}
      else{setTab('script');loadHex();}
    };
    el.appendChild(d);
  });
  const dd=await api('/api/dedup');
  $('dedup-savings').textContent=`${dd.stats.saved_bytes} B saved`;
  $('dedup-summary').textContent=`${dd.stats.logical_assets} logical refs -> ${dd.stats.unique_blobs} unique SHA-256 blobs`;
  $('dedup-body').innerHTML=dd.blobs.slice(0,40).map(b=>`<tr><td class="mono">${b.sha256.slice(0,12)}</td><td>${b.count}</td><td>${b.bytes}</td><td class="ok">${b.saved_bytes}</td></tr>`).join('');
}

async function refreshLayers(){
  const d=await api('/api/layers');const el=$('layer-stack');el.innerHTML='';
  d.stack.layers.slice().reverse().forEach(l=>{
    const row=document.createElement('div');row.className='layer-row';
    const chk=document.createElement('input');chk.type='checkbox';chk.checked=l.enabled;
    chk.onchange=async()=>{await api('/api/layers',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:'toggle',id:l.id,enabled:chk.checked})});refreshGlobal();refreshCatalog();};
    const sp=document.createElement('span');sp.style.flex='1';sp.textContent=`${l.name} (${Object.keys(l.ops||{}).length+Object.keys(l.structured_docs||{}).length})`;
    row.append(chk,sp);el.appendChild(row);
  });
}

async function refreshHistory(){
  const h=await api('/api/history');
  $('hist-out').textContent=`Undo (${h.undo.length}): ${h.undo.slice(0,4).join(', ')||'-'}\nRedo (${h.redo.length}): ${h.redo.slice(0,4).join(', ')||'-'}`;
}

function initClut(){
  const bar=$('clut-bar');bar.innerHTML='';
  CLUT.forEach(c=>{const s=document.createElement('span');s.className='swatch'+(c===S.color?' sel':'');s.style.background=c;s.onclick=()=>{S.color=c;$('spr-color').value=c;initClut();};bar.appendChild(s);});
}
function loadSprite(path){
  S.sel=path;$('spr-title').textContent=path;
  const img=new Image();img.onload=()=>{
    const off=document.createElement('canvas');off.width=img.width;off.height=img.height;
    off.getContext('2d').drawImage(img,0,0);S.img=off;
    $('spr-meta').textContent=`${img.width}x${img.height}`;drawSprite();
  };img.src='/api/asset?path='+encodeURIComponent(path);
}
function drawSprite(){
  const cv=$('spr-canvas'),ctx=cv.getContext('2d');
  ctx.fillStyle='#0b0e14';ctx.fillRect(0,0,cv.width,cv.height);
  const step=8*S.zoom;ctx.strokeStyle='#182030';ctx.beginPath();
  for(let x=0;x<cv.width;x+=step){ctx.moveTo(x,0);ctx.lineTo(x,cv.height);}
  for(let y=0;y<cv.height;y+=step){ctx.moveTo(0,y);ctx.lineTo(cv.width,y);}ctx.stroke();
  if(!S.img){
    const c=document.createElement('canvas');c.width=16;c.height=16;const g=c.getContext('2d');
    g.fillStyle='#2a3347';g.fillRect(0,0,16,16);g.fillStyle='#e6b856';g.fillRect(4,4,8,8);g.fillStyle='#ff3c14';g.fillRect(7,7,2,2);S.img=c;
  }
  const w=S.img.width*S.zoom,h=S.img.height*S.zoom,ox=(cv.width-w)/2,oy=(cv.height-h)/2;
  if($('spr-onion').checked){ctx.globalAlpha=0.25;ctx.imageSmoothingEnabled=false;ctx.drawImage(S.img,ox-10,oy+(S.anim?(S.frame%2)*2:0),w,h);ctx.globalAlpha=1;}
  ctx.imageSmoothingEnabled=false;ctx.drawImage(S.img,ox,oy,w,h);
}
$('spr-canvas').onclick=e=>{
  if(!$('spr-paint').checked||!S.img)return;
  const cv=$('spr-canvas'),r=cv.getBoundingClientRect(),sx=(e.clientX-r.left)*(cv.width/r.width),sy=(e.clientY-r.top)*(cv.height/r.height);
  const w=S.img.width*S.zoom,h=S.img.height*S.zoom,px=Math.floor((sx-(cv.width-w)/2)/S.zoom),py=Math.floor((sy-(cv.height-h)/2)/S.zoom);
  if(px>=0&&py>=0&&px<S.img.width&&py<S.img.height){const g=S.img.getContext('2d');g.fillStyle=S.color;g.fillRect(px,py,1,1);drawSprite();}
};
function drawB64Canvas(id,b64){const i=new Image();i.onload=()=>{const c=$(id),g=c.getContext('2d');g.clearRect(0,0,c.width,c.height);g.imageSmoothingEnabled=false;g.drawImage(i,0,0,c.width,c.height);};i.src='data:image/png;base64,'+b64;}
$('pbr-gen').onclick=async()=>{
  if(!S.img)drawSprite();
  const b64=S.img.toDataURL('image/png').split(',')[1];
  const r=await api('/api/pbr/generate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({stem:$('pbr-stem').value||'hero',albedo_base64:b64,params:{normal_strength:+$('pbr-norm').value,roughness_base:+$('pbr-rough').value,roughness_contrast:0.35,metallic_threshold:0.78,emissive_chroma_threshold:0.32,emissive_luma_threshold:0.58,emissive_strength:+$('pbr-em').value,ao_strength:0.65}})});
  if(r.error){$('pbr-toml').textContent=r.error;return;}
  drawB64Canvas('cv-n',r.normal_png_base64);drawB64Canvas('cv-orm',r.orm_png_base64);drawB64Canvas('cv-e',r.emissive_png_base64);
  $('pbr-toml').textContent=r.materials_toml;refreshGlobal();
};
$('spr-save').onclick=async()=>{
  if(!S.img)return;const path=S.sel||`textures/${$('pbr-stem').value||'custom'}.png`;
  const r=await api('/api/texture',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({path,png_base64:S.img.toDataURL('image/png').split(',')[1]})});
  $('spr-meta').textContent=r.error||`Saved ${r.path}`;refreshGlobal();refreshCatalog();
};
$('spr-dl').onclick=()=>{if(!S.img)return;const a=document.createElement('a');a.href=S.img.toDataURL('image/png');a.download='sprite.png';a.click();};
$('spr-zoom-in').onclick=()=>{S.zoom=Math.min(16,S.zoom*1.5);drawSprite();};
$('spr-zoom-out').onclick=()=>{S.zoom=Math.max(1,S.zoom/1.5);drawSprite();};
$('spr-onion').onchange=drawSprite;
$('spr-color').oninput=e=>{S.color=e.target.value;};
$('spr-anim').onclick=()=>{S.anim=!S.anim;$('spr-anim').textContent=S.anim?'Pause Anim':'Play Anim';};
setInterval(()=>{if(S.anim){S.frame++;drawSprite();}},250);

function proj(x,y,z,cv){
  const cx=x-5.5,cz=z-5.5;
  let px,py,pz;
  if(S.cam==='top'){px=cx;py=cz;pz=0;}
  else if(S.cam==='side'){px=cx;py=-y*2.4;pz=cz;}
  else{
    const cy=Math.cos(S.yaw),sy=Math.sin(S.yaw),cp=Math.cos(S.pitch),sp=Math.sin(S.pitch);
    const rx=cx*cy-cz*sy,rz=cx*sy+cz*cy;
    px=rx;py=-y*1.6*cp+rz*sp;pz=rz;
  }
  const sc=24*S.azoom*(S.cam==='game'?1.15:1);
  return [cv.width/2+px*sc,cv.height/2+py*sc+12,pz];
}
async function drawArea(){
  if(!S.area)S.area=await api('/api/area/preview');
  const cv=$('area-canvas'),g=cv.getContext('2d'),d=S.area,n=d.grid_size;
  g.fillStyle='#0b0e14';g.fillRect(0,0,cv.width,cv.height);
  const showH=$('lay-heights').checked,showC=$('lay-cells').checked,showG=$('lay-grid').checked;
  for(let z=0;z<n;z++)for(let x=0;x<n;x++){
    const h=showH?d.heights[z*n+x]:0,c=d.cells[z*n+x];
    const p0=proj(x,h,z,cv),p1=proj(x+1,h,z,cv),p2=proj(x+1,h,z+1,cv),p3=proj(x,h,z+1,cv);
    g.beginPath();g.moveTo(p0[0],p0[1]);g.lineTo(p1[0],p1[1]);g.lineTo(p2[0],p2[1]);g.lineTo(p3[0],p3[1]);g.closePath();
    if(showC)g.fillStyle=c===2?'#2d1c22':c===3?'#1d454c':h>0.5?'#293b52':'#1b2434';
    else g.fillStyle='#1b2434';
    g.fill();if(showG){g.strokeStyle='#31415c';g.stroke();}
  }
  if($('lay-enc').checked)d.encounters.forEach(e=>{
    const p0=proj(e.x0,0.05,e.z0,cv),p1=proj(e.x1,0.05,e.z0,cv),p2=proj(e.x1,0.05,e.z1,cv),p3=proj(e.x0,0.05,e.z1,cv);
    g.strokeStyle='#e06c75';g.lineWidth=2;g.beginPath();g.moveTo(p0[0],p0[1]);g.lineTo(p1[0],p1[1]);g.lineTo(p2[0],p2[1]);g.lineTo(p3[0],p3[1]);g.closePath();g.stroke();g.lineWidth=1;
  });
  if($('lay-exits').checked)d.exits.forEach(ex=>{const p=proj(ex.x+0.5,0.2,ex.z+0.5,cv);g.fillStyle='#4fb7d9';g.beginPath();g.arc(p[0],p[1],6,0,7);g.fill();});
  if($('lay-actors').checked)d.actors.forEach(a=>{const p=proj(a.x,a.y+0.3,a.z,cv);g.fillStyle=a.kind==='player'?'#e6b856':'#55c488';g.beginPath();g.arc(p[0],p[1],7,0,7);g.fill();g.fillStyle='#fff';g.font='10px monospace';g.fillText(a.name,p[0]+8,p[1]+3);});
}
document.querySelectorAll('.cam-btn').forEach(b=>b.onclick=()=>{
  S.cam=b.dataset.cam;if(S.cam==='iso'){S.yaw=Math.PI/4;S.pitch=0.62;}if(S.cam==='game'){S.yaw=0.25;S.pitch=0.82;}
  document.querySelectorAll('.cam-btn').forEach(x=>x.classList.toggle('primary',x===b));drawArea();
});
['lay-heights','lay-cells','lay-grid','lay-exits','lay-enc','lay-actors'].forEach(id=>$(id).onchange=drawArea);
$('area-canvas').onmousedown=e=>{S.drag=[e.clientX,e.clientY,S.yaw,S.pitch];};
window.addEventListener('mouseup',()=>S.drag=null);
window.addEventListener('mousemove',e=>{if(!S.drag)return;S.yaw=S.drag[2]+(e.clientX-S.drag[0])*0.01;S.pitch=Math.max(0.1,Math.min(1.4,S.drag[3]+(e.clientY-S.drag[1])*0.01));drawArea();});
$('area-canvas').onwheel=e=>{e.preventDefault();S.azoom=Math.max(0.4,Math.min(3,S.azoom*(e.deltaY>0?0.9:1.1)));drawArea();};
$('area-glb').onclick=()=>{window.location='/api/area/gltf';};

async function loadTables(){
  const t=await api('/api/tables');S.tables=t.patch;
  const tb=$('tbl-body');tb.innerHTML='';
  S.tables.edits.forEach((ed,i)=>{
    const tr=document.createElement('tr');tr.innerHTML=`<td>${ed.record_id}</td><td>${ed.field}</td><td class="muted">${ed.retail_value}</td><td><input data-i="${i}" value="${ed.new_value}" style="width:76px" /></td>`;
    tr.querySelector('input').oninput=ev=>{S.tables.edits[i].new_value=ev.target.value;};tb.appendChild(tr);
  });
  $('tbl-diff').textContent=JSON.stringify(t.diff,null,2);
  const sc=await api('/api/enemy-scaling');S.scaling=sc.spec;
  $('scl-band').value=sc.spec.band_offset;$('scl-hp').value=sc.spec.hp_scale;$('scl-ap').value=sc.spec.ap_scale;$('scl-pwr').value=sc.spec.power_scale;$('scl-def').value=sc.spec.defense_scale;$('scl-exp').value=sc.spec.exp_scale;
  $('scl-out').textContent=JSON.stringify(sc.diff,null,2);
}
$('tbl-add').onclick=()=>{S.tables.edits.push({record_id:$('tbl-rec').value||'mob',field:$('tbl-fld').value||'hp',retail_value:$('tbl-ret').value||'10',new_value:$('tbl-new').value||'20'});api('/api/tables',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(S.tables)}).then(loadTables);};
$('tbl-save').onclick=async()=>{const r=await api('/api/tables',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(S.tables)});$('tbl-diff').textContent=r.error||JSON.stringify(r.diff,null,2);refreshGlobal();};
$('scl-save').onclick=async()=>{
  const spec={schema:1,band_offset:+$('scl-band').value,hp_scale:+$('scl-hp').value,ap_scale:+$('scl-ap').value,power_scale:+$('scl-pwr').value,defense_scale:+$('scl-def').value,agility_scale:1.0,intelligence_scale:1.0,exp_scale:+$('scl-exp').value};
  const r=await api('/api/enemy-scaling',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(spec)});$('scl-out').textContent=r.error||r.toml;refreshGlobal();
};

async function loadL10n(){const d=await api('/api/localization');S.l10n=d.doc;$('l10n-toml').textContent=d.toml;if(typeof renderL10nEntries==='function')renderL10nEntries();}
$('l10n-add').onclick=()=>{const sec=$('l10n-sec').value,k=$('l10n-key').value.trim(),v=$('l10n-val').value;if(!k)return;S.l10n[sec]=S.l10n[sec]||{};S.l10n[sec][k]=v;if(typeof validateL10n==='function')validateL10n();else $('dlg-preview').textContent=v;if(typeof renderL10nEntries==='function')renderL10nEntries();};
$('l10n-save').onclick=async()=>{const r=await api('/api/localization',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(S.l10n)});$('l10n-toml').textContent=r.error||r.toml;refreshGlobal();};

async function loadRender(){
  const d=await api('/api/render-overrides');S.render=d.doc;const a=d.doc.atmosphere;
  $('ren-fog').value=a.fog_density;$('ren-sun').value=a.solar_azimuth_deg;$('ren-day').value=a.daylight_phase;$('ren-ao').value=a.ao_strength;$('ren-rim').value=a.rim_strength;$('ren-shd').value=a.shadow_strength;$('ren-wx').value=a.weather_kind;$('ren-wxi').value=a.weather_intensity;$('ren-refl').value=a.planar_reflection_strength;$('ren-csh').value=a.contact_shadow_strength;
  $('ren-toml').textContent=d.toml;$('ren-diff').textContent=d.diff.join(' | ')||'Default retail profile';updateSky();
}
function updateSky(){const p=+$('ren-day').value,l=Math.round(12+p*48);$('sky-swatch').style.background=`linear-gradient(90deg,hsl(220,38%,${l}%),hsl(38,55%,${l+14}%))`;}
$('ren-day').oninput=updateSky;
$('ren-save').onclick=async()=>{
  const a=S.render.atmosphere;a.fog_density=+$('ren-fog').value;a.solar_azimuth_deg=+$('ren-sun').value;a.daylight_phase=+$('ren-day').value;a.ao_strength=+$('ren-ao').value;a.rim_strength=+$('ren-rim').value;a.shadow_strength=+$('ren-shd').value;a.weather_kind=$('ren-wx').value;a.weather_intensity=+$('ren-wxi').value;a.planar_reflection_strength=+$('ren-refl').value;a.contact_shadow_strength=+$('ren-csh').value;
  const r=await api('/api/render-overrides',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(S.render)});$('ren-toml').textContent=r.error||r.toml;$('ren-diff').textContent=(r.diff||[]).join(' | ');refreshGlobal();
};

async function refreshMedia(){
  const items=await api('/api/media/list');const el=$('med-list');el.innerHTML='';
  if(!items.length){el.innerHTML='<div class="muted">No media files in workspace yet. Upload a .xa, .str, .cdda, or .wav above.</div>';return;}
  items.forEach(m=>{const d=document.createElement('div');d.className='item';d.innerHTML=`<span class="mono">${m.path}</span><span class="muted">${m.kind} (${m.size_bytes} B)</span>`;d.onclick=async()=>{$('med-out').textContent=JSON.stringify(await api('/api/media/inspect',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(m)}),null,2);};el.appendChild(d);});
}
function fileToB64(f){return new Promise(res=>{const r=new FileReader();r.onload=()=>res(r.result.split(',')[1]);r.readAsDataURL(f);});}
$('med-inspect').onclick=async()=>{const f=$('med-file').files[0];if(!f)return;const b64=await fileToB64(f);$('med-out').textContent=JSON.stringify(await api('/api/media/inspect',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({name:f.name,data_base64:b64})}),null,2);};
$('med-wav').onclick=async()=>{const f=$('med-file').files[0];if(!f)return;const b64=await fileToB64(f);const r=await fetch('/api/media/export-wav',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({name:f.name,data_base64:b64,channel:0})});if(!r.ok){$('med-out').textContent=await r.text();return;}const blob=await r.blob(),a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=f.name+'.wav';a.click();};

function renderSave(data){
  if(!data.loaded){$('sav-meta').textContent='No memory card loaded.';return;}
  const rep=data.report;$('sav-meta').textContent=`${data.filename} | ${rep.size_bytes} B | header:${rep.header_checksum_ok?'OK':'BAD'} | used:${rep.used_blocks}/15 | BoF3:${rep.bof3_slots}`;
  const grid=$('sav-grid');grid.innerHTML='';
  rep.slots.forEach(sl=>{
    const c=document.createElement('div');c.className='slot-card'+(sl.is_bof3?' bof3':'')+(sl.block===S.memBlock?' active':'');
    c.innerHTML=`<strong>#${sl.block}</strong> <span class="${sl.checksum_valid?'ok':'bad'}">${sl.checksum_valid?'CHK':'ERR'}</span><div class="muted">${sl.filename||'free'}</div>`;
    c.onclick=()=>loadSlot(sl.block);grid.appendChild(c);
  });
}
async function loadSlot(b){
  S.memBlock=b;const d=await api('/api/save/slot?block='+b);$('sav-out').textContent=JSON.stringify(d,null,2);
  if(d.summary_level!==undefined){$('sav-lv').value=d.summary_level;$('sav-zenny').value=d.zenny;$('sav-area').value=d.area_id;$('sav-time').value=d.playtime_frames;if(d.party&&d.party[0]){$('sav-hp').value=d.party[0].hp;$('sav-ap').value=d.party[0].ap;}}
}
$('sav-demo').onclick=async()=>{const d=await api('/api/save/demo',{method:'POST'});renderSave(d);loadSlot(1);};
$('sav-file').onchange=async()=>{const f=$('sav-file').files[0];if(!f)return;const d=await api('/api/save/load',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({filename:f.name,data_base64:await fileToB64(f)})});renderSave(d);};
$('sav-apply').onclick=async()=>{
  const patch={summary_level:+$('sav-lv').value,zenny:+$('sav-zenny').value,area_id:+$('sav-area').value,playtime_frames:+$('sav-time').value,party:[{index:0,hp:+$('sav-hp').value,ap:+$('sav-ap').value}],recalculate_checksums:true};
  const r=await api('/api/save/patch',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({block:S.memBlock,patch})});$('sav-out').textContent=JSON.stringify(r,null,2);
};
$('sav-export').onclick=()=>{window.location='/api/save/export';};

$('lua-load').onclick=async()=>{const d=await api('/api/luau/template?kind='+$('lua-kind').value+'&mod_id=demo.mod');$('lua-src').value=d.source;$('lua-status').textContent=d.diff;};
$('lua-val').onclick=async()=>{const d=await api('/api/luau/validate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({source:$('lua-src').value})});$('lua-status').textContent=d.valid?'Valid --!strict Luau':d.error;$('lua-status').className=d.valid?'ok':'bad';};
async function loadHex(){const d=await api(`/api/asset/hex?path=${encodeURIComponent($('hex-path').value)}&offset=${+$('hex-off').value||0}`);$('hex-magic').textContent=d.error||`${d.magic} | ${d.total_bytes} bytes`;$('hex-out').textContent=d.hex_dump||'';}
$('hex-go').onclick=loadHex;

async function engAction(action){await api('/api/engine/mode',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action})});refreshEngine(true);}
async function refreshEngine(withEnts){
  const st=await api('/api/engine/status');$('eng-status').textContent=`${st.backend} | ${st.mode}`;
  const m=st.metrics;$('eng-metrics').textContent=`frame=${m.frame_index} dt=${m.frame_time_ms.toFixed(1)}ms fps=${m.fps.toFixed(1)} draws=${m.draw_calls} ents=${m.entity_count} reloads=${m.hot_reload_count}`;
  $('eng-frame').src='/api/engine/frame?t='+Date.now();
  const logs=await api('/api/engine/logs');if(logs.length){$('eng-logs').textContent=logs.map(l=>`[${l.level}] ${l.message}`).join('\n')+'\n'+$('eng-logs').textContent;}
  if(withEnts){
    const ents=await api('/api/engine/entities');const el=$('eng-ents');el.innerHTML='';
    ents.forEach(en=>{const d=document.createElement('div');d.className='item'+(S.entId===en.id?' active':'');d.innerHTML=`<span>#${en.id} ${en.name}</span><span class="muted">${en.kind}</span>`;d.onclick=async()=>{S.entId=en.id;const obj=await api('/api/engine/entity?id='+en.id);$('eng-ent-json').value=JSON.stringify(obj,null,2);if(typeof syncInspectorCoords==='function')syncInspectorCoords(obj);};el.appendChild(d);});
    refreshSubsystems();
  }
}
async function refreshSubsystems(){
  const subs=await api('/api/engine/subsystems');const el=$('eng-subsystems');el.innerHTML='';
  if(!Array.isArray(subs))return;
  subs.forEach(sub=>{
    const row=document.createElement('div');row.className='row';
    const lbl=document.createElement('span');lbl.style.minWidth='68px';lbl.textContent=sub.kind;
    const sel=document.createElement('select');sel.style.flex='1';
    (sub.available||[]).forEach(name=>{const opt=document.createElement('option');opt.value=name;opt.textContent=name;if(name===sub.active)opt.selected=true;sel.appendChild(opt);});
    sel.onchange=async()=>{const r=await api('/api/engine/subsystem',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({kind:sub.kind,backend:sel.value})});$('eng-live-status').textContent=r.error||`${sub.kind} -> ${sel.value}`;refreshEngine(false);};
    row.append(lbl,sel);el.appendChild(row);
  });
}
$('btn-play').onclick=()=>engAction('play');$('btn-pause').onclick=()=>engAction('pause');$('btn-stop').onclick=()=>engAction('stop');$('btn-step').onclick=()=>engAction('step');$('btn-reload').onclick=()=>engAction('hot_reload');
$('eng-ent-refresh').onclick=()=>refreshEngine(true);
$('eng-sub-refresh').onclick=refreshSubsystems;
$('eng-ent-save').onclick=async()=>{if(S.entId===null||S.entId===undefined)return;await api('/api/engine/entity',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:S.entId,json:$('eng-ent-json').value})});refreshEngine(true);};
$('eng-comp-patch').onclick=async()=>{if(S.entId===null||S.entId===undefined)return;const r=await api('/api/engine/component',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:S.entId,component:$('eng-comp-name').value,json:$('eng-comp-json').value})});$('eng-live-status').textContent=r.error||`patched ${r.component} on #${r.id}`;refreshEngine(true);};
$('eng-asset-reload').onclick=async()=>{const r=await api('/api/engine/reload-asset',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({path:$('eng-asset-path').value})});$('eng-live-status').textContent=r.error||`reloaded ${r.path}`;refreshEngine(false);};
$('eng-cue-send').onclick=async()=>{const r=await api('/api/engine/feedback-cue',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({cue:$('eng-cue-name').value,intensity:+$('eng-cue-int').value,duration_ms:+$('eng-cue-dur').value})});$('eng-live-status').textContent=r.error||`cue ${r.cue} (${r.intensity}, ${r.duration_ms}ms)`;refreshEngine(false);};
$('eng-run').onclick=async()=>{const r=await api('/api/engine/command',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({command:$('eng-cmd').value})});$('eng-cmd').value='';refreshEngine(true);if(r.error)$('eng-logs').textContent='[err] '+r.error+'\n'+$('eng-logs').textContent;};
setInterval(()=>{if($('pane-engine').classList.contains('active'))refreshEngine(false);},750);

$('btn-undo').onclick=async()=>{await api('/api/history/undo',{method:'POST'});refreshGlobal();refreshCatalog();};
$('btn-redo').onclick=async()=>{await api('/api/history/redo',{method:'POST'});refreshGlobal();refreshCatalog();};
$('cat-refresh').onclick=refreshCatalog;$('cat-filter').oninput=refreshCatalog;$('cat-kind').onchange=refreshCatalog;
$('med-refresh').onclick=refreshMedia;
$('scaf-btn').onclick=async()=>{const r=await api('/api/scaffold',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({kind:$('scaf-kind').value,slug:$('scaf-slug').value,title:$('scaf-title').value})});$('scaf-out').textContent=r.error||`Created ${r.files.length} files`;};
$('lay-add-btn').onclick=async()=>{const name='Layer '+(Math.floor(Math.random()*90)+10);await api('/api/layers',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:'add',id:name.toLowerCase().replace(/\s+/g,'_'),name})});refreshGlobal();};
$('wf-comfy').onclick=async()=>{$('wf-out').textContent=JSON.stringify(await api(`/api/workflow?tool=comfyui&task=${$('wf-kind').value}&input=${encodeURIComponent(S.sel||'input.png')}`),null,2);};
$('wf-chn').onclick=async()=>{$('wf-out').textContent=JSON.stringify(await api(`/api/workflow?tool=chainner&task=${$('wf-kind').value}`),null,2);};
$('export-btn').onclick=async()=>{const r=await api(`/api/export-pk4?id=${encodeURIComponent($('pack-id').value)}&name=${encodeURIComponent($('pack-name').value)}`,{method:'POST'});$('pack-out').textContent=r.error||`Exported ${r.entries} entries (${r.total_bytes} B)`;};

async function openPalette(){$('palette-bg').classList.add('open');$('palette-q').value='';$('palette-q').focus();filterPalette();}
async function filterPalette(){
  const q=$('palette-q').value,items=await api('/api/palette?q='+encodeURIComponent(q)),hits=q?await api('/api/search?q='+encodeURIComponent(q)):[];
  const el=$('palette-list');el.innerHTML='';
  items.forEach(p=>{const d=document.createElement('div');d.className='item';d.innerHTML=`<span>${p.title}</span><span class="muted">${p.shortcut||p.category}</span>`;d.onclick=()=>{$('palette-bg').classList.remove('open');};el.appendChild(d);});
  hits.slice(0,12).forEach(h=>{const d=document.createElement('div');d.className='item';d.innerHTML=`<span class="mono">${h.path}</span><span class="muted">${h.source_layer}</span>`;d.onclick=()=>{$('palette-bg').classList.remove('open');$('hex-path').value=h.path;setTab('script');loadHex();};el.appendChild(d);});
}
$('btn-palette').onclick=openPalette;$('palette-q').oninput=filterPalette;
$('palette-bg').onclick=e=>{if(e.target===$('palette-bg'))$('palette-bg').classList.remove('open');};
window.addEventListener('keydown',e=>{
  if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();openPalette();}
  if(e.key==='Escape')$('palette-bg').classList.remove('open');
});

async function refreshModern(){
  const m=await api('/api/workspace/mode');
  $('mod-ws-mode').textContent=m.mode;
  const s=await api('/api/substitutions');const el=$('sub-list');el.innerHTML='';
  (s.entries||[]).forEach(e=>{
    const d=document.createElement('div');d.className='item';
    d.innerHTML=`<span class="mono">${e.id} (${e.kind}) -> ${e.path}</span><button class="danger" data-id="${e.id}">Del</button>`;
    d.querySelector('button').onclick=async()=>{await api('/api/substitutions/remove',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:e.id})});refreshModern();};
    el.appendChild(d);
  });
}
$('sub-refresh').onclick=refreshModern;
$('sub-register').onclick=async()=>{
  const r=await api('/api/substitutions/register',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:$('sub-id').value,kind:$('sub-kind').value,path:$('sub-path').value,replaces:$('sub-replaces').value||null,content:$('sub-content').value})});
  $('pk4v2-out').textContent=JSON.stringify(r,null,2);refreshModern();refreshGlobal();
};
$('dev-sync-btn').onclick=async()=>{const r=await api('/api/dev/sync',{method:'POST'});$('pk4v2-out').textContent=JSON.stringify(r,null,2);};
$('pk4v2-export').onclick=async()=>{
  const split=s=>(s||'').split(',').map(x=>x.trim()).filter(Boolean);
  const body={id:$('pk4v2-id').value||'modern-pack',name:$('pk4v2-name').value||'Modern Pack',version:$('pk4v2-ver').value||'1.0.0',engine_compat:$('pk4v2-compat').value||'>=0.8.0',dependencies:split($('pk4v2-deps').value),conflicts:[],replaces:[],capabilities:split($('pk4v2-caps').value)};
  const r=await api('/api/pack/v2',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  $('pk4v2-out').textContent=JSON.stringify(r,null,2);
};
$('rml-val').onclick=async()=>{const r=await api('/api/rml/validate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({source:$('rml-src').value})});$('rml-out').textContent=JSON.stringify(r,null,2);};
$('mlua-load').onclick=async()=>{const r=await api(`/api/luau/modern-template?kind=${encodeURIComponent($('mlua-kind').value)}&id=${encodeURIComponent($('mlua-id').value||'custom')}`);$('sub-kind').value='luau_prototype';$('sub-path').value=r.path;$('sub-content').value=r.source;$('rml-out').textContent=r.summary+'\n\n'+r.source;};
$('sv2-demo').onclick=async()=>{const r=await api('/api/save-v2/inspect',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({demo:true})});S.sv2B64=r.data_base64;$('sv2-out').textContent=JSON.stringify(r.report,null,2);};
$('sv2-patch').onclick=async()=>{const up={};up[$('sv2-key').value]=$('sv2-val').value;const r=await api('/api/save-v2/patch',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({data_base64:S.sv2B64,upserts:up})});if(r.data_base64)S.sv2B64=r.data_base64;$('sv2-out').textContent=JSON.stringify(r.report||r,null,2);};

initClut();drawSprite();refreshGlobal();refreshCatalog();loadTables();loadL10n();loadRender();refreshMedia();
"##;
