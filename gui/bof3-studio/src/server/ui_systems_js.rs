//! Client script extension powering Play-In-Editor controls, Scene Outliner undo/redo,
//! Game Systems editors, Scaling Curve Simulator, Localization Workbench, and Update banner.

pub(crate) const STUDIO_SYSTEMS_JS: &str = r##"
const INS_HIST={undo:[],redo:[]};
const VINPUT={buttons_mask:0,left_x:0,left_y:0,right_x:0,right_y:0};
const KEYS_DOWN=new Set();

async function sendInput(){
  await api('/api/engine/input',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(VINPUT)});
}
function recomputeKeyInput(){
  let lx=0,ly=0,mask=0;
  if(KEYS_DOWN.has('arrowleft')||KEYS_DOWN.has('a'))lx-=1;
  if(KEYS_DOWN.has('arrowright')||KEYS_DOWN.has('d'))lx+=1;
  if(KEYS_DOWN.has('arrowup')||KEYS_DOWN.has('w'))ly-=1;
  if(KEYS_DOWN.has('arrowdown')||KEYS_DOWN.has('s'))ly+=1;
  if(KEYS_DOWN.has('z')||KEYS_DOWN.has('enter')||KEYS_DOWN.has(' '))mask|=1;
  if(KEYS_DOWN.has('x')||KEYS_DOWN.has('escape'))mask|=2;
  if(KEYS_DOWN.has('q'))mask|=16;
  if(KEYS_DOWN.has('e'))mask|=32;
  if(KEYS_DOWN.has('tab')||KEYS_DOWN.has('i'))mask|=64;
  VINPUT.left_x=lx;VINPUT.left_y=ly;VINPUT.buttons_mask=mask;
  sendInput();
}
$('pie-wrap').addEventListener('keydown',e=>{
  const k=e.key.toLowerCase();
  if(['arrowup','arrowdown','arrowleft','arrowright',' ','tab'].includes(k))e.preventDefault();
  KEYS_DOWN.add(k);recomputeKeyInput();
});
$('pie-wrap').addEventListener('keyup',e=>{KEYS_DOWN.delete(e.key.toLowerCase());recomputeKeyInput();});
document.querySelectorAll('.vpad').forEach(b=>{
  b.onmousedown=()=>{VINPUT.left_x=+b.dataset.lx;VINPUT.left_y=+b.dataset.ly;sendInput();};
  b.onmouseup=()=>{VINPUT.left_x=0;VINPUT.left_y=0;sendInput();};
  b.onmouseleave=()=>{if(VINPUT.left_x||VINPUT.left_y){VINPUT.left_x=0;VINPUT.left_y=0;sendInput();}};
});
document.querySelectorAll('.vbtn').forEach(b=>{
  const bit=+b.dataset.bit;
  b.onmousedown=()=>{VINPUT.buttons_mask|=bit;sendInput();};
  b.onmouseup=()=>{VINPUT.buttons_mask&=~bit;sendInput();};
  b.onmouseleave=()=>{VINPUT.buttons_mask&=~bit;};
});

$('hdr-timescale').onchange=async()=>{
  const s=+$('hdr-timescale').value;
  await api('/api/engine/time-scale',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({time_scale:s})});
  refreshEngine(false);
};

document.querySelectorAll('.warp-btn').forEach(b=>{
  b.onclick=async()=>{
    const mode=b.dataset.mode;
    const spec={mode,scene:`${mode}_${$('warp-area').value||1}`,area_id:+$('warp-area').value||1,encounter_id:+$('warp-enc').value||1};
    await api('/api/engine/scene',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(spec)});
    refreshEngine(true);
  };
});

async function refreshEngineHUD(){
  const st=await api('/api/engine/status');
  const m=st.metrics;
  const ts=st.time_scale||1;
  $('eng-hud-left').textContent=`FPS ${m.fps.toFixed(1)} | frame ${m.frame_index} | ${ts.toFixed(2)}x`;
  $('eng-hud-right').textContent=`ents ${m.entity_count} | draws ${m.draw_calls}`;
}
setInterval(()=>{if($('pane-engine').classList.contains('active'))refreshEngineHUD();},750);

