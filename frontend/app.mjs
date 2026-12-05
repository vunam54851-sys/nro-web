import {AUTO_NAMES,ITEM_BOSS_DETECTOR_NORMAL,ITEM_BOSS_DETECTOR_VIP,clone,stateTag,autoLabel,autoTag,nextId,visibleAccounts,totals,cleanSelection,getPath,setPath,parseField,manualAllowed,applyFastDelays,applyUseSpeedLevel,applyFastGopBuy,computeTradeTurns,isNumericField,canRetryTravel,canCaptureMap,captureDestination,chooseShopItem,isSanBossActive,bagItemCount,isAttackSkill,mergeBossRows,toggleBossName,toggleSkillId,selectAllLiveBosses,isTrichXuatActive,isFarmQuaiActive,canCaptureLocation,captureTrichXuatLocation,captureFarmQuaiLocation,parseMobTemplateFilter,groupBagConsumables,parseDurationSeconds,formatShortDuration,upsertTrichXuatItem,removeTrichXuatItem,formatCountdownSecs,hoursToMinutes,minutesToHoursText,toggleDisconnectOnHaoTai} from './model.mjs';
const $=id=>document.getElementById(id), fmt=value=>Number(value||0).toLocaleString('vi-VN');
const base=String(window.NRO_CONFIG?.apiBase||'').replace(/\/$/,'');
const split=Boolean(base && new URL(base).origin!==location.origin);
const S={meta:[],accounts:[],presets:{},servers:{},defaults:null,fast:null,detail:null,selected:null,checked:new Set(),filter:'all',search:'',tab:'overview',nav:'dashboard',draft:null,dirty:false,section:'general',trade:null,tradeDraft:null,tradeDirty:false,sanBossTab:'normal',sanBossSearch:'',sanBossManual:'',sanBossLogFollow:true,sanBossDomAcc:null,sanBossDomTab:null,sanBossPickerSig:'',sanBossLogSig:'',txLogFollow:true,txDomAcc:null,txLogSig:'',fqLogFollow:true,fqDomAcc:null,fqLogSig:'',fqSkillSig:'',socket:null,retry:null,retryMs:1000,loggedIn:false,pending:false,csrf:'',token:sessionStorage.getItem('nro_session_token')||'',schema:[],logFollow:true,renderKey:null};

function E(tag,attrs={},...children){
  const el=document.createElement(tag);
  for(const [key,value] of Object.entries(attrs)){
    if(key.startsWith('on') && typeof value==='function') el.addEventListener(key.slice(2).toLowerCase(),value);
    else if(['value','checked','disabled','hidden','selected','readOnly','required'].includes(key)) el[key]=value;
    else if(value!==null && value!==undefined) el.setAttribute(key,value);
  }
  for(const child of children.flat(Infinity)) if(child!==null && child!==undefined) el.append(child instanceof Node?child:document.createTextNode(String(child)));
  return el;
}
function toast(message,error=false){const item=E('div',{class:`toast${error?' error':''}`},message);$('toasts').append(item);setTimeout(()=>item.remove(),6500);}
async function api(path,{method='GET',body,silent=false}={}){
  const headers={};if(body!==undefined)headers['Content-Type']='application/json';
  if(S.token)headers.Authorization=`Bearer ${S.token}`;
  if(method!=='GET' && S.csrf)headers['X-CSRF-Token']=S.csrf;
  const response=await fetch(`${base}/api/${path}`,{method,headers,credentials:split?'omit':'same-origin',body:body===undefined?undefined:JSON.stringify(body)});
  const data=await response.json().catch(()=>({error:'Phản hồi máy chủ không hợp lệ'}));
  if(!response.ok){if(response.status===401 && S.loggedIn)showLogin();throw new Error(data.error||`Yêu cầu thất bại (${response.status})`);}
  return data;
}
async function perform(task){if(S.pending)return;S.pending=true;try{await task();}catch(error){toast(error.message,true);}finally{S.pending=false;}}
function connection(online,text){$('connection-dot').classList.toggle('online',online);$('connection-text').textContent=text;}
function showLogin(){S.loggedIn=false;S.csrf='';S.token='';sessionStorage.removeItem('nro_session_token');clearTimeout(S.retry);if(S.socket){S.socket.onclose=null;S.socket.close();S.socket=null;}$('login-view').hidden=false;$('app-view').hidden=true;$('login-password').value='';S.detail=null;S.draft=null;S.dirty=false;$('account-rows').replaceChildren();$('detail-content').replaceChildren();if($('dialog').open)$('dialog').close();}
async function refreshMeta(){
  const data=await api('bootstrap');S.meta=data.accounts;S.presets=data.presets.presets;S.servers=data.servers;S.defaults=data.defaults;S.fast=data.fast;
  S.checked=cleanSelection(S.checked,S.meta);if(S.selected && !S.meta.some(a=>a.id===S.selected)){S.selected=null;S.detail=null;S.draft=null;S.dirty=false;}
}
function acceptWorld(data){
  S.accounts=data.accounts;S.detail=data.detail;S.checked=cleanSelection(S.checked,S.accounts);
  if(data.trade){S.trade=data.trade;if(!S.tradeDraft||(S.trade.running&&!$('dialog').open)||(!S.tradeDirty&&!$('dialog').open))S.tradeDraft=clone(data.trade.config);}
  if(S.detail && !S.draft)S.draft=clone(S.detail.settings);
  renderRows();renderMetrics();renderDetail();if(S.nav==='trade')renderTrade();if(S.nav==='sanboss')renderSanBoss(false);if(S.nav==='trichxuat')renderTrichXuat(false);if(S.nav==='farmquai')renderFarmQuai(false);$('last-update').textContent=`Cập nhật ${new Date().toLocaleTimeString('vi-VN')}`;
}
async function loadWorld(){acceptWorld(await api(`world${S.selected?`?account=${encodeURIComponent(S.selected)}`:''}`));}
async function enter(){await refreshMeta();S.loggedIn=true;$('login-view').hidden=true;$('app-view').hidden=false;await loadWorld();connectSocket();}
async function connectSocket(){
  if(!S.loggedIn)return;clearTimeout(S.retry);connection(false,'Đang đồng bộ…');
  try{
    const {ticket}=await api('ws-ticket',{method:'POST'});if(!S.loggedIn)return;
    const origin=new URL(base||location.origin);origin.protocol=origin.protocol==='https:'?'wss:':'ws:';origin.pathname='/api/ws';origin.search=`ticket=${encodeURIComponent(ticket)}`;
    const socket=new WebSocket(origin);S.socket=socket;
    socket.onopen=()=>{if(socket!==S.socket)return;S.retryMs=1000;connection(true,'Backend trực tuyến');socket.send(JSON.stringify({account:S.selected}));};
    socket.onmessage=event=>{if(socket!==S.socket)return;try{acceptWorld(JSON.parse(event.data));}catch{toast('Không đọc được cập nhật trạng thái',true);}};
    socket.onclose=()=>{if(socket!==S.socket || !S.loggedIn)return;connection(false,'Đang nối lại dashboard…');S.retry=setTimeout(connectSocket,S.retryMs);S.retryMs=Math.min(10000,S.retryMs*2);};
    socket.onerror=()=>socket.close();
  }catch(error){if(S.loggedIn){connection(false,'Chưa kết nối backend');S.retry=setTimeout(connectSocket,5000);}}
}
async function selectAccount(id){
  if(id===S.selected)return;
  if(S.dirty && !await confirmDialog('Đổi tài khoản?','Bạn có thay đổi cài đặt chưa áp dụng. Bỏ bản nháp để xem tài khoản khác?','Bỏ bản nháp'))return;
  S.selected=id;S.detail=null;S.draft=null;S.dirty=false;S.renderKey=null;
  if(S.socket?.readyState===WebSocket.OPEN)S.socket.send(JSON.stringify({account:id}));
  await loadWorld();
  if(S.nav==='sanboss')renderSanBoss(true);
  if(S.nav==='trichxuat')renderTrichXuat(true);
  if(S.nav==='farmquai')renderFarmQuai(true);
}
function renderMetrics(){const v=totals(S.accounts);$('metric-online').replaceChildren(String(v.online),E('span',{},`/ ${S.accounts.length}`));for(const key of ['running','paused','ruby','coupon'])$(`metric-${key}`).textContent=fmt(v[key]);$('nav-count').textContent=S.accounts.length;$('account-count').textContent=S.accounts.length;}
function badge(account){
  const auto=autoTag(account.auto_status),tag=stateTag(account.connection);
  const text=account.is_dead?'Đang chết':account.online?({Running:'Đang chạy',Paused:'Tạm dừng',Stopped:'Đã dừng'}[auto]||'Online'):account.connection_label;
  return E('span',{class:`badge ${account.is_dead||tag==='Error'?'bad':account.online&&auto!=='Paused'?'good':'wait'}`,title:autoLabel(account.auto_status)},text);
}
function renderRows(){
  const rows=visibleAccounts(S.accounts,S.filter,S.search), body=$('account-rows');
  body.replaceChildren(...rows.map(account=>{
    const box=E('input',{type:'checkbox',checked:S.checked.has(account.id),'aria-label':`Tick ${account.id}`,onClick:event=>event.stopPropagation(),onChange:event=>{event.target.checked?S.checked.add(account.id):S.checked.delete(account.id);renderChecked();}});
    return E('tr',{class:account.id===S.selected?'selected':'',tabindex:'0','aria-label':`Xem ${account.id}`,onClick:()=>perform(()=>selectAccount(account.id)),onKeydown:event=>{if(event.key==='Enter'){event.preventDefault();perform(()=>selectAccount(account.id));}}},E('td',{},box),E('td',{},E('div',{class:'account-name'},account.id),E('div',{class:'account-sub'},`${account.name===account.id?account.username:account.name} · ${account.server}`)),E('td',{},badge(account)),E('td',{class:'hp-text'},`${fmt(account.hp)} / ${fmt(account.hp_full)}`,E('br'),`${fmt(account.mp)} KI`),E('td',{},account.map),E('td',{},`${account.bag_used}/${account.bag_total}`),E('td',{class:'hp-text'},`${fmt(account.ruby)} / ${fmt(account.coupon)}`));
  }));
  $('accounts-empty').hidden=S.accounts.length>0;$('no-results').hidden=!S.accounts.length||rows.length>0;$('visible-count').textContent=`${rows.length} / ${S.accounts.length} tài khoản`;
  renderChecked();
}
function renderChecked(){const rows=visibleAccounts(S.accounts,S.filter,S.search);$('selected-count').textContent=`${S.checked.size} đã tick`;$('check-all').checked=rows.length>0&&rows.every(a=>S.checked.has(a.id));$('check-all').indeterminate=rows.some(a=>S.checked.has(a.id))&&!$('check-all').checked;document.querySelectorAll('[data-bulk]').forEach(button=>button.disabled=S.checked.size===0);}
async function send(action,ids=S.selected?[S.selected]:[],extra={}){if(!ids.length)throw new Error('Hãy chọn tài khoản');await api('commands',{method:'POST',body:{ids,action,...extra}});await loadWorld();}
function changeTab(tab){S.tab=tab;S.renderKey=null;renderDetail(true);}
function renderDetail(force=false){
  const detail=S.detail;$('detail-empty').hidden=Boolean(detail);$('detail-active').hidden=!detail;if(!detail)return;
  $('detail-title').textContent=detail.account_id;$('detail-server').textContent=`${detail.server} · ${detail.char_name||detail.username}`;
  const row=S.accounts.find(a=>a.id===detail.account_id);$('detail-status').replaceChildren(row?badge(row):'',E('p',{class:'subtle-note'},autoLabel(detail.auto_status)));
  if(detail.auto_restart_remaining_secs!=null)$('detail-status').append(E('p',{class:'subtle-note'},`Tự khôi phục sau ${detail.auto_restart_remaining_secs}s; đã thử ${detail.auto_restart_attempts}/2 lần. Bấm Dừng để hủy.`));
  if(detail.auto_disconnect_remaining_secs!=null)$('detail-status').append(E('p',{class:'subtle-note'},`Tự ngắt kết nối sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}${detail.auto_disconnect_at_label?` (lúc ${detail.auto_disconnect_at_label})`:''}`));
  document.querySelectorAll('[data-tab]').forEach(button=>button.classList.toggle('active',button.dataset.tab===S.tab));
  if($('capture-map'))$('capture-map').disabled=!canCaptureMap(detail);
  if(!force && $('detail-content').contains(document.activeElement) && document.activeElement.matches('input,textarea,select'))return;
  if(S.tab==='settings' && !force && $('settings-form'))return;
  if(S.tab==='npc'){
    const key=`${detail.account_id}:${detail.interaction_revision}:${manualAllowed(detail)}:${detail.npcs.length}`;
    if(!force && key===S.renderKey)return;S.renderKey=key;
  }
  const content=$('detail-content');const scroll=content.scrollTop;
  const renderers={overview:renderOverview,settings:renderSettings,bag:renderBag,npc:renderNpc,log:renderLog};
  content.replaceChildren(renderers[S.tab](detail));
  if(S.tab==='log' && S.logFollow)content.scrollTop=content.scrollHeight;else content.scrollTop=scroll;
}
function actionButton(label,action,extra={},className=''){return E('button',{class:className,onClick:()=>perform(()=>send(action,undefined,extra))},label);}
function renderOverview(detail){
  const wrap=E('div'),cell=(label,value)=>E('div',{class:'info-cell'},E('span',{},label),E('strong',{},value));
  wrap.append(E('div',{class:'info-grid'},cell('Nhân vật',detail.char_name||'Chưa vào game'),cell('Bản đồ',detail.map_name?`${detail.map_name} · Khu ${detail.zone_id}`:'—'),cell('HP / KI',`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`),cell('Túi đồ',`${detail.bag.slots.filter(Boolean).length}/${detail.bag.slots.length} ô`),cell('Vàng / Ngọc',`${fmt(detail.xu)} / ${fmt(detail.luong)}`),cell('Ngọc khóa',fmt(detail.luong_khoa))));
  wrap.append(E('div',{class:'action-row'},actionButton('Kết nối','connect',{},'accent-text'),actionButton('Ngắt kết nối','disconnect'),actionButton('Hồi sinh','revive'),actionButton('Về nhà','return_home')));
  const auto=E('select',{'aria-label':'Loại Auto'});for(const [value,label]of Object.entries(AUTO_NAMES))auto.append(E('option',{value},label));
  wrap.append(E('div',{class:'section-line'}),E('h3',{},'Điều khiển Auto'),E('div',{class:'action-row'},auto,E('button',{class:'primary',onClick:()=>perform(()=>send('start',undefined,{kind:auto.value}))},'Bắt đầu'),E('button',{disabled:!canRetryTravel(detail),onClick:()=>perform(()=>send('retry_travel'))},'Thử lại Capsule'),actionButton('Dừng Auto','stop')));
  wrap.append(E('p',{class:'subtle-note'},'Capsule VIP 194 tự đưa Gộp về Đảo Kamê (5), Mua Nhiều/NPC về map đã cấu hình. Tối đa 3 lần, 10 giây/lần; Thử lại Capsule giữ tiến độ, Bắt đầu tạo lượt Auto mới.'));
  wrap.append(E('p',{class:'subtle-note'},'Đóng tab hoặc đăng xuất không dừng Auto. Dừng/Ngắt thủ công hủy tự tiếp tục; Auto đang chạy giữ tiến độ qua reconnect.'));
  const zone=E('input',{type:'number',min:'0',max:'127',value:detail.zone_id<0?0:detail.zone_id,'aria-label':'Khu muốn chuyển'});
  wrap.append(E('div',{class:'action-row'},zone,E('button',{onClick:()=>perform(()=>send('change_zone',undefined,{zone:parseField(zone.value,'number')}))},'Chuyển khu')));
  const text=E('input',{placeholder:'Nội dung chat / lệnh game','aria-label':'Chat game',maxlength:'1000',autocomplete:'off'});
  const chat=E('form',{class:'action-row',onSubmit:event=>{event.preventDefault();perform(async()=>{await send('chat',undefined,{text:text.value});text.value='';});}},text,E('button',{type:'submit'},'Gửi chat'));
  wrap.append(chat);return wrap;
}
function renderBag(detail){
  const wrap=E('div'),entries=detail.bag.slots.map((item,index)=>({item,index})).filter(v=>v.item);
  wrap.append(E('h3',{},`${entries.length} vật phẩm trong hành trang`));
  const table=E('table',{class:'bag-table'},E('thead',{},E('tr',{},...['Ô / ID','Số lượng','Thao tác'].map(v=>E('th',{},v))))),body=E('tbody');
  for(const {item,index}of entries)body.append(E('tr',{},E('td',{},`Ô ${index} · #${item.template_id}`,E('p',{class:'subtle-note'},item.info||item.content||'')),E('td',{},fmt(item.quantity)),E('td',{},E('button',{disabled:!manualAllowed(detail),onClick:()=>perform(()=>send('use_slot',undefined,{slot:index}))},'Dùng'))));
  table.append(body);wrap.append(table);const box=detail.bag.box_slots.map((item,index)=>({item,index})).filter(v=>v.item);if(box.length){wrap.append(E('h3',{},'Rương đồ'));for(const {item,index}of box)wrap.append(E('div',{class:'list-item'},`Ô ${index} · #${item.template_id}`,E('strong',{},fmt(item.quantity))));}if(!entries.length)wrap.append(E('p',{class:'subtle-note'},'Chưa có dữ liệu túi; hãy kết nối acc.'));return wrap;
}
function renderLog(detail){
  const check=E('input',{type:'checkbox',checked:S.logFollow,onChange:event=>{S.logFollow=event.target.checked;}});
  return E('div',{},E('div',{class:'log-toolbar'},E('span',{},`${detail.logs.length} dòng gần nhất`),E('label',{class:'field checkbox'},check,E('span',{},'Theo dõi mới'))),E('div',{class:'log-entries'},...(detail.logs.length?detail.logs.map(log=>E('div',{class:`log-entry ${log.level}`},E('time',{},log.time),log.message)):[E('p',{class:'subtle-note'},'Log sẽ xuất hiện sau khi gửi lệnh hoặc kết nối.')])));
}
function markDirty(){S.dirty=true;const note=$('dirty-note');if(note)note.textContent='Có thay đổi chưa áp dụng';}
function renderSettings(){
  if(!S.draft)S.draft=clone(S.detail?.settings||S.defaults);
  const wrap=E('div',{id:'settings-form'}),select=E('select',{'aria-label':'Nhóm cài đặt',value:S.section,onChange:event=>{S.section=event.target.value;renderDetail(true);}});
  for(const section of S.schema)select.append(E('option',{value:section.key,selected:section.key===S.section},section.title));
  wrap.append(select,E('p',{class:'subtle-note'},'Cấu hình đang xem là bản nháp. Áp dụng cho acc, các acc đã tick, hoặc toàn bộ tài khoản để lưu.'),E('p',{id:'dirty-note',class:'dirty-note'},S.dirty?'Có thay đổi chưa áp dụng':'Đã đồng bộ cấu hình'));
  const section=S.schema.find(v=>v.key===S.section)||S.schema[0];
  if(['auto_mua_nhieu','npc_menu_helper'].includes(section.key))wrap.append(E('div',{class:'action-row'},E('button',{id:'capture-map',disabled:!canCaptureMap(S.detail),onClick:()=>{captureDestination(S.draft,section.key,S.detail);markDirty();renderDetail(true);}},'Lấy map hiện tại')));
  if(['auto_dung_nhanh','auto_gop'].includes(section.key))wrap.append(E('div',{class:'action-row'},E('button',{onClick:()=>{applyUseSpeedLevel(S.draft,section.key,1);markDirty();renderDetail(true);}},'Mức 1 (5ms × 1 · ~200 gói/s)'),E('button',{onClick:()=>{applyUseSpeedLevel(S.draft,section.key,2);markDirty();renderDetail(true);}},'Mức 2 (5ms × 2 · ~400 gói/s)'),...(section.key==='auto_gop'?[E('button',{onClick:()=>{applyFastGopBuy(S.draft);markDirty();renderDetail(true);}},'Mua Bánh/HN trần (520ms + gửi thẳng)')]:[])));
  if(section.key==='auto_gop')wrap.append(E('p',{class:'subtle-note'},'Gộp tự dùng Capsule VIP 194 về Đảo Kamê (ID 5). Đến đúng map, chờ ổn định 1,5 giây rồi tiếp tục tab/vòng đang chạy.'));
  for(const [index,group]of section.groups.entries()){
    const fields=E('details',{class:'settings-group',...(index===0?{open:''}:{})},E('summary',{},group.title));
    for(const field of group.fields){
      const path=section.key==='general'?field.key:`${section.key}.${field.key}`,value=getPath(S.draft,path);
      let input;
      if(field.options){input=E('select',{'aria-label':field.label});for(const [v,label]of field.options)input.append(E('option',{value:String(v),selected:Number(value)===v},label));}
      else if(field.type==='boolean')input=E('input',{type:'checkbox',checked:value,'aria-label':field.label});
      else input=E('input',{type:isNumericField(field)?'number':'text',value:Array.isArray(value)?value.join(', '):value??'',...(isNumericField(field)?{min:field.min,max:field.max,step:1,required:field.type==='number'}:{}),'aria-label':field.label});
      const change=()=>{input.setCustomValidity('');try{if(isNumericField(field)&&!input.checkValidity())return;setPath(S.draft,path,parseField(field.type==='boolean'?input.checked:input.value,field.type));markDirty();}catch(error){input.setCustomValidity(error.message);}};
      input.addEventListener('change',change);if(isNumericField(field)||field.type==='string')input.addEventListener('input',change);
      fields.append(E('label',{class:`field${field.type==='boolean'?' checkbox':''}`},...(field.type==='boolean'?[input,E('span',{},field.label)]:[E('span',{},field.label),input]),field.help?E('small',{},field.help):null));
    }wrap.append(fields);
  }
  wrap.append(E('p',{class:'subtle-note'},'Mua/Gộp/NPC giữ cấu hình của lần chạy; Dừng rồi Bắt đầu lượt mới để nhận các thay đổi. Dùng Nhanh và cài đặt khôi phục nhận ngay.'),E('div',{class:'action-row'},E('button',{onClick:()=>{applyFastDelays(S.draft,S.fast);markDirty();renderDetail(true);}},'Đặt delay nhanh cho 3 Auto'),E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=clone(S.detail.settings);S.dirty=false;renderDetail(true);})},'Tải lại')));
  const presetChoice=selectOptions(Object.entries(S.presets).map(([key,v])=>[key,`${v.label} (${key})`]),S.savePreset||S.meta.find(a=>a.id===S.selected)?.preset||Object.keys(S.presets)[0]);
  presetChoice.addEventListener('change',()=>{S.savePreset=presetChoice.value;});
  wrap.append(E('div',{class:'action-row'},labeled('Preset đang chọn',presetChoice),E('button',{onClick:()=>perform(async()=>{for(const input of wrap.querySelectorAll('input'))if(!input.reportValidity())return;await overwritePreset(presetChoice.value);})},'Lưu đè preset đang chọn')));
  const apply=async ids=>{for(const control of wrap.querySelectorAll('input'))if(!control.reportValidity())return;if(!ids.length)throw new Error('Chưa chọn tài khoản');await api('settings',{method:'PUT',body:{ids,settings:S.draft}});S.dirty=false;await refreshMeta();await loadWorld();renderDetail(true);toast(`Đã áp dụng và lưu cho ${ids.length} tài khoản`);};
  wrap.append(E('div',{class:'settings-actions'},E('button',{class:'primary',onClick:()=>perform(()=>apply([S.selected]))},'Áp dụng acc này'),E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>apply([...S.checked]))},'Áp acc đã tick'),E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng bản nháp đang xem?','Áp cho tất cả'))await apply(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),E('button',{onClick:()=>presetSaveDialog()},'Lưu preset')));
  return wrap;
}

