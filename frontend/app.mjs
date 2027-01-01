import {AUTO_NAMES,BOOTSTRAP_POST_AUTOS,DRAGON_VILLAGE_PRESETS,DRAGON_WISH_OPTIONS,FARM_QUAI_MAP_PRESETS,ITEM_BOSS_DETECTOR_NORMAL,ITEM_BOSS_DETECTOR_VIP,clone,stateTag,autoLabel,autoTag,nextId,visibleAccounts,totals,cleanSelection,getPath,setPath,parseField,manualAllowed,applyFastDelays,applyUseSpeedLevel,applyFastGopBuy,computeTradeTurns,computeItemTotalPerReceiver,computeMultiTradeTurns,bootstrapStepBadge,isNumericField,canRetryTravel,canCaptureMap,captureDestination,chooseShopItem,isSanBossActive,isSanQuaNoelActive,isSanVanKhiActive,parseNoelItemIds,toggleNoelItemId,bagItemCount,countPhapTacTypes,isAttackSkill,mergeBossRows,toggleBossName,toggleSkillId,selectAllLiveBosses,isTrichXuatActive,isFarmQuaiActive,isRongThanActive,canCaptureLocation,captureTrichXuatLocation,captureFarmQuaiLocation,captureFarmQuaiMapOnly,selectFarmQuaiPresetMap,parseMobTemplateFilter,groupBagConsumables,parseDurationSeconds,formatShortDuration,upsertTrichXuatItem,parseDurationMs,formatShortDurationMs,itemDelayMs,applyFarmQuaiItemDelay,upsertFarmQuaiItem,removeTrichXuatItem,formatCountdownSecs,hoursToMinutes,minutesToHoursText,toggleDisconnectOnHaoTai,filterCounts,hpPercent,statusTone,normalizeSettings,presetSummary} from './model.mjs';
const $=id=>document.getElementById(id), fmt=value=>Number(value||0).toLocaleString('vi-VN');
const base=String(window.NRO_CONFIG?.apiBase||'').replace(/\/$/,'');
const split=Boolean(base && new URL(base).origin!==location.origin);
const dashboardState=()=>({meta:[],accounts:[],presets:{},servers:{},defaults:null,fast:null,detail:null,selected:null,checked:new Set(),filter:'all',search:'',tab:'overview',nav:'dashboard',draft:null,draftAccountId:null,dirty:false,section:'general',trade:null,tradeDraft:null,tradeDirty:false,bootstrap:null,bootstrapDraft:null,bootstrapDirty:false,sanBossTab:'normal',sanBossSearch:'',sanBossManual:'',sanBossLogFollow:true,sanBossDomAcc:null,sanBossDomTab:null,sanBossDomMode:null,sanBossPickerSig:'',sanBossLogSig:'',txLogFollow:true,txDomAcc:null,txLogSig:'',fqLogFollow:true,fqDomAcc:null,fqLogSig:'',fqSkillSig:'',rtLogFollow:true,rtDomAcc:null,rtLogSig:'',rtHistSig:'',rtHeaderSig:'',rtBallsSig:'',rowIdsSig:'',detailStatusSig:'',overviewDomAcc:null,bagSig:'',detailLogSig:'',socket:null,retry:null,retryMs:1000,loggedIn:false,csrf:'',token:'',logFollow:true,renderKey:null,savePreset:''});
const S={...dashboardState(),token:sessionStorage.getItem('nro_session_token')||'',schema:[]};
let session=new AbortController(), socketAttempt=0, worldRequest=0;
const operations=new Set(), notifications=new Map();

const SVG_NS='http://www.w3.org/2000/svg';
const ICON_PATHS={
  check:[['polyline',{points:'20 6 9 17 4 12'}]],
  alert:[['circle',{cx:'12',cy:'12',r:'10'}],['line',{x1:'12',y1:'8',x2:'12',y2:'12'}],['line',{x1:'12',y1:'16',x2:'12.01',y2:'16'}]],
  close:[['line',{x1:'18',y1:'6',x2:'6',y2:'18'}],['line',{x1:'6',y1:'6',x2:'18',y2:'18'}]],
  sun:[['circle',{cx:'12',cy:'12',r:'4'}],['path',{d:'M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41'}]],
  moon:[['path',{d:'M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z'}]],
  eye:[['path',{d:'M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7-10-7-10-7z'}],['circle',{cx:'12',cy:'12',r:'3'}]],
  eyeOff:[['path',{d:'M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-10-8-10-8a18.45 18.45 0 0 1 5.06-5.94'}],['path',{d:'M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 10 8 10 8a18.5 18.5 0 0 1-2.16 3.19'}],['line',{x1:'1',y1:'1',x2:'23',y2:'23'}]],
};
function svgIcon(name,className='btn-icon'){
  const svg=document.createElementNS(SVG_NS,'svg');
  svg.setAttribute('viewBox','0 0 24 24');
  svg.setAttribute('fill','none');
  svg.setAttribute('stroke','currentColor');
  svg.setAttribute('stroke-width','1.85');
  svg.setAttribute('stroke-linecap','round');
  svg.setAttribute('stroke-linejoin','round');
  svg.setAttribute('aria-hidden','true');
  if(className)svg.setAttribute('class',className);
  for(const [tag,attrs] of (ICON_PATHS[name]||[])){
    const node=document.createElementNS(SVG_NS,tag);
    for(const [k,v] of Object.entries(attrs))node.setAttribute(k,v);
    svg.append(node);
  }
  return svg;
}
function applyTheme(theme){
  const next=theme==='light'?'light':'dark';
  document.documentElement.dataset.theme=next;
  try{localStorage.setItem('nro_theme',next);}catch{}
  const btn=$('theme-toggle');
  if(btn){
    const label=$('theme-label');
    if(label)label.textContent=next==='light'?'Giao diện tối':'Giao diện sáng';
    const oldIcon=btn.querySelector('svg');
    if(oldIcon)oldIcon.replaceWith(svgIcon(next==='light'?'moon':'sun','nav-icon'));
  }
}
try{applyTheme(localStorage.getItem('nro_theme')||'dark');}catch{applyTheme('dark');}

const uiEvents=new WeakMap();
let actionControl=null;
function listen(el,type,handler){
  el.addEventListener(type,event=>{
    const previous=actionControl;
    actionControl=event.submitter||el;
    try{return handler(event);}finally{actionControl=previous;}
  });
}
function setUiEvent(el,type,handler){
  let events=uiEvents.get(el);
  if(!events){events=new Map();uiEvents.set(el,events);}
  if(!events.has(type))listen(el,type,event=>events.get(type)?.(event));
  events.set(type,handler);
}
function E(tag,attrs={},...children){
  const el=document.createElement(tag);
  for(const [key,value] of Object.entries(attrs)){
    if(key.startsWith('on') && typeof value==='function') setUiEvent(el,key.slice(2).toLowerCase(),value);
    else if(['value','checked','disabled','hidden','selected','readOnly','required'].includes(key)) el[key]=value;
    else if(value!==null && value!==undefined) el.setAttribute(key,value);
  }
  for(const child of children.flat(Infinity)) if(child!==null && child!==undefined) el.append(child instanceof Node?child:document.createTextNode(String(child)));
  return el;
}
function removeToast(key){
  const entry=notifications.get(key);if(!entry)return;
  notifications.delete(key);clearTimeout(entry.timer);entry.item.remove();
}
function toast(message,error=false){
  const key=JSON.stringify([error,message]),existing=notifications.get(key);
  if(existing){existing.body.textContent=`${message} (×${++existing.count})`;return;}
  if(notifications.size>=5)removeToast(notifications.keys().next().value);
  const closeBtn=E('button',{type:'button',class:'toast-close','aria-label':'Đóng thông báo',onClick:()=>removeToast(key)},svgIcon('close'));
  const body=E('span',{class:'toast-body'},message);
  const item=E('div',{class:`toast${error?' error':''}`},svgIcon(error?'alert':'check','toast-icon'),body,closeBtn);
  notifications.set(key,{item,body,count:1,timer:setTimeout(()=>removeToast(key),6500)});
  $('toasts').append(item);
}
async function requestJson(url,options,owner){
  owner?.signal.throwIfAborted();
  const deadline=new AbortController();
  const timer=setTimeout(()=>deadline.abort(),15000);
  const onCancel=()=>deadline.abort();
  owner?.signal.addEventListener('abort',onCancel,{once:true});
  try{
    const response=await fetch(url,{...options,signal:deadline.signal});
    const data=await response.json().catch(()=>({error:'Phản hồi máy chủ không hợp lệ'}));
    deadline.signal.throwIfAborted();
    return {response,data};
  }catch(error){
    owner?.signal.throwIfAborted();
    if(deadline.signal.aborted)throw new Error('Máy chủ chưa phản hồi sau 15 giây. Hãy kiểm tra kết nối và trạng thái trước khi thử lại.');
    throw error;
  }finally{
    clearTimeout(timer);
    owner?.signal.removeEventListener('abort',onCancel);
  }
}
async function api(path,{method='GET',body}={}){
  const owner=session;
  const headers={};if(body!==undefined)headers['Content-Type']='application/json';
  if(S.token)headers.Authorization=`Bearer ${S.token}`;
  if(method!=='GET' && S.csrf)headers['X-CSRF-Token']=S.csrf;
  const {response,data}=await requestJson(`${base}/api/${path}`,{method,headers,credentials:split?'omit':'same-origin',body:body===undefined?undefined:JSON.stringify(body)},owner);
  owner.signal.throwIfAborted();
  if(!response.ok){if(response.status===401 && S.loggedIn){showLogin();if(path!=='logout')$('login-error').textContent='Phiên đăng nhập đã hết. Vui lòng đăng nhập lại.';}throw new Error(data.error||`Yêu cầu thất bại (${response.status})`);}
  return data;
}
function releaseOperation(operation){
  if(!operations.delete(operation))return;
  operation.control?.removeAttribute('aria-busy');
}
// Single-request commands can overlap on disjoint accounts. Configuration
// workflows may span requests and accounts, so they conflict with commands.
function overlaps(scope,other){
  if(scope==='logout'||other==='logout')return scope===other;
  if(scope==='read'||other==='read')return false;
  if(scope==='select'||other==='select')return scope===other||scope==='write'||other==='write';
  if(scope==='write'||other==='write')return true;
  return scope.some(id=>other.includes(id));
}
async function perform(task,scope='write',control=actionControl){
  if(!S.loggedIn)return;
  if([...operations].some(active=>active.scope==='logout'||(control&&active.control===control)||overlaps(scope,active.scope))){
    toast('Thao tác liên quan đang được xử lý. Hãy thử lại khi hoàn tất.');return;
  }
  const owner=session,operation={scope,control};
  operations.add(operation);control?.setAttribute('aria-busy','true');
  try{await task();}catch(error){if(!owner.signal.aborted)toast(error.message,true);}finally{releaseOperation(operation);}
}
function command(action,ids=S.selected?[S.selected]:[],extra={}){
  return perform(()=>send(action,ids,extra),ids);
}
function connection(online,text){$('connection-dot').classList.toggle('online',online);$('connection-text').textContent=text;}
function setText(el,text){if(el&&el.textContent!==text)el.textContent=text;}
function ensureDraft(detail){
  if(!detail)return null;
  if(!S.draft || S.draftAccountId!==detail.account_id){
    S.draft=normalizeSettings(detail.settings,S.defaults);
    S.draftAccountId=detail.account_id;
  }
  return S.draft;
}
function flushActiveInput(){
  const active=document.activeElement;
  if(active && active.matches('input,textarea,select')){
    active.dispatchEvent(new Event('change',{bubbles:true}));
  }
}
function rerenderCurrentView(){
  S.renderKey=null;S.sanBossDomAcc=null;S.sanBossDomMode=null;S.txDomAcc=null;S.fqDomAcc=null;S.rtDomAcc=null;
  if(S.nav==='dashboard')renderDetail(true);
  if(S.nav==='sanboss'||S.nav==='sannoel'||S.nav==='sanvankhi')renderBossHunt(S.nav,true);
  if(S.nav==='trichxuat')renderTrichXuat(true);
  if(S.nav==='farmquai')renderFarmQuai(true);
  if(S.nav==='rongthan')renderRongThan(true);
}
function syncDraftFromWorld({clearDirty=true}={}){
  S.draft=S.detail?normalizeSettings(S.detail.settings,S.defaults):null;
  S.draftAccountId=S.detail?.account_id||null;
  if(clearDirty)S.dirty=false;
  rerenderCurrentView();
}
const secondaryViews=['trade','bootstrap','sanboss','sannoel','sanvankhi','trichxuat','farmquai','rongthan'];
function closeSocket(){
  clearTimeout(S.retry);S.retry=null;
  const socket=S.socket;S.socket=null;
  if(!socket)return;
  socket.onopen=socket.onmessage=socket.onerror=socket.onclose=null;
  if(socket.readyState===WebSocket.CONNECTING || socket.readyState===WebSocket.OPEN)socket.close();
}
function showLogin(){
  session.abort();session=new AbortController();++socketAttempt;
  closeSocket();
  for(const operation of operations)releaseOperation(operation);
  for(const key of notifications.keys())removeToast(key);
  Object.assign(S,dashboardState());
  sessionStorage.removeItem('nro_session_token');
  const dialog=$('dialog');if(dialog.open)dialog.close();
  finishDialog();
  for(const view of secondaryViews){const panel=$(`${view}-view`);panel.hidden=true;panel.replaceChildren();}
  for(const id of ['account-rows','detail-content','detail-status'])$(id).replaceChildren();
  for(const id of ['owner-name','detail-title','detail-server','login-error'])$(id).textContent='';
  $('search').value='';$('last-update').textContent='Đang chờ dữ liệu';
  $('detail-empty').hidden=false;$('detail-active').hidden=true;
  setNav('dashboard');connection(false,'Chưa kết nối backend');
  document.querySelectorAll('[data-filter]').forEach(button=>button.classList.toggle('active',button.dataset.filter===S.filter));
  document.querySelectorAll('[data-tab]').forEach(button=>button.classList.toggle('active',button.dataset.tab===S.tab));
  $('login-view').hidden=false;$('app-view').hidden=true;
  $('login-password').value='';$('login-password').type='password';
  const toggle=$('toggle-password');if(toggle){toggle.setAttribute('aria-pressed','false');toggle.setAttribute('aria-label','Hiện mật khẩu');const old=toggle.querySelector('svg');if(old)old.replaceWith(svgIcon('eye',''));}
}
async function refreshMeta(){
  const data=await api('bootstrap');S.meta=data.accounts;S.presets=data.presets.presets;S.servers=data.servers;S.defaults=data.defaults;S.fast=data.fast;
  if(S.savePreset && !S.presets[S.savePreset])S.savePreset='';
  S.checked=cleanSelection(S.checked,S.meta);if(S.selected && !S.meta.some(a=>a.id===S.selected)){S.selected=null;S.detail=null;S.draft=null;S.draftAccountId=null;S.dirty=false;}
}
function acceptWorld(data){
  S.accounts=data.accounts;S.detail=data.detail;S.checked=cleanSelection(S.checked,S.accounts);
  if(data.trade){S.trade=data.trade;if(!S.tradeDraft||(S.trade.running&&!$('dialog').open)||(!S.tradeDirty&&!$('dialog').open))S.tradeDraft=clone(data.trade.config);}
  if(data.bootstrap){S.bootstrap=data.bootstrap;if(!S.bootstrapDraft||(S.bootstrap.running&&!$('dialog').open)||(!S.bootstrapDirty&&!$('dialog').open))S.bootstrapDraft=clone(data.bootstrap.config);}
  if(S.detail)ensureDraft(S.detail);
  if(S.nav==='dashboard'){renderRows();renderMetrics();renderDetail();}
  if(S.nav==='trade')renderTrade();if(S.nav==='bootstrap')renderBootstrap();if(S.nav==='sanboss'||S.nav==='sannoel'||S.nav==='sanvankhi')renderBossHunt(S.nav,false);if(S.nav==='trichxuat')renderTrichXuat(false);if(S.nav==='farmquai')renderFarmQuai(false);if(S.nav==='rongthan')renderRongThan(false);setText($('last-update'),`Cập nhật ${new Date().toLocaleTimeString('vi-VN')}`);
}
async function loadWorld(){
  const owner=session,selected=S.selected,request=++worldRequest;
  const data=await api(`world${selected?`?account=${encodeURIComponent(selected)}`:''}`);
  owner.signal.throwIfAborted();
  if(request===worldRequest && selected===S.selected)acceptWorld(data);
}
async function enter(owner){
  await refreshMeta();owner.signal.throwIfAborted();
  await loadWorld();owner.signal.throwIfAborted();
  S.loggedIn=true;$('login-view').hidden=true;$('app-view').hidden=false;connectSocket();
}
async function connectSocket(){
  if(!S.loggedIn)return;
  const owner=session,attempt=++socketAttempt;
  const currentAttempt=()=>!owner.signal.aborted && S.loggedIn && attempt===socketAttempt;
  closeSocket();connection(false,'Đang đồng bộ…');
  const scheduleRetry=delay=>{S.retry=setTimeout(()=>{if(currentAttempt())connectSocket();},delay);};
  try{
    const {ticket}=await api('ws-ticket',{method:'POST'});if(!currentAttempt())return;
    const origin=new URL(base||location.origin);origin.protocol=origin.protocol==='https:'?'wss:':'ws:';origin.pathname='/api/ws';origin.search=`ticket=${encodeURIComponent(ticket)}`;
    const socket=new WebSocket(origin);S.socket=socket;
    const currentSocket=()=>currentAttempt() && socket===S.socket;
    socket.onopen=()=>{if(!currentSocket())return;S.retryMs=1000;connection(true,'Backend trực tuyến');socket.send(JSON.stringify({account:S.selected}));};
    socket.onmessage=event=>{
      if(!currentSocket())return;
      try{
        const data=JSON.parse(event.data);
        // The previous subscription can still have a snapshot in flight.
        if(data.detail ? data.detail.account_id===S.selected : !data.accounts.some(account=>account.id===S.selected))acceptWorld(data);
      }catch{toast('Không đọc được cập nhật trạng thái',true);}
    };
    socket.onclose=()=>{if(!currentSocket())return;connection(false,'Đang nối lại dashboard…');scheduleRetry(S.retryMs);S.retryMs=Math.min(10000,S.retryMs*2);};
    socket.onerror=()=>{if(currentSocket())socket.close();};
  }catch(error){if(currentAttempt()){connection(false,'Chưa kết nối backend');scheduleRetry(5000);}}
}
async function selectAccount(id){
  if(id===S.selected && S.detail?.account_id===id)return;
  if(S.dirty && !await confirmDialog('Đổi tài khoản?','Bạn có thay đổi cài đặt chưa áp dụng. Bỏ bản nháp để xem tài khoản khác?','Bỏ bản nháp'))return;
  S.selected=id;S.detail=null;S.draft=null;S.draftAccountId=null;S.dirty=false;S.renderKey=null;S.detailStatusSig='';S.overviewDomAcc=null;S.bagSig='';S.detailLogSig='';
  rerenderCurrentView();
  if(S.socket?.readyState===WebSocket.OPEN)S.socket.send(JSON.stringify({account:id}));
  await loadWorld();
  if(S.nav==='sanboss'||S.nav==='sannoel'||S.nav==='sanvankhi')renderBossHunt(S.nav,true);
  if(S.nav==='trichxuat')renderTrichXuat(true);
  if(S.nav==='farmquai')renderFarmQuai(true);
  if(S.nav==='rongthan')renderRongThan(true);
}
function renderMetrics(){const v=totals(S.accounts),fc=filterCounts(S.accounts);$('metric-online').replaceChildren(String(v.online),E('span',{},`/ ${S.accounts.length}`));for(const key of ['running','paused','ruby','coupon'])$(`metric-${key}`).textContent=fmt(v[key]);$('nav-count').textContent=S.accounts.length;$('account-count').textContent=S.accounts.length;for(const el of document.querySelectorAll('[data-filter-count]'))el.textContent=fmt(fc[el.dataset.filterCount]??0);}
function badgeSpec(account){
  const auto=autoTag(account.auto_status),tone=statusTone(account),running=account.online&&auto==='Running';
  const text=account.is_dead?'Đang chết':account.online?({Running:'Đang chạy',Paused:'Tạm dừng',Stopped:'Đã dừng'}[auto]||'Online'):account.connection_label;
  return {className:`badge ${tone}${running?' running':''}`,title:autoLabel(account.auto_status),text};
}
function badge(account){
  const spec=badgeSpec(account);
  return E('span',{class:spec.className,title:spec.title},spec.text);
}
function buildAccountRow(account){
  const box=E('input',{type:'checkbox',checked:S.checked.has(account.id),'aria-label':`Tick ${account.id}`,onClick:event=>event.stopPropagation(),onChange:event=>{event.target.checked?S.checked.add(account.id):S.checked.delete(account.id);renderChecked();}});
  const nameEl=E('div',{class:'account-name'},account.id);
  const subEl=E('div',{class:'account-sub'},`${account.name===account.id?account.username:account.name} · ${account.server}`);
  const badgeEl=badge(account);
  const hpTextEl=E('div',{},`${fmt(account.hp)} / ${fmt(account.hp_full)}`);
  const hpMeterEl=E('progress',{class:'stat-meter hp',value:hpPercent(account.hp,account.hp_full),max:100,'aria-hidden':'true'});
  const mpTextEl=E('div',{},`${fmt(account.mp)} KI`);
  const mapEl=E('td',{},account.map);
  const bagEl=E('td',{class:'tabular'},`${account.bag_used}/${account.bag_total}`);
  const rubyEl=E('td',{class:'hp-text'},`${fmt(account.ruby)} / ${fmt(account.coupon)}`);
  const tr=E('tr',{class:account.id===S.selected?'selected':'',tabindex:'0','aria-label':`Xem ${account.id}`,onClick:()=>perform(()=>selectAccount(account.id),'select'),onKeydown:event=>{if(event.key==='Enter'){event.preventDefault();perform(()=>selectAccount(account.id),'select');}}},E('td',{},box),E('td',{},nameEl,subEl),E('td',{},badgeEl),E('td',{class:'hp-cell hp-text'},hpTextEl,hpMeterEl,mpTextEl),mapEl,bagEl,rubyEl);
  tr._refs={box,nameEl,subEl,badgeEl,hpTextEl,hpMeterEl,mpTextEl,mapEl,bagEl,rubyEl};
  return tr;
}
function patchAccountRow(tr,account){
  const r=tr._refs;if(!r)return;
  const sel=account.id===S.selected;
  if(tr.classList.contains('selected')!==sel)tr.classList.toggle('selected',sel);
  const chk=S.checked.has(account.id);
  if(r.box.checked!==chk)r.box.checked=chk;
  setText(r.subEl,`${account.name===account.id?account.username:account.name} · ${account.server}`);
  const spec=badgeSpec(account);
  if(r.badgeEl.className!==spec.className)r.badgeEl.className=spec.className;
  if(r.badgeEl.title!==spec.title)r.badgeEl.title=spec.title;
  setText(r.badgeEl,spec.text);
  setText(r.hpTextEl,`${fmt(account.hp)} / ${fmt(account.hp_full)}`);
  const pct=hpPercent(account.hp,account.hp_full);
  if(Number(r.hpMeterEl.value)!==pct)r.hpMeterEl.value=pct;
  setText(r.mpTextEl,`${fmt(account.mp)} KI`);
  setText(r.mapEl,account.map);
  setText(r.bagEl,`${account.bag_used}/${account.bag_total}`);
  setText(r.rubyEl,`${fmt(account.ruby)} / ${fmt(account.coupon)}`);
}
function renderRows(){
  const rows=visibleAccounts(S.accounts,S.filter,S.search), body=$('account-rows');
  const nextIdsSig=rows.map(a=>a.id).join('\n');
  if(S.rowIdsSig!==nextIdsSig || body.children.length!==rows.length){
    S.rowIdsSig=nextIdsSig;
    body.replaceChildren(...rows.map(buildAccountRow));
  }else{
    rows.forEach((account,i)=>patchAccountRow(body.children[i],account));
  }
  $('accounts-empty').hidden=S.accounts.length>0;$('no-results').hidden=!S.accounts.length||rows.length>0;setText($('visible-count'),`${rows.length} / ${S.accounts.length} tài khoản`);
  renderChecked();
}
function renderChecked(){const rows=visibleAccounts(S.accounts,S.filter,S.search);setText($('selected-count'),`${S.checked.size} đã tick`);$('bulk-toolbar')?.classList.toggle('has-selection',S.checked.size>0);$('check-all').checked=rows.length>0&&rows.every(a=>S.checked.has(a.id));$('check-all').indeterminate=rows.some(a=>S.checked.has(a.id))&&!$('check-all').checked;document.querySelectorAll('[data-bulk]').forEach(button=>{const dis=S.checked.size===0;if(button.disabled!==dis)button.disabled=dis;});}
async function send(action,ids=S.selected?[S.selected]:[],extra={}){if(!ids.length)throw new Error('Hãy chọn tài khoản');await api('commands',{method:'POST',body:{ids,action,...extra}});await loadWorld();}
function changeTab(tab){S.tab=tab;S.renderKey=null;S.overviewDomAcc=null;S.bagSig='';S.detailLogSig='';renderDetail(true);}
function renderDetail(force=false){
  const detail=S.detail;$('detail-empty').hidden=Boolean(detail);$('detail-active').hidden=!detail;if(!detail)return;
  setText($('detail-title'),detail.account_id);setText($('detail-server'),`${detail.server} · ${detail.char_name||detail.username}`);
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const spec=row?badgeSpec(row):null;
  const statusSig=`${detail.account_id}:${spec?.className||''}:${spec?.text||''}:${autoLabel(detail.auto_status)}:${detail.auto_restart_remaining_secs??''}:${detail.auto_restart_attempts??''}:${detail.auto_disconnect_remaining_secs??''}`;
  if(force || statusSig!==S.detailStatusSig){
    S.detailStatusSig=statusSig;
    $('detail-status').replaceChildren(row?badge(row):'',E('p',{class:'subtle-note'},autoLabel(detail.auto_status)));
    if(detail.auto_restart_remaining_secs!=null)$('detail-status').append(E('p',{class:'subtle-note'},`Tự khôi phục sau ${detail.auto_restart_remaining_secs}s; đã thử ${detail.auto_restart_attempts}/2 lần. Bấm Dừng để hủy.`));
    if(detail.auto_disconnect_remaining_secs!=null)$('detail-status').append(E('p',{class:'subtle-note'},`Tự ngắt kết nối sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}${detail.auto_disconnect_at_label?` (lúc ${detail.auto_disconnect_at_label})`:''}`));
  }
  document.querySelectorAll('[data-tab]').forEach(button=>button.classList.toggle('active',button.dataset.tab===S.tab));
  if($('capture-map'))$('capture-map').disabled=!canCaptureMap(detail);
  if(!force && $('detail-content').contains(document.activeElement) && document.activeElement.matches('input,textarea,select'))return;
  if(S.tab==='settings' && !force && $('settings-form'))return;
  if(S.tab==='overview' && !force && S.overviewDomAcc===detail.account_id && $('ov-wrap')){
    updateOverviewLive(detail);
    return;
  }
  if(S.tab==='bag'){
    const bagSig=`${detail.account_id}:${manualAllowed(detail)}:${detail.bag_view_seq??detail.bag_seq??0}:${detail.bag.slots.length}:${detail.bag.box_slots.length}`;
    if(!force && bagSig===S.bagSig)return;S.bagSig=bagSig;
  }
  if(S.tab==='log'){
    const lastLog=detail.logs[detail.logs.length-1];
    const logSig=`${detail.account_id}:${detail.logs.length}:${detail.logs[0]?.time||''}:${lastLog?.time||''}:${lastLog?.message||''}`;
    if(!force && logSig===S.detailLogSig)return;S.detailLogSig=logSig;
  }
  if(S.tab==='npc'){
    const key=`${detail.account_id}:${detail.interaction_revision}:${manualAllowed(detail)}:${detail.npcs.length}`;
    if(!force && key===S.renderKey)return;S.renderKey=key;
  }
  const content=$('detail-content');const scroll=content.scrollTop;
  const renderers={overview:renderOverview,settings:renderSettings,bag:renderBag,npc:renderNpc,log:renderLog};
  content.replaceChildren(renderers[S.tab](detail));
  if(S.tab==='log' && S.logFollow)content.scrollTop=content.scrollHeight;else content.scrollTop=scroll;
}
function actionButton(label,action,extra={},className=''){return E('button',{class:className,onClick:()=>command(action,undefined,extra)},label);}
function updateOverviewLive(detail){
  setText($('ov-char'),detail.char_name||'Chưa vào game');
  setText($('ov-map'),detail.map_name?`${detail.map_name} · Khu ${detail.zone_id}`:'—');
  setText($('ov-hpki'),`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`);
  const hpBar=$('ov-hp-bar'),kiBar=$('ov-ki-bar');
  const hpPct=hpPercent(detail.hp,detail.hp_full),kiPct=hpPercent(detail.mp,detail.mp_full||detail.mp);
  if(hpBar && Number(hpBar.value)!==hpPct)hpBar.value=hpPct;
  if(kiBar && Number(kiBar.value)!==kiPct)kiBar.value=kiPct;
  setText($('ov-bag'),`${detail.bag.slots.filter(Boolean).length}/${detail.bag.slots.length} ô`);
  setText($('ov-xu'),`${fmt(detail.xu)} / ${fmt(detail.luong)}`);
  setText($('ov-luong-khoa'),fmt(detail.luong_khoa));
  const retryBtn=$('ov-retry-capsule');
  if(retryBtn){const dis=!canRetryTravel(detail);if(retryBtn.disabled!==dis)retryBtn.disabled=dis;}
}
function renderOverview(detail){
  S.overviewDomAcc=detail.account_id;
  const wrap=E('div',{id:'ov-wrap'}),cell=(label,id,extra=null)=>E('div',{class:'info-cell'},E('span',{},label),E('strong',{id},'—'),extra);
  const hpCellExtra=E('div',{class:'overview-meters'},
    E('progress',{id:'ov-hp-bar',class:'stat-meter hp',value:0,max:100,'aria-hidden':'true'}),
    E('progress',{id:'ov-ki-bar',class:'stat-meter ki',value:0,max:100,'aria-hidden':'true'}));
  wrap.append(E('div',{class:'info-grid'},cell('Nhân vật','ov-char'),cell('Bản đồ','ov-map'),cell('HP / KI','ov-hpki',hpCellExtra),cell('Túi đồ','ov-bag'),cell('Vàng / Ngọc','ov-xu'),cell('Ngọc khóa','ov-luong-khoa')));
  wrap.append(E('div',{class:'action-row'},actionButton('Kết nối','connect',{},'accent-text'),actionButton('Ngắt kết nối','disconnect'),actionButton('Hồi sinh','revive'),actionButton('Về nhà','return_home')));
  const auto=E('select',{'aria-label':'Loại Auto'});for(const [value,label]of Object.entries(AUTO_NAMES))auto.append(E('option',{value},label));
  wrap.append(E('div',{class:'section-line'}),E('h3',{},'Điều khiển Auto'),E('div',{class:'action-row'},auto,E('button',{class:'primary',onClick:()=>command('start',undefined,{kind:auto.value})},'Bắt đầu'),E('button',{id:'ov-retry-capsule',disabled:!canRetryTravel(detail),onClick:()=>command('retry_travel')},'Thử lại Capsule'),actionButton('Dừng Auto','stop')));
  wrap.append(E('p',{class:'subtle-note'},'Capsule VIP 194 tự đưa Gộp về Đảo Kamê (5), Mua Nhiều/NPC về map đã cấu hình. Tối đa 3 lần, 10 giây/lần; Thử lại Capsule giữ tiến độ, Bắt đầu tạo lượt Auto mới.'));
  wrap.append(E('p',{class:'subtle-note'},'Đóng tab hoặc đăng xuất không dừng Auto. Dừng/Ngắt thủ công hủy tự tiếp tục; Auto đang chạy giữ tiến độ qua reconnect.'));
  const zone=E('input',{type:'number',min:'0',max:'127',value:detail.zone_id<0?0:detail.zone_id,'aria-label':'Khu muốn chuyển'});
  wrap.append(E('div',{class:'action-row'},zone,E('button',{onClick:()=>perform(()=>send('change_zone',undefined,{zone:parseField(zone.value,'number')}))},'Chuyển khu')));
  const text=E('input',{placeholder:'Nội dung chat / lệnh game','aria-label':'Chat game',maxlength:'1000',autocomplete:'off'});
  const chat=E('form',{class:'action-row',onSubmit:event=>{event.preventDefault();perform(async()=>{await send('chat',undefined,{text:text.value});text.value='';});}},text,E('button',{type:'submit'},'Gửi chat'));
  wrap.append(chat);
  updateOverviewLive(detail);
  return wrap;
}
function renderBag(detail){
  const wrap=E('div'),entries=detail.bag.slots.map((item,index)=>({item,index})).filter(v=>v.item);
  wrap.append(E('h3',{},`${entries.length} vật phẩm trong hành trang`));
  const table=E('table',{class:'bag-table'},E('thead',{},E('tr',{},...['Ô / ID','Số lượng','Thao tác'].map(v=>E('th',{},v))))),body=E('tbody');
  for(const {item,index}of entries)body.append(E('tr',{},E('td',{},`Ô ${index} · #${item.template_id}`,E('p',{class:'subtle-note'},item.info||item.content||'')),E('td',{},fmt(item.quantity)),E('td',{},E('button',{disabled:!manualAllowed(detail),onClick:()=>command('use_slot',undefined,{slot:index})},'Dùng'))));
  table.append(body);wrap.append(table);const box=detail.bag.box_slots.map((item,index)=>({item,index})).filter(v=>v.item);if(box.length){wrap.append(E('h3',{},'Rương đồ'));for(const {item,index}of box)wrap.append(E('div',{class:'list-item'},`Ô ${index} · #${item.template_id}`,E('strong',{},fmt(item.quantity))));}if(!entries.length)wrap.append(E('p',{class:'subtle-note'},'Chưa có dữ liệu túi; hãy kết nối acc.'));return wrap;
}
function renderLog(detail){
  const check=E('input',{type:'checkbox',checked:S.logFollow,onChange:event=>{S.logFollow=event.target.checked;}});
  return E('div',{},E('div',{class:'log-toolbar'},E('span',{},`${detail.logs.length} dòng gần nhất`),E('label',{class:'field checkbox'},check,E('span',{},'Theo dõi mới'))),E('div',{class:'log-entries'},...(detail.logs.length?detail.logs.map(log=>E('div',{class:`log-entry ${log.level}`},E('time',{},log.time),log.message)):[E('p',{class:'subtle-note'},'Log sẽ xuất hiện sau khi gửi lệnh hoặc kết nối.')])));
}
function markDirty(){S.dirty=true;const note=$('dirty-note');if(note){note.textContent='Có thay đổi chưa áp dụng';note.className='dirty-note is-dirty';}}
function buildPresetBar(validateFn){
  const accId=S.detail?.account_id||S.selected;
  const meta=accId?S.meta.find(a=>a.id===accId):null;
  const presetEntries=Object.entries(S.presets||{});
  const selectedKey=(S.savePreset && S.presets[S.savePreset])
    ?S.savePreset
    :((meta?.preset && S.presets[meta.preset])?meta.preset:(presetEntries[0]?.[0]||''));
  const presetChoice=selectOptions(presetEntries.map(([key,v])=>[key,`${v.label} (${key})`]),selectedKey);
  presetChoice.setAttribute('aria-label','Chọn preset cấu hình');
  presetChoice.addEventListener('change',()=>{S.savePreset=presetChoice.value;});
  const accPresetLabel=meta?(S.presets[meta.preset]?.label||meta.preset):'';
  const statusEl=meta
    ?E('span',{class:`dirty-note ${meta.has_overrides?'is-dirty':'is-synced'}`},meta.has_overrides?`Preset acc: ${accPresetLabel} (đang chỉnh riêng)`:`Preset acc: ${accPresetLabel} (đồng bộ)`)
    :null;
  return E('div',{class:'preset-bar'},
    E('div',{class:'preset-bar-head'},E('strong',{},'Preset cấu hình dùng chung'),statusEl),
    E('div',{class:'action-row m-0'},
      presetChoice,
      E('button',{type:'button',disabled:!accId||!selectedKey,onClick:()=>perform(async()=>{
        const name=presetChoice.value;
        if(!name||!S.presets[name])throw new Error('Hãy chọn preset');
        if((S.dirty||meta?.has_overrides) && !await confirmDialog('Tải preset vào acc?',`Áp preset "${S.presets[name].label}" (${name}) cho acc ${accId}? Thay đổi riêng chưa lưu vào preset sẽ bị thay thế.`,'Tải preset'))return;
        await api('apply-preset',{method:'POST',body:{ids:[accId],name}});
        S.savePreset=name;
        await refreshMeta();await loadWorld();syncDraftFromWorld({clearDirty:true});
        toast(`Đã tải preset "${S.presets[name].label}" cho ${accId}`);
      })},'Tải preset'),
      E('button',{type:'button',disabled:!selectedKey,onClick:()=>perform(async()=>{
        flushActiveInput();
        if(validateFn && !validateFn())return;
        await overwritePreset(presetChoice.value);
      })},'Lưu đè preset'),
      E('button',{type:'button',onClick:()=>{
        flushActiveInput();
        if(validateFn && !validateFn())return;
        presetSaveDialog();
      }},'Lưu preset mới')));
}
function renderSettings(){
  if(S.detail)ensureDraft(S.detail);
  else if(!S.draft)S.draft=normalizeSettings(null,S.defaults);
  const wrap=E('div',{id:'settings-form'}),select=E('select',{'aria-label':'Nhóm cài đặt',value:S.section,onChange:event=>{S.section=event.target.value;renderDetail(true);}});
  for(const section of S.schema)select.append(E('option',{value:section.key,selected:section.key===S.section},section.title));
  wrap.append(select,E('p',{class:'subtle-note'},'Cấu hình đang xem là bản nháp. Áp dụng cho acc, các acc đã tick, hoặc lưu vào Preset dùng chung.'),E('p',{id:'dirty-note',class:`dirty-note ${S.dirty?'is-dirty':'is-synced'}`},S.dirty?'Có thay đổi chưa áp dụng':'Đã đồng bộ cấu hình'));
  const section=S.schema.find(v=>v.key===S.section)||S.schema[0];
  if(['auto_mua_nhieu','npc_menu_helper'].includes(section.key))wrap.append(E('div',{class:'action-row'},E('button',{id:'capture-map',disabled:!canCaptureMap(S.detail),onClick:()=>{captureDestination(S.draft,section.key,S.detail);markDirty();renderDetail(true);}},'Lấy map hiện tại')));
  if(['auto_dung_nhanh','auto_gop'].includes(section.key))wrap.append(E('div',{class:'action-row'},E('button',{onClick:()=>{applyUseSpeedLevel(S.draft,section.key,1);markDirty();renderDetail(true);}},'Mức 1 (5ms × 1 · ~200 gói/s)'),E('button',{onClick:()=>{applyUseSpeedLevel(S.draft,section.key,2);markDirty();renderDetail(true);}},'Mức 2 (5ms × 2 · ~400 gói/s)'),...(section.key==='auto_gop'?[E('button',{onClick:()=>{applyFastGopBuy(S.draft);markDirty();renderDetail(true);}},'Mua Bánh/HN trần (520ms + gửi thẳng)')]:[])));
  if(section.key==='auto_gop')wrap.append(E('p',{class:'subtle-note'},'Gộp tự dùng Capsule VIP 194 về Đảo Kamê (ID 5). Đến đúng map, chờ ổn định 1,5 giây rồi tiếp tục tab/vòng đang chạy.'));
  for(const [index,group]of section.groups.entries()){
    const fields=E('details',{class:'settings-group',...(index===0?{open:''}:{})},E('summary',{},group.title));
    for(const field of group.fields){
      const path=section.key==='general'?field.key:`${section.key}.${field.key}`,value=getPath(S.draft,path);
      let input;
      if(field.options){input=E('select',{'aria-label':field.label});for(const [v,label]of field.options)input.append(E('option',{value:String(v),selected:String(value)===String(v)},label));}
      else if(field.type==='boolean')input=E('input',{type:'checkbox',checked:value,'aria-label':field.label});
      else input=E('input',{type:isNumericField(field)?'number':'text',value:Array.isArray(value)?value.join(', '):value??'',...(isNumericField(field)?{min:field.min,max:field.max,step:1,required:field.type==='number'}:{}),'aria-label':field.label});
      const commit=(strict)=>{input.setCustomValidity('');try{if(isNumericField(field)&&!input.checkValidity())return;setPath(S.draft,path,parseField(field.type==='boolean'?input.checked:input.value,field.type));markDirty();}catch(error){if(strict)input.setCustomValidity(error.message);}};
      input.addEventListener('change',()=>commit(true));if(isNumericField(field)||field.type==='string'||field.type==='array')input.addEventListener('input',()=>commit(false));
      fields.append(E('label',{class:`field${field.type==='boolean'?' checkbox':''}`},...(field.type==='boolean'?[input,E('span',{},field.label)]:[E('span',{},field.label),input]),field.help?E('small',{},field.help):null));
    }wrap.append(fields);
  }
  const validateSettingsInputs=()=>{for(const control of wrap.querySelectorAll('input'))if(!control.reportValidity())return false;return true;};
  wrap.append(E('p',{class:'subtle-note'},'Mua/Gộp/NPC giữ cấu hình của lần chạy; Dừng rồi Bắt đầu lượt mới để nhận các thay đổi. Dùng Nhanh và cài đặt khôi phục nhận ngay.'),E('div',{class:'action-row'},E('button',{onClick:()=>{applyFastDelays(S.draft,S.fast);markDirty();renderDetail(true);}},'Đặt delay nhanh cho 3 Auto'),E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=normalizeSettings(S.detail.settings,S.defaults);S.draftAccountId=S.detail.account_id;S.dirty=false;renderDetail(true);})},'Tải lại')));
  wrap.append(buildPresetBar(validateSettingsInputs));
  const apply=async ids=>{flushActiveInput();if(!validateSettingsInputs())return;if(!ids.length)throw new Error('Chưa chọn tài khoản');await api('settings',{method:'PUT',body:{ids,settings:normalizeSettings(S.draft,S.defaults)}});await refreshMeta();await loadWorld();syncDraftFromWorld({clearDirty:true});toast(`Đã áp dụng và lưu cho ${ids.length} tài khoản`);};
  wrap.append(E('div',{class:'settings-actions'},E('button',{class:'primary',onClick:()=>perform(()=>apply([S.selected]))},'Áp dụng acc này'),E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>apply([...S.checked]))},'Áp acc đã tick'),E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng bản nháp đang xem?','Áp cho tất cả'))await apply(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ')));
  return wrap;
}