$('eng-ent-spawn').onclick=async()=>{
  const kind=$('eng-spawn-kind').value;
  const prefab={name:`${kind}_${Math.floor(Math.random()*90+10)}`,kind,x:Math.round((Math.random()-0.5)*50),y:Math.round((Math.random()-0.5)*30),z:0};
  const r=await api('/api/engine/entity/spawn',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({prefab})});
  if(r.id!==undefined&&r.id!==null){S.entId=r.id;$('eng-ent-json').value=JSON.stringify(r.entity||prefab,null,2);syncInspectorCoords(r.entity||prefab);}
  refreshEngine(true);
};
$('eng-ent-dup').onclick=async()=>{
  if(S.entId===null||S.entId===undefined)return;
  const r=await api('/api/engine/entity/duplicate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:S.entId})});
  if(r.id!==undefined&&r.id!==null)S.entId=r.id;
  refreshEngine(true);
};
$('eng-ent-del').onclick=async()=>{
  if(S.entId===null||S.entId===undefined)return;
  await api('/api/engine/entity/destroy',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:S.entId})});
  S.entId=null;$('eng-ent-json').value='{}';
  refreshEngine(true);
};
function syncInspectorCoords(obj){
  if(!obj)return;
  $('ins-x').value=obj.x??0;$('ins-y').value=obj.y??0;$('ins-z').value=obj.z??0;
}
$('ins-apply-xf').onclick=async()=>{
  if(S.entId===null||S.entId===undefined)return;
  const before=await api('/api/engine/entity?id='+S.entId);
  const next=Object.assign({},before,{x:+$('ins-x').value||0,y:+$('ins-y').value||0,z:+$('ins-z').value||0});
  INS_HIST.undo.push({id:S.entId,before,after:next});INS_HIST.redo.length=0;
  $('eng-ent-json').value=JSON.stringify(next,null,2);
  await api('/api/engine/entity',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:S.entId,data:next})});
  refreshEngine(true);
};
$('ins-undo').onclick=async()=>{
  const e=INS_HIST.undo.pop();if(!e)return;
  INS_HIST.redo.push(e);S.entId=e.id;$('eng-ent-json').value=JSON.stringify(e.before,null,2);syncInspectorCoords(e.before);
  await api('/api/engine/entity',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:e.id,data:e.before})});
  refreshEngine(true);
};
$('ins-redo').onclick=async()=>{
  const e=INS_HIST.redo.pop();if(!e)return;
  INS_HIST.undo.push(e);S.entId=e.id;$('eng-ent-json').value=JSON.stringify(e.after,null,2);syncInspectorCoords(e.after);
  await api('/api/engine/entity',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:e.id,data:e.after})});
  refreshEngine(true);
};

async function loadPartyTab(){
  const p=await api('/api/engine/state?domain=party');
  $('party-zenny').value=p.zenny??0;$('party-form').value=p.formation||'normal';
  $('party-json').value=JSON.stringify(p,null,2);
  const inv=await api('/api/engine/state?domain=inventory');
  $('inv-json').value=JSON.stringify(inv,null,2);
}
$('party-reload').onclick=loadPartyTab;
$('party-save').onclick=async()=>{
  try{
    const patch=JSON.parse($('party-json').value);
    patch.zenny=+$('party-zenny').value||0;patch.formation=$('party-form').value;
    const r=await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'party',patch})});
    $('party-status').textContent=r.error||'Applied party state live.';
  }catch(err){$('party-status').textContent=String(err);}
};
$('inv-save').onclick=async()=>{
  try{
    const patch=JSON.parse($('inv-json').value);
    const r=await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'inventory',patch})});
    $('inv-status').textContent=r.error||'Applied inventory state live.';
  }catch(err){$('inv-status').textContent=String(err);}
};

