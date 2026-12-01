export const AUTO_NAMES = { AutoDungNhanh: 'Dùng Nhanh', AutoMuaNhieu: 'Mua Nhiều', AutoGop: 'Gộp', NpcMenuHelper: 'NPC Menu', AutoSanBoss: 'Săn Boss' };
export const ITEM_BOSS_DETECTOR_NORMAL = 1296;
export const ITEM_BOSS_DETECTOR_VIP = 1728;
export const clone = value => structuredClone(value);
export function stateTag(value) { return typeof value === 'string' ? value : Object.keys(value || {})[0] || 'Offline'; }
export function autoLabel(value) {
  const tag = stateTag(value), data = value?.[tag];
  return tag === 'Running' ? data.step : tag === 'Paused' || tag === 'Stopped' ? data.reason : tag === 'Alert' ? data.message : 'Chưa chạy Auto';
}
export function autoTag(value) { return stateTag(value); }
export function nextId(accounts) {
  let n = 1; while (accounts.some(a => a.id === `acc_${String(n).padStart(2,'0')}`)) n++;
  return `acc_${String(n).padStart(2,'0')}`;
}
export function visibleAccounts(accounts, filter, search) {
  const needle = search.toLocaleLowerCase('vi');
  return accounts.filter(a => (!needle || `${a.id} ${a.name} ${a.username} ${a.server}`.toLocaleLowerCase('vi').includes(needle)) &&
    (filter === 'all' || (filter === 'online' && a.online) || (filter === 'running' && a.online && autoTag(a.auto_status) === 'Running') || (filter === 'paused' && autoTag(a.auto_status) === 'Paused') || (filter === 'offline' && !a.online) || (filter === 'error' && (a.is_dead || stateTag(a.connection) === 'Error'))));
}
export function totals(accounts) {
  return accounts.reduce((v,a) => ({online:v.online+Number(a.online),running:v.running+Number(a.online && autoTag(a.auto_status)==='Running'),paused:v.paused+Number(autoTag(a.auto_status)==='Paused'),ruby:v.ruby+Number(a.ruby||0),coupon:v.coupon+Number(a.coupon||0)}),{online:0,running:0,paused:0,ruby:0,coupon:0});
}
export function cleanSelection(ids, accounts) { return new Set([...ids].filter(id => accounts.some(a=>a.id===id))); }
export function getPath(object, path) { return path.split('.').reduce((value,key) => value?.[key],object); }
export function setPath(object, path, value) {
  const keys=path.split('.'), leaf=keys.pop(); let target=object;
  for(const key of keys) target=target[key]; target[leaf]=value;
}
export function parseField(raw, kind) {
  if(kind==='nullable_number' && String(raw).trim()==='') return null;
  if(kind==='boolean') return Boolean(raw);
  if(kind==='array') {
    const list=String(raw).split(/[,\s]+/).filter(Boolean).map(Number);
    if(list.some(v=>!Number.isSafeInteger(v)||v<0||v>32767)) throw new Error('Danh sách ID cần là các số từ 0 đến 32767');
    return [...new Set(list)];
  }
  if(kind==='number'||kind==='nullable_number') { const v=Number(raw); if(String(raw).trim()===''||!Number.isSafeInteger(v)) throw new Error('Giá trị cần là số nguyên'); return v; }
  return String(raw);
}
export function manualAllowed(detail) { return detail && detail.connection==='Online' && !['Running','Paused'].includes(autoTag(detail.auto_status)); }
export const isNumericField = field => ['number','nullable_number'].includes(field.type);
export const canRetryTravel = detail => Boolean(detail?.connection==='Online' && detail.travel_retry_available);
export const canCaptureMap = detail => Boolean(detail?.connection==='Online' && Number.isInteger(detail.map_id) && detail.map_id>=0 && detail.map_id<=255 && String(detail.map_name||'').trim());
export function captureDestination(draft, section, detail) {
  if(!['auto_mua_nhieu','npc_menu_helper'].includes(section)) throw new Error('Auto này không có map đích tùy chỉnh');
  if(!canCaptureMap(detail)) throw new Error('Cần acc Online và dữ liệu map hợp lệ để lấy map hiện tại');
  draft[section].destination={map_id:detail.map_id,map_name:detail.map_name};
  return draft;
}
export function chooseShopItem(draft, detail, item) {
  if(!manualAllowed(detail)||!Number.isInteger(item.template_id)||item.template_id<0||item.template_id>32767||![0,1,3].includes(item.buy_type)) throw new Error('Vật phẩm shop hoặc trạng thái tài khoản không hợp lệ');
  captureDestination(draft,'auto_mua_nhieu',detail);
  Object.assign(draft.auto_mua_nhieu,{target_item_id:item.template_id,target_item_name:`Vật phẩm ${item.template_id}`,target_buy_type:item.buy_type,target_npc_id:Number.isInteger(detail.focused_npc)&&detail.focused_npc>=0?detail.focused_npc:null});
  return draft;
}
export function applyFastDelays(draft, fast) {
  for (const [group,fields] of Object.entries({auto_mua_nhieu:['delay_ms'],auto_dung_nhanh:['delay_ms'],auto_gop:['delay_buy_banh_ms','delay_buy_hn_ms','delay_use_banh_ms','delay_diem_ms','delay_zeno_ms','delay_between_tabs_ms','route_delay_hn_ms','route_delay_zeno_ms']})) {
    for(const field of fields) draft[group][field]=Math.min(draft[group][field],fast[group][field]);
  }
  return draft;
}
export function applyUseSpeedLevel(draft, section, level) {
  const batch = level === 2 ? 2 : 1;
  if (section === 'auto_dung_nhanh') {
    draft.auto_dung_nhanh.delay_ms = 5;
    draft.auto_dung_nhanh.batch_size = batch;
  } else if (section === 'auto_gop') {
    draft.auto_gop.delay_use_banh_ms = 5;
    draft.auto_gop.use_banh_batch_size = batch;
  }
  return draft;
}
export function applyFastGopBuy(draft) {
  draft.auto_gop.delay_buy_banh_ms = 520;
  draft.auto_gop.delay_buy_hn_ms = 520;
  draft.auto_gop.pipeline_buy_banh_hn = true;
  return draft;
}
export function computeTradeTurns(bagQty, keepQty, qtyPerTrade) {
  const q = Number(qtyPerTrade);
  if (!Number.isFinite(q) || q <= 0) return 0;
  const excess = Number(bagQty || 0) - Math.max(0, Number(keepQty || 0));
  return excess <= 0 ? 0 : Math.floor(excess / q);
}
export function isSanBossActive(autoStatus) {
  const tag = autoTag(autoStatus);
  return ['Running', 'Paused'].includes(tag) && autoStatus?.[tag]?.kind === 'AutoSanBoss';
}
export function bagItemCount(detail, templateId) {
  let total = 0;
  for (const slot of detail?.bag?.slots || []) {
    if (slot && slot.template_id === templateId) total += Number(slot.quantity || 0);
  }
  return total;
}
export function isBossAlive(entry) {
  const info = String(entry?.info || '').toLocaleLowerCase('vi');
  return !info.includes('chết') && !info.includes('dead') && info.includes('hp:');
}
export function isAttackSkill(skill) {
  return Number(skill?.skill_type) === 1;
}
export function mergeBossRows(liveEntries = [], selectedNames = [], search = '') {
  const selectedLower = new Set(
    (selectedNames || []).map(s => String(s).trim().toLocaleLowerCase('vi')).filter(Boolean),
  );
  const needle = String(search || '').trim().toLocaleLowerCase('vi');
  const seen = new Set();
  const rows = [];
  for (const entry of liveEntries || []) {
    const name = String(entry?.name || '').trim();
    if (!name) continue;
    const lower = name.toLocaleLowerCase('vi');
    if (seen.has(lower)) continue;
    seen.add(lower);
    rows.push({
      name,
      live: true,
      alive: isBossAlive(entry),
      info: String(entry?.info || ''),
      info2: String(entry?.info2 || ''),
      selected: selectedLower.has(lower),
    });
  }
  for (const raw of selectedNames || []) {
    const name = String(raw || '').trim();
    if (!name) continue;
    const lower = name.toLocaleLowerCase('vi');
    if (seen.has(lower)) continue;
    seen.add(lower);
    rows.push({ name, live: false, alive: false, info: '', info2: '', selected: true });
  }
  return needle ? rows.filter(r => r.name.toLocaleLowerCase('vi').includes(needle)) : rows;
}
export function toggleBossName(list = [], name, checked) {
  const clean = String(name || '').trim();
  if (!clean) return [...(list || [])];
  const lower = clean.toLocaleLowerCase('vi');
  const exists = (list || []).some(s => String(s).trim().toLocaleLowerCase('vi') === lower);
  if (checked) return exists ? [...(list || [])] : [...(list || []), clean];
  return (list || []).filter(s => String(s).trim().toLocaleLowerCase('vi') !== lower);
}
export function toggleSkillId(list = [], skillId, checked) {
  const id = Number(skillId);
  if (!Number.isInteger(id) || id < 0) return [...(list || [])];
  const rest = (list || []).filter(v => Number(v) !== id);
  return checked ? [...rest, id] : rest;
}
export function selectAllLiveBosses(list = [], liveEntries = []) {
  let next = [...(list || [])];
  for (const entry of liveEntries || []) {
    next = toggleBossName(next, entry?.name, true);
  }
  return next;
}