function renderNpc(detail){
  const wrap=E('div'),enabled=manualAllowed(detail);
  wrap.append(E('p',{class:'subtle-note'},enabled?'Chọn NPC trong map hiện tại để mở menu hoặc cửa hàng.':'Kết nối và Dừng Auto trước khi thao tác NPC thủ công. Các lựa chọn cũ tự hết hiệu lực khi menu thay đổi.'));
  for(const npc of detail.npcs){const id=npc.template_id,label=({39:'Santa',18:'Karin · Zeno',56:'Shop Hồng Ngọc',66:'Nồi bánh · Điểm',92:'Shop Bánh'})[id]||`NPC ${id}`;
    wrap.append(E('div',{class:'list-item'},E('div',{},E('p',{},label),E('small',{},`ID ${id} · ${npc.x}, ${npc.y}`)),E('button',{disabled:!enabled,onClick:()=>perform(()=>send('open_npc',undefined,{npc:id}))},'Mở menu')));
  }
  if(!detail.npcs.length)wrap.append(E('p',{class:'subtle-note'},'Chưa có NPC trong dữ liệu bản đồ.'));
  if(detail.npc_menu){const menu=detail.npc_menu,revision=detail.interaction_revision;
    const box=E('section',{class:'npc-menu'},E('h3',{},`NPC ${menu.npc_id}`),E('p',{},menu.say));
    menu.options.forEach((label,option)=>box.append(E('button',{disabled:!enabled,onClick:()=>perform(()=>send('confirm_menu',undefined,{npc:menu.npc_id,option,revision}))},label)));
    wrap.append(box);
  }
  if(detail.client_input){const formInfo=detail.client_input,revision=detail.interaction_revision;
    const form=E('form',{class:'npc-menu'}),inputs=[];form.append(E('h3',{},formInfo.title));
    for(const name of formInfo.field_names){const input=E('input',{required:true,autocomplete:'off',maxlength:'256',type:/mật khẩu|password/i.test(name)?'password':'text'});inputs.push(input);form.append(E('label',{class:'field'},E('span',{},name),input));}
    form.append(E('button',{type:'submit',class:'primary',disabled:!enabled},'Gửi biểu mẫu'));
    form.addEventListener('submit',event=>{event.preventDefault();perform(async()=>{await send('input',undefined,{values:inputs.map(v=>v.value),revision});inputs.forEach(v=>v.value='');});});wrap.append(form);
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
function openDialog(title,content,onClose){const dialog=$('dialog');$('dialog-title').textContent=title;$('dialog-content').replaceChildren(content);dialog.onclose=()=>{onClose?.();$('dialog-content').replaceChildren();};if(!dialog.open)dialog.showModal();}
function confirmDialog(title,message,label='Xác nhận'){return new Promise(resolve=>{let accepted=false;openDialog(title,E('div',{},E('p',{class:'muted'},message),E('div',{class:'dialog-actions'},E('button',{onClick:()=>$('dialog').close()},'Hủy'),E('button',{class:'danger',onClick:()=>{accepted=true;$('dialog').close();}},label))),()=>resolve(accepted));});}
function selectOptions(options,value){const select=E('select');for(const [key,label]of options)select.append(E('option',{value:key,selected:key===value},label));return select;}
function labeled(label,input){return E('label',{},label,input);}
function accountDialog(edit=false){
  const current=edit?S.meta.find(v=>v.id===S.selected):null;if(edit&&!current)return;
  const id=E('input',{required:true,value:current?.id||nextId(S.meta),readOnly:edit,pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64'}),user=E('input',{required:true,value:current?.username||'',autocomplete:'off',maxlength:'200'}),password=E('input',{type:'password',required:!edit,autocomplete:'new-password',maxlength:'256',placeholder:edit?'Để trống để giữ mật khẩu hiện tại':''});
  const server=selectOptions(Object.keys(S.servers).map(v=>[v,v]),current?.server||Object.keys(S.servers)[0]),preset=selectOptions(Object.entries(S.presets).map(([key,v])=>[key,v.label]),current?.preset||Object.keys(S.presets)[0]),auto=E('input',{type:'checkbox',checked:current?.auto_connect||false});
  const form=E('form',{class:'dialog-form'},labeled('ID trong dashboard',id),labeled('Tài khoản game',user),labeled('Mật khẩu game',password),E('div',{class:'small-grid'},labeled('Server',server),labeled('Preset',preset)),E('label',{class:'check'},auto,'Tự kết nối khi backend khởi động'),E('p',{class:'subtle-note'},edit?'Đổi server có hiệu lực ở lần kết nối tiếp theo.':'Tài khoản được lưu trên backend. Mật khẩu đã lưu không hiển thị lại trong dashboard.'),E('div',{class:'dialog-actions'},E('button',{type:'button',onClick:()=>$('dialog').close()},'Hủy'),E('button',{type:'submit',class:'primary'},edit?'Lưu thay đổi':'Thêm tài khoản')));
  form.addEventListener('submit',event=>{event.preventDefault();perform(async()=>{await api(edit?`accounts/${encodeURIComponent(current.id)}`:'accounts',{method:edit?'PUT':'POST',body:{id:id.value,server:server.value,username:user.value,password:password.value,preset:preset.value,auto_connect:auto.checked,overrides:null}});password.value='';const created=id.value;$('dialog').close();await refreshMeta();await loadWorld();if(!edit)await selectAccount(created);toast(edit?'Đã lưu thay đổi tài khoản':'Đã thêm tài khoản');});});
  openDialog(edit?'Sửa tài khoản':'Thêm tài khoản',form);
}
async function removeAccounts(ids){
  if(!ids.length)throw new Error('Chưa chọn tài khoản');
  if(!await confirmDialog(`Xóa ${ids.length} tài khoản?`,`${ids.join(', ')}. Kết nối và Auto của các acc này sẽ dừng. Chỉ xóa khỏi dashboard, không xóa tài khoản game.`,'Xóa khỏi dashboard'))return;
  await api('accounts/delete',{method:'POST',body:{ids}});await refreshMeta();await loadWorld();toast('Đã xóa và lưu danh sách tài khoản');
}
function presetSaveDialog(){
  const key=E('input',{required:true,pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64',placeholder:'vi-du: farm_chung'}),label=E('input',{required:true,maxlength:'200',placeholder:'Tên dễ nhớ'});
  const config=clone(S.draft||S.detail?.settings||S.defaults);
  const form=E('form',{class:'dialog-form'},labeled('Mã preset',key),labeled('Tên hiển thị',label),E('p',{class:'subtle-note'},'Lưu toàn bộ cấu hình bản nháp thành preset. Áp preset để dùng chung cho các acc.'),E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu preset')));
  form.addEventListener('submit',event=>{event.preventDefault();perform(async()=>{if(S.presets[key.value]&&!await confirmDialog('Ghi đè preset?',`Preset ${key.value} đã tồn tại. Cập nhật cấu hình dùng chung?`,'Cập nhật preset'))return;await api(`presets/${encodeURIComponent(key.value)}`,{method:'PUT',body:{label:label.value,settings:config}});$('dialog').close();await refreshMeta();toast('Đã lưu preset');});});openDialog('Lưu preset mới',form);
}
async function overwritePreset(name){
  if(!S.presets[name])throw new Error('Hãy chọn preset cần lưu đè');
  const config=clone(S.draft||S.detail?.settings||S.defaults);
  if(!await confirmDialog('Lưu đè preset đang chọn?',`Lưu bản nháp vào preset ${name}? Các acc dùng preset này và không có cấu hình riêng sẽ nhận thay đổi.`,'Lưu đè preset'))return;
  await api(`presets/${encodeURIComponent(name)}`,{method:'PUT',body:{label:S.presets[name].label,settings:config}});
  await refreshMeta();await loadWorld();toast('Đã lưu preset trên backend; giữ lại qua update khi dùng volume dữ liệu');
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
  file.addEventListener('change',()=>{
    source=null;commit.disabled=true;report.textContent='';
    const selected=file.files[0],revision=++previewRevision;if(!selected)return;
    if(S.pending){report.textContent='Đang xử lý thao tác khác. Hãy chọn lại file sau khi hoàn tất.';return;}
    perform(async()=>{
    if(selected.size>16*1024*1024)throw new Error('File JSON tối đa 16 MiB');
    const text=await selected.text();
    const result=await api('accounts/import',{method:'POST',body:{json:text,preview:true}});
    if(revision!==previewRevision||!file.isConnected)return;
    source=text;report.textContent=`Thêm ${result.report.added}, cập nhật ${result.report.updated} acc trùng ID; nhập ${result.report.presets} preset. Các acc trong file sẽ ngắt Auto/kết nối và ở Offline. Các preset/server cùng mã được cập nhật.`;commit.disabled=false;
    });
  });
  const download=ids=>perform(async()=>{
    const bundle=await api('accounts/export',{method:'POST',body:{ids}});
    const url=URL.createObjectURL(new Blob([JSON.stringify(bundle,null,2)],{type:'application/json'}));
    const link=E('a',{href:url,download:`nro-accounts-${new Date().toISOString().replace(/[:.]/g,'-')}.json`});document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),1000);toast('Đã xuất JSON kèm mật khẩu game và preset');
  });
  openDialog('Import / Export tài khoản JSON',E('div',{class:'dialog-form'},
    E('p',{class:'subtle-note'},'File chứa mật khẩu game, server, preset và cấu hình riêng. Giữ file ở nơi riêng tư. Dùng được giữa desktop và web.'),
    E('div',{class:'action-row'},E('button',{onClick:()=>download([])},'Xuất toàn bộ'),E('button',{disabled:!S.checked.size,onClick:()=>download([...S.checked])},'Xuất acc đã tick')),
    labeled('Chọn JSON để kiểm tra trước khi nhập',file),report,E('div',{class:'dialog-actions'},commit)),()=>{source=null;previewRevision++;file.value='';});
}
function presetEditor(name){
  const existing=S.presets[name],draft=clone(existing?.settings||S.defaults),key=E('input',{required:true,value:name||'',readOnly:Boolean(name),pattern:'[A-Za-z0-9_.-]{1,64}',maxlength:'64'}),label=E('input',{required:true,value:existing?.label||'',maxlength:'200'}),form=E('form',{class:'dialog-form'},labeled('Mã preset',key),labeled('Tên hiển thị',label));
  for(const section of S.schema){const block=E('details',{class:'settings-group'},E('summary',{},section.title));
    if(['auto_mua_nhieu','npc_menu_helper'].includes(section.key))block.append(E('button',{type:'button',disabled:!canCaptureMap(S.detail),onClick:()=>{captureDestination(draft,section.key,S.detail);for(const input of block.querySelectorAll('[data-setting]')){const value=getPath(draft,input.dataset.setting);input.value=value??'';input.setCustomValidity('');}}},'Lấy map acc đang xem'));
    if(section.key==='auto_gop')block.append(E('p',{class:'subtle-note'},'Gộp dùng Capsule VIP 194 về Đảo Kamê (5).'));
    for(const group of section.groups){block.append(E('h3',{},group.title));for(const field of group.fields){const path=section.key==='general'?field.key:`${section.key}.${field.key}`,value=getPath(draft,path);let input;
      if(field.options)input=selectOptions(field.options.map(([v,label])=>[String(v),label]),String(value));else if(field.type==='boolean')input=E('input',{type:'checkbox',checked:value});else input=E('input',{type:isNumericField(field)?'number':'text',value:Array.isArray(value)?value.join(', '):value??'',...(isNumericField(field)?{min:field.min,max:field.max,required:field.type==='number'}: {})});
      if(field.key.startsWith('destination.'))input.dataset.setting=path;
      input.addEventListener('change',()=>{input.setCustomValidity('');try{setPath(draft,path,parseField(field.type==='boolean'?input.checked:input.value,field.type));}catch(error){input.setCustomValidity(error.message);}});block.append(E('label',{class:field.type==='boolean'?'check':''},...(field.type==='boolean'?[input,field.label]:[field.label,input])));
    }}form.append(block);
  }
  form.append(E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu preset')));form.addEventListener('submit',event=>{event.preventDefault();perform(async()=>{await api(`presets/${encodeURIComponent(key.value)}`,{method:'PUT',body:{label:label.value,settings:draft}});$('dialog').close();await refreshMeta();toast('Đã lưu preset; cấu hình riêng của acc được giữ lại');});});openDialog(name?'Sửa preset':'Tạo preset',form);
}
function presetsDialog(){
  const content=E('div');for(const [name,preset]of Object.entries(S.presets)){
    content.append(E('div',{class:'list-item'},E('div',{},E('p',{},preset.label),E('small',{},name)),E('div',{class:'action-row'},E('button',{onClick:()=>presetEditor(name)},'Sửa'),E('button',{disabled:!S.selected&&!S.checked.size,onClick:()=>perform(async()=>{const ids=S.checked.size?[...S.checked]:[S.selected];await api('apply-preset',{method:'POST',body:{ids,name}});S.draft=null;S.dirty=false;await refreshMeta();await loadWorld();$('dialog').close();renderDetail(true);toast(`Đã áp preset cho ${ids.length} acc`);})},'Áp acc tick / chọn'),E('button',{class:'danger-text',onClick:()=>perform(async()=>{if(await confirmDialog('Xóa preset?',`Xóa ${preset.label}? Preset đang được acc sử dụng sẽ được giữ lại.`,'Xóa preset')){await api(`presets/${encodeURIComponent(name)}`,{method:'DELETE'});await refreshMeta();presetsDialog();}})},'Xóa'))));
  }content.append(E('div',{class:'dialog-actions'},E('button',{class:'primary',onClick:()=>presetEditor(null)},'Tạo preset')),E('p',{class:'subtle-note'},'Nút Áp dùng các acc đã tick; nếu chưa tick thì dùng acc đang xem. Acc có cấu hình riêng chỉ đổi khi bạn áp preset lại.'));openDialog('Preset cấu hình',content);
}
function serversDialog(){
  const content=E('div');for(const [name,endpoint]of Object.entries(S.servers))content.append(E('div',{class:'list-item'},E('div',{},E('p',{},name),E('small',{},`${endpoint.host}:${endpoint.port}`)),E('div',{class:'action-row'},E('button',{onClick:()=>serverEditor(name)},'Sửa'),E('button',{class:'danger-text',onClick:()=>perform(async()=>{if(await confirmDialog('Xóa server?',`Xóa ${name} khỏi danh sách? Server đang được acc sử dụng không thể xóa.`,'Xóa server')){await api(`servers/${encodeURIComponent(name)}`,{method:'DELETE'});await refreshMeta();serversDialog();}})},'Xóa'))));content.append(E('div',{class:'dialog-actions'},E('button',{class:'primary',onClick:()=>serverEditor(null)},'Thêm server')));openDialog('Máy chủ game',content);
}
function serverEditor(name){const current=S.servers[name],key=E('input',{required:true,value:name||'',readOnly:Boolean(name),pattern:'[A-Za-z0-9_.-]{1,64}'}),host=E('input',{required:true,value:current?.host||'',placeholder:'Địa chỉ IP hoặc tên miền'}),port=E('input',{required:true,type:'number',min:1,max:65535,value:current?.port||14445});
  const form=E('form',{class:'dialog-form'},labeled('Tên server',key),labeled('Địa chỉ',host),labeled('Cổng',port),E('p',{class:'subtle-note'},'Thay đổi địa chỉ có hiệu lực ở lần kết nối tiếp theo của các acc dùng server này.'),E('div',{class:'dialog-actions'},E('button',{type:'submit',class:'primary'},'Lưu server')));form.addEventListener('submit',event=>{event.preventDefault();perform(async()=>{await api(`servers/${encodeURIComponent(key.value)}`,{method:'PUT',body:{host:host.value.trim(),port:Number(port.value)}});$('dialog').close();await refreshMeta();toast('Đã lưu server');});});openDialog(name?'Sửa server':'Thêm server',form);
}
function guideDialog(){openDialog('Bắt đầu với NRO Control',E('div',{class:'guide-content'},E('p',{},'1. Thêm tài khoản game, chọn server và kết nối. Xem Log nếu server từ chối đăng nhập.'),E('p',{},'2. Chọn acc, vào Cài đặt để chỉnh Auto. Áp dụng cho acc, các acc đã tick hoặc TẤT CẢ; lưu preset để dùng lại.'),E('p',{},'3. Mua Nhiều: mở NPC / Shop, chọn vật phẩm để lấy cả NPC và map đích; kiểm tra số lượng rồi áp dụng và Bắt đầu. Có thể nhập ID/tên map hoặc dùng Lấy map hiện tại.'),E('p',{},'4. Gộp tự về Đảo Kamê (5); Mua Nhiều/NPC tự về map cấu hình bằng Capsule VIP 194. Cần có VIP trong túi; không tự mua hoặc dùng Capsule thường 193. Chưa có tìm đường đi bộ qua map.'),E('p',{},'5. Capsule thử tối đa 3 lần, 10 giây/lần. Thiếu VIP hoặc lỗi đích sẽ tạm dừng, giữ tiến độ. Xử lý xong bấm Thử lại Capsule trong Tổng quan; nút Bắt đầu tạo lượt mới. Đến đúng map chờ ổn định 1,5 giây và NPC trước khi tiếp tục.'),E('p',{},'6. Khi chết: hồi sinh, sau 2 giây thử về nhà, đến 5 giây chưa thành công thì reconnect. Sau khi sống/map mới xác nhận, Auto sẽ dùng Capsule quay lại map đích nếu cần.'),E('p',{},'Đóng trình duyệt hoặc đăng xuất không dừng các worker. Ngắt kết nối hủy tự tiếp tục. Nếu backend khởi động lại, cấu hình còn lưu nhưng bạn cần Bắt đầu Auto lại; hạn mức trong RAM của lần chạy không được khôi phục.'),E('p',{},'Các Auto Pha Lê, Độ Kiếp, Phân Rã và Doanh Trại chưa triển khai trên bản web; bản web hỗ trợ Dùng Nhanh, Mua Nhiều, Gộp, NPC Menu, Auto Giao Dịch, Auto Săn Boss và Auto Trích Xuất TT.')));}

$('login-form').addEventListener('submit',async event=>{event.preventDefault();const button=event.submitter||$('login-form').querySelector('button[type=submit]');button.disabled=true;$('login-error').textContent='';try{const value=await api('login',{method:'POST',body:{username:$('login-user').value,password:$('login-password').value,bearer:split}});S.csrf=value.csrf;S.token=value.token||'';if(S.token)sessionStorage.setItem('nro_session_token',S.token);$('owner-name').textContent=value.username;$('login-password').value='';await enter();}catch(error){$('login-error').textContent=error.message;}finally{button.disabled=false;}});
$('logout').addEventListener('click',()=>perform(async()=>{await api('logout',{method:'POST'});showLogin();toast('Đã đăng xuất dashboard. Auto trên backend vẫn tiếp tục.');}));
$('dialog-close').addEventListener('click',()=>$('dialog').close());
$('add-account').addEventListener('click',()=>accountDialog());$('add-first').addEventListener('click',()=>accountDialog());
$('edit-account').addEventListener('click',()=>accountDialog(true));$('delete-account').addEventListener('click',()=>perform(()=>removeAccounts([S.selected])));
$('search').addEventListener('input',event=>{S.search=event.target.value;renderRows();});
$('filters').addEventListener('click',event=>{const button=event.target.closest('[data-filter]');if(!button)return;S.filter=button.dataset.filter;document.querySelectorAll('[data-filter]').forEach(b=>b.classList.toggle('active',b===button));renderRows();});
$('check-all').addEventListener('change',event=>{for(const account of visibleAccounts(S.accounts,S.filter,S.search))event.target.checked?S.checked.add(account.id):S.checked.delete(account.id);renderRows();});
$('detail-tabs').addEventListener('click',event=>{const button=event.target.closest('[data-tab]');if(button)changeTab(button.dataset.tab);});
document.querySelectorAll('[data-bulk]').forEach(button=>button.addEventListener('click',()=>perform(async()=>{const ids=[...S.checked],action=button.dataset.bulk;if(action==='delete')await removeAccounts(ids);else{await send(action,ids,action==='start'?{kind:$('bulk-auto').value}:{});toast(`Đã gửi lệnh cho ${ids.length} acc`);}})));
const TRADE_ITEMS=[[1581,'Hộp HN SS (1581)'],[1337,'Bánh Thập Cẩm (1337)'],[459,'Phiếu Giảm Giá (459)'],[1583,'Vé Zeno (1583)']];
const TRADE_MAPS=['Làng Moori','Đảo Kamê','Làng Aru','Làng Kakarot','Siêu thị'];
function setNav(target){
  S.nav=target;
  document.querySelectorAll('[data-nav]').forEach(b=>b.classList.toggle('active',b.dataset.nav===target));
  $('dashboard-view').hidden=target!=='dashboard';
  $('trade-view').hidden=target!=='trade';
  $('sanboss-view').hidden=target!=='sanboss';
  $('trichxuat-view').hidden=target!=='trichxuat';
  $('farmquai-view').hidden=target!=='farmquai';
  if(target==='trade')renderTrade(true);
  if(target==='sanboss'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id));
    renderSanBoss(true);
  }
  if(target==='trichxuat'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id));
    renderTrichXuat(true);
  }
  if(target==='farmquai'){
    if(!S.selected && S.accounts.length)perform(()=>selectAccount(S.accounts[0].id));
    renderFarmQuai(true);
  }
}
async function saveTradeConfig(nextCfg=S.tradeDraft){
  if(!nextCfg)return;
  S.tradeDraft=nextCfg;
  const res=await api('trade/config',{method:'PUT',body:nextCfg});
  S.trade=res.trade;S.tradeDraft=clone(res.trade.config);S.tradeDirty=false;
  renderTrade(true);
}
function pickSendersDialog(){
  const snapCfg=clone(S.tradeDraft||S.trade?.config);if(!snapCfg)return;
  const chosen=new Set(snapCfg.sender_ids);
  const list=E('div',{class:'dialog-form'});
  for(const acc of S.accounts){
    if(acc.id===snapCfg.receiver_id)continue;
    const cb=E('input',{type:'checkbox',checked:chosen.has(acc.id),onChange:e=>{e.target.checked?chosen.add(acc.id):chosen.delete(acc.id);}});
    list.append(E('label',{class:'check'},cb,`${acc.id} · ${acc.name} (${acc.online?'Online':'Offline'} · 1581: ${fmt(acc.ruby)})`));
  }
  const ordered=()=>[...snapCfg.sender_ids.filter(id=>chosen.has(id)),...[...chosen].filter(id=>!snapCfg.sender_ids.includes(id))];
  list.append(E('div',{class:'dialog-actions'},E('button',{type:'button',onClick:()=>$('dialog').close()},'Hủy'),E('button',{type:'button',class:'primary',onClick:()=>perform(async()=>{const next=clone(S.tradeDraft||snapCfg);next.sender_ids=ordered();S.tradeDirty=true;await saveTradeConfig(next);$('dialog').close();toast(`Đã chọn ${next.sender_ids.length} acc gửi vào hàng chờ`);})},'Lưu hàng chờ')));
  openDialog('Chọn các Acc giao dịch (Hàng chờ)',list);
}
function pickReceiverDialog(){
  const snapCfg=clone(S.tradeDraft||S.trade?.config);if(!snapCfg)return;
  const list=E('div',{class:'dialog-form'});
  for(const acc of S.accounts){
    list.append(E('div',{class:'list-item'},E('div',{},E('p',{},`${acc.id} · ${acc.name}`),E('small',{},`${acc.online?'Online':'Offline'} · ${acc.map} · 1581: ${fmt(acc.ruby)}`)),E('button',{type:'button',class:snapCfg.receiver_id===acc.id?'primary':'',onClick:()=>perform(async()=>{const next=clone(S.tradeDraft||snapCfg);next.receiver_id=acc.id;next.sender_ids=next.sender_ids.filter(id=>id!==acc.id);S.tradeDirty=true;await saveTradeConfig(next);$('dialog').close();toast(`Đã chọn Acc nhận: ${acc.id}`);})},snapCfg.receiver_id===acc.id?'Đang chọn':'Chọn')));
  }
  openDialog('Chọn 1 Acc nhận giao dịch',list);
}
function renderTrade(force=false){
  const root=$('trade-view');if(!root||root.hidden)return;
  if(!force && root.contains(document.activeElement) && ['INPUT','SELECT'].includes(document.activeElement.tagName))return;
  const t=S.trade||{running:false,status:'Chưa chạy',queue_items:[],receiver_info:null,total_trades_done:0,total_items_traded:0,logs:[]};
  const cfg=S.tradeDraft||(t.config?clone(t.config):{sender_ids:[],receiver_id:null,item_id:1581,keep_qty:400000,qty_per_trade:200000,delay_between_trades_ms:5500,delay_lock_accept_ms:300,map_name:'Làng Mori',zone_id:5,resume_auto:true,auto_disconnect_hours_enabled:false,auto_disconnect_minutes:300});
  S.tradeDraft=cfg;
  const locked=Boolean(t.running);

  // Khối trên: 2 cột (Acc giao dịch | Acc nhận GD)
  const queueRows=cfg.sender_ids.map((id,idx)=>{
    const live=t.queue_items?.find(r=>r.account_id===id);
    const acc=S.accounts.find(a=>a.id===id);
    const qty=live?live.item_qty:(cfg.item_id===1581?(acc?.ruby||0):cfg.item_id===459?(acc?.coupon||0):0);
    const turns=live&&!S.tradeDirty?live.turns:computeTradeTurns(qty,cfg.keep_qty,cfg.qty_per_trade);
    const move=dir=>perform(async()=>{const next=clone(S.tradeDraft||cfg);const ni=idx+dir;if(ni<0||ni>=next.sender_ids.length)return;[next.sender_ids[idx],next.sender_ids[ni]]=[next.sender_ids[ni],next.sender_ids[idx]];S.tradeDirty=true;await saveTradeConfig(next);});
    const remove=()=>perform(async()=>{const next=clone(S.tradeDraft||cfg);next.sender_ids.splice(idx,1);S.tradeDirty=true;await saveTradeConfig(next);});
    return E('div',{class:`trade-queue-row${live?.active?' active':''}`},
      E('div',{},E('strong',{},`${idx+1}. ${id}`),E('span',{class:'muted'},` (${live?.char_name||acc?.name||id}) — `),E('strong',{},`Số lượt: ${turns}`),E('small',{class:'muted'},` · Túi: ${fmt(qty)}`)),
      E('div',{class:'action-row'},E('button',{disabled:locked||idx===0,onClick:()=>move(-1)},'▲'),E('button',{disabled:locked||idx===cfg.sender_ids.length-1,onClick:()=>move(1)},'▼'),E('button',{class:'danger-text',disabled:locked,onClick:remove},'✕')));
  });
  const leftCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},E('h3',{},`Acc giao dịch (Hàng chờ: ${cfg.sender_ids.length})`),E('div',{class:'action-row'},
      E('button',{disabled:locked||!S.checked.size,onClick:()=>perform(async()=>{const next=clone(S.tradeDraft||cfg);const ids=[...S.checked].filter(id=>id!==next.receiver_id);next.sender_ids=[...new Set([...next.sender_ids,...ids])];S.tradeDirty=true;await saveTradeConfig(next);toast(`Đã thêm ${ids.length} acc tick vào hàng chờ`);})},'Lấy các acc đã tick'),
      E('button',{disabled:locked,onClick:()=>pickSendersDialog()},'Chọn từ DS'))),
    E('div',{class:'trade-queue-list'},...(queueRows.length?queueRows:[E('p',{class:'subtle-note'},'Chưa chọn acc giao dịch nào. Bấm "Chọn từ DS" hoặc tick acc ở tab Tài khoản rồi bấm "Lấy các acc đã tick".')])));

  const recv=t.receiver_info;
  const rightCol=E('div',{class:'trade-col'},
    E('div',{class:'trade-col-head'},E('h3',{},'Acc nhận GD'),E('button',{disabled:locked,onClick:()=>pickReceiverDialog()},'Chọn acc')),
    recv?E('div',{class:'trade-queue-row active'},E('div',{},E('strong',{},`1. ${recv.account_id}`),E('span',{class:'muted'},` (${recv.char_name})`),E('div',{class:'muted'},`${recv.online?'Online':'Offline'} · ${recv.map_zone} · Item ${cfg.item_id}: ${fmt(recv.item_qty)}`))):E('p',{class:'subtle-note'},'Chưa chọn Acc nhận giao dịch (chỉ chọn 1 acc).'));

  // Khối giữa: Cấu hình
  const itemSelect=E('select',{disabled:locked,onChange:e=>{const v=Number(e.target.value);if(v>=0){cfg.item_id=v;S.tradeDirty=true;renderTrade(true);}}},
    ...TRADE_ITEMS.map(([id,label])=>E('option',{value:String(id),selected:cfg.item_id===id},label)),
    E('option',{value:'-1',selected:!TRADE_ITEMS.some(([id])=>id===cfg.item_id)},'ID tùy chỉnh…'));
  const numInput=(key,min,max)=>E('input',{type:'number',min,max,step:1,disabled:locked,value:cfg[key],onInput:e=>{const v=Number(e.target.value);if(Number.isFinite(v)){cfg[key]=Math.trunc(v);S.tradeDirty=true;}}});
  const mapInput=E('input',{type:'text',list:'trade-map-list',disabled:locked,value:cfg.map_name,onInput:e=>{cfg.map_name=e.target.value;S.tradeDirty=true;}});
  const mapList=E('datalist',{id:'trade-map-list'},...TRADE_MAPS.map(m=>E('option',{value:m})));
  const resumeCheck=E('input',{type:'checkbox',disabled:locked,checked:cfg.resume_auto,onChange:e=>{cfg.resume_auto=e.target.checked;S.tradeDirty=true;}});
  const tradeDiscCheck=E('input',{type:'checkbox',disabled:locked,checked:Boolean(cfg.auto_disconnect_hours_enabled),onChange:e=>{cfg.auto_disconnect_hours_enabled=e.target.checked;S.tradeDirty=true;}});
  const tradeDiscHoursInput=E('input',{type:'text',disabled:locked,value:minutesToHoursText(cfg.auto_disconnect_minutes??300),placeholder:'5 hoặc 1.5','aria-label':'Giờ online tự ngắt Acc nhận'});
  const syncTradeHours=()=>{
    tradeDiscHoursInput.setCustomValidity('');
    try{cfg.auto_disconnect_minutes=hoursToMinutes(tradeDiscHoursInput.value);S.tradeDirty=true;}
    catch(err){tradeDiscHoursInput.setCustomValidity(err.message);}
  };
  tradeDiscHoursInput.addEventListener('input',syncTradeHours);tradeDiscHoursInput.addEventListener('change',syncTradeHours);

  const formGrid=E('div',{class:'trade-form-grid'},
    E('label',{class:'field'},E('span',{},'Chọn Items nhanh'),itemSelect),
    E('label',{class:'field'},E('span',{},'Hoặc nhập ID Item'),numInput('item_id',0,32767)),
    E('label',{class:'field'},E('span',{},'Nhập số giữ lại trong túi'),numInput('keep_qty',0,2000000000),E('small',{},'Số lượt = floor((Túi - Giữ lại) / SL mỗi lần)')),
    E('label',{class:'field'},E('span',{},'Số lượng / lần GD'),numInput('qty_per_trade',1,2000000000)),
    E('label',{class:'field'},E('span',{},'Delay mỗi lượt (ms)'),numInput('delay_between_trades_ms',200,60000)),
    E('label',{class:'field'},E('span',{},'Delay Khóa & XN (ms)'),numInput('delay_lock_accept_ms',50,10000)),
    E('label',{class:'field'},E('span',{},'Map giao dịch (Capsule VIP 194)'),mapInput,mapList),
    E('label',{class:'field'},E('span',{},'Khu'),numInput('zone_id',0,99)),
    E('label',{class:'field checkbox'},resumeCheck,E('span',{},'Quay lại Auto cũ sau khi GD xong')),
    E('label',{class:'field checkbox'},tradeDiscCheck,E('span',{},'Tự ngắt kết nối Acc nhận theo giờ')),
    E('label',{class:'field'},E('span',{},'Số giờ online Acc nhận'),tradeDiscHoursInput,E('small',{},'Tính từ lúc bấm Chạy Auto GD (hỗ trợ số lẻ vd: 1.5)')));

  const validateTradeInputs=()=>{
    for(const inp of formGrid.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };

  // Khối dưới: 3 cột (Chạy/Dừng | Log GD | Thống kê Nhận GD)
  const runBox=E('div',{class:'trade-run-box'},
    E('button',{class:`trade-run-btn ${locked?'danger':'primary'}`,onClick:()=>perform(async()=>{
      if(locked){const res=await api('trade/stop',{method:'POST'});S.trade=res.trade;toast('Đã dừng Auto Giao Dịch');renderTrade(true);}
      else{
        if(!validateTradeInputs())return;
        try{await saveTradeConfig(S.tradeDraft);const res=await api('trade/start',{method:'POST'});S.trade=res.trade;toast('Đã bắt đầu Auto Giao Dịch');renderTrade(true);}
        catch(err){await loadWorld();renderTrade(true);throw err;}
      }
    })},locked?'Dừng Auto GD':'Chạy Auto GD'),
    E('button',{disabled:locked||!S.tradeDirty,onClick:()=>perform(async()=>{if(!validateTradeInputs())return;await saveTradeConfig();toast('Đã lưu cấu hình Auto Giao Dịch');})},'Lưu cấu hình'),
    t.disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt Acc nhận sau ${formatCountdownSecs(t.disconnect_remaining_secs)}${t.disconnect_at_label?` (${t.disconnect_at_label})`:''}`):null,
    E('p',{class:'subtle-note'},t.status||'Chưa chạy'));

  const activeLabel=t.running?(t.active_sender_id?`Đang chạy: ${t.active_sender_id} → ${cfg.receiver_id||'--'} (lượt ${t.active_sender_turn}/${t.active_sender_target})`:`Đang chuẩn bị Acc nhận: ${cfg.receiver_id||'--'}`):'Chưa chạy';
  const logBox=E('div',{class:'trade-log-box'},E('div',{class:'trade-col-head'},E('strong',{},'Log GD'),E('span',{class:`badge ${t.running?'good':'wait'}`},activeLabel)),...(t.logs?.length?t.logs.slice().reverse().map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message)):[E('p',{class:'subtle-note'},'Log giao dịch sẽ hiện tại đây khi chạy.')]));

  const statBox=E('div',{class:'trade-stat-box'},
    E('h3',{style:'margin:0;font-size:.95rem'},'Nhận GD'),
    E('div',{class:'trade-stat-big'},`Đã GD ${fmt(t.total_trades_done)} lần`),
    E('p',{class:'subtle-note'},`Tổng item ${cfg.item_id}: ${fmt(t.total_items_traded)}`),
    t.active_sender_id?E('p',{class:'subtle-note'},`Đang xử lý: ${t.active_sender_id} (${t.active_sender_turn}/${t.active_sender_target})`):null);

  root.replaceChildren(
    E('div',{class:'trade-top'},leftCol,rightCol),
    formGrid,
    E('div',{class:'trade-bottom'},runBox,logBox,statBox));
}

function markSanBossDirty(){
  S.dirty=true;
  const note=$('sb-dirty-note');
  if(note)note.textContent='Có thay đổi chưa lưu';
}
function sanBossPickerSignature(detail,cfg){
  return [
    detail.account_id,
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
function updateSanBossTabBadges(cfg){
  const bN=$('sb-tab-normal'),bV=$('sb-tab-vip'),bS=$('sb-tab-skills');
  if(bN)bN.textContent=`Boss thường 1296 (${(cfg.selected_bosses_normal||[]).length})`;
  if(bV)bV.textContent=`Boss VIP 1728 (${(cfg.selected_bosses_vip||[]).length})`;
  if(bS){
    const n=(cfg.selected_skill_ids||[]).length;
    bS.textContent=`Skill đánh Boss (${n?n:'Tự động'})`;
  }
}
function renderSanBossPickerRows(detail,cfg){
  const listEl=$('sb-picker-list');if(!listEl)return;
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
          markSanBossDirty();updateSanBossTabBadges(cfg);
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
    const btnAll=$('sb-btn-select-all'),btnClear=$('sb-btn-clear-all');
    if(btnAll)btnAll.disabled=!live.length;
    if(btnClear)btnClear.disabled=!selected.length;
    if(!rows.length){
      listEl.replaceChildren(E('p',{class:'subtle-note'},'Chưa có danh sách boss. Kết nối Online rồi bấm "Tải DS Boss" hoặc nhập tên thủ công.'));
    }else{
      listEl.replaceChildren(...rows.map(row=>{
        const cb=E('input',{type:'checkbox',checked:row.selected,onChange:e=>{
          if(isVip)cfg.selected_bosses_vip=toggleBossName(cfg.selected_bosses_vip,row.name,e.target.checked);
          else cfg.selected_bosses_normal=toggleBossName(cfg.selected_bosses_normal,row.name,e.target.checked);
          markSanBossDirty();updateSanBossTabBadges(cfg);
          if($('sb-btn-clear-all'))$('sb-btn-clear-all').disabled=!(isVip?cfg.selected_bosses_vip:cfg.selected_bosses_normal).length;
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
function updateSanBossLiveSections(detail,cfg){
  const sel=$('sb-account-select');
  if(sel){
    for(const opt of sel.options){
      const acc=S.accounts.find(a=>a.id===opt.value);
      if(acc)opt.textContent=`${acc.id} · ${acc.name===acc.id?acc.username:acc.name} (${acc.online?'Online':'Offline'} · Hạ: ${fmt(acc.san_boss_killed||0)})`;
    }
    if(sel.value!==detail.account_id)sel.value=detail.account_id;
  }
  const row=S.accounts.find(a=>a.id===detail.account_id);
  const meta=$('sb-live-header');
  if(meta){
    const mapText=detail.map_name?`${detail.map_name} · Khu ${detail.zone_id}`:'Chưa vào map';
    const restartEl=detail.auto_restart_remaining_secs!=null?E('span',{class:'badge wait'},`Khôi phục sau ${detail.auto_restart_remaining_secs}s (${detail.auto_restart_attempts}/2)`):null;
    const discBadge=detail.auto_disconnect_remaining_secs!=null?E('span',{class:'badge wait'},`Ngắt sau ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}`):null;
    meta.replaceChildren(row?badge(row):'',E('span',{},`${detail.server} · ${detail.char_name||detail.username}`),E('span',{},mapText),E('span',{class:'hp-text'},`${fmt(detail.hp)} HP · ${fmt(detail.mp)} KI`),restartEl,discBadge);
  }
  const active=isSanBossActive(detail.auto_status);
  const online=detail.connection==='Online';
  const startBtn=$('sb-start-btn'),stopBtn=$('sb-stop-btn');
  if(startBtn&&stopBtn){
    startBtn.hidden=active;stopBtn.hidden=!active;
    startBtn.disabled=!online;
  }
  for(const [id,needOnline] of [['sb-btn-scan-normal',true],['sb-btn-scan-vip',true],['sb-btn-scan-skills',true]]){
    const btn=$(id);if(btn)btn.disabled=!online&&needOnline;
  }
  const stats=detail.san_boss_stats||{killed_count:0,skipped_count:0,active_skip_count:0,active_boss_name:'',damage_elapsed_ms:0,state_label:''};
  const stEl=$('sb-status-text');
  if(stEl)stEl.textContent=`TT: ${stats.state_label||autoLabel(detail.auto_status)||'Sẵn sàng'}`;
  const killedEl=$('sb-killed');if(killedEl)killedEl.textContent=`Đã hạ được: ${fmt(stats.killed_count)}`;
  const skippedEl=$('sb-skipped');if(skippedEl)skippedEl.textContent=`${fmt(stats.skipped_count)} (>${cfg.boss_damage_timeout_sec}s)`;
  const activeSkipEl=$('sb-active-skip');if(activeSkipEl)activeSkipEl.textContent=fmt(stats.active_skip_count);
  const targetEl=$('sb-target');if(targetEl)targetEl.textContent=stats.active_boss_name||'Chưa có';
  const dmgEl=$('sb-damage-time');if(dmgEl)dmgEl.textContent=stats.damage_elapsed_ms>0?`${(stats.damage_elapsed_ms/1000).toFixed(1)}s / ${cfg.boss_damage_timeout_sec}s`:'—';
  const cntN=bagItemCount(detail,ITEM_BOSS_DETECTOR_NORMAL),cntV=bagItemCount(detail,ITEM_BOSS_DETECTOR_VIP);
  const detN=$('sb-det-normal'),detV=$('sb-det-vip');
  if(detN)detN.textContent=cntN>0?`Có (${fmt(cntN)})`:'Hết';
  if(detV)detV.textContent=cntV>0?`Có (${fmt(cntV)})`:'Hết';
  const discEl=$('sb-disc-countdown');
  if(discEl){
    if(!S.draft?.auto_disconnect_hours_enabled)discEl.textContent='Đang tắt';
    else if(detail.auto_disconnect_remaining_secs!=null)discEl.textContent=`Còn ${formatCountdownSecs(detail.auto_disconnect_remaining_secs)}${detail.auto_disconnect_at_label?` (${detail.auto_disconnect_at_label})`:''}`;
    else discEl.textContent='Đang bật · đợi kết nối';
  }
  const qTitle=$('sb-queue-title');
  if(qTitle)qTitle.textContent=`Hàng đợi Boss (15s · bay khi ≤${cfg.boss_teleport_lead_ms??1000}ms)`;
  const q=stats.boss_queue||[];
  const qCount=$('sb-queue-count');
  if(qCount)qCount.textContent=q.length?`${q.length} boss`:'Trống';
  const qList=$('sb-queue-list');
  if(qList){
    qList.replaceChildren(...(q.length
      ?q.map(b=>E('div',{class:'sanboss-queue-item',title:b.info||''},
        E('strong',{},b.name),
        E('span',{class:'muted'},b.is_vip?'VIP 1728':'1296'),
        E('span',{class:`sanboss-queue-pill ${b.ready?'ready':'wait'}`},b.ready?(b.remaining_secs>0?'Sẵn sàng (bay sớm)':'Sẵn sàng'):`Chờ ${b.remaining_secs}s`)))
      :[E('p',{class:'subtle-note',style:'margin:0'},'Chưa có boss đang chọn nào trong hàng đợi.')]));
  }

  const logScroll=$('sb-log-scroll');
  const nextLogSig=sanBossLogSignature(detail);
  if(logScroll && nextLogSig!==S.sanBossLogSig){
    const prevTop=logScroll.scrollTop;
    const logs=detail.logs||[];
    logScroll.replaceChildren(...(logs.length
      ?logs.map(l=>E('div',{class:`log-entry ${l.level}`},E('time',{},l.time),l.message))
      :[E('p',{class:'subtle-note'},'Log săn boss sẽ xuất hiện tại đây khi kết nối hoặc chạy Auto.')]));
    if(S.sanBossLogFollow)logScroll.scrollTop=logScroll.scrollHeight;
    else logScroll.scrollTop=prevTop;
    S.sanBossLogSig=nextLogSig;
  }
  const nextPickerSig=sanBossPickerSignature(detail,cfg);
  if(nextPickerSig!==S.sanBossPickerSig && !$('sb-picker-list')?.contains(document.activeElement)){
    updateSanBossTabBadges(cfg);
    renderSanBossPickerRows(detail,cfg);
  }
}
function renderSanBoss(force=false){
  const root=$('sanboss-view');if(!root||root.hidden)return;
  if(!S.accounts.length){
    S.sanBossDomAcc=null;
    root.replaceChildren(E('div',{class:'empty-state'},E('div',{class:'empty-symbol'},'⚔'),E('h3',{},'Chưa có tài khoản để Săn Boss'),E('p',{},'Thêm tài khoản game ở tab Tài khoản trước khi cấu hình Auto Săn Boss.'),E('button',{class:'primary',onClick:()=>accountDialog()},'＋ Thêm tài khoản')));
    return;
  }
  const detail=S.detail;
  if(!detail){
    S.sanBossDomAcc=null;
    const pick=selectOptions(S.accounts.map(a=>[a.id,`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'})`]),S.selected||S.accounts[0].id);
    pick.addEventListener('change',()=>perform(()=>selectAccount(pick.value)));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value))},'Tải dữ liệu acc'))));
    return;
  }
  if(!S.draft)S.draft=clone(detail.settings||S.defaults);
  const cfg=S.draft.auto_san_boss;
  if(!force && S.sanBossDomAcc===detail.account_id && S.sanBossDomTab===S.sanBossTab && $('sb-log-scroll')){
    updateSanBossLiveSections(detail,cfg);
    return;
  }
  S.sanBossDomAcc=detail.account_id;
  S.sanBossDomTab=S.sanBossTab;
  S.sanBossLogSig='';

  const accSelect=E('select',{id:'sb-account-select','aria-label':'Chọn tài khoản Săn Boss',onChange:e=>perform(()=>selectAccount(e.target.value))},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Hạ: ${fmt(a.san_boss_killed||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'sb-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row',style:'margin:0'},
      E('button',{class:'accent-text',onClick:()=>perform(()=>send('connect',[detail.account_id]))},'Kết nối'),
      E('button',{onClick:()=>perform(()=>send('disconnect',[detail.account_id]))},'Ngắt'),
      E('button',{onClick:()=>perform(()=>send('revive',[detail.account_id]))},'Hồi sinh'),
      E('button',{onClick:()=>perform(()=>send('return_home',[detail.account_id]))},'Về nhà')));

  const configCol=E('div',{class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Cấu hình Auto Săn Boss'),E('span',{id:'sb-dirty-note',class:'dirty-note'},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
  const sbBool=(key,label)=>{
    const cb=E('input',{type:'checkbox',checked:Boolean(cfg[key]),onChange:e=>{cfg[key]=e.target.checked;markSanBossDirty();}});
    return E('label',{class:'field checkbox'},cb,E('span',{},label));
  };
  const sbNum=(key,label,min,max)=>{
    const input=E('input',{type:'number',min,max,step:1,required:true,value:cfg[key],'aria-label':label});
    const sync=()=>{input.setCustomValidity('');if(!input.checkValidity())return;try{cfg[key]=parseField(input.value,'number');markSanBossDirty();}catch(err){input.setCustomValidity(err.message);}};
    input.addEventListener('input',sync);input.addEventListener('change',sync);
    return E('label',{class:'field'},E('span',{},label),input);
  };
  if(cfg.auto_attack_ak===undefined)cfg.auto_attack_ak=true;
  if(cfg.boss_teleport_lead_ms===undefined)cfg.boss_teleport_lead_ms=1000;
  configCol.append(
    E('div',{class:'sanboss-check-grid'},sbBool('use_detector_normal','Dùng máy dò Boss thường (1296)'),sbBool('use_detector_vip','Dùng máy dò Boss VIP (1728)')),
    E('div',{class:'sanboss-num-grid'},
      sbNum('delay_switch_boss_ms','Delay đổi boss (ms)',50,30000),
      sbNum('boss_damage_timeout_sec','Quá dame (giây)',1,120),
      sbNum('boss_teleport_lead_ms','Bay trước hết 15s (ms)',0,15000),
      sbNum('home_rescan_delay_ms','Quét lại tại nhà (ms)',200,60000),
      sbNum('eat_pean_percent','Ăn đậu HP/KI (%)',5,95)),
    E('div',{class:'sanboss-check-grid'},
      sbBool('auto_attack_ak','Tự đánh liên tục (ak)'),
      sbBool('auto_pick','Nhặt đồ boss rơi'),
      sbBool('verify_loot_pickup','Xác minh nhặt sạch đồ'),
      sbBool('auto_eat_pean','Ăn đậu & thu hoạch đậu'),
      sbBool('tan_sat_nguoi','Tàn sát người trong map'),
      sbBool('hide_detector_ui','Ẩn UI máy dò Boss'),
      sbBool('go_home_when_empty','Về nhà khi hết boss'),
      sbBool('return_home_on_dead','Về nhà khi chết'),
      sbBool('revive_in_place_on_dead','Hồi sinh tại chỗ')));

  const validateSanBossInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applySanBoss=async ids=>{
    if(!validateSanBossInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:S.draft}});
    S.dirty=false;await refreshMeta();await loadWorld();
    if(S.detail)S.draft=clone(S.detail.settings);
    renderSanBoss(true);
    toast(`Đã lưu cấu hình Săn Boss cho ${ids.length} tài khoản`);
  };
  const discHoursCheck=E('input',{type:'checkbox',checked:Boolean(S.draft.auto_disconnect_hours_enabled),onChange:e=>{S.draft.auto_disconnect_hours_enabled=e.target.checked;markSanBossDirty();updateSanBossLiveSections(detail,cfg);}});
  const discHoursInput=E('input',{type:'text',class:'sanboss-disc-hours',value:minutesToHoursText(S.draft.auto_disconnect_minutes??300),placeholder:'5','aria-label':'Số giờ online tự ngắt kết nối'});
  const syncSbHours=()=>{
    discHoursInput.setCustomValidity('');
    try{S.draft.auto_disconnect_minutes=hoursToMinutes(discHoursInput.value);markSanBossDirty();}
    catch(err){discHoursInput.setCustomValidity(err.message);}
  };
  discHoursInput.addEventListener('input',syncSbHours);discHoursInput.addEventListener('change',syncSbHours);
  const skipHaoTaiCheck=E('input',{id:'sb-skip-hao-tai',type:'checkbox',disabled:Boolean(S.draft.disconnect_on_hao_tai),checked:!S.draft.disconnect_on_hao_tai&&Boolean(cfg.skip_hao_tai),onChange:e=>{cfg.skip_hao_tai=e.target.checked;markSanBossDirty();}});
  const discHaoTaiCheck=E('input',{type:'checkbox',checked:Boolean(S.draft.disconnect_on_hao_tai),onChange:e=>{
    toggleDisconnectOnHaoTai(S.draft,e.target.checked);
    skipHaoTaiCheck.disabled=e.target.checked;
    if(e.target.checked)skipHaoTaiCheck.checked=false;
    markSanBossDirty();
  }});
  configCol.append(
    E('div',{class:'sanboss-disc-card'},
      E('h4',{},'Tự ngắt kết nối & Boss Hao Tài'),
      E('div',{class:'sanboss-disc-row'},
        E('label',{class:'field checkbox'},discHoursCheck,E('span',{},'Tự ngắt kết nối sau (giờ online)')),
        discHoursInput,
        E('span',{id:'sb-disc-countdown',class:'subtle-note',style:'margin:0'},'Đang tắt')),
      E('label',{class:'field checkbox',style:'margin:0'},discHaoTaiCheck,E('span',{},'Tự ngắt kết nối khi có boss "Hao Tài" xuất hiện')),
      E('label',{class:'field checkbox',style:'margin:0'},skipHaoTaiCheck,E('span',{},'Bỏ qua boss "Hao Tài" (không bay tới)'))),
    E('div',{class:'action-row',style:'margin:.2rem 0 0'},
      E('button',{class:'primary',onClick:()=>perform(()=>applySanBoss([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applySanBoss([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applySanBoss(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=clone(S.detail.settings);S.dirty=false;renderSanBoss(true);})},'Tải lại'),
      E('button',{onClick:()=>presetSaveDialog()},'Lưu preset')));

  const pickerCol=E('div',{class:'sanboss-col sanboss-picker-col'});
  const subTabs=E('nav',{class:'tabs'},
    E('button',{id:'sb-tab-normal',class:S.sanBossTab==='normal'?'active':'',onClick:()=>{S.sanBossTab='normal';renderSanBoss(true);}}),
    E('button',{id:'sb-tab-vip',class:S.sanBossTab==='vip'?'active':'',onClick:()=>{S.sanBossTab='vip';renderSanBoss(true);}}),
    E('button',{id:'sb-tab-skills',class:S.sanBossTab==='skills'?'active':'',onClick:()=>{S.sanBossTab='skills';renderSanBoss(true);}}));
  pickerCol.append(subTabs);

  if(S.sanBossTab==='skills'){
    pickerCol.append(
      E('div',{class:'sanboss-picker-bar'},
        E('button',{id:'sb-btn-scan-skills',onClick:()=>perform(async()=>{await send('refresh_skills',[detail.account_id]);toast('Đã gửi yêu cầu tải DS Skill từ server');})},'Tải DS Skill từ Server'),
        E('button',{onClick:()=>{cfg.selected_skill_ids=[];markSanBossDirty();updateSanBossTabBadges(cfg);renderSanBossPickerRows(detail,cfg);}},'Chế độ Tự động (bỏ chọn hết)')),
      E('p',{class:'subtle-note',style:'margin:0'},'Không tích skill nào = tự động dùng skill tấn công tốt nhất hiện có của nhân vật.'));
  }else{
    const isVip=S.sanBossTab==='vip';
    const searchInput=E('input',{placeholder:'Tìm theo tên boss…',value:S.sanBossSearch,'aria-label':'Lọc tên boss',onInput:e=>{S.sanBossSearch=e.target.value;renderSanBossPickerRows(detail,cfg);}});
    const manualInput=E('input',{placeholder:'Nhập tên boss thủ công (vd: Fide Đại Đế)',value:S.sanBossManual,'aria-label':'Thêm tên boss thủ công',onInput:e=>{S.sanBossManual=e.target.value;}});
    const addManual=()=>{
      const name=S.sanBossManual.trim();if(!name)return;
      if(isVip)cfg.selected_bosses_vip=toggleBossName(cfg.selected_bosses_vip,name,true);
      else cfg.selected_bosses_normal=toggleBossName(cfg.selected_bosses_normal,name,true);
      S.sanBossManual='';manualInput.value='';
      markSanBossDirty();updateSanBossTabBadges(cfg);renderSanBossPickerRows(detail,cfg);
    };
    manualInput.addEventListener('keydown',e=>{if(e.key==='Enter'){e.preventDefault();addManual();}});
    pickerCol.append(
      E('div',{class:'sanboss-picker-bar'},
        E('button',{id:isVip?'sb-btn-scan-vip':'sb-btn-scan-normal',onClick:()=>perform(async()=>{await send('scan_boss_list',[detail.account_id],{vip:isVip});toast(`Đã gửi lệnh quét máy dò ${isVip?'1728 VIP':'1296 Thường'}`);})},isVip?'Tải DS Boss VIP (1728)':'Tải DS Boss (1296)'),
        E('button',{id:'sb-btn-select-all',onClick:()=>{
          const live=isVip?(detail.boss_list_vip||[]):(detail.boss_list_normal||[]);
          if(isVip)cfg.selected_bosses_vip=selectAllLiveBosses(cfg.selected_bosses_vip,live);
          else cfg.selected_bosses_normal=selectAllLiveBosses(cfg.selected_bosses_normal,live);
          markSanBossDirty();updateSanBossTabBadges(cfg);renderSanBossPickerRows(detail,cfg);
        }},'Chọn tất cả'),
        E('button',{id:'sb-btn-clear-all',onClick:()=>{
          if(isVip)cfg.selected_bosses_vip=[];else cfg.selected_bosses_normal=[];
          markSanBossDirty();updateSanBossTabBadges(cfg);renderSanBossPickerRows(detail,cfg);
        }},'Bỏ chọn hết')),
      E('div',{class:'sanboss-picker-bar'},searchInput,manualInput,E('button',{type:'button',onClick:addManual},'+ Thêm')));
  }
  pickerCol.append(E('div',{id:'sb-picker-list',class:'sanboss-picker-list'}));

  const runBox=E('div',{id:'sb-run-box',class:'sanboss-run-box'},
    E('button',{id:'sb-start-btn',class:'trade-run-btn primary',onClick:()=>perform(async()=>{
      if(!validateSanBossInputs())return;
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:S.draft}});
        S.dirty=false;
        const note=$('sb-dirty-note');if(note)note.textContent='Đã đồng bộ';
      }
      await send('start',[detail.account_id],{kind:'AutoSanBoss'});
      toast('Đã bắt đầu Auto Săn Boss');
    })},'Chạy Auto Săn Boss'),
    E('button',{id:'sb-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Săn Boss');
    })},'Dừng Săn Boss'),
    E('p',{id:'sb-status-text',class:'subtle-note',style:'margin:0'}),
    E('p',{class:'subtle-note',style:'margin:0'},'Khi bấm Chạy sẽ tự lưu cấu hình nháp đang chỉnh. Chết/kẹt tự cứu và nối lại tiếp tục Săn Boss.'));

  const followCheck=E('input',{type:'checkbox',checked:S.sanBossLogFollow,onChange:e=>{S.sanBossLogFollow=e.target.checked;if(e.target.checked&&$('sb-log-scroll'))$('sb-log-scroll').scrollTop=$('sb-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Săn Boss'),E('label',{class:'field checkbox',style:'margin:0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'sb-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'sb-stat-box',class:'sanboss-stat-box'},
    E('h3',{style:'margin:0;font-size:.95rem'},'Thống kê Săn Boss'),
    E('div',{id:'sb-killed',class:'sanboss-stat-big'},'Đã hạ được: 0'),
    E('div',{class:'sanboss-stat-rows'},
      statRow('Đã bỏ qua:','sb-skipped'),
      statRow('Đang skip:','sb-active-skip'),
      statRow('Mục tiêu:','sb-target'),
      statRow('Thời gian dame:','sb-damage-time'),
      statRow('Máy dò 1296:','sb-det-normal'),
      statRow('Máy dò 1728:','sb-det-vip')),
    E('button',{onClick:()=>perform(async()=>{await send('reset_san_boss_stats',[detail.account_id]);toast('Đã xóa danh sách skip & reset thống kê');})},'Xóa skip & Reset'));

  const queueCard=E('div',{class:'sanboss-queue-card'},
    E('div',{class:'sanboss-col-head'},E('h3',{id:'sb-queue-title'},`Hàng đợi Boss (15s · bay khi ≤${cfg.boss_teleport_lead_ms??1000}ms)`),E('span',{id:'sb-queue-count',class:'count-chip'},'Trống')),
    E('div',{id:'sb-queue-list',class:'sanboss-queue-list'}));

  root.replaceChildren(
    topBar,
    E('div',{class:'sanboss-mid'},configCol,pickerCol),
    queueCard,
    E('div',{class:'sanboss-bottom'},runBox,logCol,statBox));

  updateSanBossTabBadges(cfg);
  renderSanBossPickerRows(detail,cfg);
  updateSanBossLiveSections(detail,cfg);
}

function markTxDirty(){
  S.dirty=true;
  const note=$('tx-dirty-note');
  if(note)note.textContent='Có thay đổi chưa lưu';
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
    pick.addEventListener('change',()=>perform(()=>selectAccount(pick.value)));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value))},'Tải dữ liệu acc'))));
    return;
  }
  if(!S.draft)S.draft=clone(detail.settings||S.defaults);
  const cfg=S.draft.auto_trich_xuat;
  if(!force && S.txDomAcc===detail.account_id && $('tx-log-scroll')){
    updateTxLiveSections(detail,cfg);
    return;
  }
  S.txDomAcc=detail.account_id;
  S.txLogSig='';

  const accSelect=E('select',{id:'tx-account-select','aria-label':'Chọn tài khoản Trích Xuất TT',onChange:e=>perform(()=>selectAccount(e.target.value))},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Trích: ${fmt(a.trich_xuat_done||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'tx-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row',style:'margin:0'},
      E('button',{class:'accent-text',onClick:()=>perform(()=>send('connect',[detail.account_id]))},'Kết nối'),
      E('button',{onClick:()=>perform(()=>send('disconnect',[detail.account_id]))},'Ngắt'),
      E('button',{onClick:()=>perform(()=>send('revive',[detail.account_id]))},'Hồi sinh'),
      E('button',{onClick:()=>perform(()=>send('return_home',[detail.account_id]))},'Về nhà')));

  const configCol=E('div',{id:'tx-config-col',class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Vị trí quay lại & Cấu hình Trích Xuất'),E('span',{id:'tx-dirty-note',class:'dirty-note'},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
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
      E('button',{id:'tx-capture-loc',class:'primary',style:'min-height:36px;padding:.4rem .75rem',onClick:()=>{
        try{captureTrichXuatLocation(S.draft,detail);markTxDirty();renderTrichXuat(true);toast(`Đã lưu vị trí: ${cfg.saved_map_name} · Khu ${cfg.saved_zone_id} · (${cfg.saved_x}, ${cfg.saved_y})`);}
        catch(err){toast(err.message,true);}
      }},'📍 Lưu vị trí hiện tại')),
    E('div',{class:'tx-loc-grid'},
      txNum('saved_map_id','ID Map (0–255)',0,255),
      txStr('saved_map_name','Tên Map Capsule','vd: Đảo Kamê'),
      txNum('saved_zone_id','Khu (-1 = giữ)',-1,127),
      txNum('saved_x','Tọa độ X',-1,30000),
      txNum('saved_y','Tọa độ Y',-1,30000),
      E('div',{style:'display:flex;align-items:flex-end'},
        E('button',{type:'button',style:'width:100%',onClick:()=>{
          Object.assign(cfg,{use_saved_location:false,saved_zone_id:-1,saved_x:-1,saved_y:-1});
          markTxDirty();renderTrichXuat(true);
        }},'Xóa vị trí'))),
    E('p',{class:'subtle-note',style:'margin:0'},'Mất kết nối hoặc chết: bay Capsule VIP (194) về đúng Map, thử đổi đúng Khu tối đa 5 lần (nếu khu đầy vẫn chạy tiếp tại khu hiện tại) rồi chạy về tọa độ (X, Y) để auto tiếp.'));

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
      E('span',{class:'subtle-note',style:'margin:0;align-self:center'},'Delay nhanh:'),
      E('button',{type:'button',onClick:()=>setDelayPreset(60)},'1p (60s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(120)},'2p (120s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(300)},'5p (300s)'),
      E('button',{type:'button',onClick:()=>setDelayPreset(600)},'10p (600s)')));

  const validateTxInputs=()=>{
    for(const inp of configCol.querySelectorAll('input'))if(!inp.reportValidity())return false;
    return true;
  };
  const applyTx=async ids=>{
    if(!validateTxInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:S.draft}});
    S.dirty=false;await refreshMeta();await loadWorld();
    if(S.detail)S.draft=clone(S.detail.settings);
    renderTrichXuat(true);
    toast(`Đã lưu cấu hình Trích Xuất TT cho ${ids.length} tài khoản`);
  };
  configCol.append(
    E('div',{class:'action-row',style:'margin:.2rem 0 0'},
      E('button',{class:'primary',onClick:()=>perform(()=>applyTx([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applyTx([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applyTx(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=clone(S.detail.settings);S.dirty=false;renderTrichXuat(true);})},'Tải lại'),
      E('button',{onClick:()=>presetSaveDialog()},'Lưu preset')));

  const itemCol=E('div',{class:'sanboss-col'},
    E('div',{class:'sanboss-col-head'},
      E('h3',{},`Auto Dùng Nhiều Item (${cfg.items.length})`),
      E('div',{class:'action-row',style:'margin:0'},
        E('button',{type:'button',onClick:()=>pickTxBagItemsDialog(detail,cfg)},'＋ Chọn từ túi'),
        E('button',{type:'button',disabled:!cfg.items.length,onClick:()=>{cfg.items=[];markTxDirty();renderTrichXuat(true);}},'Xóa hết'))),
    txBool('item_auto_enabled','Bật Auto Dùng Item song song'),
    E('div',{class:'sanboss-check-grid'},
      txBool('item_use_by_timer','Dùng items theo thời gian (lặp theo delay)'),
      txBool('item_reuse_on_reconnect','Dùng lại sau reconnect nếu hết tác dụng (cmd 65)')));

  const addIdInput=E('input',{type:'number',min:0,max:32767,placeholder:'ID Item','aria-label':'ID item cần thêm',style:'width:95px;flex:0 0 95px'});
  const addNameInput=E('input',{type:'text',maxlength:128,placeholder:'Tên item (tùy chọn)','aria-label':'Tên item'});
  const addDelayInput=E('input',{type:'text',value:'1h',placeholder:'Delay (1h, 30p, 60s)','aria-label':'Delay item',style:'width:110px;flex:0 0 110px'});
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
    E('p',{class:'subtle-note',style:'margin:0'},'Delay hỗ trợ: 60s (giây), 30p (phút), 1h (giờ). Số trống mặc định tính bằng phút.'));

  const itemList=E('div',{class:'tx-item-list'});
  if(!cfg.items.length){
    itemList.append(E('p',{class:'subtle-note'},'Chưa có item nào. Bấm "＋ Chọn từ túi" hoặc nhập ID item ở trên.'));
  }else{
    for(const item of cfg.items){
      const cb=E('input',{type:'checkbox',checked:Boolean(item.enabled),onChange:e=>{item.enabled=e.target.checked;markTxDirty();}});
      const delayInp=E('input',{type:'text',value:formatShortDuration(item.delay_seconds),'aria-label':`Delay ${item.item_name}`});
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
      if(!validateTxInputs())return;
      if(!cfg.extract_enabled&&!cfg.item_auto_enabled){toast('Hãy bật ít nhất Trích Xuất TT hoặc Auto Dùng Item',true);return;}
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:S.draft}});
        S.dirty=false;
        const note=$('tx-dirty-note');if(note)note.textContent='Đã đồng bộ';
      }
      await send('start',[detail.account_id],{kind:'AutoTrichXuat'});
      toast('Đã bắt đầu Auto Trích Xuất TT');
    })},'Chạy Auto Trích Xuất TT'),
    E('button',{id:'tx-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Trích Xuất TT');
    })},'Dừng Auto'),
    E('button',{id:'tx-retry-capsule',disabled:!canRetryTravel(detail),onClick:()=>perform(()=>send('retry_travel',[detail.account_id]))},'Thử lại Capsule'),
    E('p',{id:'tx-status-text',class:'subtle-note',style:'margin:0'}),
    E('p',{id:'tx-item-status-text',class:'subtle-note',style:'margin:0'}));

  const followCheck=E('input',{type:'checkbox',checked:S.txLogFollow,onChange:e=>{S.txLogFollow=e.target.checked;if(e.target.checked&&$('tx-log-scroll'))$('tx-log-scroll').scrollTop=$('tx-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Trích Xuất TT'),E('label',{class:'field checkbox',style:'margin:0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'tx-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'tx-stat-box',class:'sanboss-stat-box'},
    E('h3',{style:'margin:0;font-size:.95rem'},'Thống kê Trích Xuất TT'),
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
  const note=$('fq-dirty-note');if(note)note.textContent='Có thay đổi chưa lưu';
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
          cfg.items=upsertTrichXuatItem(cfg.items,{item_id:item.template_id,item_name:item.name,delay_seconds:3600,enabled:true});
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
    savedEl.textContent=cfg.return_to_saved_map
      ?`${cfg.saved_map_name||`Map ${cfg.saved_map_id}`} (ID ${cfg.saved_map_id}) · Khu ${cfg.saved_zone_id>=0?cfg.saved_zone_id:'Giữ'}`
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
      span.textContent=t.remaining_secs>0?`Còn ${formatShortDuration(t.remaining_secs)}`:'Sẵn sàng';
    }else{
      span.textContent='Đang chờ';
    }
  }
  const nextSkillSig=(detail.skills||[]).map(s=>`${s.template_id}:${s.cool_down}`).join(';');
  if(nextSkillSig!==S.fqSkillSig){
    S.fqSkillSig=nextSkillSig;
    renderFarmQuai(true);
    return;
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
    pick.addEventListener('change',()=>perform(()=>selectAccount(pick.value)));
    root.replaceChildren(E('div',{class:'sanboss-top'},E('div',{class:'sanboss-account-bar'},E('strong',{},'Chọn tài khoản:'),pick,E('button',{class:'primary',onClick:()=>perform(()=>selectAccount(pick.value))},'Tải dữ liệu acc'))));
    return;
  }
  if(!S.draft)S.draft=clone(detail.settings||S.defaults);
  if(!S.draft.auto_farm_quai)S.draft.auto_farm_quai=clone(S.defaults.auto_farm_quai);
  const cfg=S.draft.auto_farm_quai;
  if(!force && S.fqDomAcc===detail.account_id && $('fq-log-scroll')){
    updateFqLiveSections(detail,cfg);
    return;
  }
  S.fqDomAcc=detail.account_id;
  S.fqLogSig='';
  S.fqSkillSig=(detail.skills||[]).map(s=>`${s.template_id}:${s.cool_down}`).join(';');

  const accSelect=E('select',{id:'fq-account-select','aria-label':'Chọn tài khoản Auto Farm Quái',onChange:e=>perform(()=>selectAccount(e.target.value))},
    ...S.accounts.map(a=>E('option',{value:a.id,selected:a.id===detail.account_id},`${a.id} · ${a.name===a.id?a.username:a.name} (${a.online?'Online':'Offline'} · Diệt: ${fmt(a.farm_quai_killed||0)})`)));
  const topBar=E('div',{class:'sanboss-top'},
    E('div',{class:'sanboss-account-bar'},E('strong',{},'Tài khoản:'),accSelect,E('div',{id:'fq-live-header',class:'sanboss-live-meta'})),
    E('div',{class:'action-row',style:'margin:0'},
      E('button',{class:'accent-text',onClick:()=>perform(()=>send('connect',[detail.account_id]))},'Kết nối'),
      E('button',{onClick:()=>perform(()=>send('disconnect',[detail.account_id]))},'Ngắt'),
      E('button',{onClick:()=>perform(()=>send('revive',[detail.account_id]))},'Hồi sinh'),
      E('button',{onClick:()=>perform(()=>send('return_home',[detail.account_id]))},'Về nhà')));

  const configCol=E('div',{id:'fq-config-col',class:'sanboss-col sanboss-config-col'},
    E('div',{class:'sanboss-col-head'},E('h3',{},'Cấu hình Auto Farm Quái & Quay lại Map'),E('span',{id:'fq-dirty-note',class:'dirty-note'},S.dirty?'Có thay đổi chưa lưu':'Đã đồng bộ')));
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

  // Vị trí map (Capsule + Xmap theo Map ID)
  const locCard=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      fqBool('return_to_saved_map','Tự quay lại Map theo ID (Capsule + Xmap tự động)'),
      E('button',{id:'fq-capture-loc',class:'primary',style:'min-height:36px;padding:.4rem .75rem',onClick:()=>{
        try{captureFarmQuaiLocation(S.draft,detail);markFqDirty();renderFarmQuai(true);toast(`Đã lưu map farm: ${cfg.saved_map_name} (ID ${cfg.saved_map_id}) · Khu ${cfg.saved_zone_id}`);}
        catch(err){toast(err.message,true);}
      }},'📍 Lưu vị trí hiện tại')),
    E('div',{class:'tx-loc-grid'},
      fqNum('saved_map_id','ID Map đích (0–255)',0,255),
      fqStr('saved_map_name','Tên Map (tùy chọn)','vd: Hang quỷ chim'),
      fqNum('saved_zone_id','Khu (-1 = giữ)',-1,127),
      E('div',{style:'display:flex;align-items:flex-end'},
        E('button',{type:'button',style:'width:100%',onClick:()=>{
          Object.assign(cfg,{return_to_saved_map:false,saved_zone_id:-1,saved_x:-1,saved_y:-1});
          markFqDirty();renderFarmQuai(true);
        }},'Xóa vị trí'))),
    E('p',{class:'subtle-note',style:'margin:0'},'Nếu map không có trong Capsule, Auto tự bay Capsule tới map gần nhất (VD: TP Vegeta) rồi Xmap qua NPC/cổng tới đúng ID Map đích.'));

  // Chọn nhiều skill đánh (xoay vòng không delay thừa)
  const atkSkills=(detail.skills||[]).filter(isAttackSkill);
  const skillWrap=E('div',{class:'tx-loc-card'},
    E('div',{class:'sanboss-col-head'},
      E('strong',{},`Chọn skill đánh xoay vòng (${(cfg.selected_skill_ids||[]).length||'Tự chọn 2 skill nhanh nhất'})`),
      E('button',{type:'button',onClick:()=>perform(async()=>{await send('refresh_skills',[detail.account_id]);toast('Đã yêu cầu tải lại danh sách skill');})},'↻ Tải lại skill')));
  const skillList=E('div',{class:'sanboss-check-grid'});
  if(!atkSkills.length){
    skillList.append(E('p',{class:'subtle-note',style:'margin:0'},'Chưa có danh sách skill (kết nối acc hoặc bấm Tải lại skill). Mặc định tự dùng 2 skill hồi chiêu nhanh nhất.'));
  }else{
    for(const sk of atkSkills){
      const checked=(cfg.selected_skill_ids||[]).map(Number).includes(Number(sk.template_id));
      const cb=E('input',{type:'checkbox',checked,onChange:e=>{
        cfg.selected_skill_ids=toggleSkillId(cfg.selected_skill_ids,sk.template_id,e.target.checked);
        markFqDirty();
        renderFarmQuai(true);
      }});
      skillList.append(E('label',{class:'field checkbox'},cb,E('span',{},`${sk.name} (ID ${sk.template_id} · ${sk.cool_down}ms)`)));
    }
  }
  skillWrap.append(skillList);

  // Lọc template_id quái (tùy chọn)
  const mobFilterInput=E('input',{type:'text',value:(cfg.mob_template_filter||[]).join(', '),placeholder:'Để trống = đánh tất cả quái thường (VD: 50, 53, 54)','aria-label':'Lọc template_id quái'});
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
  discHrsInput.addEventListener('change',()=>{
    try{S.draft.auto_disconnect_minutes=hoursToMinutes(discHrsInput.value);markFqDirty();}
    catch(err){toast(err.message,true);}
  });

  configCol.append(
    locCard,
    skillWrap,
    E('div',{class:'sanboss-check-grid'},
      fqBool('switch_zone_on_boss','Tự chuyển khu khi có Boss (trừ Hao Tài · ở lại khu mới farm)'),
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
    if(!validateFqInputs())return;
    if(!ids.length)throw new Error('Chưa chọn tài khoản');
    await api('settings',{method:'PUT',body:{ids,settings:S.draft}});
    S.dirty=false;await refreshMeta();await loadWorld();
    if(S.detail)S.draft=clone(S.detail.settings);
    renderFarmQuai(true);
    toast(`Đã lưu cấu hình Auto Farm Quái cho ${ids.length} tài khoản`);
  };
  configCol.append(
    E('div',{class:'action-row',style:'margin:.2rem 0 0'},
      E('button',{class:'primary',onClick:()=>perform(()=>applyFq([detail.account_id]))},'Lưu acc này'),
      E('button',{disabled:!S.checked.size,onClick:()=>perform(()=>applyFq([...S.checked]))},'Áp acc đã tick'),
      E('button',{onClick:()=>perform(async()=>{if(await confirmDialog('Áp dụng toàn bộ?','Thay cấu hình của tất cả tài khoản bằng cấu hình đang xem?','Áp cho tất cả'))await applyFq(S.meta.map(a=>a.id));})},'Áp cho TẤT CẢ'),
      E('button',{onClick:()=>perform(async()=>{if(S.dirty&&!await confirmDialog('Bỏ bản nháp?','Tải lại cấu hình đang lưu của tài khoản?','Tải lại'))return;S.draft=clone(S.detail.settings);S.dirty=false;renderFarmQuai(true);})},'Tải lại'),
      E('button',{onClick:()=>presetSaveDialog()},'Lưu preset')));

  // Cột phải: Auto Dùng Nhiều Item + đếm ngược thời gian dùng tiếp theo
  const itemCol=E('div',{class:'sanboss-col'},
    E('div',{class:'sanboss-col-head'},
      E('h3',{},`Auto Dùng Items (${(cfg.items||[]).length})`),
      E('div',{class:'action-row',style:'margin:0'},
        E('button',{type:'button',onClick:()=>pickFqBagItemsDialog(detail,cfg)},'＋ Chọn từ túi'),
        E('button',{type:'button',disabled:!(cfg.items||[]).length,onClick:()=>{cfg.items=[];markFqDirty();renderFarmQuai(true);}},'Xóa hết'))),
    fqBool('item_auto_enabled','Bật Auto Dùng Item song song khi farm (hiện thời gian đếm ngược)'),
    E('div',{class:'sanboss-check-grid'},
      fqBool('item_use_by_timer','Dùng items theo thời gian (lặp theo delay)'),
      fqBool('item_reuse_on_reconnect','Dùng lại sau reconnect nếu hết tác dụng (cmd 65)')));

  const addIdInput=E('input',{type:'number',min:0,max:32767,placeholder:'ID Item','aria-label':'ID item cần thêm',style:'width:95px;flex:0 0 95px'});
  const addNameInput=E('input',{type:'text',maxlength:128,placeholder:'Tên item (tùy chọn)','aria-label':'Tên item'});
  const addDelayInput=E('input',{type:'text',value:'1h',placeholder:'Delay (1h, 30p, 60s)','aria-label':'Delay item',style:'width:110px;flex:0 0 110px'});
  const addItem=()=>{
    try{
      const id=parseField(addIdInput.value,'number');
      const delay=parseDurationSeconds(addDelayInput.value,true);
      cfg.items=upsertTrichXuatItem(cfg.items,{item_id:id,item_name:addNameInput.value,delay_seconds:delay,enabled:true});
      addIdInput.value='';addNameInput.value='';
      markFqDirty();renderFarmQuai(true);
    }catch(err){toast(err.message,true);}
  };
  itemCol.append(
    E('div',{class:'sanboss-picker-bar'},addIdInput,addNameInput,addDelayInput,E('button',{type:'button',onClick:addItem},'＋ Thêm')),
    E('p',{class:'subtle-note',style:'margin:0'},'Delay hỗ trợ: 60s (giây), 30p (phút), 1h (giờ). Thời gian còn lại của từng item cập nhật trực tiếp bên dưới.'));

  const itemList=E('div',{class:'tx-item-list'});
  if(!(cfg.items||[]).length){
    itemList.append(E('p',{class:'subtle-note'},'Chưa có item nào. Bấm "＋ Chọn từ túi" hoặc nhập ID item ở trên.'));
  }else{
    for(const item of cfg.items){
      const cb=E('input',{type:'checkbox',checked:Boolean(item.enabled),onChange:e=>{item.enabled=e.target.checked;markFqDirty();}});
      const delayInp=E('input',{type:'text',value:formatShortDuration(item.delay_seconds),'aria-label':`Delay ${item.item_name}`});
      delayInp.addEventListener('change',()=>{
        try{
          item.delay_seconds=parseDurationSeconds(delayInp.value,true);
          delayInp.value=formatShortDuration(item.delay_seconds);
          markFqDirty();
        }catch(err){
          toast(err.message,true);
          delayInp.value=formatShortDuration(item.delay_seconds);
        }
      });
      itemList.append(E('div',{class:'tx-item-row'},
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
      if(!validateFqInputs())return;
      if(S.dirty){
        await api('settings',{method:'PUT',body:{ids:[detail.account_id],settings:S.draft}});
        S.dirty=false;
        const note=$('fq-dirty-note');if(note)note.textContent='Đã đồng bộ';
      }
      await send('start',[detail.account_id],{kind:'AutoFarmQuai'});
      toast('Đã bắt đầu Auto Farm Quái');
    })},'Chạy Auto Farm Quái'),
    E('button',{id:'fq-stop-btn',class:'trade-run-btn danger',hidden:true,onClick:()=>perform(async()=>{
      await send('stop',[detail.account_id]);
      toast('Đã dừng Auto Farm Quái');
    })},'Dừng Auto'),
    E('p',{id:'fq-status-text',class:'subtle-note',style:'margin:0'}));

  const followCheck=E('input',{type:'checkbox',checked:S.fqLogFollow,onChange:e=>{S.fqLogFollow=e.target.checked;if(e.target.checked&&$('fq-log-scroll'))$('fq-log-scroll').scrollTop=$('fq-log-scroll').scrollHeight;}});
  const logCol=E('div',{class:'sanboss-log-col'},
    E('div',{class:'sanboss-log-head'},E('strong',{},'Log Auto Farm Quái'),E('label',{class:'field checkbox',style:'margin:0'},followCheck,E('span',{},'Theo dõi mới'))),
    E('div',{id:'fq-log-scroll',class:'sanboss-log-entries'}));

  const statRow=(label,id)=>E('div',{class:'sanboss-stat-row'},E('span',{},label),E('strong',{id},'—'));
  const statBox=E('div',{id:'fq-stat-box',class:'sanboss-stat-box'},
    E('h3',{style:'margin:0;font-size:.95rem'},'Thống kê Auto Farm Quái'),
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

  updateFqLiveSections(detail,cfg);
}
document.querySelectorAll('[data-nav]').forEach(button=>button.addEventListener('click',()=>{({presets:presetsDialog,servers:serversDialog,guide:guideDialog,dashboard:()=>setNav('dashboard'),trade:()=>setNav('trade'),sanboss:()=>setNav('sanboss'),trichxuat:()=>setNav('trichxuat'),farmquai:()=>setNav('farmquai')})[button.dataset.nav]();}));
try{S.schema=await fetch('./schema.json').then(response=>{if(!response.ok)throw new Error('Không tải được cấu hình giao diện');return response.json();});const user=await api('session',{silent:true});S.csrf=user.csrf;$('owner-name').textContent=user.username;await enter();}catch(error){showLogin();if(!S.schema.length)$('login-error').textContent=error.message;}

document.querySelector('.bulk-toolbar').append(E('button',{onClick:transferDialog},'Import / Export JSON'));