const SIM_COLORS={classic:'#8f9db5',balanced:'#55c488',dynamic:'#4fb7d9',tactical:'#e6b856',overdrive:'#e06c75',glass_cannon:'#ff8f66',arcane_surge:'#b682f2',iron_vanguard:'#6fa8dc',chaos_trial:'#e86fb7'};
async function runScalingSim(){
  $('sim-dt-val').textContent=$('sim-dt').value;
  const body={
    formula:$('sim-formula').value,
    encounter_tier:$('sim-tier').value,
    boss_scaling_mode:$('sim-boss-mode').value,
    dragon_trials_tier:+$('sim-dt').value,
    overdrive_boost:$('sim-overdrive').checked,
    enemy_pack_scaling:$('sim-pack').checked,
    base_enemy_level:+$('sim-lv').value||10,
    base_hp:+$('sim-hp').value||180,
    pack_size:+$('sim-pack-sz').value||3
  };
  const rep=await api('/api/scaling/simulate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  const cv=$('sim-canvas'),g=cv.getContext('2d'),w=cv.width,h=cv.height;
  g.fillStyle='#0b0e14';g.fillRect(0,0,w,h);
  const padL=48,padR=16,padT=14,padB=24,pw=w-padL-padR,ph=h-padT-padB;
  let maxHp=1;
  (rep.curves||[]).forEach(c=>c.points.forEach(p=>{if(p.hp>maxHp)maxHp=p.hp;}));
  g.strokeStyle='#1f2838';g.lineWidth=1;
  for(let i=0;i<=4;i++){const y=padT+(ph*i)/4;g.beginPath();g.moveTo(padL,y);g.lineTo(w-padR,y);g.stroke();g.fillStyle='#7888a4';g.font='10px monospace';g.fillText(Math.round(maxHp*(1-i/4)),6,y+3);}
  (rep.curves||[]).forEach(c=>{
    const col=SIM_COLORS[c.id]||'#fff';
    g.strokeStyle=col;g.lineWidth=(c.id===rep.active_formula)?3:1.5;g.beginPath();
    c.points.forEach((p,idx)=>{
      const x=padL+((p.party_level-1)/98)*pw;
      const y=padT+ph-(p.hp/maxHp)*ph;
      if(idx===0)g.moveTo(x,y);else g.lineTo(x,y);
    });
    g.stroke();
  });
  g.fillStyle='#7888a4';g.fillText('Lv 1',padL,h-6);g.fillText('Lv 50',padL+pw/2-12,h-6);g.fillText('Lv 99',w-padR-28,h-6);
  $('sim-legend').innerHTML=(rep.curves||[]).map(c=>{const last=c.points[c.points.length-1];return `<span style="color:${SIM_COLORS[c.id]}">${c.label}: Lv99 HP=${last.hp} (${last.hp_mult}x) DEF=${last.def} AGI=${last.agi} Hit=${last.hit_pct}% Eva=${last.evade_pct}% Sta=${last.status_hit_pct}% Rev=${last.revive_hit_pct}% Buff=+${last.buff_delta} Deb=${last.debuff_delta}</span>`;}).join(' | ');
}
['sim-formula','sim-tier','sim-boss-mode','sim-dt','sim-overdrive','sim-pack','sim-lv','sim-hp','sim-pack-sz'].forEach(id=>$(id).oninput=runScalingSim);
$('sim-run').onclick=runScalingSim;

let EVT_FLAGS={};
async function loadEventsTab(){
  const dlg=await api('/api/engine/state?domain=dialogue');
  $('evt-dlg-json').value=JSON.stringify(dlg,null,2);
  EVT_FLAGS=await api('/api/engine/state?domain=flags');
  renderFlags();
  const shop=await api('/api/engine/state?domain=shop');
  $('evt-shop-json').value=JSON.stringify(shop,null,2);
}
function renderFlags(){
  const el=$('evt-flags');el.innerHTML='';
  Object.keys(EVT_FLAGS).sort().forEach(k=>{
    const row=document.createElement('div');row.className='flag-row';
    const lbl=document.createElement('span');lbl.className='mono';lbl.textContent=k;
    const chk=document.createElement('input');chk.type='checkbox';chk.checked=!!EVT_FLAGS[k];
    chk.onchange=async()=>{EVT_FLAGS[k]=chk.checked;const p={};p[k]=chk.checked;await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'flags',patch:p})});};
    row.append(lbl,chk);el.appendChild(row);
  });
}
$('flg-add').onclick=async()=>{const k=$('flg-new').value.trim();if(!k)return;EVT_FLAGS[k]=false;$('flg-new').value='';renderFlags();const p={};p[k]=false;await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'flags',patch:p})});};
$('evt-dlg-save').onclick=async()=>{await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'dialogue',patch:JSON.parse($('evt-dlg-json').value)})});};
$('evt-dlg-test').onclick=async()=>{await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'dialogue',patch:JSON.parse($('evt-dlg-json').value)})});await api('/api/engine/scene',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({mode:'dialogue',scene:'dialogue_test'})});setTab('engine');};
$('evt-shop-save').onclick=async()=>{await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'shop',patch:JSON.parse($('evt-shop-json').value)})});};
$('evt-shop-test').onclick=async()=>{await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'shop',patch:JSON.parse($('evt-shop-json').value)})});await api('/api/engine/scene',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({mode:'shop',scene:'shop_test'})});setTab('engine');};