function renderNpc(detail){
  const wrap=E('div'),enabled=manualAllowed(detail);
  wrap.append(E('p',{class:'subtle-note'},enabled?'Chọn NPC trong map hiện tại để mở menu hoặc cửa hàng.':'Kết nối và Dừng Auto trước khi thao tác NPC thủ công. Các lựa chọn cũ tự hết hiệu lực khi menu thay đổi.'));
  for(const npc of detail.npcs){const id=npc.template_id,label=({39:'Santa',18:'Karin · Zeno',56:'Shop Hồng Ngọc',66:'Nồi bánh · Điểm',92:'Shop Bánh'})[id]||`NPC ${id}`;
    wrap.append(E('div',{class:'list-item'},E('div',{},E('p',{},label),E('small',{},`ID ${id} · ${npc.x}, ${npc.y}`)),E('button',{disabled:!enabled,onClick:()=>command('open_npc',undefined,{npc:id})},'Mở menu')));
  }
  if(!detail.npcs.length)wrap.append(E('p',{class:'subtle-note'},'Chưa có NPC trong dữ liệu bản đồ.'));
  if(detail.npc_menu){const menu=detail.npc_menu,revision=detail.interaction_revision;
    const box=E('section',{class:'npc-menu'},E('h3',{},`NPC ${menu.npc_id}`),E('p',{},menu.say));
    menu.options.forEach((label,option)=>box.append(E('button',{disabled:!enabled,onClick:()=>command('confirm_menu',undefined,{npc:menu.npc_id,option,revision})},label)));
    wrap.append(box);
  }
  if(detail.client_input){const formInfo=detail.client_input,revision=detail.interaction_revision;
    const form=E('form',{class:'npc-menu'}),inputs=[];form.append(E('h3',{},formInfo.title));
    for(const name of formInfo.field_names){const input=E('input',{required:true,autocomplete:'off',maxlength:'256',type:/mật khẩu|password/i.test(name)?'password':'text'});inputs.push(input);form.append(E('label',{class:'field'},E('span',{},name),input));}
    form.append(E('button',{type:'submit',class:'primary',disabled:!enabled},'Gửi biểu mẫu'));
    listen(form,'submit',event=>{event.preventDefault();perform(async()=>{await send('input',undefined,{values:inputs.map(v=>v.value),revision});inputs.forEach(v=>v.value='');});});wrap.append(form);
  }
  if(detail.shop){wrap.append(E('div',{class:'section-line'}),E('h3',{},'Cửa hàng'));
    for(const tab of detail.shop.tabs){wrap.append(E('p',{class:'subtle-note'},tab.name));const grid=E('div',{class:'shop-grid'});
      for(const item of tab.items.filter(Boolean)){
        const price=item.special_currency!=null?`${fmt(item.special_price)} × vật phẩm ${item.special_currency}`:item.gold?`${fmt(item.gold)} ngọc`:`${fmt(item.coin)} vàng`;
        grid.append(E('article',{class:'shop-item'},E('strong',{},`Vật phẩm #${item.template_id}`),E('p',{},`Giá: ${price}`,item.reason?` · ${item.reason}`:''),E('p',{},item.options.map(v=>`Option ${v.id??v.option_template_id??'?'}: ${v.param??v.value??''}`).join(' · ')),E('button',{disabled:!enabled||![0,1,3].includes(item.buy_type),onClick:()=>perform(()=>{S.draft=chooseShopItem(clone(S.draft||detail.settings),detail,item);S.dirty=true;S.section='auto_mua_nhieu';changeTab('settings');toast('Đã chọn vật phẩm, NPC và map đích. Kiểm tra số lượng rồi áp dụng cài đặt trước khi chạy.');})},'Chọn cho Mua Nhiều')));
      }wrap.append(grid);
    }
  }return wrap;
}
let onDialogClose=null;
function finishDialog(){
  const onClose=onDialogClose;onDialogClose=null;
  $('dialog-title').textContent='';$('dialog-content').replaceChildren();onClose?.();
}
function openDialog(title,content,onClose){
  const dialog=$('dialog');finishDialog();
  $('dialog-title').textContent=title;$('dialog-content').replaceChildren(content);onDialogClose=onClose;
  dialog.onclose=()=>{if(!dialog.open)finishDialog();};
  if(!dialog.open)dialog.showModal();
}
function confirmDialog(title,message,label='Xác nhận'){
  const owner=session;
  return new Promise(resolve=>{
    let accepted=false;
    openDialog(title,E('div',{},E('p',{class:'muted'},message),E('div',{class:'dialog-actions'},E('button',{onClick:()=>$('dialog').close()},'Hủy'),E('button',{class:'danger',onClick:()=>{accepted=true;$('dialog').close();}},label))),()=>resolve(accepted&&!owner.signal.aborted));
  });
}
function selectOptions(options,value){const select=E('select');for(const [key,label]of options)select.append(E('option',{value:key,selected:key===value},label));return select;}
function labeled(label,input){return E('label',{},label,input);}
function accountDialog(edit=false){
  const current=edit?S.meta.find(v=>v.id===S.selected):null;if(edit&&!current)return;
  const id=E('input',{required:true,value:current?.id||nextId(S.meta),readOnly:edit,pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64'}),user=E('input',{required:true,value:current?.username||'',autocomplete:'off',maxlength:'200'}),password=E('input',{type:'password',required:!edit,autocomplete:'new-password',maxlength:'256',placeholder:edit?'Để trống để giữ mật khẩu hiện tại':''});
  const server=selectOptions(Object.keys(S.servers).map(v=>[v,v]),current?.server||Object.keys(S.servers)[0]),preset=selectOptions(Object.entries(S.presets).map(([key,v])=>[key,v.label]),current?.preset||Object.keys(S.presets)[0]),auto=E('input',{type:'checkbox',checked:current?.auto_connect||false});
  const form=E('form',{class:'dialog-form'},labeled('ID trong dashboard',id),labeled('Tài khoản game',user),labeled('Mật khẩu game',password),E('div',{class:'small-grid'},labeled('Server',server),labeled('Preset',preset)),E('label',{class:'check'},auto,'Tự kết nối khi backend khởi động'),E('p',{class:'subtle-note'},edit?'Đổi server có hiệu lực ở lần kết nối tiếp theo.':'Tài khoản được lưu trên backend. Mật khẩu đã lưu không hiển thị lại trong dashboard.'),edit&&current?.has_overrides?E('p',{class:'subtle-note'},'Acc đang có cấu hình riêng; nếu đổi sang preset khác sẽ xóa cấu hình riêng cũ và áp cấu hình của preset mới.'):null,E('div',{class:'dialog-actions'},E('button',{type:'button',onClick:()=>$('dialog').close()},'Hủy'),E('button',{type:'submit',class:'primary'},edit?'Lưu thay đổi':'Thêm tài khoản')));
  listen(form,'submit',event=>{event.preventDefault();perform(async()=>{await api(edit?`accounts/${encodeURIComponent(current.id)}`:'accounts',{method:edit?'PUT':'POST',body:{id:id.value,server:server.value,username:user.value,password:password.value,preset:preset.value,auto_connect:auto.checked,overrides:null}});password.value='';const created=id.value;$('dialog').close();await refreshMeta();await loadWorld();if(!edit)await selectAccount(created);else if(current.id===S.selected && (preset.value!==current.preset || !S.dirty))syncDraftFromWorld({clearDirty:true});toast(edit?'Đã lưu thay đổi tài khoản':'Đã thêm tài khoản');});});
  openDialog(edit?'Sửa tài khoản':'Thêm tài khoản',form);
}
async function removeAccounts(ids){
  if(!ids.length)throw new Error('Chưa chọn tài khoản');
  if(!await confirmDialog(`Xóa ${ids.length} tài khoản?`,`${ids.join(', ')}. Kết nối và Auto của các acc này sẽ dừng. Chỉ xóa khỏi dashboard, không xóa tài khoản game.`,'Xóa khỏi dashboard'))return;
  await api('accounts/delete',{method:'POST',body:{ids}});await refreshMeta();await loadWorld();toast('Đã xóa và lưu danh sách tài khoản');
}
function presetSaveDialog(){
  flushActiveInput();
  const key=E('input',{required:true,pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64',placeholder:'vi-du: farm_chung'}),label=E('input',{required:true,maxlength:'200',placeholder:'Tên dễ nhớ'});
  const config=normalizeSettings(S.draft||S.detail?.settings,S.defaults);
  const bindCurrent=E('input',{type:'checkbox',checked:Boolean(S.selected)});
  const form=E('form',{class:'dialog-form'},
    labeled('Mã preset',key),
    labeled('Tên hiển thị',label),
    E('div',{class:'preset-summary'},E('strong',{},'Nội dung toàn bộ cấu hình sẽ lưu:'),E('p',{class:'subtle-note m-0'},presetSummary(config))),
    S.selected?E('label',{class:'check'},bindCurrent,`Gán và đồng bộ preset này cho acc hiện tại (${S.selected})`):null,
    E('p',{class:'subtle-note'},'Lưu đầy đủ mọi tab (Săn Boss, Trích Xuất, Farm Quái, Rồng Thần, Chung/Mua/Gộp) vào preset dùng chung.'),
    E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu preset')));
  listen(form,'submit',event=>{event.preventDefault();perform(async()=>{
    if(S.presets[key.value]&&!await confirmDialog('Ghi đè preset?',`Preset ${key.value} đã tồn tại. Cập nhật cấu hình dùng chung?`,'Cập nhật preset'))return;
    const bindIds=bindCurrent.checked&&S.selected?[S.selected]:[];
    await api(`presets/${encodeURIComponent(key.value)}`,{method:'PUT',body:{label:label.value,settings:config,bind_ids:bindIds,sync_existing_overrides:false}});
    S.savePreset=key.value;
    $('dialog').close();await refreshMeta();await loadWorld();
    if(bindIds.length)syncDraftFromWorld({clearDirty:true});
    toast(bindIds.length?`Đã lưu preset và đồng bộ cho ${S.selected}`:'Đã lưu preset');
  });});
  openDialog('Lưu preset mới',form);
}
async function overwritePreset(name){
  if(!S.presets[name])throw new Error('Hãy chọn preset cần lưu đè');
  flushActiveInput();
  const config=normalizeSettings(S.draft||S.detail?.settings,S.defaults);
  const otherUsers=S.meta.filter(a=>a.preset===name&&a.id!==S.selected).length;
  const note=otherUsers?` cùng ${otherUsers} acc khác đang dùng preset này`:'';
  if(!await confirmDialog('Lưu đè preset đang chọn?',`Lưu toàn bộ bản nháp (tất cả tab Auto) vào preset "${S.presets[name].label}" (${name}) và đồng bộ cho acc hiện tại${note}?`,'Lưu đè preset'))return;
  await api(`presets/${encodeURIComponent(name)}`,{method:'PUT',body:{label:S.presets[name].label,settings:config,bind_ids:S.selected?[S.selected]:[],sync_existing_overrides:true}});
  S.savePreset=name;
  await refreshMeta();await loadWorld();syncDraftFromWorld({clearDirty:true});
  toast(`Đã lưu đè preset "${S.presets[name].label}" và đồng bộ cấu hình`);
}
function transferDialog(){
  let source=null,previewRevision=0;
  const file=E('input',{type:'file',accept:'.json,application/json'}),report=E('p',{class:'subtle-note'});
  const commit=E('button',{class:'primary',disabled:true,onClick:()=>perform(async()=>{
    if(source===null)return;
    const result=await api('accounts/import',{method:'POST',body:{json:source}});
    source=null;S.draft=null;S.dirty=false;$('dialog').close();await refreshMeta();await loadWorld();renderDetail(true);
    toast(`Đã nhập: thêm ${result.report.added}, cập nhật ${result.report.updated} acc`);
  })},'Xác nhận nhập và lưu');
  listen(file,'change',()=>{
    source=null;commit.disabled=true;report.textContent='';
    const selected=file.files[0],revision=++previewRevision;if(!selected)return;
    const owner=session;
    perform(async()=>{
    if(selected.size>16*1024*1024)throw new Error('File JSON tối đa 16 MiB');
    const text=await selected.text();owner.signal.throwIfAborted();
    const result=await api('accounts/import',{method:'POST',body:{json:text,preview:true}});
    if(revision!==previewRevision||!file.isConnected)return;
    source=text;report.textContent=`Thêm ${result.report.added}, cập nhật ${result.report.updated} acc trùng ID; nhập ${result.report.presets} preset. Các acc trong file sẽ ngắt Auto/kết nối và ở Offline. Các preset/server cùng mã được cập nhật.`;commit.disabled=false;
    },'read',null);
  });
  const download=ids=>perform(async()=>{
    const bundle=await api('accounts/export',{method:'POST',body:{ids}});
    const url=URL.createObjectURL(new Blob([JSON.stringify(bundle,null,2)],{type:'application/json'}));
    const link=E('a',{href:url,download:`nro-accounts-${new Date().toISOString().replace(/[:.]/g,'-')}.json`});document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),1000);toast('Đã xuất JSON kèm mật khẩu game và preset');
  },'read');
  openDialog('Import / Export tài khoản JSON',E('div',{class:'dialog-form'},
    E('p',{class:'subtle-note'},'File chứa mật khẩu game, server, preset và cấu hình riêng. Giữ file ở nơi riêng tư. Dùng được giữa desktop và web.'),
    E('div',{class:'action-row'},E('button',{onClick:()=>download([])},'Xuất toàn bộ'),E('button',{disabled:!S.checked.size,onClick:()=>download([...S.checked])},'Xuất acc đã tick')),
    labeled('Chọn JSON để kiểm tra trước khi nhập',file),report,E('div',{class:'dialog-actions'},commit)),()=>{source=null;previewRevision++;file.value='';});
}
function presetEditor(name){
  const existing=S.presets[name],draft=normalizeSettings(existing?.settings,S.defaults),key=E('input',{required:true,value:name||'',readOnly:Boolean(name),pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64'}),label=E('input',{required:true,value:existing?.label||'',maxlength:'200'}),form=E('form',{class:'dialog-form'},labeled('Mã preset',key),labeled('Tên hiển thị',label));
  form.append(E('div',{class:'preset-summary'},E('strong',{},'Cấu hình các tab Auto chuyên biệt trong preset:'),E('p',{class:'subtle-note m-0'},presetSummary(draft)),E('small',{class:'muted'},'Lưu tại đây vẫn giữ nguyên danh sách Boss, Skill, Trích Xuất và Farm Quái. Muốn sửa các mục đó hãy chỉnh ở từng tab rồi bấm "Lưu đè preset".')));
  for(const section of S.schema){const block=E('details',{class:'settings-group'},E('summary',{},section.title));
    if(['auto_mua_nhieu','npc_menu_helper'].includes(section.key))block.append(E('button',{type:'button',disabled:!canCaptureMap(S.detail),onClick:()=>{captureDestination(draft,section.key,S.detail);for(const input of block.querySelectorAll('[data-setting]')){const value=getPath(draft,input.dataset.setting);input.value=value??'';input.setCustomValidity('');}}},'Lấy map acc đang xem'));
    if(section.key==='auto_gop')block.append(E('p',{class:'subtle-note'},'Gộp dùng Capsule VIP 194 về Đảo Kamê (5).'));
    for(const group of section.groups){block.append(E('h3',{},group.title));for(const field of group.fields){const path=section.key==='general'?field.key:`${section.key}.${field.key}`,value=getPath(draft,path);let input;
      if(field.options)input=selectOptions(field.options.map(([v,label])=>[String(v),label]),String(value));else if(field.type==='boolean')input=E('input',{type:'checkbox',checked:value});else input=E('input',{type:isNumericField(field)?'number':'text',value:Array.isArray(value)?value.join(', '):value??'',...(isNumericField(field)?{min:field.min,max:field.max,required:field.type==='number'}: {})});
      if(field.key.startsWith('destination.'))input.dataset.setting=path;
      const syncField=(strict)=>{input.setCustomValidity('');try{if(isNumericField(field)&&!input.checkValidity())return;setPath(draft,path,parseField(field.type==='boolean'?input.checked:input.value,field.type));}catch(error){if(strict)input.setCustomValidity(error.message);}};
      input.addEventListener('change',()=>syncField(true));
      if(isNumericField(field)||field.type==='string'||field.type==='array')input.addEventListener('input',()=>syncField(false));
      block.append(E('label',{class:field.type==='boolean'?'check':''},...(field.type==='boolean'?[input,field.label]:[field.label,input])));
    }}form.append(block);
  }
  const syncAll=E('input',{type:'checkbox',checked:Boolean(name)});
  if(name)form.append(E('label',{class:'check'},syncAll,'Đồng bộ cho tất cả acc đang dùng preset này (gồm cả acc có chỉnh riêng)'));
  form.append(E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu preset')));
  listen(form,'submit',event=>{event.preventDefault();perform(async()=>{
    flushActiveInput();
    for(const inp of form.querySelectorAll('input'))if(!inp.reportValidity())return;
    await api(`presets/${encodeURIComponent(key.value)}`,{method:'PUT',body:{label:label.value,settings:normalizeSettings(draft,S.defaults),bind_ids:[],sync_existing_overrides:Boolean(name&&syncAll.checked)}});
    $('dialog').close();await refreshMeta();await loadWorld();
    if(!S.dirty)syncDraftFromWorld({clearDirty:true});
    toast(name&&syncAll.checked?'Đã lưu và đồng bộ preset cho các acc đang dùng':'Đã lưu preset');
  });});
  openDialog(name?'Sửa preset':'Tạo preset',form);
}
function presetsDialog(){
  const content=E('div');for(const [name,preset]of Object.entries(S.presets)){
    const usedCount=S.meta.filter(a=>a.preset===name).length;
    content.append(E('div',{class:'list-item'},
      E('div',{},E('p',{},preset.label),E('small',{},`${name} · ${usedCount} acc`),E('p',{class:'subtle-note m-0'},presetSummary(preset.settings))),
      E('div',{class:'action-row'},
        E('button',{onClick:()=>presetEditor(name)},'Sửa'),
        E('button',{disabled:!S.selected&&!S.checked.size,onClick:()=>perform(async()=>{const ids=S.checked.size?[...S.checked]:[S.selected];await api('apply-preset',{method:'POST',body:{ids,name}});S.savePreset=name;await refreshMeta();await loadWorld();$('dialog').close();syncDraftFromWorld({clearDirty:true});toast(`Đã áp preset "${preset.label}" cho ${ids.length} acc`);})},'Áp acc tick / chọn'),
        E('button',{class:'danger-text',onClick:()=>perform(async()=>{if(await confirmDialog('Xóa preset?',`Xóa ${preset.label}? Preset đang được acc sử dụng sẽ được giữ lại.`,'Xóa preset')){await api(`presets/${encodeURIComponent(name)}`,{method:'DELETE'});await refreshMeta();presetsDialog();}})},'Xóa'))));
  }content.append(E('div',{class:'dialog-actions'},E('button',{class:'primary',onClick:()=>presetEditor(null)},'Tạo preset')),E('p',{class:'subtle-note'},'Nút Áp dùng các acc đã tick; nếu chưa tick thì dùng acc đang xem và đồng bộ ngay trên màn hình cấu hình.'));openDialog('Preset cấu hình',content);
}
function serversDialog(){
  const content=E('div');for(const [name,endpoint]of Object.entries(S.servers))content.append(E('div',{class:'list-item'},E('div',{},E('p',{},name),E('small',{},`${endpoint.host}:${endpoint.port}`)),E('div',{class:'action-row'},E('button',{onClick:()=>serverEditor(name)},'Sửa'),E('button',{class:'danger-text',onClick:()=>perform(async()=>{if(await confirmDialog('Xóa server?',`Xóa ${name} khỏi danh sách? Server đang được acc sử dụng không thể xóa.`,'Xóa server')){await api(`servers/${encodeURIComponent(name)}`,{method:'DELETE'});await refreshMeta();serversDialog();}})},'Xóa'))));content.append(E('div',{class:'dialog-actions'},E('button',{class:'primary',onClick:()=>serverEditor(null)},'Thêm server')));openDialog('Máy chủ game',content);
}
function serverEditor(name){const current=S.servers[name],key=E('input',{required:true,value:name||'',readOnly:Boolean(name),pattern:'[A-Za-z0-9_.-]{1,64}'}),host=E('input',{required:true,value:current?.host||'',placeholder:'Địa chỉ IP hoặc tên miền'}),port=E('input',{required:true,type:'number',min:1,max:65535,value:current?.port||14445});
  const form=E('form',{class:'dialog-form'},labeled('Tên server',key),labeled('Địa chỉ',host),labeled('Cổng',port),E('p',{class:'subtle-note'},'Thay đổi địa chỉ có hiệu lực ở lần kết nối tiếp theo của các acc dùng server này.'),E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu server')));listen(form,'submit',event=>{event.preventDefault();perform(async()=>{await api(`servers/${encodeURIComponent(key.value)}`,{method:'PUT',body:{host:host.value.trim(),port:Number(port.value)}});$('dialog').close();await refreshMeta();toast('Đã lưu server');});});openDialog(name?'Sửa server':'Thêm server',form);
}
function guideDialog(){openDialog('Bắt đầu với NRO Control',E('div',{class:'guide-content'},E('p',{},'1. Thêm tài khoản game, chọn server và kết nối. Xem Log nếu server từ chối đăng nhập.'),E('p',{},'2. Chọn acc, vào Cài đặt để chỉnh Auto. Áp dụng cho acc, các acc đã tick hoặc TẤT CẢ; lưu preset để dùng lại.'),E('p',{},'3. Mua Nhiều: mở NPC / Shop, chọn vật phẩm để lấy cả NPC và map đích; kiểm tra số lượng rồi áp dụng và Bắt đầu. Có thể nhập ID/tên map hoặc dùng Lấy map hiện tại.'),E('p',{},'4. Gộp tự về Đảo Kamê (5); Mua Nhiều/NPC tự về map cấu hình bằng Capsule VIP 194. Cần có VIP trong túi; không tự mua hoặc dùng Capsule thường 193. Chưa có tìm đường đi bộ qua map.'),E('p',{},'5. Capsule thử tối đa 3 lần, 10 giây/lần. Thiếu VIP hoặc lỗi đích sẽ tạm dừng, giữ tiến độ. Xử lý xong bấm Thử lại Capsule trong Tổng quan; nút Bắt đầu tạo lượt mới. Đến đúng map chờ ổn định 1,5 giây và NPC trước khi tiếp tục.'),E('p',{},'6. Khi chết: hồi sinh, sau 2 giây thử về nhà, đến 5 giây chưa thành công thì reconnect. Sau khi sống/map mới xác nhận, Auto sẽ dùng Capsule quay lại map đích nếu cần.'),E('p',{},'Đóng trình duyệt hoặc đăng xuất không dừng các worker. Ngắt kết nối hủy tự tiếp tục. Nếu backend khởi động lại, Auto Giao Dịch giữ tiến độ đã xác nhận. Các Auto theo acc đã bấm Chạy sẽ tự bật lại theo cấu hình đã lưu, bắt đầu một lượt chạy mới.'),E('p',{},'Các Auto Pha Lê, Độ Kiếp, Phân Rã và Doanh Trại chưa triển khai trên bản web; bản web hỗ trợ Dùng Nhanh, Mua Nhiều, Gộp, NPC Menu, Auto Giao Dịch, Auto Săn Boss và Auto Trích Xuất TT.')));}

let authenticating=false, schemaRequest=null;
function loadSchema(){
  if(S.schema.length)return Promise.resolve();
  if(!schemaRequest)schemaRequest=requestJson('./schema.json',{}).then(({response,data})=>{
    if(!response.ok||!Array.isArray(data))throw new Error('Không tải được cấu hình giao diện');
    S.schema=data;
  }).finally(()=>{schemaRequest=null;});
  return schemaRequest;
}
$('login-form').addEventListener('submit',async event=>{
  event.preventDefault();if(authenticating||S.loggedIn)return;
  authenticating=true;
  const button=event.submitter||$('login-form').querySelector('button[type=submit]');button.disabled=true;
  const body={username:$('login-user').value,password:$('login-password').value,bearer:split};
  showLogin();const owner=session;
  try{
    await loadSchema();owner.signal.throwIfAborted();
    const value=await api('login',{method:'POST',body});owner.signal.throwIfAborted();
    S.csrf=value.csrf;S.token=value.token||'';
    if(S.token)sessionStorage.setItem('nro_session_token',S.token);
    $('owner-name').textContent=value.username;
    await enter(owner);
  }catch(error){if(!owner.signal.aborted){showLogin();$('login-error').textContent=error.message;}}
  finally{authenticating=false;button.disabled=false;}
});
listen($('logout'),'click',()=>perform(async()=>{
  await api('logout',{method:'POST'});showLogin();toast('Đã đăng xuất dashboard. Auto trên backend vẫn tiếp tục.');
},'logout'));
$('dialog-close').addEventListener('click',()=>$('dialog').close());
$('add-account').addEventListener('click',()=>accountDialog());$('add-first').addEventListener('click',()=>accountDialog());
$('edit-account').addEventListener('click',()=>accountDialog(true));listen($('delete-account'),'click',()=>perform(()=>removeAccounts([S.selected])));
$('search').addEventListener('input',event=>{S.search=event.target.value;renderRows();});
$('filters').addEventListener('click',event=>{const button=event.target.closest('[data-filter]');if(!button)return;S.filter=button.dataset.filter;document.querySelectorAll('[data-filter]').forEach(b=>b.classList.toggle('active',b===button));renderRows();});
$('check-all').addEventListener('change',event=>{for(const account of visibleAccounts(S.accounts,S.filter,S.search))event.target.checked?S.checked.add(account.id):S.checked.delete(account.id);renderRows();});
$('detail-tabs').addEventListener('click',event=>{const button=event.target.closest('[data-tab]');if(button)changeTab(button.dataset.tab);});
document.querySelectorAll('[data-bulk]').forEach(button=>listen(button,'click',()=>perform(async()=>{const ids=[...S.checked],action=button.dataset.bulk;if(action==='delete')await removeAccounts(ids);else{await send(action,ids,action==='start'?{kind:$('bulk-auto').value}:{});toast(`Đã gửi lệnh cho ${ids.length} acc`);}})));
const TRADE_ITEMS=[[1581,'Hộp HN SS (1581)'],[1337,'Bánh Thập Cẩm (1337)'],[459,'Phiếu Giảm Giá (459)'],[1583,'Vé Zeno (1583)']];
const TRADE_MAPS=['Làng Moori','Đảo Kamê','Làng Aru','Làng Kakarot','Siêu thị'];
const NAV_HEADERS={
  dashboard:{eyebrow:'CONTROL CENTER',title:'Tài khoản & Auto',subtitle:'Trạng thái trực tiếp từ các Rust worker trên máy chủ của bạn.'},
  trade:{eyebrow:'TỰ ĐỘNG HÓA · GIAO DỊCH 2 CHIỀU',title:'Auto Giao Dịch',subtitle:'Hỗ trợ 2 chiều: Gom đồ (Nhiều → 1) và Phát đồ (1 → Nhiều) với đa vật phẩm & số lần.'},
  bootstrap:{eyebrow:'TỰ ĐỘNG HÓA · TẠO ACC TREO',title:'Tạo Acc Treo',subtitle:'Ra làng mua Capsule VIP 194, bay qua Acc gửi nhận đồ (1→Nhiều), rồi bay Đảo Kamê đổi hết vé Zeno.'},
  sanboss:{eyebrow:'TỰ ĐỘNG HÓA · SĂN BOSS',title:'Auto Săn Boss',subtitle:'Theo dõi hàng đợi 15s, chọn máy dò Boss 1296/1728 và tự cứu khi chết.'},
  sannoel:{eyebrow:'TỰ ĐỘNG HÓA · SĂN QUÀ NOEL',title:'Auto Săn Quà Noel',subtitle:'Kế thừa Săn Boss với danh sách boss riêng, ưu tiên nhặt quà ngay đúng khu boss (cộng bù quá dame & lúc phạt 5s).'},
  sanvankhi:{eyebrow:'TỰ ĐỘNG HÓA · SĂN VẬN KHÍ',title:'Auto Săn Vận Khí',subtitle:'Danh sách boss riêng với tùy chọn "Chỉ tele theo" (bám theo boss không đánh, tự nhặt đồ rơi).'},
  trichxuat:{eyebrow:'TỰ ĐỘNG HÓA · TRÍCH XUẤT',title:'Auto Trích Xuất TT',subtitle:'Quay lại đúng Map · Khu · Tọa độ và tự động dùng item theo bộ đếm giờ.'},
  farmquai:{eyebrow:'TỰ ĐỘNG HÓA · FARM QUÁI',title:'Auto Farm Quái',subtitle:'Xoay vòng đa skill, tự tránh Boss/người chơi và quản lý vật phẩm hỗ trợ.'},
  rongthan:{eyebrow:'TỰ ĐỘNG HÓA · RỒNG THẦN',title:'Auto Gọi Rồng Thần',subtitle:'Tự kiểm tra NR 1s, ngắt kết nối đếm ngược, tự đăng nhập sớm và spam gọi ước Rồng Thần.'},
};
function setNav(target){
  S.nav=target;
  document.querySelectorAll('[data-nav]').forEach(b=>b.classList.toggle('active',b.dataset.nav===target));
  $('dashboard-view').hidden=target!=='dashboard';
  $('trade-view').hidden=target!=='trade';
  $('bootstrap-view').hidden=target!=='bootstrap';
  $('sanboss-view').hidden=target!=='sanboss';
  if($('sannoel-view'))$('sannoel-view').hidden=target!=='sannoel';
  if($('sanvankhi-view'))$('sanvankhi-view').hidden=target!=='sanvankhi';
  $('trichxuat-view').hidden=target!=='trichxuat';
  $('farmquai-view').hidden=target!=='farmquai';
  $('rongthan-view').hidden=target!=='rongthan';
  if($('metrics-bar'))$('metrics-bar').hidden=target!=='dashboard';
  const hdr=NAV_HEADERS[target]||NAV_HEADERS.dashboard;
  if($('page-eyebrow'))$('page-eyebrow').textContent=hdr.eyebrow;
  if($('page-title'))$('page-title').textContent=hdr.title;
  if($('page-subtitle'))$('page-subtitle').textContent=hdr.subtitle;
  if(target==='dashboard'){renderRows();renderMetrics();renderDetail(true);}
  if(target==='trade')renderTrade(true);
  if(target==='bootstrap')renderBootstrap(true);
  if(target==='sanboss'||target==='sannoel'||target==='sanvankhi'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id),'select');
    renderBossHunt(target,true);
  }
  if(target==='trichxuat'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id),'select');
    renderTrichXuat(true);
  }
  if(target==='farmquai'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id),'select');
    renderFarmQuai(true);
  }
  if(target==='rongthan'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id),'select');
    renderRongThan(true);
  }
}
function defaultTradeConfig(){
  return {
    mode:'ManyToOne',
    sender_ids:[],receiver_id:null,item_id:1581,keep_qty:400000,qty_per_trade:200000,
    items:[{item_id:1581,keep_qty:400000,qty_per_trade:200000,trade_count:0}],
    delay_between_trades_ms:5500,delay_lock_accept_ms:300,map_name:'Làng Moori',zone_id:5,resume_auto:true,auto_disconnect_hours_enabled:false,auto_disconnect_minutes:300,
    distribute:{
      sender_id:null,receiver_ids:[],
      items:[{item_id:1581,keep_qty:0,qty_per_trade:100,trade_count:1}],
      delay_between_trades_ms:5500,delay_lock_accept_ms:300,map_name:'Làng Moori',zone_id:5,resume_auto:true,auto_disconnect_hours_enabled:false,auto_disconnect_minutes:300
    }
  };
}
function ensureTradeShape(raw){
  const def=defaultTradeConfig();
  const cfg=Object.assign(def,raw||{});
  if(!['ManyToOne','OneToMany'].includes(cfg.mode))cfg.mode='ManyToOne';
  if(!Array.isArray(cfg.items)||!cfg.items.length)cfg.items=[{item_id:cfg.item_id??1581,keep_qty:cfg.keep_qty??400000,qty_per_trade:cfg.qty_per_trade??200000,trade_count:0}];
  cfg.distribute=Object.assign(def.distribute,cfg.distribute||{});
  if(!Array.isArray(cfg.distribute.items)||!cfg.distribute.items.length)cfg.distribute.items=[{item_id:1581,keep_qty:0,qty_per_trade:100,trade_count:1}];
  if(!Array.isArray(cfg.sender_ids))cfg.sender_ids=[];
  if(!Array.isArray(cfg.distribute.receiver_ids))cfg.distribute.receiver_ids=[];
  return cfg;
}
async function saveTradeConfig(nextCfg=S.tradeDraft){
  if(!nextCfg)return;
  const shaped=ensureTradeShape(nextCfg);
  if(shaped.items.length){
    shaped.item_id=Number(shaped.items[0].item_id||0);
    shaped.keep_qty=Number(shaped.items[0].keep_qty||0);
    shaped.qty_per_trade=Math.max(1,Number(shaped.items[0].qty_per_trade||1));
  }
  S.tradeDraft=shaped;
  const res=await api('trade/config',{method:'PUT',body:shaped});
  S.trade=res.trade;S.tradeDraft=ensureTradeShape(clone(res.trade.config));S.tradeDirty=false;
  renderTrade(true);
  if(S.nav==='bootstrap')renderBootstrap(true);
}
function pickTradeQueueDialog(isOneToMany){
  const snapCfg=ensureTradeShape(clone(S.tradeDraft||S.trade?.config));
  const currentList=isOneToMany?snapCfg.distribute.receiver_ids:snapCfg.sender_ids;
  const anchorId=isOneToMany?snapCfg.distribute.sender_id:snapCfg.receiver_id;
  const chosen=new Set(currentList);
  const list=E('div',{class:'dialog-form'});
  for(const acc of S.accounts){
    if(acc.id===anchorId)continue;
    const cb=E('input',{type:'checkbox',checked:chosen.has(acc.id),onChange:e=>{e.target.checked?chosen.add(acc.id):chosen.delete(acc.id);}});
    list.append(E('label',{class:'check'},cb,`${acc.id} · ${acc.name} (${acc.online?'Online':'Offline'} · 1581: ${fmt(acc.ruby)})`));
  }
  const ordered=()=>[...currentList.filter(id=>chosen.has(id)),...[...chosen].filter(id=>!currentList.includes(id))];
  list.append(E('div',{class:'dialog-actions'},E('button',{type:'button',onClick:()=>$('dialog').close()},'Hủy'),E('button',{type:'button',class:'primary',onClick:()=>perform(async()=>{const next=ensureTradeShape(clone(S.tradeDraft||snapCfg));if(isOneToMany)next.distribute.receiver_ids=ordered();else next.sender_ids=ordered();S.tradeDirty=true;await saveTradeConfig(next);$('dialog').close();toast(`Đã chọn ${ordered().length} acc vào hàng chờ`);})},'Lưu hàng chờ')));
  openDialog(isOneToMany?'Chọn các Acc nhận GD (Hàng chờ)':'Chọn các Acc giao dịch (Hàng chờ)',list);
}
function pickTradeAnchorDialog(isOneToMany){
  const snapCfg=ensureTradeShape(clone(S.tradeDraft||S.trade?.config));
  const currentAnchor=isOneToMany?snapCfg.distribute.sender_id:snapCfg.receiver_id;
  const list=E('div',{class:'dialog-form'});
  for(const acc of S.accounts){
    list.append(E('div',{class:'list-item'},E('div',{},E('p',{},`${acc.id} · ${acc.name}`),E('small',{},`${acc.online?'Online':'Offline'} · ${acc.map} · 1581: ${fmt(acc.ruby)}`)),E('button',{type:'button',class:currentAnchor===acc.id?'primary':'',onClick:()=>perform(async()=>{const next=ensureTradeShape(clone(S.tradeDraft||snapCfg));if(isOneToMany){next.distribute.sender_id=acc.id;next.distribute.receiver_ids=next.distribute.receiver_ids.filter(id=>id!==acc.id);}else{next.receiver_id=acc.id;next.sender_ids=next.sender_ids.filter(id=>id!==acc.id);}S.tradeDirty=true;await saveTradeConfig(next);$('dialog').close();toast(`Đã chọn ${isOneToMany?'Acc gửi':'Acc nhận'}: ${acc.id}`);})},currentAnchor===acc.id?'Đang chọn':'Chọn')));
  }
  openDialog(isOneToMany?'Chọn 1 Acc gửi đồ (Kho phát)':'Chọn 1 Acc nhận giao dịch',list);
}
// Patch in place: replacing buttons on each WebSocket frame can swallow clicks.
function updateTradeView(current,next){
  const scrollable='.trade-log-box,.trade-queue-list';
  const scroll=current.matches(scrollable)?[current.scrollTop,current.scrollLeft]:null;
  function patch(old,fresh){
    if(old.nodeName!==fresh.nodeName){old.replaceWith(fresh);return;}
    if(old.nodeType===3){if(old.data!==fresh.data)old.data=fresh.data;return;}
    if(old.matches('.trade-log-box')&&old.isEqualNode(fresh))return;
    for(const name of old.getAttributeNames())if(!fresh.hasAttribute(name))old.removeAttribute(name);
    for(const {name,value} of fresh.attributes)if(old.getAttribute(name)!==value)old.setAttribute(name,value);
    const freshEvents=uiEvents.get(fresh);
    for(const name of uiEvents.get(old)?.keys()||[])if(!freshEvents?.has(name))setUiEvent(old,name,null);
    for(const [name,handler] of freshEvents||[])setUiEvent(old,name,handler);
    const value=fresh.matches('input,select')?fresh.value:null;
    updateTradeView(old,fresh);
    for(const prop of ['disabled','checked','selected','readOnly','required','hidden']){
      if(prop in fresh && old[prop]!==fresh[prop])old[prop]=fresh[prop];
    }
    if(value!==null&&old.value!==value)old.value=value;
  }
  const before=[...current.childNodes], after=[...next.childNodes];
  for(let i=0;i<after.length;i++){
    if(before[i])patch(before[i],after[i]);
    else current.append(after[i]);
  }
  for(const old of before.slice(after.length))old.remove();
  if(scroll){current.scrollTop=scroll[0];current.scrollLeft=scroll[1];}
}
function renderTrade(force=false){
  const root=$('trade-view');if(!root||root.hidden)return;
  if(!force && root.contains(document.activeElement) && ['INPUT','SELECT'].includes(document.activeElement.tagName))return;
  const t=S.trade||{mode:'ManyToOne',running:false,status:'Chưa chạy',queue_items:[],receiver_info:null,total_trades_done:0,total_items_traded:0,traded_by_item:[],logs:[]};
  const cfg=ensureTradeShape(S.tradeDraft||(t.config?clone(t.config):defaultTradeConfig()));
  S.tradeDraft=cfg;
  const locked=Boolean(t.running);
  const isOneToMany=cfg.mode==='OneToMany';
  const activeCfg=isOneToMany?cfg.distribute:cfg;
  const rules=activeCfg.items;
  const queueIds=isOneToMany?cfg.distribute.receiver_ids:cfg.sender_ids;
  const anchorId=isOneToMany?cfg.distribute.sender_id:cfg.receiver_id;

  // Thanh chuyển đổi cơ chế cũ (Nhiều -> 1) / mới (1 -> Nhiều)
  const switchMode=nextMode=>perform(async()=>{
    if(locked||cfg.mode===nextMode)return;
    const next=ensureTradeShape(clone(S.tradeDraft||cfg));
    next.mode=nextMode;
    S.tradeDirty=true;
    await saveTradeConfig(next);
    toast(nextMode==='OneToMany'?'Đã bật cơ chế mới: 1 gửi → Nhiều nhận':'Đã chuyển cơ chế cũ: Nhiều gửi → 1 nhận');
  });
  const modeBar=E('div',{class:'trade-mode-switch'},
    E('div',{class:'trade-mode-tabs'},
      E('button',{type:'button',class:!isOneToMany?'primary':'',disabled:locked,onClick:()=>switchMode('ManyToOne')},'Cơ chế cũ · Gom đồ (Nhiều gửi → 1 nhận)'),
      E('button',{type:'button',class:isOneToMany?'primary':'',disabled:locked,onClick:()=>switchMode('OneToMany')},'Cơ chế mới · Phát đồ (1 gửi → Nhiều nhận)')),
    E('span',{class:'subtle-note'},'Cấu hình 2 chiều được lưu riêng biệt; đổi chiều không mất danh sách acc & item.'));

  const bagMapFor=(liveRow,acc)=>{
    const m={};
    if(liveRow?.item_counts?.length){for(const ic of liveRow.item_counts)m[ic.item_id]=ic.qty;}
    else if(acc){m[1581]=acc.ruby||0;m[459]=acc.coupon||0;}
    return m;
  };

  // Cột hàng chờ (Acc gửi ở Nhiều->1 | Acc nhận ở 1->Nhiều)
  const queueRows=queueIds.map((id,idx)=>{
    const live=(t.mode===cfg.mode)?t.queue_items?.find(r=>r.account_id===id):null;
    const acc=S.accounts.find(a=>a.id===id);
    const bagMap=bagMapFor(live,acc);
    const turns=live&&!S.tradeDirty?live.turns:computeMultiTradeTurns(rules,bagMap,cfg.mode);
    const summaryText=isOneToMany
      ?`Nhận: ${rules.map(r=>`${r.item_id}×${fmt(computeItemTotalPerReceiver(r))}`).join(', ')}`
      :`Túi: ${rules.map(r=>`${r.item_id}:${fmt(bagMap[r.item_id]||0)}`).join(' · ')}`;
    const move=dir=>perform(async()=>{const next=ensureTradeShape(clone(S.tradeDraft||cfg));const arr=isOneToMany?next.distribute.receiver_ids:next.sender_ids;const ni=idx+dir;if(ni<0||ni>=arr.length)return;[arr[idx],arr[ni]]=[arr[ni],arr[idx]];S.tradeDirty=true;await saveTradeConfig(next);});
    const remove=()=>perform(async()=>{const next=ensureTradeShape(clone(S.tradeDraft||cfg));const arr=isOneToMany?next.distribute.receiver_ids:next.sender_ids;arr.splice(idx,1);S.tradeDirty=true;await saveTradeConfig(next);});
    return E('div',{class:`trade-queue-row${live?.active?' active':''}`},
      E('div',{},E('strong',{},`${idx+1}. ${id}`),E('span',{class:'muted'},` (${live?.char_name||acc?.name||id}) — `),E('strong',{},`Số lượt: ${turns}`),E('div',{class:'muted'},summaryText)),
      E('div',{class:'action-row'},E('button',{disabled:locked||idx===0,onClick:()=>move(-1)},'▲'),E('button',{disabled:locked||idx===queueIds.length-1,onClick:()=>move(1)},'▼'),E('button',{class:'danger-text',disabled:locked,onClick:remove},'✕')));
  });

  const queueCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},
      E('h3',{},isOneToMany?`Các Acc nhận GD (Hàng chờ: ${queueIds.length})`:`Acc giao dịch (Hàng chờ: ${queueIds.length})`),
      E('div',{class:'action-row'},
        E('button',{disabled:locked||!S.checked.size,onClick:()=>perform(async()=>{const next=ensureTradeShape(clone(S.tradeDraft||cfg));const ids=[...S.checked].filter(id=>id!==anchorId);if(isOneToMany)next.distribute.receiver_ids=[...new Set([...next.distribute.receiver_ids,...ids])];else next.sender_ids=[...new Set([...next.sender_ids,...ids])];S.tradeDirty=true;await saveTradeConfig(next);toast(`Đã thêm ${ids.length} acc tick vào hàng chờ`);})},'Lấy các acc đã tick'),
        E('button',{disabled:locked,onClick:()=>pickTradeQueueDialog(isOneToMany)},'Chọn từ DS'))),
    E('div',{class:'trade-queue-list'},...(queueRows.length?queueRows:[E('p',{class:'subtle-note'},isOneToMany?'Chưa chọn Acc nhận nào. Bấm "Chọn từ DS" hoặc tick acc rồi bấm "Lấy các acc đã tick".':'Chưa chọn acc giao dịch nào. Bấm "Chọn từ DS" hoặc tick acc ở tab Tài khoản rồi bấm "Lấy các acc đã tick".')])));

  // Cột Anchor (1 Acc nhận ở Nhiều->1 | 1 Acc gửi ở 1->Nhiều)
  const liveAnchor=(t.mode===cfg.mode)?t.receiver_info:null;
  const anchorAcc=anchorId?S.accounts.find(a=>a.id===anchorId):null;
  const anchorCountsText=rules.map(r=>{
    const liveCnt=liveAnchor?.item_counts?.find(c=>c.item_id===r.item_id)?.qty;
    const fallback=r.item_id===1581?(anchorAcc?.ruby||0):r.item_id===459?(anchorAcc?.coupon||0):0;
    return `ID ${r.item_id}: ${fmt(liveCnt??fallback)}`;
  }).join(' · ');
  const anchorCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},
      E('h3',{},isOneToMany?'1 Acc gửi đồ (Kho phát)':'1 Acc nhận GD'),
      E('button',{disabled:locked,onClick:()=>pickTradeAnchorDialog(isOneToMany)},'Chọn acc')),
    anchorId
      ?E('div',{class:'trade-queue-row active'},
        E('div',{},
          E('strong',{},`1. ${anchorId}`),
          E('span',{class:'muted'},` (${liveAnchor?.char_name||anchorAcc?.name||anchorId})`),
          E('div',{class:'muted'},`${(liveAnchor?.online??anchorAcc?.online)?'Online':'Offline'} · ${liveAnchor?.map_zone||anchorAcc?.map||'--'}`),
          E('div',{class:'muted'},anchorCountsText)))
      :E('p',{class:'subtle-note'},isOneToMany?'Chưa chọn 1 Acc gửi đồ (dùng chung luôn cho Tạo Acc Treo).':'Chưa chọn Acc nhận giao dịch (chỉ chọn 1 acc).'));

  const topBlock=isOneToMany?E('div',{class:'trade-top'},anchorCol,queueCol):E('div',{class:'trade-top'},queueCol,anchorCol);

  // Bảng cấu hình đa vật phẩm (áp dụng cho cả 2 chiều)
  const itemsBox=E('div',{class:'trade-items-box'},
    E('div',{class:'trade-col-head'},
      E('div',{},
        E('h3',{},`Danh sách vật phẩm giao dịch (${rules.length} item — gộp chung khung GD)`),
        E('small',{class:'subtle-note'},isOneToMany
          ?'VD: Item 1 SL 100 × 1 lần, Item 2 SL 10 × 2 lần → lượt 1 bỏ cả 2 item, lượt 2 bỏ Item 2. Thiếu đồ sẽ dừng toàn bộ.'
          :'Số lần = 0 sẽ gom hết phần dư (túi - giữ lại); > 0 sẽ giới hạn tối đa N lượt mỗi acc gửi.')),
      E('button',{type:'button',disabled:locked,onClick:()=>{
        const used=new Set(rules.map(r=>Number(r.item_id)));
        const nextPreset=TRADE_ITEMS.find(([id])=>!used.has(id))?.[0]??0;
        rules.push({item_id:nextPreset,keep_qty:0,qty_per_trade:isOneToMany?10:1000,trade_count:isOneToMany?1:0});
        S.tradeDirty=true;renderTrade(true);
      }},'+ Thêm vật phẩm')),
    ...rules.map((rule,idx)=>{
      const quickSel=E('select',{disabled:locked,onChange:e=>{const v=Number(e.target.value);if(v>=0){rule.item_id=v;S.tradeDirty=true;renderTrade(true);}}},
        ...TRADE_ITEMS.map(([id,label])=>E('option',{value:String(id),selected:Number(rule.item_id)===id},label)),
        E('option',{value:'-1',selected:!TRADE_ITEMS.some(([id])=>id===Number(rule.item_id))},'ID tùy chỉnh…'));
      const idInp=E('input',{type:'number',min:0,max:32767,step:1,disabled:locked,value:rule.item_id,onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){rule.item_id=Math.trunc(v);S.tradeDirty=true;}}});
      const qtyInp=E('input',{type:'number',min:1,max:2000000000,step:1,disabled:locked,value:rule.qty_per_trade,onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){rule.qty_per_trade=Math.trunc(v);S.tradeDirty=true;}renderTradeSummaryOnly(e.currentTarget.closest('.trade-item-row').querySelector('.trade-item-summary'),rule,idx,isOneToMany,queueIds.length);}});
      const countInp=E('input',{type:'number',min:isOneToMany?1:0,max:100000,step:1,disabled:locked,value:rule.trade_count??(isOneToMany?1:0),onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){rule.trade_count=Math.trunc(v);S.tradeDirty=true;}renderTradeSummaryOnly(e.currentTarget.closest('.trade-item-row').querySelector('.trade-item-summary'),rule,idx,isOneToMany,queueIds.length);}});
      const keepInp=E('input',{type:'number',min:0,max:2000000000,step:1,disabled:locked,value:rule.keep_qty??0,onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){rule.keep_qty=Math.trunc(v);S.tradeDirty=true;}renderTradeSummaryOnly(e.currentTarget.closest('.trade-item-row').querySelector('.trade-item-summary'),rule,idx,isOneToMany,queueIds.length);}});
      const summaryEl=E('div',{class:'trade-item-summary'});
      renderTradeSummaryOnly(summaryEl,rule,idx,isOneToMany,queueIds.length);
      return E('div',{class:'trade-item-row'},
        E('label',{class:'field'},E('span',{},`Item #${idx+1}`),quickSel),
        E('label',{class:'field'},E('span',{},'ID Item'),idInp),
        E('label',{class:'field'},E('span',{},'SL / lần GD'),qtyInp),
        E('label',{class:'field'},E('span',{},isOneToMany?'Số lần / acc':'Số lần (0=hết)'),countInp),
        E('label',{class:'field'},E('span',{},'Giữ lại'),keepInp),
        summaryEl,
        E('button',{type:'button',class:'danger-text',disabled:locked||rules.length<=1,onClick:()=>{rules.splice(idx,1);S.tradeDirty=true;renderTrade(true);}},'✕'));
    }));

  // Khối cài đặt chung của chiều đang chọn
  const numInput=(key,min,max)=>E('input',{type:'number',min,max,step:1,disabled:locked,value:activeCfg[key],onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){activeCfg[key]=Math.trunc(v);S.tradeDirty=true;}}});
  const mapInput=E('input',{type:'text',list:'trade-map-list',disabled:locked,value:activeCfg.map_name,onInput:e=>{activeCfg.map_name=e.target.value;S.tradeDirty=true;}});
  const mapList=E('datalist',{id:'trade-map-list'},...TRADE_MAPS.map(m=>E('option',{value:m})));
  const resumeCheck=E('input',{type:'checkbox',disabled:locked,checked:activeCfg.resume_auto,onChange:e=>{activeCfg.resume_auto=e.target.checked;S.tradeDirty=true;}});
  const tradeDiscCheck=E('input',{type:'checkbox',disabled:locked,checked:Boolean(activeCfg.auto_disconnect_hours_enabled),onChange:e=>{activeCfg.auto_disconnect_hours_enabled=e.target.checked;S.tradeDirty=true;}});
  const tradeDiscHoursInput=E('input',{type:'text',disabled:locked,value:minutesToHoursText(activeCfg.auto_disconnect_minutes??300),placeholder:'5 hoặc 1.5','aria-label':'Giờ online tự ngắt Acc neo'});
  const syncTradeHours=event=>{
    const field=event.currentTarget;
    field.setCustomValidity('');
    try{activeCfg.auto_disconnect_minutes=hoursToMinutes(field.value);S.tradeDirty=true;}
    catch(err){field.setCustomValidity(err.message);}
  };
  setUiEvent(tradeDiscHoursInput,'input',syncTradeHours);setUiEvent(tradeDiscHoursInput,'change',syncTradeHours);

  const canUseAnchorMap=liveAnchor?.account_id===anchorId && liveAnchor?.online && liveAnchor.map_name && Number.isInteger(liveAnchor.zone_id) && liveAnchor.zone_id>=0 && liveAnchor.zone_id<=99;
  const useAnchorMap=E('button',{type:'button',disabled:locked||!canUseAnchorMap,onClick:()=>{
    activeCfg.map_name=liveAnchor.map_name;
    activeCfg.zone_id=liveAnchor.zone_id;
    S.tradeDirty=true;
    renderTrade(true);
  }},isOneToMany?'Lấy Map/Khu acc gửi':'Lấy Map/Khu acc nhận');
  const formGrid=E('div',{class:'trade-form-grid'},
    E('label',{class:'field'},E('span',{},'Delay mỗi lượt (ms)'),numInput('delay_between_trades_ms',200,60000)),
    E('label',{class:'field'},E('span',{},'Delay Khóa & XN (ms)'),numInput('delay_lock_accept_ms',50,10000)),
    E('label',{class:'field'},E('span',{},'Map giao dịch (Capsule VIP 194)'),mapInput,mapList),
    E('label',{class:'field'},E('span',{},'Khu'),numInput('zone_id',0,99),useAnchorMap),
    E('label',{class:'field checkbox'},resumeCheck,E('span',{},'Quay lại Auto cũ sau khi GD xong')),
    E('label',{class:'field checkbox'},tradeDiscCheck,E('span',{},isOneToMany?'Tự ngắt kết nối Acc gửi theo giờ':'Tự ngắt kết nối Acc nhận theo giờ')),
    E('label',{class:'field'},E('span',{},isOneToMany?'Số giờ online Acc gửi':'Số giờ online Acc nhận'),tradeDiscHoursInput,E('small',{},'Tính từ lúc bấm Chạy Auto GD (hỗ trợ số lẻ vd: 1.5)')));

  const validateTradeInputs=()=>{
    for(const inp of root.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };

  // Khối dưới: 3 cột (Chạy/Dừng | Log GD | Thống kê)
  const runBox=E('div',{class:'trade-run-box'},
    E('button',{class:`trade-run-btn ${locked?'danger':'primary'}`,onClick:()=>perform(async()=>{
      if(locked){const res=await api('trade/stop',{method:'POST'});S.trade=res.trade;toast('Đã dừng Auto Giao Dịch');renderTrade(true);}
      else{
        if(!validateTradeInputs())return;
        try{await saveTradeConfig(S.tradeDraft);const res=await api('trade/start',{method:'POST'});S.trade=res.trade;toast(res.trade.running?'Đã bắt đầu Auto Giao Dịch':res.trade.status,!res.trade.running);renderTrade(true);}
        catch(err){await loadWorld();renderTrade(true);throw err;}
      }
    })},locked?'Dừng Auto GD':'Chạy Auto GD'),
    E('button',{disabled:locked||!S.tradeDirty,onClick:()=>perform(async()=>{if(!validateTradeInputs())return;await saveTradeConfig();toast('Đã lưu cấu hình Auto Giao Dịch');})},'Lưu cấu hình'),
    t.disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt ${isOneToMany?'Acc gửi':'Acc nhận'} sau ${formatCountdownSecs(t.disconnect_remaining_secs)}${t.disconnect_at_label?` (${t.disconnect_at_label})`:''}`):null,
    E('p',{class:'subtle-note'},t.status||'Chưa chạy'));

  const peerId=t.active_peer_id;
  const activeLabel=t.running
    ?(peerId?(isOneToMany?`Đang phát: ${anchorId||'--'} → ${peerId} (lượt ${t.active_sender_turn}/${t.active_sender_target})`:`Đang gom: ${peerId} → ${anchorId||'--'} (lượt ${t.active_sender_turn}/${t.active_sender_target})`):`Đang chuẩn bị: ${anchorId||'--'}`)
    :'Chưa chạy';
  const logBox=E('div',{class:'trade-log-box'},E('div',{class:'trade-col-head'},E('strong',{},'Log GD'),E('span',{class:`badge ${t.running?'good':'wait'}`},activeLabel)),...(t.logs?.length?t.logs.slice().reverse().map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message)):[E('p',{class:'subtle-note'},'Log giao dịch sẽ hiện tại đây khi chạy.')]));

  const statDetails=(t.traded_by_item||[]).map(it=>E('p',{class:'subtle-note'},`Item ${it.item_id}: ${fmt(it.qty)}`));
  const statBox=E('div',{class:'trade-stat-box'},
    E('h3',{class:'section-heading'},isOneToMany?'Phát GD':'Nhận GD'),
    E('div',{class:'trade-stat-big'},`Đã GD ${fmt(t.total_trades_done)} lần`),
    E('p',{class:'subtle-note'},`Tổng vật phẩm: ${fmt(t.total_items_traded)}`),
    ...statDetails,
    peerId?E('p',{class:'subtle-note'},`Đang xử lý: ${peerId} (${t.active_sender_turn}/${t.active_sender_target})`):null);

  updateTradeView(root,E('div',{},
    modeBar,
    topBlock,
    itemsBox,
    formGrid,
    E('div',{class:'trade-bottom'},runBox,logBox,statBox)));
}
function renderTradeSummaryOnly(el,rule,idx,isOneToMany,queueLen){
  const totalPer=computeItemTotalPerReceiver(rule);
  if(isOneToMany){
    el.replaceChildren(
      E('strong',{},`Mỗi acc nhận: ${fmt(totalPer)}`),
      queueLen>1?E('small',{class:'muted'},`Tổng cần (${queueLen} acc): ${fmt(totalPer*queueLen)}`):null);
  }else{
    const cnt=Math.max(0,Math.trunc(Number(rule.trade_count||0)));
    el.replaceChildren(
      E('strong',{},cnt>0?`Tối đa ${fmt(Math.max(0,Number(rule.qty_per_trade||0))*cnt)}/acc`:'Gom hết phần dư'));
  }
}

async function saveBootstrapConfig(nextCfg=S.bootstrapDraft){
  if(!nextCfg)return;
  S.bootstrapDraft=nextCfg;
  const res=await api('bootstrap/config',{method:'PUT',body:nextCfg});
  S.bootstrap=res.bootstrap;S.bootstrapDraft=clone(res.bootstrap.config);S.bootstrapDirty=false;
  renderBootstrap(true);
}
function pickBootstrapAccountsDialog(){
  const snapCfg=clone(S.bootstrapDraft||S.bootstrap?.config||{account_ids:[],post_auto:'None',action_delay_ms:350,zeno_ticket_id:1583});
  const tradeCfg=ensureTradeShape(S.tradeDraft||S.trade?.config);
  const senderId=tradeCfg.distribute.sender_id;
  const chosen=new Set(snapCfg.account_ids||[]);
  const list=E('div',{class:'dialog-form'});
  for(const acc of S.accounts){
    if(acc.id===senderId)continue;
    const cb=E('input',{type:'checkbox',checked:chosen.has(acc.id),onChange:e=>{e.target.checked?chosen.add(acc.id):chosen.delete(acc.id);}});
    list.append(E('label',{class:'check'},cb,`${acc.id} · ${acc.name} (${acc.online?'Online':'Offline'} · ${acc.map})`));
  }
  const ordered=()=>[...(snapCfg.account_ids||[]).filter(id=>chosen.has(id)),...[...chosen].filter(id=>!(snapCfg.account_ids||[]).includes(id))];
  list.append(E('div',{class:'dialog-actions'},E('button',{type:'button',onClick:()=>$('dialog').close()},'Hủy'),E('button',{type:'button',class:'primary',onClick:()=>perform(async()=>{const next=clone(S.bootstrapDraft||snapCfg);next.account_ids=ordered();S.bootstrapDirty=true;await saveBootstrapConfig(next);$('dialog').close();toast(`Đã chọn ${next.account_ids.length} acc để Tạo Acc Treo`);})},'Lưu danh sách')));
  openDialog('Chọn các Acc mới cần Tạo Acc Treo',list);
}
function renderBootstrap(force=false){
  const root=$('bootstrap-view');if(!root||root.hidden)return;
  if(!force && root.contains(document.activeElement) && ['INPUT','SELECT'].includes(document.activeElement.tagName))return;
  const b=S.bootstrap||{running:false,status:'Chưa chạy',sender_id:null,sender_map_zone:'--',active_trade_account:null,completed_count:0,failed_count:0,total_count:0,accounts:[],logs:[]};
  const cfg=S.bootstrapDraft||(b.config?clone(b.config):{account_ids:[],post_auto:'None',action_delay_ms:350,zeno_ticket_id:1583});
  S.bootstrapDraft=cfg;
  const locked=Boolean(b.running);
  const tradeCfg=ensureTradeShape(S.tradeDraft||S.trade?.config);
  const dist=tradeCfg.distribute;
  const senderId=b.sender_id||dist.sender_id;
  const senderAcc=senderId?S.accounts.find(a=>a.id===senderId):null;

  // Cột trái: Danh sách Acc treo & tiến độ Bước 1/2/3
  const rows=(cfg.account_ids||[]).map((id,idx)=>{
    const live=b.accounts?.find(r=>r.account_id===id);
    const acc=S.accounts.find(a=>a.id===id);
    const badgeInfo=bootstrapStepBadge(live?.step||'Pending');
    const isTrading=b.active_trade_account===id;
    const remove=()=>perform(async()=>{const next=clone(S.bootstrapDraft||cfg);next.account_ids.splice(idx,1);S.bootstrapDirty=true;await saveBootstrapConfig(next);});
    return E('div',{class:`bootstrap-acc-row${isTrading?' active':''}`},
      E('div',{},
        E('div',{},
          E('strong',{},`${idx+1}. ${id}`),
          E('span',{class:'muted'},` (${live?.char_name||acc?.name||id}) · `),
          E('span',{class:`badge ${badgeInfo.tone}`},badgeInfo.label)),
        E('div',{class:'bootstrap-acc-meta'},
          E('span',{class:`badge ${(live?.online??acc?.online)?'good':'neutral'}`},(live?.online??acc?.online)?'Online':'Offline'),
          E('small',{class:'muted'},live?.map_zone||acc?.map||'--'),
          live?E('small',{class:'muted'},`Cap 194: ${live.has_capsule?'Có':'Chưa'} · Vé Zeno: ${fmt(live.zeno_tickets)}`):null,
          live&&live.trade_target>0?E('small',{class:'muted'},`GD: ${live.trade_turn}/${live.trade_target}`):null),
        live?.detail?E('small',{class:'subtle-note'},live.detail):null),
      E('button',{type:'button',class:'danger-text',disabled:locked,onClick:remove},'✕'));
  });

  const leftCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},
      E('h3',{},`Acc cần Tạo Treo (${(cfg.account_ids||[]).length})`),
      E('div',{class:'action-row'},
        E('button',{disabled:locked||!S.checked.size,onClick:()=>perform(async()=>{const next=clone(S.bootstrapDraft||cfg);const ids=[...S.checked].filter(id=>id!==senderId);next.account_ids=[...new Set([...(next.account_ids||[]),...ids])];S.bootstrapDirty=true;await saveBootstrapConfig(next);toast(`Đã thêm ${ids.length} acc tick vào Tạo Acc Treo`);})},'Lấy các acc đã tick'),
        E('button',{disabled:locked,onClick:()=>pickBootstrapAccountsDialog()},'Chọn từ DS'))),
    E('div',{class:'trade-queue-list'},...(rows.length?rows:[E('p',{class:'subtle-note'},'Chưa chọn acc mới nào. Tick acc ở tab Tài khoản hoặc bấm "Chọn từ DS".')])));

  // Cột phải: Cấu hình phát đồ dùng chung từ Auto GD (1 -> Nhiều)
  const neededRows=computeDistributeNeeded(dist.items,(cfg.account_ids||[]).length);
  const rightCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},
      E('h3',{},'Cấu hình phát đồ (dùng chung 1 → Nhiều)'),
      E('button',{type:'button',disabled:locked,onClick:()=>perform(async()=>{
        const nextTrade=ensureTradeShape(clone(S.tradeDraft||S.trade?.config));
        if(nextTrade.mode!=='OneToMany'&&!S.trade?.running){nextTrade.mode='OneToMany';await saveTradeConfig(nextTrade);}
        setNav('trade');
      })},'Chỉnh ở Auto GD (1→Nhiều)')),
    senderId
      ?E('div',{class:'trade-queue-row active'},
        E('div',{},
          E('strong',{},`Acc gửi: ${senderId}`),
          E('span',{class:'muted'},` (${senderAcc?.name||senderId})`),
          E('div',{class:'muted'},`${senderAcc?.online?'Online':'Offline'} · Map bay tới: ${b.sender_map_zone!=='--'?b.sender_map_zone:(senderAcc?.map||'--')}`)))
      :E('p',{class:'subtle-note'},'Chưa chọn 1 Acc gửi đồ. Bấm "Chỉnh ở Auto GD (1→Nhiều)" để chọn Acc gửi và vật phẩm.'),
    E('div',{class:'trade-queue-list'},
      ...dist.items.map((r,i)=>E('div',{class:'trade-queue-row'},
        E('div',{},E('strong',{},`Item ${r.item_id}`),E('span',{class:'muted'},` · ${fmt(r.qty_per_trade)} × ${r.trade_count} lần`)),
        E('div',{},E('strong',{},`Mỗi acc: ${fmt(neededRows[i]?.per_receiver||0)}`),E('small',{class:'muted'},` (Tổng: ${fmt(neededRows[i]?.total_needed||0)})`))))));

  // Khối giữa: Cấu hình Tạo Acc Treo
  const postAutoSel=E('select',{disabled:locked,onChange:e=>{cfg.post_auto=e.target.value;S.bootstrapDirty=true;}},
    ...BOOTSTRAP_POST_AUTOS.map(([val,label])=>E('option',{value:val,selected:(cfg.post_auto||'None')===val},label)));
  const bNumInput=(key,min,max)=>E('input',{type:'number',min,max,step:1,disabled:locked,value:cfg[key],onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){cfg[key]=Math.trunc(v);S.bootstrapDirty=true;}}});
  const formGrid=E('div',{class:'trade-form-grid'},
    E('label',{class:'field'},E('span',{},'Tự bật Auto sau khi đổi Zeno xong'),postAutoSel,E('small',{},'Mặc định: Không (chỉ dừng & báo hoàn tất)')),
    E('label',{class:'field'},E('span',{},'ID Vé Zeno (đổi hết tại Thần Mèo 18)'),bNumInput('zeno_ticket_id',1,32767)),
    E('label',{class:'field'},E('span',{},'Delay thao tác NPC/Shop (ms)'),bNumInput('action_delay_ms',100,10000)));

  const validateBootstrapInputs=()=>{
    for(const inp of root.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };

  // Khối dưới: Điều khiển | Log | Thống kê
  const runBox=E('div',{class:'trade-run-box'},
    E('button',{class:`trade-run-btn ${locked?'danger':'primary'}`,onClick:()=>perform(async()=>{
      if(locked){const res=await api('bootstrap/stop',{method:'POST'});S.bootstrap=res.bootstrap;toast('Đã dừng Tạo Acc Treo');renderBootstrap(true);}
      else{
        if(!validateBootstrapInputs())return;
        try{await saveBootstrapConfig(S.bootstrapDraft);const res=await api('bootstrap/start',{method:'POST'});S.bootstrap=res.bootstrap;toast('Đã bắt đầu Tạo Acc Treo');renderBootstrap(true);}
        catch(err){await loadWorld();renderBootstrap(true);throw err;}
      }
    })},locked?'Dừng Tạo Acc Treo':'Chạy Tạo Acc Treo'),
    E('button',{disabled:locked||!S.bootstrapDirty,onClick:()=>perform(async()=>{if(!validateBootstrapInputs())return;await saveBootstrapConfig();toast('Đã lưu cấu hình Tạo Acc Treo');})},'Lưu cấu hình'),
    E('p',{class:'subtle-note'},b.status||'Chưa chạy'));

  const logBox=E('div',{class:'trade-log-box'},
    E('div',{class:'trade-col-head'},E('strong',{},'Log Tạo Acc Treo'),E('span',{class:`badge ${b.running?'good':'wait'}`},b.running?(b.active_trade_account?`Đang GD: ${b.active_trade_account}`:'Đang xử lý song song'):'Chưa chạy')),
    ...(b.logs?.length?b.logs.slice().reverse().map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message)):[E('p',{class:'subtle-note'},'Log Tạo Acc Treo sẽ hiện tại đây khi chạy.')]));

  const statBox=E('div',{class:'trade-stat-box'},
    E('h3',{class:'section-heading'},'Tiến độ'),
    E('div',{class:'trade-stat-big'},`${b.completed_count}/${b.total_count} xong`),
    E('p',{class:'subtle-note'},`Lỗi: ${b.failed_count} acc`),
    E('p',{class:'subtle-note'},`Luồng: Nhà→Làng mua 194 → GD ${senderId||'--'} → Đảo Kamê đổi hết ${cfg.zeno_ticket_id}`));

  updateTradeView(root,E('div',{},
    E('div',{class:'trade-top'},leftCol,rightCol),
    formGrid,
    E('div',{class:'trade-bottom'},runBox,logBox,statBox)));
}

const BOSS_HUNT_MODES={
  sanboss:{
    navKey:'sanboss',viewId:'sanboss-view',kind:'AutoSanBoss',cfgKey:'auto_san_boss',p:'sb',
    title:'Auto Săn Boss',configTitle:'Cấu hình Auto Săn Boss',
    startLabel:'Chạy Auto Săn Boss',stopLabel:'Dừng Săn Boss',logTitle:'Log Săn Boss',statTitle:'Thống kê Săn Boss',
    runHint:'Khi bấm Chạy sẽ tự lưu cấu hình nháp đang chỉnh. Chết/kẹt tự cứu và nối lại tiếp tục Săn Boss.',
    activeFn:isSanBossActive,showPhapTac:true,showNoelFilter:false,showFollowOnly:false,
  },
  sannoel:{
    navKey:'sannoel',viewId:'sannoel-view',kind:'AutoSanQuaNoel',cfgKey:'auto_san_qua_noel',p:'sn',
    title:'Auto Săn Quà Noel',configTitle:'Cấu hình Auto Săn Quà Noel',
    startLabel:'Chạy Săn Quà Noel',stopLabel:'Dừng Săn Quà Noel',logTitle:'Log Săn Quà Noel',statTitle:'Thống kê Săn Quà Noel',
    runHint:'Danh sách boss riêng biệt. Ưu tiên nhặt quà ngay đúng khu boss (cộng bù quá dame & lúc phạt 5s).',
    activeFn:isSanQuaNoelActive,showPhapTac:false,showNoelFilter:true,showFollowOnly:false,
  },
  sanvankhi:{
    navKey:'sanvankhi',viewId:'sanvankhi-view',kind:'AutoSanVanKhi',cfgKey:'auto_san_van_khi',p:'svk',
    title:'Auto Săn Vận Khí',configTitle:'Cấu hình Auto Săn Vận Khí',
    startLabel:'Chạy Săn Vận Khí',stopLabel:'Dừng Săn Vận Khí',logTitle:'Log Săn Vận Khí',statTitle:'Thống kê Săn Vận Khí',
    runHint:'Danh sách boss riêng biệt. Bật "Chỉ tele theo" để bám theo boss không đánh & tự nhặt đồ rơi.',
    activeFn:isSanVanKhiActive,showPhapTac:false,showNoelFilter:false,showFollowOnly:true,
  },
};
function markSanBossDirty(prefix='sb'){
  S.dirty=true;
  const note=$(`${prefix}-dirty-note`);
  if(note){note.textContent='Có thay đổi chưa lưu';note.className='dirty-note is-dirty';}
}
function sanBossPickerSignature(detail,cfg){
  return [
    detail.account_id,
    S.sanBossDomMode||'',
    S.sanBossTab,
    S.sanBossSearch,
    (detail.boss_list_normal||[]).map(e=>`${e.name}:${e.info}:${e.info2}`).join(';'),
    (detail.boss_list_vip||[]).map(e=>`${e.name}:${e.info}:${e.info2}`).join(';'),
    (detail.skills||[]).map(s=>`${s.template_id}:${s.point}`).join(';'),
    JSON.stringify(cfg.selected_bosses_normal||[]),
    JSON.stringify(cfg.selected_bosses_vip||[]),
    JSON.stringify(cfg.selected_skill_ids||[]),
  ].join('|');
}
function sanBossLogSignature(detail){
  const logs=detail.logs||[], last=logs[logs.length-1];
  return `${logs.length}|${last?.time||''}|${last?.message||''}`;
}
function updateSanBossTabBadges(cfg,p='sb'){
  const bN=$(`${p}-tab-normal`),bV=$(`${p}-tab-vip`),bS=$(`${p}-tab-skills`);
  if(bN)bN.textContent=`Boss thường 1296 (${(cfg.selected_bosses_normal||[]).length})`;
  if(bV)bV.textContent=`Boss VIP 1728 (${(cfg.selected_bosses_vip||[]).length})`;
  if(bS){
    const n=(cfg.selected_skill_ids||[]).length;
    bS.textContent=`Skill đánh Boss (${n?n:'Tự động'})`;
  }
}
function pickNoelBagItemsDialog(detail,cfg,onUpdated){
  const grouped=groupBagConsumables(detail);
  const wrap=E('div',{class:'dialog-form'});
  if(!grouped.length){
    wrap.append(E('p',{class:'subtle-note'},'Hành trang trống hoặc chưa kết nối Online.'));
  }else{
    for(const item of grouped){
      const selected=(cfg.noel_item_ids||[]).map(Number).includes(item.template_id);
      const cb=E('input',{type:'checkbox',checked:selected,onChange:e=>{
        cfg.noel_item_ids=toggleNoelItemId(cfg.noel_item_ids,item.template_id,e.target.checked);
        cfg.noel_auto_pick_all=cfg.noel_item_ids.length===0;
        onUpdated();
      }});
      wrap.append(E('label',{class:'field checkbox'},cb,E('span',{},`[${item.template_id}] ${item.name} (x${fmt(item.total_quantity)})`)));
    }
  }
  const done=E('button',{class:'primary',type:'button',onClick:()=>finishDialog(true)},'Xong');
  openDialog('Chọn vật phẩm quà từ hành trang',E('div',{},wrap,E('div',{class:'action-row mt-xs'},done)));
}
function renderSanBossPickerRows(detail,cfg,p='sb'){
  const listEl=$(`${p}-picker-list`);if(!listEl)return;
  const prevScroll=listEl.scrollTop;
  if(S.sanBossTab==='skills'){
    const skills=(detail.skills||[]).filter(isAttackSkill);
    const chosen=new Set((cfg.selected_skill_ids||[]).map(Number));
    if(!skills.length){
      listEl.replaceChildren(E('p',{class:'subtle-note'},'Chưa có dữ liệu skill (kết nối Online rồi bấm "Tải DS Skill từ Server").'));
    }else{
      listEl.replaceChildren(...skills.map(sk=>{
        const cb=E('input',{type:'checkbox',checked:chosen.has(sk.template_id),onChange:e=>{
          cfg.selected_skill_ids=toggleSkillId(cfg.selected_skill_ids,sk.template_id,e.target.checked);
          markSanBossDirty(p);updateSanBossTabBadges(cfg,p);
          S.sanBossPickerSig=sanBossPickerSignature(detail,cfg);
        }});
        return E('div',{class:'sanboss-picker-row'},
          E('label',{},cb,E('span',{},`${sk.name} (ID ${sk.template_id} | Lv.${sk.point} | MP: ${sk.mana_use} | CD: ${sk.cool_down}ms)`)));
      }));
    }
  }else{
    const isVip=S.sanBossTab==='vip';
    const live=isVip?(detail.boss_list_vip||[]):(detail.boss_list_normal||[]);
    const selected=isVip?(cfg.selected_bosses_vip||[]):(cfg.selected_bosses_normal||[]);
    const rows=mergeBossRows(live,selected,S.sanBossSearch);
    const btnAll=$(`${p}-btn-select-all`),btnClear=$(`${p}-btn-clear-all`);
    if(btnAll)btnAll.disabled=!live.length;
    if(btnClear)btnClear.disabled=!selected.length;
    if(!rows.length){
      listEl.replaceChildren(E('p',{class:'subtle-note'},'Chưa có danh sách boss. Kết nối Online rồi bấm "Tải DS Boss" hoặc nhập tên thủ công.'));
    }else{
      listEl.replaceChildren(...rows.map(row=>{
        const cb=E('input',{type:'checkbox',checked:row.selected,onChange:e=>{
          if(isVip)cfg.selected_bosses_vip=toggleBossName(cfg.selected_bosses_vip,row.name,e.target.checked);
          else cfg.selected_bosses_normal=toggleBossName(cfg.selected_bosses_normal,row.name,e.target.checked);
          markSanBossDirty(p);updateSanBossTabBadges(cfg,p);
          if($(`${p}-btn-clear-all`))$(`${p}-btn-clear-all`).disabled=!(isVip?cfg.selected_bosses_vip:cfg.selected_bosses_normal).length;
          S.sanBossPickerSig=sanBossPickerSignature(detail,cfg);
        }});
        const statusEl=row.live
          ?E('span',{class:row.alive?'sanboss-boss-live':'sanboss-boss-dead'},row.info2?`${row.info} • ${row.info2}`:row.info)
          :E('span',{class:'sanboss-boss-saved'},'(Đã lưu)');
        return E('div',{class:'sanboss-picker-row'},E('label',{},cb,E('span',{},row.name)),statusEl);
      }));
    }
  }
  listEl.scrollTop=prevScroll;
  S.sanBossPickerSig=sanBossPickerSignature(detail,cfg);
}
function updateSanBossLiveSections(detail,cfg,mode=BOSS_HUNT_MODES.sanboss){
  const p=mode.p;
  const sel=$(`${p}-account-select`);
  if(sel){
    for(const opt of sel.options){
      const acc=S.accounts.find(a=>a.id===opt.value);
      if(acc)opt.textContent=`${acc.id} · ${acc.name===acc.id?acc.username:acc.name} (${acc.online?'Online':'Offline'} · Hạ: ${fmt(acc.san_boss_killed||0)})`;
    }
    if(sel.value!==detail.account_id)sel.value=detail.account_id;
  }
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const meta=$(`${p}-live-header`);
  if(meta){
    const mapText=detail.map_name?`${detail.map_name} · Khu ${detail.zone_id}`:'Chưa vào map';
    const restartEl=detail.auto_restart_remaining_secs!=null?E('span',{class:'badge wait'},`Khôi phục sau ${detail.auto_restart_remaining_secs}s (${detail.auto_restart_attempts}/2)`):null;
    const discBadge=detail.auto_disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}`):null;
    meta.replaceChildren(row?badge(row):'',E('span',{},`${detail.server} · ${detail.char_name||detail.username}`),E('span',{},mapText),E('span',{class:'hp-text'},`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`),restartEl,discBadge);
  }
  const active=mode.activeFn(detail.auto_status);
  const online=detail.connection==='Online';
  const startBtn=$(`${p}-start-btn`),stopBtn=$(`${p}-stop-btn`);
  if(startBtn&&stopBtn){
    startBtn.hidden=active;stopBtn.hidden=!active;
    startBtn.disabled=!online;
  }
  for(const [id,needOnline] of [[`${p}-btn-scan-normal`,true],[`${p}-btn-scan-vip`,true],[`${p}-btn-scan-skills`,true]]){
    const btn=$(id);if(btn)btn.disabled=!online&&needOnline;
  }
  const stats=detail.san_boss_stats||{killed_count:0,ks_count:0,skipped_count:0,active_skip_count:0,active_boss_name:'',damage_elapsed_ms:0,state_label:'',picked_item_count:0,reroll_attempt_count:0,total_reroll_count:0,reported_boss_count:0,last_synced_hint:''};
  const stEl=$(`${p}-status-text`);
  if(stEl)stEl.textContent=`TT: ${active?(stats.state_label||autoLabel(detail.auto_status)):(autoLabel(detail.auto_status)||'Sẵn sàng')}`;
  const killedNum=Number(stats.killed_count||0),ksNum=Number(stats.ks_count||0),totalEnc=killedNum+ksNum;
  const killedEl=$(`${p}-killed`);if(killedEl)killedEl.textContent=`Đã hạ (của mình): ${fmt(killedNum)}${totalEnc>0?` (${Math.round(killedNum*100/totalEnc)}%)`:''}`;
  const pickedEl=$(`${p}-picked`);if(pickedEl)pickedEl.textContent=fmt(stats.picked_item_count||0);
  const rerollEl=$(`${p}-reroll`);if(rerollEl)rerollEl.textContent=`${fmt(stats.reroll_attempt_count||0)}/${cfg.max_reroll_attempts??25} (Tổng: ${fmt(stats.total_reroll_count||0)})`;
  const syncEl=$(`${p}-sync-hint`);
  if(syncEl){
    const role=Number(cfg.multi_acc_role||0);
    if(role===0)syncEl.textContent='Độc lập';
    else if(role===1)syncEl.textContent=`Báo: ${fmt(stats.reported_boss_count||0)}${stats.last_synced_hint?` · ${stats.last_synced_hint}`:''}`;
    else syncEl.textContent=stats.last_synced_hint||`Nhóm #${cfg.multi_acc_group??1}`;
  }
  const ksEl=$(`${p}-ks`);if(ksEl)ksEl.textContent=fmt(ksNum);
  const skippedEl=$(`${p}-skipped`);if(skippedEl)skippedEl.textContent=cfg.fight_until_boss_dead?`${fmt(stats.skipped_count)} (đang tắt — đánh tới chết)`:`${fmt(stats.skipped_count)} (>${cfg.boss_damage_timeout_sec}s)`;
  const activeSkipEl=$(`${p}-active-skip`);if(activeSkipEl)activeSkipEl.textContent=fmt(stats.active_skip_count);
  const targetEl=$(`${p}-target`);if(targetEl)targetEl.textContent=stats.active_boss_name||'Chưa có';
  const dmgEl=$(`${p}-damage-time`);if(dmgEl)dmgEl.textContent=(mode.showFollowOnly&&cfg.follow_only_no_attack)?'Chỉ tele theo':(stats.damage_elapsed_ms>0?(cfg.fight_until_boss_dead?`${(stats.damage_elapsed_ms/1000).toFixed(1)}s (tới chết)`:`${(stats.damage_elapsed_ms/1000).toFixed(1)}s / ${cfg.boss_damage_timeout_sec}s`):'—');
  const cntN=bagItemCount(detail,ITEM_BOSS_DETECTOR_NORMAL),cntV=bagItemCount(detail,ITEM_BOSS_DETECTOR_VIP);
  const detN=$(`${p}-det-normal`),detV=$(`${p}-det-vip`);
  if(detN)detN.textContent=cntN>0?`Có (${fmt(cntN)})`:'Hết';
  if(detV)detV.textContent=cntV>0?`Có (${fmt(cntV)})`:'Hết';
  if(mode.showPhapTac){
    const ptOrbs=$(`${p}-pt-orbs`),ptProg=$(`${p}-pt-progress`),ptDone=$(`${p}-pt-done`),ptState=$(`${p}-pt-state`);
    const orbsOwned=active?(stats.phap_tac_types_owned??countPhapTacTypes(detail)):countPhapTacTypes(detail);
    if(ptOrbs)ptOrbs.textContent=`${orbsOwned} / 18 loại`;
    if(ptProg)ptProg.textContent=stats.phap_tac_progress_pct!=null?`${stats.phap_tac_progress_pct}% / 100%`:'—';
    if(ptDone)ptDone.textContent=`${fmt(stats.phap_tac_done_count||0)} lần`;
    if(ptState)ptState.textContent=active?(stats.phap_tac_state_label||'Đang gom'):(cfg.auto_linh_hoi_phap_tac?'Đang bật (chờ chạy)':'Đang tắt');
  }
  const discEl=$(`${p}-disc-countdown`);
  if(discEl){
    if(!S.draft?.auto_disconnect_hours_enabled)discEl.textContent='Đang tắt';
    else if(detail.auto_disconnect_remaining_secs!=null)discEl.textContent=`Còn ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}${detail.auto_disconnect_at_label?` (${detail.auto_disconnect_at_label})`:''}`;
    else discEl.textContent='Đang bật · đợi kết nối';
  }
  const qTitle=$(`${p}-queue-title`);
  if(qTitle)qTitle.textContent=`Hàng đợi Boss (15s · bay khi ≤${cfg.boss_teleport_lead_ms??1000}ms)`;
  const q=stats.boss_queue||[];
  const qCount=$(`${p}-queue-count`);
  if(qCount)qCount.textContent=q.length?`${q.length} boss`:'Trống';
  const qList=$(`${p}-queue-list`);
  if(qList){
    qList.replaceChildren(...(q.length
      ?q.map(b=>E('div',{class:'sanboss-queue-item',title:b.info||''},
        E('strong',{},b.name),
        E('span',{class:'muted'},b.is_vip?'VIP 1728':'1296'),
        E('span',{class:`sanboss-queue-pill ${b.ready?'ready':'wait'}`},b.ready?(b.remaining_secs>0?'Sẵn sàng (bay sớm)':'Sẵn sàng'):`Chờ ${b.remaining_secs}s`)))
      :[E('p',{class:'subtle-note m-0'},'Chưa có boss đang chọn nào trong hàng đợi.')]));
  }

  const logScroll=$(`${p}-log-scroll`);
  const nextLogSig=sanBossLogSignature(detail);
  if(logScroll && nextLogSig!==S.sanBossLogSig){
    const prevTop=logScroll.scrollTop;
    const logs=detail.logs||[];
    logScroll.replaceChildren(...(logs.length
      ?logs.map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message))
      :[E('p',{class:'subtle-note'},`Log ${mode.title} sẽ xuất hiện tại đây khi kết nối hoặc chạy Auto.`)]));
    if(S.sanBossLogFollow)logScroll.scrollTop=logScroll.scrollHeight;
    else logScroll.scrollTop=prevTop;
    S.sanBossLogSig=nextLogSig;
  }
  const nextPickerSig=sanBossPickerSignature(detail,cfg);
  if(nextPickerSig!==S.sanBossPickerSig && !$(`${p}-picker-list`)?.contains(document.activeElement)){
    updateSanBossTabBadges(cfg,p);
    renderSanBossPickerRows(detail,cfg,p);
  }
}
function renderSanBoss(force=false){
  renderBossHunt('sanboss',force);
}
function renderBossHunt(navKey='sanboss',force=false){
  const mode=BOSS_HUNT_MODES[navKey]||BOSS_HUNT_MODES.sanboss;
  const p=mode.p;
  const root=$(mode.viewId);if(!root||root.hidden)return;
  if(!S.accounts.length){
    S.sanBossDomAcc=null;S.sanBossDomMode=null;
    root.replaceChildren(E('div',{class:'empty-state'},E('div',{class:'empty-symbol'},'⚔'),E('h3',{},`Chưa có tài khoản để ${mode.title}`),E('p',{},`Thêm tài khoản game ở tab Tài khoản trước khi cấu hình ${mode.title}.`),E('button',{class:'primary',onClick:()=>accountDialog()},'＋ Thêm tài khoản')));
    return;
  }
  const detail=S.detail;
  if(!detail){
    S.sanBossDomAcc=null;S.sanBossDomMode=null;
    const pick=selectOptions(S.accounts.map(a=>[a.id,`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'})`]),S.selected||S.accounts[0].id);
    listen(pick,'change',()=>perform(()=>selectAccount(pick.value),'select'));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value),'select')},'Tải dữ liệu acc'))));
    return;
  }
  ensureDraft(detail);
  const cfg=(S.draft[mode.cfgKey]??={});
  if(!force && S.sanBossDomMode===mode.navKey && S.sanBossDomAcc===detail.account_id && S.sanBossDomTab===S.sanBossTab && $(`${p}-log-scroll`)){
    updateSanBossLiveSections(detail,cfg,mode);
    return;
  }
  S.sanBossDomMode=mode.navKey;
  S.sanBossDomAcc=detail.account_id;
  S.sanBossDomTab=S.sanBossTab;
  S.sanBossLogSig='';

  const accSelect=E('select',{id:`${p}-account-select`,'aria-label':`Chọn tài khoản ${mode.title}`,onChange:e=>perform(()=>selectAccount(e.target.value),'select')},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Hạ: ${fmt(a.san_boss_killed||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:`${p}-live-header`,class:'sanboss-live-meta'})),
    E('div',{class:'action-row m-0'},
      E('button',{class:'accent-text',onClick:()=>command('connect',[detail.account_id])},'Kết nối'),
      E('button',{onClick:()=>command('disconnect',[detail.account_id])},'Ngắt'),
      E('button',{onClick:()=>command('revive',[detail.account_id])},'Hồi sinh'),
      E('button',{onClick:()=>command('return_home',[detail.account_id])},'Về nhà')));

  const configCol=E('div',{class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},mode.configTitle),E('span',{id:`${p}-dirty-note`,class:`dirty-note ${S.dirty?'is-dirty':'is-synced'}`},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
  const sbBool=(key,label)=>{
    const cb=E('input',{type:'checkbox',checked:Boolean(cfg[key]),onChange:e=>{cfg[key]=e.target.checked;markSanBossDirty(p);}});
    return E('label',{class:'field checkbox'},cb,E('span',{},label));
  };
  const sbNum=(key,label,min,max)=>{
    const input=E('input',{type:'number',min,max,step:1,required:true,value:cfg[key],'aria-label':label});
    const sync=()=>{input.setCustomValidity('');if(!input.checkValidity())return;try{cfg[key]=parseField(input.value,'number');markSanBossDirty(p);}catch(err){input.setCustomValidity(err.message);}};
    input.addEventListener('input',sync);input.addEventListener('change',sync);
    return E('label',{class:'field'},E('span',{},label),input);
  };
  if(cfg.fight_until_boss_dead===undefined)cfg.fight_until_boss_dead=false;
  if(cfg.pick_while_fighting===undefined)cfg.pick_while_fighting=false;
  if(cfg.auto_attack_ak===undefined)cfg.auto_attack_ak=false;
  if(cfg.attack_after_pk_delay_ms===undefined)cfg.attack_after_pk_delay_ms=0;
  if(cfg.pause_on_early_attack_penalty===undefined)cfg.pause_on_early_attack_penalty=true;
  if(cfg.early_attack_penalty_wait_ms===undefined)cfg.early_attack_penalty_wait_ms=5100;
  if(cfg.fast_hunt_mode===undefined)cfg.fast_hunt_mode=true;
  if(cfg.boss_teleport_lead_ms===undefined)cfg.boss_teleport_lead_ms=1000;
  if(cfg.auto_linh_hoi_phap_tac===undefined)cfg.auto_linh_hoi_phap_tac=false;
  if(cfg.linh_hoi_discard_types_count===undefined)cfg.linh_hoi_discard_types_count=3;
  if(cfg.linh_hoi_min_keep_per_item===undefined)cfg.linh_hoi_min_keep_per_item=2;
  if(cfg.linh_hoi_ruby_box_use_qty===undefined)cfg.linh_hoi_ruby_box_use_qty=25000;
  if(cfg.noel_auto_pick_all===undefined)cfg.noel_auto_pick_all=true;
  if(!Array.isArray(cfg.noel_item_ids))cfg.noel_item_ids=[];
  if(cfg.follow_only_no_attack===undefined)cfg.follow_only_no_attack=mode.showFollowOnly;
  if(cfg.detector_reroll===undefined)cfg.detector_reroll=true;
  if(cfg.reroll_check_delay_ms===undefined)cfg.reroll_check_delay_ms=400;
  if(cfg.max_reroll_attempts===undefined)cfg.max_reroll_attempts=25;
  if(cfg.multi_acc_role===undefined)cfg.multi_acc_role=0;
  if(cfg.multi_acc_group===undefined)cfg.multi_acc_group=1;

  const timeoutField=sbNum('boss_damage_timeout_sec','Quá dame (giây)',1,999999);
  const timeoutInput=timeoutField.querySelector('input');
  if(timeoutInput)timeoutInput.id=`${p}-damage-timeout`;
  const fightUntilDeadCheck=E('input',{type:'checkbox',checked:Boolean(cfg.fight_until_boss_dead),onChange:e=>{
    cfg.fight_until_boss_dead=e.target.checked;
    if(timeoutInput && e.target.checked && !timeoutInput.checkValidity()){
      timeoutInput.value=cfg.boss_damage_timeout_sec;
      timeoutInput.setCustomValidity('');
    }
    markSanBossDirty(p);
    updateSanBossLiveSections(detail,cfg,mode);
  }});
  if(mode.showFollowOnly){
    const followCheck=E('input',{id:`${p}-follow-only`,type:'checkbox',checked:Boolean(cfg.follow_only_no_attack),onChange:e=>{
      cfg.follow_only_no_attack=e.target.checked;
      markSanBossDirty(p);
      updateSanBossLiveSections(detail,cfg,mode);
    }});
    configCol.append(E('div',{class:'sanboss-phaptac-card'},
      E('div',{class:'sanboss-phaptac-head'},
        E('h4',{},'Chế độ Vận Khí'),
        E('label',{class:'field checkbox m-0'},followCheck,E('span',{},'Chỉ tele theo (không gây dame)'))),
      E('p',{class:'subtle-note m-0'},'Khi bật: bám theo tọa độ boss liên tục, bỏ qua timeout quá dame và tự nhặt đồ rơi (nếu bật Nhặt đồ).')));
  }
  configCol.append(
    E('div',{class:'sanboss-check-grid'},sbBool('use_detector_normal','Dùng máy dò Boss thường (1296)'),sbBool('use_detector_vip','Dùng máy dò Boss VIP (1728)')),
    E('div',{class:'sanboss-num-grid'},
      sbNum('delay_switch_boss_ms','Delay đổi boss (ms)',50,30000),
      timeoutField,
      sbNum('boss_teleport_lead_ms','Bay trước hết 15s (ms)',0,15000),
      sbNum('attack_after_pk_delay_ms','Delay sau mở PK (ms)',0,5000),
      sbNum('early_attack_penalty_wait_ms','Chờ phạt đánh sớm (ms)',500,30000),
      sbNum('home_rescan_delay_ms','Quét lại tại nhà (ms)',200,60000),
      sbNum('eat_pean_percent','Ăn đậu HP/KI (%)',5,95)),
    E('div',{class:'sanboss-check-grid'},
      E('label',{class:'field checkbox'},fightUntilDeadCheck,E('span',{},'Đánh đến khi boss chết mới chuyển')),
      sbBool('auto_attack_ak','Đánh sớm trước khi mở PK (AK cũ)'),
      sbBool('pause_on_early_attack_penalty','Tự ngừng đánh khi bị báo đánh sớm'),
      sbBool('fast_hunt_mode','Cơ chế săn boss mới (tối ưu tốc độ)'),
      sbBool('auto_pick','Nhặt đồ boss rơi'),
      sbBool('pick_while_fighting','Vừa đánh vừa nhặt đồ (nhặt nhanh)'),
      sbBool('verify_loot_pickup','Xác minh nhặt sạch đồ'),
      sbBool('auto_eat_pean','Ăn đậu & thu hoạch đậu'),
      sbBool('tan_sat_nguoi','Tàn sát người trong map'),
      sbBool('hide_detector_ui','Ẩn UI máy dò Boss'),
      sbBool('go_home_when_empty','Về nhà khi hết boss'),
      sbBool('return_home_on_dead','Về nhà khi chết'),
      sbBool('revive_in_place_on_dead','Hồi sinh tại chỗ')));

  if(mode.showNoelFilter){
    const allCb=E('input',{id:`${p}-noel-all`,type:'checkbox',checked:Boolean(cfg.noel_auto_pick_all),onChange:e=>{
      cfg.noel_auto_pick_all=e.target.checked;
      markSanBossDirty(p);
    }});
    const idInput=E('input',{id:`${p}-noel-ids`,type:'text',value:(cfg.noel_item_ids||[]).join(', '),placeholder:'Trống = tất cả (vd: 533, 648)','aria-label':'Danh sách ID quà Noel'});
    const syncNoelIds=()=>{
      idInput.setCustomValidity('');
      try{
        const ids=parseNoelItemIds(idInput.value);
        cfg.noel_item_ids=ids;
        cfg.noel_auto_pick_all=ids.length===0;
        allCb.checked=cfg.noel_auto_pick_all;
        markSanBossDirty(p);
      }catch(err){idInput.setCustomValidity(err.message);}
    };
    idInput.addEventListener('change',syncNoelIds);
    const refreshFilterUi=()=>{
      idInput.value=(cfg.noel_item_ids||[]).join(', ');
      idInput.setCustomValidity('');
      allCb.checked=Boolean(cfg.noel_auto_pick_all);
      markSanBossDirty(p);
    };
    configCol.append(E('div',{class:'sanboss-phaptac-card'},
      E('div',{class:'sanboss-phaptac-head'},
        E('h4',{},'Lọc quà Noel ưu tiên nhặt'),
        E('label',{class:'field checkbox m-0'},allCb,E('span',{},'Tự động nhặt TẤT CẢ đồ'))),
      E('div',{class:'sanboss-picker-bar'},
        idInput,
        E('button',{type:'button',onClick:()=>pickNoelBagItemsDialog(detail,cfg,refreshFilterUi)},'Chọn từ hành trang'),
        E('button',{type:'button',onClick:()=>{cfg.noel_item_ids=[];cfg.noel_auto_pick_all=true;refreshFilterUi();}},'Xóa DS')),
      E('p',{class:'subtle-note m-0'},'Để trống hoặc bật Tự động = nhặt mọi vật phẩm rơi ngay khi ở đúng khu boss mục tiêu.')));
  }

  const validateSanBossInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applySanBoss=async ids=>{
    flushActiveInput();
    if(!validateSanBossInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:normalizeSettings(S.draft,S.defaults)}});
    await refreshMeta();await loadWorld();
    syncDraftFromWorld({clearDirty:true});
    toast(`Đã lưu cấu hình ${mode.title} cho ${ids.length} tài khoản`);
  };
  const discHoursCheck=E('input',{type:'checkbox',checked:Boolean(S.draft.auto_disconnect_hours_enabled),onChange:e=>{S.draft.auto_disconnect_hours_enabled=e.target.checked;markSanBossDirty(p);updateSanBossLiveSections(detail,cfg,mode);}});
  const discHoursInput=E('input',{type:'text',class:'sanboss-disc-hours',value:minutesToHoursText(S.draft.auto_disconnect_minutes??300),placeholder:'5','aria-label':'Số giờ online tự ngắt kết nối'});
  const syncSbHours=()=>{
    discHoursInput.setCustomValidity('');
    try{S.draft.auto_disconnect_minutes=hoursToMinutes(discHoursInput.value);markSanBossDirty(p);}
    catch(err){discHoursInput.setCustomValidity(err.message);}
  };
  discHoursInput.addEventListener('input',syncSbHours);discHoursInput.addEventListener('change',syncSbHours);
  const skipHaoTaiCheck=E('input',{id:`${p}-skip-hao-tai`,type:'checkbox',disabled:Boolean(S.draft.disconnect_on_hao_tai),checked:!S.draft.disconnect_on_hao_tai&&Boolean(cfg.skip_hao_tai),onChange:e=>{cfg.skip_hao_tai=e.target.checked;markSanBossDirty(p);}});
  const discHaoTaiCheck=E('input',{type:'checkbox',checked:Boolean(S.draft.disconnect_on_hao_tai),onChange:e=>{
    toggleDisconnectOnHaoTai(S.draft,e.target.checked);
    skipHaoTaiCheck.disabled=e.target.checked;
    if(e.target.checked)skipHaoTaiCheck.checked=false;
    markSanBossDirty(p);
  }});
  const roleSelect=E('select',{id:`${p}-multi-role`,'aria-label':'Chế độ đa tài khoản',onChange:e=>{
    cfg.multi_acc_role=Number(e.target.value)||0;
    markSanBossDirty(p);
    updateSanBossLiveSections(detail,cfg,mode);
  }},
    E('option',{value:'0',selected:Number(cfg.multi_acc_role)===0},'Độc lập'),
    E('option',{value:'1',selected:Number(cfg.multi_acc_role)===1},'Trinh sát (dò & báo khu)'),
    E('option',{value:'2',selected:Number(cfg.multi_acc_role)===2},'Săn chính (nhảy khu team)'),
    E('option',{value:'3',selected:Number(cfg.multi_acc_role)===3},'Đồng đội (nhảy khu team)'));
  const rerollDelayField=sbNum('reroll_check_delay_ms','Chờ check khu sau tele (ms)',50,3000);
  const rerollDelayInput=rerollDelayField.querySelector('input');
  if(rerollDelayInput){rerollDelayInput.id=`${p}-reroll-delay`;rerollDelayInput.step=10;}
  const maxRerollField=sbNum('max_reroll_attempts','Số lần dò lại tối đa / boss',1,100);
  const maxRerollInput=maxRerollField.querySelector('input');
  if(maxRerollInput)maxRerollInput.id=`${p}-max-reroll`;
  const multiGroupField=sbNum('multi_acc_group','Nhóm đa acc (1–9)',1,9);
  const multiGroupInput=multiGroupField.querySelector('input');
  if(multiGroupInput)multiGroupInput.id=`${p}-multi-group`;
  configCol.append(E('div',{class:'sanboss-phaptac-card'},
    E('div',{class:'sanboss-phaptac-head'},
      E('h4',{},'Dò lại khu (Spam máy dò) & Đa tài khoản'),
      sbBool('detector_reroll','Dò lại khu (spam máy dò liên tục)')),
    E('div',{class:'sanboss-num-grid'},
      rerollDelayField,
      maxRerollField,
      E('label',{class:'field'},E('span',{},'Chế độ đa tài khoản'),roleSelect),
      multiGroupField),
    E('p',{class:'subtle-note m-0'},'Khi tele tới map chưa thấy boss: tự bấm lại máy dò để roll khu ngẫu nhiên (từ 50ms). Chế độ Trinh sát báo tọa độ qua RAM cho Săn chính / Đồng đội cùng nhóm nhảy khu.')));

  if(mode.showPhapTac){
    configCol.append(
      E('div',{class:'sanboss-phaptac-card'},
        E('div',{class:'sanboss-phaptac-head'},
          E('h4',{},'Auto lĩnh hội Pháp Tắc'),
          sbBool('auto_linh_hoi_phap_tac','Bật Auto lĩnh hội Pháp Tắc')),
        E('p',{class:'subtle-note m-0'},'Đủ 18 Thần Châu (1802–1819) → bay Vách núi đen (20) → Vua Vegeta (15) lĩnh hội, xong tự săn boss tiếp.'),
        E('div',{class:'sanboss-num-grid sanboss-phaptac-grid'},
          sbNum('linh_hoi_discard_types_count','Số loại vứt khi đầy túi',1,18),
          sbNum('linh_hoi_min_keep_per_item','Giữ tối thiểu / loại',1,99),
          sbNum('linh_hoi_ruby_box_use_qty','SL Hộp Hồng Ngọc SSS (1581)',1,10000000))));
  }
  configCol.append(
    E('div',{class:'sanboss-disc-card'},
      E('h4',{},'Tự ngắt kết nối & Boss Hao Tài'),
      E('div',{class:'sanboss-disc-row'},
        E('label',{class:'field checkbox'},discHoursCheck,E('span',{},'Tự ngắt kết nối sau (giờ online)')),
        discHoursInput,
        E('span',{id:`${p}-disc-countdown`,class:'subtle-note m-0'},'Đang tắt')),
      E('label',{class:'field checkbox m-0'},discHaoTaiCheck,E('span',{},'Tự ngắt kết nối khi có boss "Hao Tài" xuất hiện')),
      E('label',{class:'field checkbox m-0'},skipHaoTaiCheck,E('span',{},'Bỏ qua boss "Hao Tài" (không bay tới)'))),
    E('div',{class:'action-row mt-xs'},
      E('button',{class:'primary',onClick:()=>perform(()=>applySanBoss([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applySanBoss([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applySanBoss(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=normalizeSettings(S.detail.settings,S.defaults);S.draftAccountId=S.detail.account_id;S.dirty=false;renderBossHunt(navKey,true);})},'Tải lại')),
    buildPresetBar(validateSanBossInputs));

  const pickerCol=E('div',{class:'sanboss-col sanboss-picker-col'});
  const subTabs=E('nav',{class:'tabs'},
    E('button',{id:`${p}-tab-normal`,class:S.sanBossTab==='normal'?'active':'',onClick:()=>{S.sanBossTab='normal';renderBossHunt(navKey,true);}}),
    E('button',{id:`${p}-tab-vip`,class:S.sanBossTab==='vip'?'active':'',onClick:()=>{S.sanBossTab='vip';renderBossHunt(navKey,true);}}),
    E('button',{id:`${p}-tab-skills`,class:S.sanBossTab==='skills'?'active':'',onClick:()=>{S.sanBossTab='skills';renderBossHunt(navKey,true);}}));
  pickerCol.append(subTabs);

  if(S.sanBossTab==='skills'){
    pickerCol.append(
      E('div',{class:'sanboss-picker-bar'},
        E('button',{id:`${p}-btn-scan-skills`,onClick:()=>perform(async()=>{await send('refresh_skills',[detail.account_id]);toast('Đã gửi yêu cầu tải DS Skill từ server');})},'Tải DS Skill từ Server'),
        E('button',{onClick:()=>{cfg.selected_skill_ids=[];markSanBossDirty(p);updateSanBossTabBadges(cfg,p);renderSanBossPickerRows(detail,cfg,p);}},'Chế độ Tự động (bỏ chọn hết)')),
      E('p',{class:'subtle-note m-0'},'Không tích skill nào = tự động dùng skill tấn công tốt nhất hiện có của nhân vật.'));
  }else{
    const isVip=S.sanBossTab==='vip';
    const searchInput=E('input',{placeholder:'Tìm theo tên boss…',value:S.sanBossSearch,'aria-label':'Lọc tên boss',onInput:e=>{S.sanBossSearch=e.target.value;renderSanBossPickerRows(detail,cfg,p);}});
    const manualInput=E('input',{placeholder:'Nhập tên boss thủ công (vd: Fide Đại Đế)',value:S.sanBossManual,'aria-label':'Thêm tên boss thủ công',onInput:e=>{S.sanBossManual=e.target.value;}});
    const addManual=()=>{
      const name=S.sanBossManual.trim();if(!name)return;
      if(isVip)cfg.selected_bosses_vip=toggleBossName(cfg.selected_bosses_vip,name,true);
      else cfg.selected_bosses_normal=toggleBossName(cfg.selected_bosses_normal,name,true);
      S.sanBossManual='';manualInput.value='';
      markSanBossDirty(p);updateSanBossTabBadges(cfg,p);renderSanBossPickerRows(detail,cfg,p);
    };
    manualInput.addEventListener('keydown',e=>{if(e.key==='Enter'){e.preventDefault();addManual();}});
    pickerCol.append(
      E('div',{class:'sanboss-picker-bar'},
        E('button',{id:isVip?`${p}-btn-scan-vip`:`${p}-btn-scan-normal`,onClick:()=>perform(async()=>{await send('scan_boss_list',[detail.account_id],{vip:isVip});toast(`Đã gửi lệnh quét máy dò ${isVip?'1728 VIP':'1296 Thường'}`);})},isVip?'Tải DS Boss VIP (1728)':'Tải DS Boss (1296)'),
        E('button',{id:`${p}-btn-select-all`,onClick:()=>{
          const live=isVip?(detail.boss_list_vip||[]):(detail.boss_list_normal||[]);
          if(isVip)cfg.selected_bosses_vip=selectAllLiveBosses(cfg.selected_bosses_vip,live);
          else cfg.selected_bosses_normal=selectAllLiveBosses(cfg.selected_bosses_normal,live);
          markSanBossDirty(p);updateSanBossTabBadges(cfg,p);renderSanBossPickerRows(detail,cfg,p);
        }},'Chọn tất cả'),
        E('button',{id:`${p}-btn-clear-all`,onClick:()=>{
          if(isVip)cfg.selected_bosses_vip=[];else cfg.selected_bosses_normal=[];
          markSanBossDirty(p);updateSanBossTabBadges(cfg,p);renderSanBossPickerRows(detail,cfg,p);
        }},'Bỏ chọn hết')),
      E('div',{class:'sanboss-picker-bar'},searchInput,manualInput,E('button',{type:'button',onClick:addManual},'+ Thêm')));
  }
  pickerCol.append(E('div',{id:`${p}-picker-list`,class:'sanboss-picker-list'}));

  const runBox=E('div',{id:`${p}-run-box`,class:'sanboss-run-box'},
    E('button',{id:`${p}-start-btn`,class:'trade-run-btn primary',onClick:()=>perform(async()=>{
      flushActiveInput();
      if(!validateSanBossInputs())return;
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:normalizeSettings(S.draft,S.defaults)}});
        await refreshMeta();
        S.dirty=false;
        const note=$(`${p}-dirty-note`);if(note){note.textContent='Đã đồng bộ';note.className='dirty-note is-synced';}
      }
      await send('start',[detail.account_id],{kind:mode.kind});
      toast(`Đã bắt đầu ${mode.title}`);
    })},mode.startLabel),
    E('button',{id:`${p}-stop-btn`,class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast(`Đã dừng ${mode.title}`);
    })},mode.stopLabel),
    E('p',{id:`${p}-status-text`,class:'subtle-note m-0'}),
    E('p',{class:'subtle-note m-0'},mode.runHint));

  const followCheck=E('input',{type:'checkbox',checked:S.sanBossLogFollow,onChange:e=>{S.sanBossLogFollow=e.target.checked;if(e.target.checked&&$(`${p}-log-scroll`))$(`${p}-log-scroll`).scrollTop=$(`${p}-log-scroll`).scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},mode.logTitle),E('label',{class:'field checkbox m-0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:`${p}-log-scroll`,class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statRows=[
    ...(mode.showNoelFilter||mode.showFollowOnly?[statRow('Đã nhặt đồ/quà:',`${p}-picked`)]:[]),
    statRow('Bị KS / người khác:',`${p}-ks`),
    statRow('Đã bỏ qua:',`${p}-skipped`),
    statRow('Đang skip:',`${p}-active-skip`),
    statRow('Dò lại khu:',`${p}-reroll`),
    statRow('Đồng bộ team:',`${p}-sync-hint`),
    statRow('Mục tiêu:',`${p}-target`),
    statRow('Thời gian dame:',`${p}-damage-time`),
    statRow('Máy dò 1296:',`${p}-det-normal`),
    statRow('Máy dò 1728:',`${p}-det-vip`),
    ...(mode.showPhapTac?[
      statRow('Thần Châu (1802–1819):',`${p}-pt-orbs`),
      statRow('Tiến độ Pháp Tắc:',`${p}-pt-progress`),
      statRow('Đã lĩnh hội:',`${p}-pt-done`),
      statRow('TT Pháp Tắc:',`${p}-pt-state`),
    ]:[]),
  ];
  const statBox=E('div',{id:`${p}-stat-box`,class:'sanboss-stat-box'},
    E('h3',{class:'section-heading'},mode.statTitle),
    E('div',{id:`${p}-killed`,class:'sanboss-stat-big'},'Đã hạ (của mình): 0'),
    E('div',{class:'sanboss-stat-rows'},...statRows),
    E('button',{onClick:()=>perform(async()=>{await send('reset_san_boss_stats',[detail.account_id]);toast('Đã xóa danh sách skip & reset thống kê');})},'Xóa skip & Reset'));

  const queueCard=E('div',{class:'sanboss-queue-card'},
    E('div',{class:'sanboss-col-head'},E('h3',{id:`${p}-queue-title`},`Hàng đợi Boss (15s · bay khi ≤${cfg.boss_teleport_lead_ms??1000}ms)`),E('span',{id:`${p}-queue-count`,class:'count-chip'},'Trống')),
    E('div',{id:`${p}-queue-list`,class:'sanboss-queue-list'}));

  root.replaceChildren(
    topBar,
    E('div',{class:'sanboss-mid'},configCol,pickerCol),
    queueCard,
    E('div',{class:'sanboss-bottom'},runBox,logCol,statBox));

  updateSanBossTabBadges(cfg,p);
  renderSanBossPickerRows(detail,cfg,p);
  updateSanBossLiveSections(detail,cfg,mode);
}

function markTxDirty(){
  S.dirty=true;
  const note=$('tx-dirty-note');
  if(note){note.textContent='Có thay đổi chưa lưu';note.className='dirty-note is-dirty';}
}
function pickTxBagItemsDialog(detail,cfg){
  const grouped=groupBagConsumables(detail);
  const wrap=E('div',{class:'dialog-form'});
  if(!grouped.length){
    wrap.append(E('p',{class:'subtle-note'},'Hành trang trống hoặc chưa kết nối Online.'));
  }else{
    for(const item of grouped){
      const active=cfg.items.some(it=>Number(it.item_id)===item.template_id);
      const cb=E('input',{type:'checkbox',checked:active,onChange:e=>{
        if(e.target.checked){
          cfg.items=upsertTrichXuatItem(cfg.items,{item_id:item.template_id,item_name:item.name,delay_seconds:3600,enabled:true});
        }else{
          cfg.items=removeTrichXuatItem(cfg.items,item.template_id);
        }
        markTxDirty();
        renderTrichXuat(true);
      }});
      wrap.append(E('label',{class:'check'},cb,`#${item.template_id} · ${item.name} (Túi: ${fmt(item.total_quantity)})`));
    }
  }
  wrap.append(E('div',{class:'dialog-actions'},E('button',{type:'button',class:'primary',onClick:()=>$('dialog').close()},'Xong')));
  openDialog('Chọn vật phẩm từ hành trang',wrap);
}
function updateTxLiveSections(detail,cfg){
  const sel=$('tx-account-select');
  if(sel){
    for(const opt of sel.options){
      const acc=S.accounts.find(a=>a.id===opt.value);
      if(acc)opt.textContent=`${acc.id} · ${acc.name===acc.id?acc.username:acc.name} (${acc.online?'Online':'Offline'} · Trích: ${fmt(acc.trich_xuat_done||0)})`;
    }
    if(sel.value!==detail.account_id)sel.value=detail.account_id;
  }
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const meta=$('tx-live-header');
  if(meta){
    const locText=detail.map_name?`${detail.map_name} (${detail.map_id}) · Khu ${detail.zone_id} · (${detail.x}, ${detail.y})`:'Chưa vào map';
    const restartEl=detail.auto_restart_remaining_secs!=null?E('span',{class:'badge wait'},`Khôi phục sau ${detail.auto_restart_remaining_secs}s (${detail.auto_restart_attempts}/2)`):null;
    const discEl=detail.auto_disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}`):null;
    meta.replaceChildren(row?badge(row):'',E('span',{},`${detail.server} · ${detail.char_name||detail.username}`),E('span',{},locText),E('span',{class:'hp-text'},`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`),restartEl,discEl);
  }
  const capBtn=$('tx-capture-loc');if(capBtn)capBtn.disabled=!canCaptureLocation(detail);
  const retryBtn=$('tx-retry-capsule');if(retryBtn)retryBtn.disabled=!canRetryTravel(detail);
  const active=isTrichXuatActive(detail.auto_status);
  const online=detail.connection==='Online';
  const startBtn=$('tx-start-btn'),stopBtn=$('tx-stop-btn');
  if(startBtn&&stopBtn){
    startBtn.hidden=active;stopBtn.hidden=!active;
    startBtn.disabled=!online;
  }
  const stats=detail.trich_xuat_stats||{extracts_done:0,items_used:0,state_label:'',item_status_label:'',next_extract_in_secs:0,last_linh_khi:null,last_req_linh_khi:null,last_binh_count:null};
  const stEl=$('tx-status-text');if(stEl)stEl.textContent=`TT: ${stats.state_label||autoLabel(detail.auto_status)||'Sẵn sàng'}`;
  const itEl=$('tx-item-status-text');if(itEl)itEl.textContent=`Item: ${stats.item_status_label||(cfg.item_auto_enabled?'Sẵn sàng':'Chưa bật')}`;
  const doneEl=$('tx-done');if(doneEl)doneEl.textContent=`Đã trích xuất: ${fmt(stats.extracts_done)}`;
  const itemsUsedEl=$('tx-items-used');if(itemsUsedEl)itemsUsedEl.textContent=fmt(stats.items_used);
  const lkEl=$('tx-linh-khi');
  if(lkEl){
    lkEl.textContent=stats.last_linh_khi!=null&&stats.last_req_linh_khi!=null
      ?`${fmt(stats.last_linh_khi)} / ${fmt(stats.last_req_linh_khi)}`
      :stats.last_linh_khi!=null?fmt(stats.last_linh_khi):'—';
  }
  const binhEl=$('tx-binh');if(binhEl)binhEl.textContent=stats.last_binh_count!=null?fmt(stats.last_binh_count):'—';
  const cdEl=$('tx-next-cd');if(cdEl)cdEl.textContent=stats.next_extract_in_secs>0?formatShortDuration(stats.next_extract_in_secs):'Sẵn sàng';
  const savedEl=$('tx-saved-summary');
  if(savedEl){
    savedEl.textContent=cfg.use_saved_location
      ?`${cfg.saved_map_name||`Map ${cfg.saved_map_id}`} (${cfg.saved_map_id}) · Khu ${cfg.saved_zone_id>=0?cfg.saved_zone_id:'Giữ'} · (${cfg.saved_x}, ${cfg.saved_y})`
      :'Chưa bật / chưa lưu';
  }
  for(const span of document.querySelectorAll('[data-tx-bag-id]')){
    const id=Number(span.dataset.txBagId);
    span.textContent=`Túi: ${fmt(bagItemCount(detail,id))}`;
  }
  const logScroll=$('tx-log-scroll');
  const nextSig=sanBossLogSignature(detail);
  if(logScroll && nextSig!==S.txLogSig){
    const prevTop=logScroll.scrollTop;
    const logs=detail.logs||[];
    logScroll.replaceChildren(...(logs.length
      ?logs.map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message))
      :[E('p',{class:'subtle-note'},'Log Trích Xuất TT sẽ xuất hiện tại đây khi kết nối hoặc chạy Auto.')]));
    if(S.txLogFollow)logScroll.scrollTop=logScroll.scrollHeight;
    else logScroll.scrollTop=prevTop;
    S.txLogSig=nextSig;
  }
}
function renderTrichXuat(force=false){
  const root=$('trichxuat-view');if(!root||root.hidden)return;
  if(!S.accounts.length){
    S.txDomAcc=null;
    root.replaceChildren(E('div',{class:'empty-state'},E('div',{class:'empty-symbol'},'✦'),E('h3',{},'Chưa có tài khoản để Trích Xuất TT'),E('p',{},'Thêm tài khoản game ở tab Tài khoản trước khi cấu hình Auto Trích Xuất TT.'),E('button',{class:'primary',onClick:()=>accountDialog()},'＋ Thêm tài khoản')));
    return;
  }
  const detail=S.detail;
  if(!detail){
    S.txDomAcc=null;
    const pick=selectOptions(S.accounts.map(a=>[a.id,`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'})`]),S.selected||S.accounts[0].id);
    listen(pick,'change',()=>perform(()=>selectAccount(pick.value),'select'));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value),'select')},'Tải dữ liệu acc'))));
    return;
  }
  ensureDraft(detail);
  const cfg=S.draft.auto_trich_xuat;
  if(!force && S.txDomAcc===detail.account_id && $('tx-log-scroll')){
    updateTxLiveSections(detail,cfg);
    return;
  }
  S.txDomAcc=detail.account_id;
  S.txLogSig='';

  const accSelect=E('select',{id:'tx-account-select','aria-label':'Chọn tài khoản Trích Xuất TT',onChange:e=>perform(()=>selectAccount(e.target.value),'select')},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Trích: ${fmt(a.trich_xuat_done||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'tx-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row m-0'},
      E('button',{class:'accent-text',onClick:()=>command('connect',[detail.account_id])},'Kết nối'),
      E('button',{onClick:()=>command('disconnect',[detail.account_id])},'Ngắt'),
      E('button',{onClick:()=>command('revive',[detail.account_id])},'Hồi sinh'),
      E('button',{onClick:()=>command('return_home',[detail.account_id])},'Về nhà')));

  const configCol=E('div',{id:'tx-config-col',class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Vị trí quay lại & Cấu hình Trích Xuất'),E('span',{id:'tx-dirty-note',class:`dirty-note ${S.dirty?'is-dirty':'is-synced'}`},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
  const txBool=(key,label)=>{
    const cb=E('input',{type:'checkbox',checked:Boolean(cfg[key]),onChange:e=>{cfg[key]=e.target.checked;markTxDirty();}});
    return E('label',{class:'field checkbox'},cb,E('span',{},label));
  };
  const txNum=(key,label,min,max)=>{
    const input=E('input',{type:'number',min,max,step:1,required:true,value:cfg[key],'aria-label':label});
    const sync=()=>{input.setCustomValidity('');if(!input.checkValidity())return;try{cfg[key]=parseField(input.value,'number');markTxDirty();}catch(err){input.setCustomValidity(err.message);}};
    input.addEventListener('input',sync);input.addEventListener('change',sync);
    return E('label',{class:'field'},E('span',{},label),input);
  };
  const txStr=(key,label,placeholder='')=>{
    const input=E('input',{type:'text',maxlength:128,value:cfg[key]||'',placeholder,'aria-label':label});
    input.addEventListener('input',()=>{cfg[key]=input.value;markTxDirty();});
    return E('label',{class:'field'},E('span',{},label),input);
  };

  const locCard=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      txBool('use_saved_location','Tự quay lại Map · Khu · Tọa độ khi reconnect / sau khi trích'),
      E('button',{id:'tx-capture-loc',class:'primary btn-compact',onClick:()=>{
        try{captureTrichXuatLocation(S.draft,detail);markTxDirty();renderTrichXuat(true);toast(`Đã lưu vị trí: ${cfg.saved_map_name} · Khu ${cfg.saved_zone_id} · (${cfg.saved_x}, ${cfg.saved_y})`);}
        catch(err){toast(err.message,true);}
      }},'Lưu vị trí hiện tại')),
    E('div',{class:'tx-loc-grid'},
      txNum('saved_map_id','ID Map (0–255)',0,255),
      txStr('saved_map_name','Tên Map Capsule','vd: Đảo Kamê'),
      txNum('saved_zone_id','Khu (-1 = giữ)',-1,127),
      txNum('saved_x','Tọa độ X',-1,30000),
      txNum('saved_y','Tọa độ Y',-1,30000),
      E('div',{class:'flex-end'},
        E('button',{type:'button',class:'w-full',onClick:()=>{
          Object.assign(cfg,{use_saved_location:false,saved_zone_id:-1,saved_x:-1,saved_y:-1});
          markTxDirty();renderTrichXuat(true);
        }},'Xóa vị trí'))),
    E('p',{class:'subtle-note m-0'},'Mất kết nối hoặc chết: bay Capsule VIP (194) về đúng Map, thử đổi đúng Khu tối đa 5 lần (nếu khu đầy vẫn chạy tiếp tại khu hiện tại) rồi chạy về tọa độ (X, Y) để auto tiếp.'));

  const extractDelayField=txNum('extract_delay_seconds','Delay trích xuất (giây)',1,86400);
  const setDelayPreset=sec=>{
    cfg.extract_delay_seconds=sec;
    extractDelayField.querySelector('input').value=String(sec);
    markTxDirty();
  };
  configCol.append(
    locCard,
    E('div',{class:'sanboss-check-grid'},
      txBool('extract_enabled','Bật Auto Trích Xuất Tiên Thiên (Bà Hạt Mít)'),
      txBool('hide_ui','Ẩn hộp thoại/menu UI khi trích xuất')),
    E('div',{class:'sanboss-num-grid'},
      extractDelayField,
      txNum('menu_retry_delay_ms','Delay retry mở menu (ms)',100,5000)),
    E('div',{class:'tx-quick-delays'},
      E('span',{class:'subtle-note m-0'},'Delay nhanh:'),
      E('button',{type:'button',onClick:()=>setDelayPreset(60)},'1p (60s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(120)},'2p (120s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(300)},'5p (300s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(600)},'10p (600s)')));

  const validateTxInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applyTx=async ids=>{
    flushActiveInput();
    if(!validateTxInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:normalizeSettings(S.draft,S.defaults)}});
    await refreshMeta();await loadWorld();
    syncDraftFromWorld({clearDirty:true});
    toast(`Đã lưu cấu hình Trích Xuất TT cho ${ids.length} tài khoản`);
  };
  configCol.append(
    E('div',{class:'action-row mt-xs'},
      E('button',{class:'primary',onClick:()=>perform(()=>applyTx([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applyTx([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applyTx(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=normalizeSettings(S.detail.settings,S.defaults);S.draftAccountId=S.detail.account_id;S.dirty=false;renderTrichXuat(true);})},'Tải lại')),
    buildPresetBar(validateTxInputs));

  const itemCol=E('div',{class:'sanboss-col'},
    E('div',{class:'sanboss-col-head'},
      E('h3',{},`Auto Dùng Nhiều Item (${cfg.items.length})`),
      E('div',{class:'action-row m-0'},
        E('button',{type:'button',onClick:()=>pickTxBagItemsDialog(detail,cfg)},'＋ Chọn từ túi'),
        E('button',{type:'button',disabled:!cfg.items.length,onClick:()=>{cfg.items=[];markTxDirty();renderTrichXuat(true);}},'Xóa hết'))),
    txBool('item_auto_enabled','Bật Auto Dùng Item song song'),
    E('div',{class:'sanboss-check-grid'},
      txBool('item_use_by_timer','Dùng items theo thời gian (lặp theo delay)'),
      txBool('item_reuse_on_reconnect','Dùng lại sau reconnect nếu hết tác dụng (cmd 65)')));

  const addIdInput=E('input',{type:'number',min:0,max:32767,placeholder:'ID Item','aria-label':'ID item cần thêm',class:'input-id'});
  const addNameInput=E('input',{type:'text',maxlength:128,placeholder:'Tên item (tùy chọn)','aria-label':'Tên item'});
  const addDelayInput=E('input',{type:'text',value:'1h',placeholder:'Delay (1h, 30p, 60s)','aria-label':'Delay item',class:'input-delay'});
  const addItem=()=>{
    try{
      const id=parseField(addIdInput.value,'number');
      const delay=parseDurationSeconds(addDelayInput.value,true);
      cfg.items=upsertTrichXuatItem(cfg.items,{item_id:id,item_name:addNameInput.value,delay_seconds:delay,enabled:true});
      addIdInput.value='';addNameInput.value='';
      markTxDirty();renderTrichXuat(true);
    }catch(err){toast(err.message,true);}
  };
  itemCol.append(
    E('div',{class:'sanboss-picker-bar'},addIdInput,addNameInput,addDelayInput,E('button',{type:'button',onClick:addItem},'＋ Thêm')),
    E('p',{class:'subtle-note m-0'},'Delay hỗ trợ: 60s (giây), 30p (phút), 1h (giờ). Số trống mặc định tính bằng phút.'));

  const itemList=E('div',{class:'tx-item-list'});
  if(!cfg.items.length){
    itemList.append(E('p',{class:'subtle-note'},'Chưa có item nào. Bấm "＋ Chọn từ túi" hoặc nhập ID item ở trên.'));
  }else{
    for(const item of cfg.items){
      const cb=E('input',{type:'checkbox',checked:Boolean(item.enabled),onChange:e=>{item.enabled=e.target.checked;markTxDirty();}});
      const delayInp=E('input',{type:'text',value:formatShortDuration(item.delay_seconds),'aria-label':`Delay ${item.item_name}`});
      delayInp.addEventListener('input',()=>{
        try{item.delay_seconds=parseDurationSeconds(delayInp.value,true);markTxDirty();}catch{}
      });
      delayInp.addEventListener('change',()=>{
        try{
          item.delay_seconds=parseDurationSeconds(delayInp.value,true);
          delayInp.value=formatShortDuration(item.delay_seconds);
          markTxDirty();
        }catch(err){
          toast(err.message,true);
          delayInp.value=formatShortDuration(item.delay_seconds);
        }
      });
      itemList.append(E('div',{class:'tx-item-row'},
        E('label',{},cb,E('span',{},`#${item.item_id} · ${item.item_name||`ID ${item.item_id}`}`)),
        E('span',{class:'tx-bag-qty','data-tx-bag-id':String(item.item_id)},`Túi: ${fmt(bagItemCount(detail,item.item_id))}`),
        delayInp,
        E('button',{type:'button',class:'accent-text',disabled:detail.connection!=='Online',title:'Dùng ngay vật phẩm này',onClick:()=>perform(async()=>{await send('use_item',[detail.account_id],{item:Number(item.item_id)});toast(`Đã gửi lệnh dùng #${item.item_id}`);})},'Dùng'),
        E('button',{type:'button',class:'icon-button danger-text',title:'Xóa item',onClick:()=>{cfg.items=removeTrichXuatItem(cfg.items,item.item_id);markTxDirty();renderTrichXuat(true);}},'✕')));
    }
  }
  itemCol.append(itemList);

  const runBox=E('div',{id:'tx-run-box',class:'sanboss-run-box'},
    E('button',{id:'tx-start-btn',class:'trade-run-btn primary',onClick:()=>perform(async()=>{
      flushActiveInput();
      if(!validateTxInputs())return;
      if(!cfg.extract_enabled&&!cfg.item_auto_enabled){toast('Hãy bật ít nhất Trích Xuất TT hoặc Auto Dùng Item',true);return;}
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:normalizeSettings(S.draft,S.defaults)}});
        await refreshMeta();
        S.dirty=false;
        const note=$('tx-dirty-note');if(note){note.textContent='Đã đồng bộ';note.className='dirty-note is-synced';}
      }
      await send('start',[detail.account_id],{kind:'AutoTrichXuat'});
      toast('Đã bắt đầu Auto Trích Xuất TT');
    })},'Chạy Auto Trích Xuất TT'),
    E('button',{id:'tx-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Trích Xuất TT');
    })},'Dừng Auto'),
    E('button',{id:'tx-retry-capsule',disabled:!canRetryTravel(detail),onClick:()=>command('retry_travel',[detail.account_id])},'Thử lại Capsule'),
    E('p',{id:'tx-status-text',class:'subtle-note m-0'}),
    E('p',{id:'tx-item-status-text',class:'subtle-note m-0'}));

  const followCheck=E('input',{type:'checkbox',checked:S.txLogFollow,onChange:e=>{S.txLogFollow=e.target.checked;if(e.target.checked&&$('tx-log-scroll'))$('tx-log-scroll').scrollTop=$('tx-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Trích Xuất TT'),E('label',{class:'field checkbox m-0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'tx-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'tx-stat-box',class:'sanboss-stat-box'},
    E('h3',{class:'section-heading'},'Thống kê Trích Xuất TT'),
    E('div',{id:'tx-done',class:'sanboss-stat-big'},'Đã trích xuất: 0'),
    E('div',{class:'sanboss-stat-rows'},
      statRow('Đã dùng item:','tx-items-used'),
      statRow('Linh khí:','tx-linh-khi'),
      statRow('Bình Ngưng Khí:','tx-binh'),
      statRow('Lượt trích kế:','tx-next-cd'),
      statRow('Vị trí đã lưu:','tx-saved-summary')),
    E('button',{onClick:()=>perform(async()=>{await send('reset_trich_xuat_stats',[detail.account_id]);toast('Đã đặt lại thống kê Trích Xuất TT');})},'Reset thống kê'));

  root.replaceChildren(
    topBar,
    E('div',{class:'sanboss-mid'},configCol,itemCol),
    E('div',{class:'sanboss-bottom'},runBox,logCol,statBox));

  updateTxLiveSections(detail,cfg);
}

function markFqDirty(){
  S.dirty=true;
  const note=$('fq-dirty-note');if(note){note.textContent='Có thay đổi chưa lưu';note.className='dirty-note is-dirty';}
}
function pickFqBagItemsDialog(detail,cfg){
  const consumables=groupBagConsumables(detail);
  const existing=new Set((cfg.items||[]).map(it=>Number(it.item_id)));
  const wrap=E('div',{class:'dialog-form'});
  if(!consumables.length){
    wrap.append(E('p',{class:'subtle-note'},'Hành trang đang trống hoặc chưa kết nối acc.'));
  }else{
    for(const item of consumables){
      const cb=E('input',{type:'checkbox',checked:existing.has(item.template_id),onChange:e=>{
        if(e.target.checked){
          cfg.items=upsertFarmQuaiItem(cfg.items,{item_id:item.template_id,item_name:item.name,delay_seconds:3600,enabled:true});
        }else{
          cfg.items=removeTrichXuatItem(cfg.items,item.template_id);
        }
        markFqDirty();
        renderFarmQuai(true);
      }});
      wrap.append(E('label',{class:'check'},cb,`#${item.template_id} · ${item.name} (Túi: ${fmt(item.total_quantity)})`));
    }
  }
  wrap.append(E('div',{class:'dialog-actions'},E('button',{type:'button',class:'primary',onClick:()=>$('dialog').close()},'Xong')));
  openDialog('Chọn vật phẩm từ hành trang (Farm Quái)',wrap);
}
function updateFqLiveSections(detail,cfg){
  const sel=$('fq-account-select');
  if(sel){
    for(const opt of sel.options){
      const acc=S.accounts.find(a=>a.id===opt.value);
      if(acc)opt.textContent=`${acc.id} · ${acc.name===acc.id?acc.username:acc.name} (${acc.online?'Online':'Offline'} · Diệt: ${fmt(acc.farm_quai_killed||0)})`;
    }
    if(sel.value!==detail.account_id)sel.value=detail.account_id;
  }
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const meta=$('fq-live-header');
  if(meta){
    const locText=detail.map_name?`${detail.map_name} (${detail.map_id}) · Khu ${detail.zone_id} · (${detail.x}, ${detail.y})`:'Chưa vào map';
    const restartEl=detail.auto_restart_remaining_secs!=null?E('span',{class:'badge wait'},`Khôi phục sau ${detail.auto_restart_remaining_secs}s (${detail.auto_restart_attempts}/2)`):null;
    const discEl=detail.auto_disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}`):null;
    meta.replaceChildren(row?badge(row):'',E('span',{},`${detail.server} · ${detail.char_name||detail.username}`),E('span',{},locText),E('span',{class:'hp-text'},`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`),restartEl,discEl);
  }
  const capMapBtn=$('fq-capture-map');if(capMapBtn)capMapBtn.disabled=!canCaptureMap(detail);
  const capBtn=$('fq-capture-loc');if(capBtn)capBtn.disabled=!canCaptureLocation(detail);
  const active=isFarmQuaiActive(detail.auto_status);
  const online=detail.connection==='Online';
  const startBtn=$('fq-start-btn'),stopBtn=$('fq-stop-btn');
  if(startBtn&&stopBtn){
    startBtn.hidden=active;stopBtn.hidden=!active;
    startBtn.disabled=!online;
  }
  const stats=detail.farm_quai_stats||{killed_count:0,kills_per_min_x10:0,items_picked:0,items_used:0,boss_dodges:0,state_label:'',item_timers:[]};
  const stEl=$('fq-status-text');if(stEl)stEl.textContent=`Trạng thái: ${stats.state_label||autoLabel(detail.auto_status)||'Sẵn sàng'}`;
  const killedEl=$('fq-killed');if(killedEl)killedEl.textContent=`Quái đã diệt: ${fmt(stats.killed_count)}`;
  const kpmEl=$('fq-kpm');if(kpmEl)kpmEl.textContent=`${(Number(stats.kills_per_min_x10||0)/10).toFixed(1)} quái/phút`;
  const pickEl=$('fq-picked');if(pickEl)pickEl.textContent=fmt(stats.items_picked);
  const usedEl=$('fq-items-used');if(usedEl)usedEl.textContent=fmt(stats.items_used);
  const dodgeEl=$('fq-boss-dodges');if(dodgeEl)dodgeEl.textContent=fmt(stats.boss_dodges);
  const savedEl=$('fq-saved-summary');
  if(savedEl){
    const zoneLabel=cfg.saved_zone_id>=0?`Khu ${cfg.saved_zone_id}`:'Khu tự do';
    savedEl.textContent=cfg.return_to_saved_map
      ?(cfg.saved_map_id===255 && cfg.saved_map_name
        ?`${cfg.saved_map_name} · ${zoneLabel}`
        :`${cfg.saved_map_name||`Map ${cfg.saved_map_id}`} (ID ${cfg.saved_map_id}) · ${zoneLabel}`)
      :'Chưa bật';
  }
  const timerById=new Map((stats.item_timers||[]).map(t=>[Number(t.item_id),t]));
  for(const span of document.querySelectorAll('[data-fq-bag-id]')){
    const id=Number(span.dataset.fqBagId);
    span.textContent=`Túi: ${fmt(bagItemCount(detail,id))}`;
  }
  for(const span of document.querySelectorAll('[data-fq-timer-id]')){
    const id=Number(span.dataset.fqTimerId);
    const t=timerById.get(id);
    if(!cfg.item_auto_enabled){
      span.textContent='Chưa bật';
    }else if(t && t.enabled){
      const remMs=Number(t.remaining_ms||0);
      if(remMs>0)span.textContent=`Còn ${formatShortDurationMs(remMs)}`;
      else if(t.remaining_secs>0)span.textContent=`Còn ${formatShortDuration(t.remaining_secs)}`;
      else span.textContent='Sẵn sàng';
    }else{
      span.textContent='Đang chờ';
    }
  }
  const nextSkillSig=(detail.skills||[]).map(s=>`${s.template_id}:${s.cool_down}`).join(';');
  if(nextSkillSig!==S.fqSkillSig){
    S.fqSkillSig=nextSkillSig;
    renderFqSkillList(detail,cfg);
  }
  const logScroll=$('fq-log-scroll');
  const nextSig=sanBossLogSignature(detail);
  if(logScroll && nextSig!==S.fqLogSig){
    const prevTop=logScroll.scrollTop;
    const logs=detail.logs||[];
    logScroll.replaceChildren(...(logs.length
      ?logs.map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message))
      :[E('p',{class:'subtle-note'},'Log Auto Farm Quái sẽ xuất hiện tại đây khi kết nối hoặc chạy Auto.')]));
    if(S.fqLogFollow)logScroll.scrollTop=logScroll.scrollHeight;
    else logScroll.scrollTop=prevTop;
    S.fqLogSig=nextSig;
  }
}
function renderFqSkillList(detail,cfg){
  const list=$('fq-skill-list');if(!list)return;
  const countEl=$('fq-skill-count');
  if(countEl)countEl.textContent=`Chọn skill đánh xoay vòng (${(cfg.selected_skill_ids||[]).length||'Tự chọn 2 skill nhanh nhất'})`;
  const atkSkills=(detail.skills||[]).filter(isAttackSkill);
  if(!atkSkills.length){
    list.replaceChildren(E('p',{class:'subtle-note m-0'},'Chưa có danh sách skill (kết nối acc hoặc bấm Tải lại skill). Mặc định tự dùng 2 skill hồi chiêu nhanh nhất.'));
    return;
  }
  list.replaceChildren(...atkSkills.map(sk=>{
    const checked=(cfg.selected_skill_ids||[]).map(Number).includes(Number(sk.template_id));
    const cb=E('input',{type:'checkbox',checked,onChange:e=>{
      cfg.selected_skill_ids=toggleSkillId(cfg.selected_skill_ids,sk.template_id,e.target.checked);
      markFqDirty();
      renderFqSkillList(detail,cfg);
    }});
    return E('label',{class:'field checkbox'},cb,E('span',{},`${sk.name} (ID ${sk.template_id} · ${sk.cool_down}ms)`));
  }));
}
function renderFarmQuai(force=false){
  const root=$('farmquai-view');if(!root||root.hidden)return;
  if(!S.accounts.length){
    S.fqDomAcc=null;
    root.replaceChildren(E('div',{class:'empty-state'},E('div',{class:'empty-symbol'},'⚡'),E('h3',{},'Chưa có tài khoản để Auto Farm Quái'),E('p',{},'Thêm tài khoản game ở tab Tài khoản trước khi cấu hình Auto Farm Quái.'),E('button',{class:'primary',onClick:()=>accountDialog()},'＋ Thêm tài khoản')));
    return;
  }
  const detail=S.detail;
  if(!detail){
    S.fqDomAcc=null;
    const pick=selectOptions(S.accounts.map(a=>[a.id,`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'})`]),S.selected||S.accounts[0].id);
    listen(pick,'change',()=>perform(()=>selectAccount(pick.value),'select'));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value),'select')},'Tải dữ liệu acc'))));
    return;
  }
  ensureDraft(detail);
  if(!S.draft.auto_farm_quai)S.draft.auto_farm_quai=clone(S.defaults.auto_farm_quai);
  const cfg=S.draft.auto_farm_quai;
  if(!force && S.fqDomAcc===detail.account_id && $('fq-log-scroll')){
    updateFqLiveSections(detail,cfg);
    return;
  }
  S.fqDomAcc=detail.account_id;
  S.fqLogSig='';
  S.fqSkillSig=(detail.skills||[]).map(s=>`${s.template_id}:${s.cool_down}`).join(';');

  const accSelect=E('select',{id:'fq-account-select','aria-label':'Chọn tài khoản Auto Farm Quái',onChange:e=>perform(()=>selectAccount(e.target.value),'select')},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Diệt: ${fmt(a.farm_quai_killed||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'fq-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row m-0'},
      E('button',{class:'accent-text',onClick:()=>command('connect',[detail.account_id])},'Kết nối'),
      E('button',{onClick:()=>command('disconnect',[detail.account_id])},'Ngắt'),
      E('button',{onClick:()=>command('revive',[detail.account_id])},'Hồi sinh'),
      E('button',{onClick:()=>command('return_home',[detail.account_id])},'Về nhà')));

  const configCol=E('div',{id:'fq-config-col',class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Cấu hình Auto Farm Quái & Quay lại Map'),E('span',{id:'fq-dirty-note',class:`dirty-note ${S.dirty?'is-dirty':'is-synced'}`},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
  const fqBool=(key,label)=>{
    const cb=E('input',{type:'checkbox',checked:Boolean(cfg[key]),onChange:e=>{cfg[key]=e.target.checked;markFqDirty();}});
    return E('label',{class:'field checkbox'},cb,E('span',{},label));
  };
  const fqNum=(key,label,min,max)=>{
    const input=E('input',{type:'number',min,max,step:1,required:true,value:cfg[key],'aria-label':label});
    const sync=()=>{input.setCustomValidity('');if(!input.checkValidity())return;try{cfg[key]=parseField(input.value,'number');markFqDirty();}catch(err){input.setCustomValidity(err.message);}};
    input.addEventListener('input',sync);input.addEventListener('change',sync);
    return E('label',{class:'field'},E('span',{},label),input);
  };
  const fqStr=(key,label,placeholder='')=>{
    const input=E('input',{type:'text',maxlength:128,value:cfg[key]||'',placeholder,'aria-label':label});
    input.addEventListener('input',()=>{cfg[key]=input.value;markFqDirty();});
    return E('label',{class:'field'},E('span',{},label),input);
  };

  // Vị trí map (Capsule + Xmap theo Map ID / tên map)
  const locCard=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      fqBool('return_to_saved_map','Tự quay lại Map khi về nhà (Capsule + Xmap tự động)'),
      E('div',{class:'action-row m-0'},
        E('button',{id:'fq-capture-map',class:'primary btn-compact',disabled:!canCaptureMap(detail),onClick:()=>{
          try{captureFarmQuaiMapOnly(S.draft,detail);markFqDirty();renderFarmQuai(true);toast(`Đã lưu map farm: ${cfg.saved_map_name} (không khóa khu)`);}
          catch(err){toast(err.message,true);}
        }},'Lưu map (không lưu khu)'),
        E('button',{id:'fq-capture-loc',class:'btn-compact',disabled:!canCaptureLocation(detail),onClick:()=>{
          try{captureFarmQuaiLocation(S.draft,detail);markFqDirty();renderFarmQuai(true);toast(`Đã lưu map farm: ${cfg.saved_map_name} (ID ${cfg.saved_map_id}) · Khu ${cfg.saved_zone_id}`);}
          catch(err){toast(err.message,true);}
        }},'Lưu map + khu'))),
    E('div',{class:'action-row m-0'},
      E('span',{class:'subtle-note m-0'},'Map nhanh:'),
      ...FARM_QUAI_MAP_PRESETS.map(p=>E('button',{type:'button',class:'btn-compact',title:p.hint,onClick:()=>{
        selectFarmQuaiPresetMap(S.draft,p.key);
        markFqDirty();renderFarmQuai(true);
        toast(`Đã chọn ${p.label}: ${p.hint}`);
      }},p.label))),
    E('div',{class:'tx-loc-grid'},
      fqNum('saved_map_id','ID Map đích (0–255)',0,255),
      fqStr('saved_map_name','Tên Map (tùy chọn)','vd: Cổ Mộ 1 / Tây thánh địa'),
      fqNum('saved_zone_id','Khu (-1 = không khóa)',-1,127),
      E('div',{class:'flex-end'},
        E('button',{type:'button',class:'w-full',onClick:()=>{
          Object.assign(cfg,{return_to_saved_map:false,saved_zone_id:-1,saved_x:-1,saved_y:-1});
          markFqDirty();renderFarmQuai(true);
        }},'Xóa vị trí'))),
    E('p',{class:'subtle-note m-0'},'Để Khu = -1 nếu chỉ cần quay lại đúng map sau khi về nhà. Hỗ trợ sẵn tuyến Cổ Mộ 1 (Làng Aru* → Atula → Cổ Mộ 1) và Tây thánh địa (Đảo Kamê* → Quy Lão [3] → LĐBH → NPC 47 [0]).'));

  // Chọn nhiều skill đánh (xoay vòng không delay thừa)
  const skillList=E('div',{id:'fq-skill-list',class:'sanboss-check-grid'});
  const skillWrap=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      E('strong',{id:'fq-skill-count'},`Chọn skill đánh xoay vòng (${(cfg.selected_skill_ids||[]).length||'Tự chọn 2 skill nhanh nhất'})`),
      E('button',{type:'button',onClick:()=>perform(async()=>{await send('refresh_skills',[detail.account_id]);toast('Đã yêu cầu tải lại danh sách skill');})},'↻ Tải lại skill')),
    skillList);

  // Lọc template_id quái (tùy chọn)
  const mobFilterInput=E('input',{type:'text',value:(cfg.mob_template_filter||[]).join(', '),placeholder:'Để trống = đánh tất cả quái thường (VD: 50, 53, 54)','aria-label':'Lọc template_id quái'});
  mobFilterInput.addEventListener('input',()=>{
    mobFilterInput.setCustomValidity('');
    try{cfg.mob_template_filter=parseMobTemplateFilter(mobFilterInput.value);markFqDirty();}catch{}
  });
  mobFilterInput.addEventListener('change',()=>{
    mobFilterInput.setCustomValidity('');
    try{cfg.mob_template_filter=parseMobTemplateFilter(mobFilterInput.value);markFqDirty();}
    catch(err){mobFilterInput.setCustomValidity(err.message);toast(err.message,true);}
  });

  // Điều kiện ngắt kết nối dùng chung (giống Auto Săn Boss)
  const haoTaiCb=E('input',{type:'checkbox',checked:Boolean(S.draft.disconnect_on_hao_tai),onChange:e=>{
    toggleDisconnectOnHaoTai(S.draft,e.target.checked);
    markFqDirty();
  }});
  const discHrsCb=E('input',{type:'checkbox',checked:Boolean(S.draft.auto_disconnect_hours_enabled),onChange:e=>{
    S.draft.auto_disconnect_hours_enabled=e.target.checked;
    markFqDirty();
  }});
  const discHrsInput=E('input',{type:'number',min:0.5,max:168,step:0.5,value:minutesToHoursText(S.draft.auto_disconnect_minutes),'aria-label':'Ngắt kết nối sau (giờ)'});
  const syncFqHours=(strict)=>{
    discHrsInput.setCustomValidity('');
    try{S.draft.auto_disconnect_minutes=hoursToMinutes(discHrsInput.value);markFqDirty();}
    catch(err){if(strict){discHrsInput.setCustomValidity(err.message);toast(err.message,true);}}
  };
  discHrsInput.addEventListener('input',()=>syncFqHours(false));
  discHrsInput.addEventListener('change',()=>syncFqHours(true));

  configCol.append(
    locCard,
    skillWrap,
    E('div',{class:'sanboss-check-grid'},
      fqBool('switch_zone_on_boss','Tự chuyển khu khi có Boss (trừ Hao Tài · ở lại khu mới farm)'),
      fqBool('prefer_empty_zone','Ưu tiên khu trống / ít người nhất (tự né người & chọn khu vắng)'),
      fqBool('revive_in_place_on_dead','Tự hồi sinh tại chỗ khi chết'),
      fqBool('auto_pick','Tự nhặt đồ (của mình + đồ tự do)'),
      fqBool('auto_eat_pean','Tự ăn đậu thần khi thiếu HP/MP'),
      E('label',{class:'field checkbox'},haoTaiCb,E('span',{},'Ngắt kết nối khi gặp Hao Tài')),
      E('label',{class:'field checkbox'},discHrsCb,E('span',{},'Hẹn giờ tự ngắt kết nối'))),
    E('div',{class:'sanboss-num-grid'},
      fqNum('attack_delay_ms','Delay giữa các đòn (ms · tối ưu 180)',20,5000),
      fqNum('eat_pean_percent','Ăn đậu khi HP/MP < (%)',5,95),
      E('label',{class:'field'},E('span',{},'Ngắt sau (giờ)'),discHrsInput)),
    E('label',{class:'field'},E('span',{},'Lọc template_id quái (tùy chọn)'),mobFilterInput));

  const validateFqInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applyFq=async ids=>{
    flushActiveInput();
    if(!validateFqInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:normalizeSettings(S.draft,S.defaults)}});
    await refreshMeta();await loadWorld();
    syncDraftFromWorld({clearDirty:true});
    toast(`Đã lưu cấu hình Auto Farm Quái cho ${ids.length} tài khoản`);
  };
  configCol.append(
    E('div',{class:'action-row mt-xs'},
      E('button',{class:'primary',onClick:()=>perform(()=>applyFq([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applyFq([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applyFq(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=normalizeSettings(S.detail.settings,S.defaults);S.draftAccountId=S.detail.account_id;S.dirty=false;renderFarmQuai(true);})},'Tải lại')),
    buildPresetBar(validateFqInputs));

  // Cột phải: Auto Dùng Nhiều Item + đếm ngược thời gian dùng tiếp theo
  const itemCol=E('div',{class:'sanboss-col'},
    E('div',{class:'sanboss-col-head'},
      E('h3',{},`Auto Dùng Items (${(cfg.items||[]).length})`),
      E('div',{class:'action-row m-0'},
        E('button',{type:'button',onClick:()=>pickFqBagItemsDialog(detail,cfg)},'＋ Chọn từ túi'),
        E('button',{type:'button',disabled:!(cfg.items||[]).length,onClick:()=>{cfg.items=[];markFqDirty();renderFarmQuai(true);}},'Xóa hết'))),
    fqBool('item_auto_enabled','Bật Auto Dùng Item song song khi farm (hiện thời gian đếm ngược)'),
    E('div',{class:'sanboss-check-grid'},
      fqBool('item_use_by_timer','Dùng items theo thời gian (lặp theo delay)'),
      fqBool('item_reuse_on_reconnect','Dùng lại sau reconnect nếu hết tác dụng (cmd 65)')));

  const addIdInput=E('input',{type:'number',min:0,max:32767,placeholder:'ID Item','aria-label':'ID item cần thêm',class:'input-id'});
  const addNameInput=E('input',{type:'text',maxlength:128,placeholder:'Tên item (tùy chọn)','aria-label':'Tên item'});
  const addDelayInput=E('input',{type:'text',value:'1h',placeholder:'Delay (1h, 30p, 1s, 500ms)','aria-label':'Delay item',class:'input-delay'});
  const addItem=()=>{
    try{
      const id=parseField(addIdInput.value,'number');
      const delayMs=parseDurationMs(addDelayInput.value,true,5);
      cfg.items=upsertFarmQuaiItem(cfg.items,{item_id:id,item_name:addNameInput.value,delay_ms:delayMs,enabled:true});
      addIdInput.value='';addNameInput.value='';
      markFqDirty();renderFarmQuai(true);
    }catch(err){toast(err.message,true);}
  };
  itemCol.append(
    E('div',{class:'sanboss-picker-bar'},addIdInput,addNameInput,addDelayInput,E('button',{type:'button',onClick:addItem},'＋ Thêm')),
    E('p',{class:'subtle-note m-0'},'Delay hỗ trợ từ 5ms: 500ms, 1s (giây), 30p (phút), 1h (giờ). Thời gian còn lại của từng item cập nhật trực tiếp bên dưới.'));

  const itemList=E('div',{class:'tx-item-list'});
  if(!(cfg.items||[]).length){
    itemList.append(E('p',{class:'subtle-note'},'Chưa có item nào. Bấm "＋ Chọn từ túi" hoặc nhập ID item ở trên.'));
  }else{
    for(const item of cfg.items){
      const cb=E('input',{type:'checkbox',checked:Boolean(item.enabled),onChange:e=>{item.enabled=e.target.checked;markFqDirty();}});
      const delayInp=E('input',{type:'text',value:formatShortDurationMs(itemDelayMs(item)),'aria-label':`Delay ${item.item_name}`});
      delayInp.addEventListener('input',()=>{
        try{applyFarmQuaiItemDelay(item,parseDurationMs(delayInp.value,true,5));markFqDirty();}catch{}
      });
      delayInp.addEventListener('change',()=>{
        try{
          applyFarmQuaiItemDelay(item,parseDurationMs(delayInp.value,true,5));
          delayInp.value=formatShortDurationMs(itemDelayMs(item));
          markFqDirty();
        }catch(err){
          toast(err.message,true);
          delayInp.value=formatShortDurationMs(itemDelayMs(item));
        }
      });
      itemList.append(E('div',{class:'fq-item-row'},
        E('label',{},cb,E('span',{},`#${item.item_id} · ${item.item_name||`ID ${item.item_id}`}`)),
        E('span',{class:'tx-bag-qty','data-fq-bag-id':String(item.item_id)},`Túi: ${fmt(bagItemCount(detail,item.item_id))}`),
        E('span',{class:'badge wait','data-fq-timer-id':String(item.item_id)},'Chưa bật'),
        delayInp,
        E('button',{type:'button',class:'accent-text',disabled:detail.connection!=='Online',title:'Dùng ngay vật phẩm này',onClick:()=>perform(async()=>{await send('use_item',[detail.account_id],{item:Number(item.item_id)});toast(`Đã gửi lệnh dùng #${item.item_id}`);})},'Dùng'),
        E('button',{type:'button',class:'icon-button danger-text',title:'Xóa item',onClick:()=>{cfg.items=removeTrichXuatItem(cfg.items,item.item_id);markFqDirty();renderFarmQuai(true);}},'✕')));
    }
  }
  itemCol.append(itemList);

  const runBox=E('div',{id:'fq-run-box',class:'sanboss-run-box'},
    E('button',{id:'fq-start-btn',class:'trade-run-btn primary',onClick:()=>perform(async()=>{
      flushActiveInput();
      if(!validateFqInputs())return;
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:normalizeSettings(S.draft,S.defaults)}});
        await refreshMeta();
        S.dirty=false;
        const note=$('fq-dirty-note');if(note){note.textContent='Đã đồng bộ';note.className='dirty-note is-synced';}
      }
      await send('start',[detail.account_id],{kind:'AutoFarmQuai'});
      toast('Đã bắt đầu Auto Farm Quái');
    })},'Chạy Auto Farm Quái'),
    E('button',{id:'fq-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Farm Quái');
    })},'Dừng Auto'),
    E('p',{id:'fq-status-text',class:'subtle-note m-0'}));

  const followCheck=E('input',{type:'checkbox',checked:S.fqLogFollow,onChange:e=>{S.fqLogFollow=e.target.checked;if(e.target.checked&&$('fq-log-scroll'))$('fq-log-scroll').scrollTop=$('fq-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Auto Farm Quái'),E('label',{class:'field checkbox m-0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'fq-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'fq-stat-box',class:'sanboss-stat-box'},
    E('h3',{class:'section-heading'},'Thống kê Auto Farm Quái'),
    E('div',{id:'fq-killed',class:'sanboss-stat-big'},'Quái đã diệt: 0'),
    E('div',{class:'sanboss-stat-rows'},
      statRow('Tốc độ farm:','fq-kpm'),
      statRow('Đồ đã nhặt:','fq-picked'),
      statRow('Item đã dùng:','fq-items-used'),
      statRow('Lần né Boss:','fq-boss-dodges'),
      statRow('Map đã lưu:','fq-saved-summary')),
    E('button',{onClick:()=>perform(async()=>{await send('reset_farm_quai_stats',[detail.account_id]);toast('Đã đặt lại thống kê Auto Farm Quái');})},'Reset thống kê'));

  root.replaceChildren(
    topBar,
    E('div',{class:'sanboss-mid'},configCol,itemCol),
    E('div',{class:'sanboss-bottom'},runBox,logCol,statBox));

  renderFqSkillList(detail,cfg);
  updateFqLiveSections(detail,cfg);
}

function markRtDirty(){
  S.dirty=true;
  const note=$('rt-dirty-note');
  if(note){note.textContent='Có thay đổi chưa lưu';note.className='dirty-note is-dirty';}
}
function formatTimerClock(secs){
  if(secs===null||secs===undefined||!Number.isFinite(Number(secs)))return '—';
  const s=Math.max(0,Math.floor(Number(secs)));
  const h=Math.floor(s/3600);
  const m=Math.floor((s%3600)/60);
  const r=s%60;
  return h>0
    ?`${String(h).padStart(2,'0')}:${String(m).padStart(2,'0')}:${String(r).padStart(2,'0')}`
    :`${String(m).padStart(2,'0')}:${String(r).padStart(2,'0')}`;
}
function updateRtLiveSections(detail,cfg){
  const sel=$('rt-account-select');
  if(sel){
    for(const opt of sel.options){
      const acc=S.accounts.find(a=>a.id===opt.value);
      if(acc){
        const stLabel=acc.online?'Online':(stateTag(acc.connection)==='DragonWaiting'?acc.connection_label:'Offline');
        const txt=`${acc.id} · ${acc.name===acc.id?acc.username:acc.name} (${stLabel} · Thành công: ${fmt(acc.rong_than_done||0)})`;
        if(opt.textContent!==txt)opt.textContent=txt;
      }
    }
    if(sel.value!==detail.account_id)sel.value=detail.account_id;
  }
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const meta=$('rt-live-header');
  if(meta){
    const spec=row?badgeSpec(row):null;
    const locText=detail.map_name?`${detail.map_name} (${detail.map_id}) · Khu ${detail.zone_id}`:'Chưa vào map';
    const headerSig=`${detail.account_id}:${spec?.className||''}:${spec?.text||''}:${detail.char_name||detail.username}:${locText}:${detail.hp}:${detail.mp}`;
    if(headerSig!==S.rtHeaderSig){
      S.rtHeaderSig=headerSig;
      meta.replaceChildren(row?badge(row):'',E('span',{},`${detail.server} · ${detail.char_name||detail.username}`),E('span',{},locText),E('span',{class:'hp-text'},`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`));
    }
  }
  const capBtn=$('rt-capture-map');
  if(capBtn){const dis=!canCaptureMap(detail);if(capBtn.disabled!==dis)capBtn.disabled=dis;}
  const active=isRongThanActive(detail.auto_status);
  const startBtn=$('rt-start-btn'),stopBtn=$('rt-stop-btn');
  if(startBtn&&stopBtn){
    if(startBtn.hidden!==active)startBtn.hidden=active;
    if(stopBtn.hidden!==!active)stopBtn.hidden=!active;
    if(startBtn.disabled)startBtn.disabled=false;
  }
  const stats=detail.rong_than_stats||{success_count:0,spam_count:0,cooldown_remaining_secs:null,login_in_secs:null,state_label:'',last_wish_at:'',last_wish_name:'',last_map_name:'',recent_history:[]};
  setText($('rt-cooldown-clock'),formatTimerClock(stats.cooldown_remaining_secs));
  setText($('rt-login-clock'),formatTimerClock(stats.login_in_secs));
  setText($('rt-spam-count'),`${fmt(stats.spam_count||0)} lần`);
  setText($('rt-status-text'),`Trạng thái: ${stats.state_label||autoLabel(detail.auto_status)||'Sẵn sàng'}`);
  setText($('rt-success-count'),`Thành công: ${fmt(stats.success_count)} lần`);
  setText($('rt-last-wish'),stats.last_wish_name||'—');
  setText($('rt-last-at'),stats.last_wish_at||'—');
  setText($('rt-last-map'),stats.last_map_name||'—');
  const cfgWish=(DRAGON_WISH_OPTIONS.find(([k])=>k===cfg.wish)||[])[1]||cfg.wish;
  setText($('rt-target-summary'),`${cfg.target_map_name||`Map ${cfg.target_map_id}`} (ID ${cfg.target_map_id}) · ${cfgWish}`);

  const ballsWrap=$('rt-balls-strip');
  if(ballsWrap){
    const counts=[];
    for(let id=14;id<=20;id++)counts.push(bagItemCount(detail,id));
    const ballsSig=counts.join(',');
    if(ballsSig!==S.rtBallsSig){
      S.rtBallsSig=ballsSig;
      ballsWrap.replaceChildren(...counts.map((qty,i)=>E('span',{class:`badge ${qty>0?'good':'bad'}`},`${i+1}★ (#${i+14}): ${fmt(qty)}`)));
    }
  }

  const histBox=$('rt-history-list');
  const hist=stats.recent_history||[];
  const nextHistSig=`${stats.success_count}:${hist.length}:${hist[0]?.timestamp||''}`;
  if(histBox && nextHistSig!==S.rtHistSig){
    S.rtHistSig=nextHistSig;
    histBox.replaceChildren(...(hist.length
      ?hist.map(h=>E('div',{class:'list-item'},
        E('div',{},E('strong',{},h.wish_label),E('p',{class:'subtle-note m-0'},`${h.map_name} · Khu ${h.zone_id}`)),
        E('span',{class:'subtle-note tabular'},h.timestamp)))
      :[E('p',{class:'subtle-note'},'Chưa có lịch sử gọi Rồng Thần thành công.')]));
  }

  const logScroll=$('rt-log-scroll');
  const nextSig=sanBossLogSignature(detail);
  if(logScroll && nextSig!==S.rtLogSig){
    const prevTop=logScroll.scrollTop;
    const logs=detail.logs||[];
    logScroll.replaceChildren(...(logs.length
      ?logs.map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message))
      :[E('p',{class:'subtle-note'},'Log Auto Gọi Rồng Thần sẽ xuất hiện tại đây.')]));
    if(S.rtLogFollow)logScroll.scrollTop=logScroll.scrollHeight;
    else logScroll.scrollTop=prevTop;
    S.rtLogSig=nextSig;
  }
}
function renderRongThan(force=false){
  const root=$('rongthan-view');if(!root||root.hidden)return;
  if(!S.accounts.length){
    S.rtDomAcc=null;
    root.replaceChildren(E('div',{class:'empty-state'},E('div',{class:'empty-symbol'},'🐉'),E('h3',{},'Chưa có tài khoản để Gọi Rồng Thần'),E('p',{},'Thêm tài khoản game ở tab Tài khoản trước khi cấu hình Auto Gọi Rồng Thần.'),E('button',{class:'primary',onClick:()=>accountDialog()},'＋ Thêm tài khoản')));
    return;
  }
  const detail=S.detail;
  if(!detail){
    S.rtDomAcc=null;
    const pick=selectOptions(S.accounts.map(a=>[a.id,`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'})`]),S.selected||S.accounts[0].id);
    listen(pick,'change',()=>perform(()=>selectAccount(pick.value),'select'));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value),'select')},'Tải dữ liệu acc'))));
    return;
  }
  ensureDraft(detail);
  if(!S.draft.auto_rong_than)S.draft.auto_rong_than=clone(S.defaults.auto_rong_than);
  const cfg=S.draft.auto_rong_than;
  if(!force && S.rtDomAcc===detail.account_id && $('rt-log-scroll')){
    updateRtLiveSections(detail,cfg);
    return;
  }
  S.rtDomAcc=detail.account_id;
  S.rtLogSig='';
  S.rtHistSig='';
  S.rtHeaderSig='';
  S.rtBallsSig='';

  const accSelect=E('select',{id:'rt-account-select','aria-label':'Chọn tài khoản Gọi Rồng Thần',onChange:e=>perform(()=>selectAccount(e.target.value),'select')},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Thành công: ${fmt(a.rong_than_done||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'rt-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row m-0'},
      E('button',{class:'accent-text',onClick:()=>command('connect',[detail.account_id])},'Kết nối'),
      E('button',{onClick:()=>command('disconnect',[detail.account_id])},'Ngắt')));

  const configCol=E('div',{id:'rt-config-col',class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Cấu hình Gọi Rồng Thần'),E('span',{id:'rt-dirty-note',class:`dirty-note ${S.dirty?'is-dirty':'is-synced'}`},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));

  const mapIdInput=E('input',{type:'number',min:0,max:255,step:1,required:true,value:cfg.target_map_id,'aria-label':'ID Map gọi Rồng'});
  const mapNameInput=E('input',{type:'text',maxlength:128,value:cfg.target_map_name||'','aria-label':'Tên Map gọi Rồng'});
  const matchedPreset=DRAGON_VILLAGE_PRESETS.find(p=>p.map_id===Number(cfg.target_map_id));
  const villageSelect=E('select',{'aria-label':'Chọn nhanh làng gọi Rồng'});
  for(const p of DRAGON_VILLAGE_PRESETS){
    villageSelect.append(E('option',{value:String(p.map_id),selected:matchedPreset?.map_id===p.map_id},`${p.map_name} (ID ${p.map_id})`));
  }
  villageSelect.append(E('option',{value:'custom',selected:!matchedPreset},'Tùy chỉnh theo ID Map...'));
  villageSelect.addEventListener('change',()=>{
    if(villageSelect.value==='custom')return;
    const preset=DRAGON_VILLAGE_PRESETS.find(p=>String(p.map_id)===villageSelect.value);
    if(preset){
      cfg.target_map_id=preset.map_id;
      cfg.target_map_name=preset.map_name;
      mapIdInput.value=String(preset.map_id);
      mapNameInput.value=preset.map_name;
      markRtDirty();
    }
  });
  const syncMapInputs=()=>{
    mapIdInput.setCustomValidity('');
    if(!mapIdInput.checkValidity())return;
    try{
      cfg.target_map_id=parseField(mapIdInput.value,'number');
      cfg.target_map_name=mapNameInput.value;
      const hit=DRAGON_VILLAGE_PRESETS.find(p=>p.map_id===cfg.target_map_id);
      villageSelect.value=hit?String(hit.map_id):'custom';
      markRtDirty();
    }catch(err){mapIdInput.setCustomValidity(err.message);}
  };
  mapIdInput.addEventListener('input',syncMapInputs);
  mapIdInput.addEventListener('change',syncMapInputs);
  mapNameInput.addEventListener('input',()=>{cfg.target_map_name=mapNameInput.value;markRtDirty();});

  const wishSelect=E('select',{'aria-label':'Chọn điều ước Rồng Thần'});
  for(const [val,label] of DRAGON_WISH_OPTIONS){
    wishSelect.append(E('option',{value:val,selected:String(cfg.wish)===val},label));
  }
  wishSelect.addEventListener('change',()=>{cfg.wish=wishSelect.value;markRtDirty();});

  const zoneCb=E('input',{type:'checkbox',checked:Boolean(cfg.switch_to_empty_zone),onChange:e=>{cfg.switch_to_empty_zone=e.target.checked;markRtDirty();}});
  const rtNum=(key,label,min,max)=>{
    const input=E('input',{type:'number',min,max,step:1,required:true,value:cfg[key],'aria-label':label});
    const sync=()=>{input.setCustomValidity('');if(!input.checkValidity())return;try{cfg[key]=parseField(input.value,'number');markRtDirty();}catch(err){input.setCustomValidity(err.message);}};
    input.addEventListener('input',sync);input.addEventListener('change',sync);
    return E('label',{class:'field'},E('span',{},label),input);
  };

  const locCard=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      E('strong',{},'Địa điểm gọi Rồng Thần'),
      E('button',{id:'rt-capture-map',class:'primary btn-compact',onClick:()=>{
        if(!canCaptureMap(detail)){toast('Cần acc Online với Map hợp lệ',true);return;}
        cfg.target_map_id=detail.map_id;
        cfg.target_map_name=detail.map_name;
        markRtDirty();
        renderRongThan(true);
        toast(`Đã chọn ${detail.map_name} (ID ${detail.map_id})`);
      }},'Lấy map hiện tại')),
    E('label',{class:'field'},E('span',{},'Làng gọi nhanh'),villageSelect),
    E('div',{class:'tx-loc-grid'},
      E('label',{class:'field'},E('span',{},'ID Map (0–255)'),mapIdInput),
      E('label',{class:'field'},E('span',{},'Tên Map'),mapNameInput)),
    E('label',{class:'field checkbox'},zoneCb,E('span',{},'Tự đổi sang khu vắng (ít người nhất) khi đến làng')));

  configCol.append(
    locCard,
    E('label',{class:'field'},E('span',{},'Điều ước chọn tự động (Panel A -> Panel B -> Xác nhận)'),wishSelect),
    E('div',{class:'sanboss-num-grid'},
      rtNum('pre_login_secs','Login sớm trước hồi chiêu (giây)',3,120),
      rtNum('spam_delay_ms','Delay spam NR 1s (ms)',20,5000),
      rtNum('post_wish_delay_ms','Delay sau khi ước xong (ms)',1000,30000),
      rtNum('spam_timeout_secs','Timeout spam tối đa (giây)',10,180),
      rtNum('menu_timeout_secs','Timeout chờ menu Rồng (giây)',2,60),
      rtNum('target_wishes','Số lần ước mục tiêu (0 = vô hạn)',0,10000)));

  const validateRtInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applyRt=async ids=>{
    flushActiveInput();
    if(!validateRtInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:normalizeSettings(S.draft,S.defaults)}});
    await refreshMeta();await loadWorld();
    syncDraftFromWorld({clearDirty:true});
    toast(`Đã lưu cấu hình Gọi Rồng Thần cho ${ids.length} tài khoản`);
  };
  configCol.append(
    E('div',{class:'action-row mt-xs'},
      E('button',{class:'primary',onClick:()=>perform(()=>applyRt([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applyRt([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applyRt(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=normalizeSettings(S.detail.settings,S.defaults);S.draftAccountId=S.detail.account_id;S.dirty=false;renderRongThan(true);})},'Tải lại')),
    buildPresetBar(validateRtInputs));

  const rightCol=E('div',{class:'sanboss-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Đếm ngược & Bộ 7 Ngọc Rồng (1s–7s)')),
    E('div',{class:'tx-loc-card'},
      E('div',{class:'sanboss-stat-rows'},
        E('div',{class:'sanboss-stat-row'},E('span',{},'Thời gian chờ Rồng còn lại:'),E('strong',{id:'rt-cooldown-clock',class:'sanboss-stat-big tabular'},'—')),
        E('div',{class:'sanboss-stat-row'},E('span',{},'Tự đăng nhập lại sau:'),E('strong',{id:'rt-login-clock',class:'tabular'},'—')),
        E('div',{class:'sanboss-stat-row'},E('span',{},'Số lần spam đợt này:'),E('strong',{id:'rt-spam-count',class:'tabular'},'0 lần'))),
      E('div',{id:'rt-balls-strip',class:'action-row mt-xs'})),
    E('div',{class:'sanboss-col-head mt-xs'},E('h3',{},'Lịch sử gọi thành công (lưu bền vững)')),
    E('div',{id:'rt-history-list',class:'sanboss-log-entries'}));

  const runBox=E('div',{class:'sanboss-run-box'},
    E('button',{id:'rt-start-btn',class:'trade-run-btn primary',onClick:()=>perform(async()=>{
      flushActiveInput();
      if(!validateRtInputs())return;
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:normalizeSettings(S.draft,S.defaults)}});
        await refreshMeta();
        S.dirty=false;
        const note=$('rt-dirty-note');if(note){note.textContent='Đã đồng bộ';note.className='dirty-note is-synced';}
      }
      await send('start',[detail.account_id],{kind:'AutoRongThan'});
      toast('Đã bật Auto Gọi Rồng Thần (tự đăng nhập nếu đang Offline)');
    })},'Chạy Auto Gọi Rồng Thần'),
    E('button',{id:'rt-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Gọi Rồng Thần');
    })},'Dừng Auto'),
    E('p',{id:'rt-status-text',class:'subtle-note m-0'}));

  const followCheck=E('input',{type:'checkbox',checked:S.rtLogFollow,onChange:e=>{S.rtLogFollow=e.target.checked;if(e.target.checked&&$('rt-log-scroll'))$('rt-log-scroll').scrollTop=$('rt-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Auto Gọi Rồng Thần'),E('label',{class:'field checkbox m-0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'rt-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'rt-stat-box',class:'sanboss-stat-box'},
    E('h3',{class:'section-heading'},'Thống kê Gọi Rồng Thần'),
    E('div',{id:'rt-success-count',class:'sanboss-stat-big'},'Thành công: 0 lần'),
    E('div',{class:'sanboss-stat-rows'},
      statRow('Điều ước gần nhất:','rt-last-wish'),
      statRow('Thời gian gần nhất:','rt-last-at'),
      statRow('Địa điểm gần nhất:','rt-last-map'),
      statRow('Cấu hình đích:','rt-target-summary')),
    E('button',{onClick:()=>perform(async()=>{await send('reset_rong_than_stats',[detail.account_id]);toast('Đã đặt lại bộ đếm & lịch sử Rồng Thần');})},'Reset bộ đếm'));

  root.replaceChildren(
    topBar,
    E('div',{class:'sanboss-mid'},configCol,rightCol),
    E('div',{class:'sanboss-bottom'},runBox,logCol,statBox));

  updateRtLiveSections(detail,cfg);
}
document.querySelectorAll('[data-nav]').forEach(button=>button.addEventListener('click',()=>{({presets:presetsDialog,servers:serversDialog,guide:guideDialog,dashboard:()=>setNav('dashboard'),trade:()=>setNav('trade'),bootstrap:()=>setNav('bootstrap'),sanboss:()=>setNav('sanboss'),sannoel:()=>setNav('sannoel'),sanvankhi:()=>setNav('sanvankhi'),trichxuat:()=>setNav('trichxuat'),farmquai:()=>setNav('farmquai'),rongthan:()=>setNav('rongthan')})[button.dataset.nav]?.();}));
$('theme-toggle')?.addEventListener('click',()=>applyTheme(document.documentElement.dataset.theme==='light'?'dark':'light'));
$('toggle-password')?.addEventListener('click',()=>{
  const pwd=$('login-password'),btn=$('toggle-password');
  if(!pwd||!btn)return;
  const show=pwd.type==='password';
  pwd.type=show?'text':'password';
  btn.setAttribute('aria-pressed',String(show));
  btn.setAttribute('aria-label',show?'Ẩn mật khẩu':'Hiện mật khẩu');
  const old=btn.querySelector('svg');
  if(old)old.replaceWith(svgIcon(show?'eyeOff':'eye',''));
});
$('transfer-btn')?.addEventListener('click',transferDialog);
document.addEventListener('keydown',event=>{
  if($('login-view') && !$('login-view').hidden)return;
  if($('dialog')?.open)return;
  const active=document.activeElement;
  if(event.key==='/' && S.nav==='dashboard' && (!active || !['INPUT','TEXTAREA','SELECT'].includes(active.tagName))){
    event.preventDefault();
    $('search')?.focus();
  }else if(event.key==='Escape' && active===$('search')){
    if($('search').value){$('search').value='';S.search='';renderRows();}
    $('search').blur();
  }
});
const initialSession=session;
try{
  await loadSchema();initialSession.signal.throwIfAborted();
  const user=await api('session');initialSession.signal.throwIfAborted();
  S.csrf=user.csrf;$('owner-name').textContent=user.username;
  await enter(initialSession);
}catch(error){if(!initialSession.signal.aborted){showLogin();if(!S.schema.length)$('login-error').textContent=error.message;}}
