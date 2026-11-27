export const AUTO_NAMES = { AutoDungNhanh: 'Dùng Nhanh', AutoMuaNhieu: 'Mua Nhiều', AutoGop: 'Gộp', NpcMenuHelper: 'NPC Menu' };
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
  if(kind==='boolean') return Boolean(raw);
  if(kind==='array') {
    const list=String(raw).split(/[,\s]+/).filter(Boolean).map(Number);
    if(list.some(v=>!Number.isSafeInteger(v)||v<0||v>32767)) throw new Error('Danh sách ID cần là các số từ 0 đến 32767');
    return [...new Set(list)];
  }
  if(kind==='number') { const v=Number(raw); if(String(raw).trim()===''||!Number.isSafeInteger(v)) throw new Error('Giá trị cần là số nguyên'); return v; }
  return String(raw);
}
export function manualAllowed(detail) { return detail && detail.connection==='Online' && !['Running','Paused'].includes(autoTag(detail.auto_status)); }
export function applyFastDelays(draft, fast) {
  for (const [group,fields] of Object.entries({auto_mua_nhieu:['delay_ms'],auto_dung_nhanh:['delay_ms'],auto_gop:['delay_buy_banh_ms','delay_buy_hn_ms','delay_use_banh_ms','delay_diem_ms','delay_zeno_ms','delay_between_tabs_ms','route_delay_hn_ms','route_delay_zeno_ms']})) {
    for(const field of fields) draft[group][field]=Math.min(draft[group][field],fast[group][field]);
  }
  return draft;
}