$('ren-pie').onclick=async()=>{
  const patch={
    fog_density:+$('ren-fog').value,solar_azimuth_deg:+$('ren-sun').value,daylight_phase:+$('ren-day').value,
    ao_strength:+$('ren-ao').value,rim_strength:+$('ren-rim').value,shadow_strength:+$('ren-shd').value,
    weather_kind:$('ren-wx').value,weather_intensity:+$('ren-wxi').value,
    planar_reflection_strength:+$('ren-refl').value,contact_shadow_strength:+$('ren-csh').value,
    bloom_strength:+$('ren-bloom').value,vignette_strength:+$('ren-vig').value,crt_scanlines:$('ren-crt').checked
  };
  await api('/api/engine/state',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({domain:'atmosphere',patch})});
  refreshEngine(false);
};

$('lua-run').onclick=async()=>{
  const r=await api('/api/engine/script',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({source:$('lua-src').value})});
  if(r.error){$('lua-status').textContent=r.error;$('lua-status').className='bad';$('lua-out').textContent=r.error;return;}
  $('lua-status').textContent='Executed live on engine';$('lua-status').className='ok';
  $('lua-out').textContent=JSON.stringify(r.result,null,2)+'\n'+((r.logs||[]).map(l=>`[${l.level}] ${l.message}`).join('\n'));
};

function renderL10nEntries(){
  const doc=S.l10n||{strings:{},game:{},master:{},area:{}};
  const secF=$('l10n-filter-sec').value,q=$('l10n-search').value.toLowerCase();
  const el=$('l10n-entries');el.innerHTML='';
  ['strings','game','master','area'].forEach(sec=>{
    if(secF&&secF!==sec)return;
    const map=doc[sec]||{};
    Object.keys(map).sort().forEach(k=>{
      const v=map[k];
      if(q&&!k.toLowerCase().includes(q)&&!String(v).toLowerCase().includes(q))return;
      const d=document.createElement('div');d.className='item';
      d.innerHTML=`<span class="mono">${sec}.${k}</span><span class="muted">${String(v).slice(0,28)}</span>`;
      d.onclick=()=>{$('l10n-sec').value=sec;$('l10n-key').value=k;$('l10n-val').value=v;if(!$('l10n-base').value)$('l10n-base').value=v;validateL10n();};
      el.appendChild(d);
    });
  });
}
async function validateL10n(){
  const r=await api('/api/l10n/validate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({text:$('l10n-val').value,baseline:$('l10n-base').value||null,max_cols:32,max_lines:4})});
  const pages=r.pages||[];
  $('dlg-preview').textContent=pages.map((p,i)=>`[Page ${i+1}]\n${p.join('\n')}`).join('\n\n')||'';
  $('l10n-val-out').textContent=JSON.stringify({valid:r.valid,max_line_len:r.max_line_len,codes:r.control_codes,errors:r.errors,warnings:r.warnings},null,2);
}
$('l10n-filter-sec').onchange=renderL10nEntries;
$('l10n-search').oninput=renderL10nEntries;
$('l10n-validate').onclick=validateL10n;
$('l10n-val').oninput=validateL10n;
$('l10n-export').onclick=async()=>{
  const r=await api('/api/l10n/export-pk4',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:'localization-pack',name:'Localization Pack'})});
  $('l10n-val-out').textContent=JSON.stringify(r,null,2);
};

function showUpdateBanner(st){
  if(!st||!st.update_available){$('update-banner').classList.remove('open');return;}
  $('update-banner-text').textContent=`Update available (${st.channel}): ${st.current_version} -> ${st.latest_version}`;
  if(st.release_url){$('update-banner-link').href=st.release_url;$('update-banner-link').style.display='inline';}
  else{$('update-banner-link').style.display='none';}
  $('update-banner').classList.add('open');
}
$('update-banner-dismiss').onclick=()=>$('update-banner').classList.remove('open');
$('btn-upd-check').onclick=async()=>{
  const st=await api('/api/update/check',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({channel:'stable',force:true})});
  showUpdateBanner(st);
  if(!st.update_available){$('top-stats').title=`Updates: ${st.status} (${st.current_version})`;}
};
api('/api/update/status').then(showUpdateBanner).catch(()=>{});

const origSetTab=setTab;
setTab=function(t){
  origSetTab(t);
  if(t==='party')loadPartyTab();
  if(t==='tables')runScalingSim();
  if(t==='events')loadEventsTab();
  if(t==='l10n'){loadL10n().then(renderL10nEntries);}
};
setTimeout(()=>{refreshEngine(true);runScalingSim();},50);
"##;
