export const AUTO_NAMES = { AutoDungNhanh: 'Dùng Nhanh', AutoMuaNhieu: 'Mua Nhiều', AutoGop: 'Gộp', NpcMenuHelper: 'NPC Menu', AutoSanBoss: 'Săn Boss', AutoSanQuaNoel: 'Săn Quà Noel', AutoSanVanKhi: 'Săn Vận Khí', AutoTrichXuat: 'Trích Xuất TT', AutoFarmQuai: 'Farm Quái', AutoRongThan: 'Gọi Rồng Thần' };
export const DRAGON_VILLAGE_PRESETS = [
  { map_id: 7, map_name: 'Làng Mori' },
  { map_id: 0, map_name: 'Làng Aru' },
  { map_id: 14, map_name: 'Làng Kakarot' },
  { map_id: 5, map_name: 'Đảo Kamê' },
  { map_id: 9, map_name: 'Thị trấn Moori' },
  { map_id: 16, map_name: 'Làng Plant' },
];
export const DRAGON_WISH_OPTIONS = [
  ['KhiVan20', '+20 Khí Vận (Panel B)'],
  ['GiauCo2TyVang', 'Giàu có +2 Tỷ Vàng (Panel A)'],
  ['GangTayLen1Cap', 'Găng tay đang mang lên 1 cấp (Panel A)'],
  ['ChiMangGoc2Pct', 'Chí mạng Gốc +2% (Panel A)'],
  ['ThayChieu23DeTu', 'Thay Chiêu 2-3 Đệ tử (Panel A)'],
  ['DepTraiNhatVuTru', 'Đẹp trai nhất Vũ trụ (Panel B)'],
  ['ThayChieu4DeTu', 'Thay Chiêu 4 Đệ tử (Panel B)'],
  ['SucManhTiemNang2Ty', '+2 Tỷ Sức mạnh và tiềm năng (Panel B)'],
  ['GangTayDeLen1Cap', 'Găng tay đệ đang mang lên 1 cấp (Panel B)'],
];
export const ITEM_BOSS_DETECTOR_NORMAL = 1296;
export const ITEM_BOSS_DETECTOR_VIP = 1728;
export const PHAP_TAC_ITEM_START = 1802;
export const PHAP_TAC_ITEM_END = 1819;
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
export function isAutoKindActive(autoStatus, kind) {
  const tag = autoTag(autoStatus);
  return ['Running', 'Paused'].includes(tag) && autoStatus?.[tag]?.kind === kind;
}
export function isSanBossActive(autoStatus) {
  return isAutoKindActive(autoStatus, 'AutoSanBoss');
}
export function isSanQuaNoelActive(autoStatus) {
  return isAutoKindActive(autoStatus, 'AutoSanQuaNoel');
}
export function isSanVanKhiActive(autoStatus) {
  return isAutoKindActive(autoStatus, 'AutoSanVanKhi');
}
export function parseNoelItemIds(raw) {
  const text = String(raw || '').trim();
  if (!text) return [];
  const list = text.split(/[,\s;|]+/).filter(Boolean).map(Number);
  if (list.some(v => !Number.isInteger(v) || v < 0 || v > 32767)) {
    throw new Error('ID quà cần là các số nguyên từ 0 đến 32767');
  }
  return [...new Set(list)].sort((a, b) => a - b);
}
export function toggleNoelItemId(list = [], itemId, checked) {
  const id = Number(itemId);
  if (!Number.isInteger(id) || id < 0 || id > 32767) return [...(list || [])];
  const rest = (list || []).map(Number).filter(v => v !== id);
  return (checked ? [...rest, id] : rest).sort((a, b) => a - b);
}
export function bagItemCount(detail, templateId) {
  let total = 0;
  for (const slot of detail?.bag?.slots || []) {
    if (slot && slot.template_id === templateId) total += Number(slot.quantity || 0);
  }
  return total;
}
export function countPhapTacTypes(detail) {
  const seen = new Set();
  for (const slot of detail?.bag?.slots || []) {
    if (!slot) continue;
    const id = Number(slot.template_id);
    const qty = Number(slot.quantity || 0);
    if (Number.isInteger(id) && id >= PHAP_TAC_ITEM_START && id <= PHAP_TAC_ITEM_END && qty > 0) {
      seen.add(id);
    }
  }
  return seen.size;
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
export function isTrichXuatActive(autoStatus) {
  const tag = autoTag(autoStatus);
  return ['Running', 'Paused'].includes(tag) && autoStatus?.[tag]?.kind === 'AutoTrichXuat';
}
export function isFarmQuaiActive(autoStatus) {
  const tag = autoTag(autoStatus);
  return ['Running', 'Paused'].includes(tag) && autoStatus?.[tag]?.kind === 'AutoFarmQuai';
}
export function isRongThanActive(autoStatus) {
  const tag = autoTag(autoStatus);
  return ['Running', 'Paused'].includes(tag) && autoStatus?.[tag]?.kind === 'AutoRongThan';
}
export const FARM_QUAI_MAP_PRESETS = [
  { key: 'co_mo_1', label: 'Cổ Mộ 1', hint: 'Làng Aru* → Atula → Cổ Mộ 1', map_id: 255, map_name: 'Cổ Mộ 1' },
  { key: 'tay_thanh_dia', label: 'Tây thánh địa', hint: 'Đảo Kamê* → Quy Lão (3) → LĐBH → NPC 47 (0)', map_id: 156, map_name: 'Tây thánh địa' },
];
export function captureFarmQuaiMapOnly(draft, detail) {
  if (!canCaptureMap(detail)) throw new Error('Cần acc Online với dữ liệu Map hợp lệ');
  Object.assign(draft.auto_farm_quai, {
    return_to_saved_map: true,
    saved_map_id: detail.map_id,
    saved_map_name: detail.map_name,
    saved_zone_id: -1,
    saved_x: -1,
    saved_y: -1,
  });
  return draft;
}
export function selectFarmQuaiPresetMap(draft, key) {
  const preset = FARM_QUAI_MAP_PRESETS.find(p => p.key === key);
  if (!preset) throw new Error('Không tìm thấy map mẫu');
  Object.assign(draft.auto_farm_quai, {
    return_to_saved_map: true,
    saved_map_id: preset.map_id,
    saved_map_name: preset.map_name,
    saved_zone_id: -1,
    saved_x: -1,
    saved_y: -1,
  });
  return preset;
}
export function captureFarmQuaiLocation(draft, detail) {
  if (!canCaptureLocation(detail)) throw new Error('Cần acc Online với dữ liệu Map, Khu và tọa độ (X, Y) hợp lệ');
  Object.assign(draft.auto_farm_quai, {
    return_to_saved_map: true,
    saved_map_id: detail.map_id,
    saved_map_name: detail.map_name,
    saved_zone_id: detail.zone_id,
    saved_x: detail.x,
    saved_y: detail.y,
  });
  return draft;
}
export function parseMobTemplateFilter(raw) {
  const text = String(raw || '').trim();
  if (!text) return [];
  const list = text.split(/[,\s]+/).filter(Boolean).map(Number);
  if (list.some(v => !Number.isInteger(v) || v < 0 || v > 255)) {
    throw new Error('Template ID quái cần là các số nguyên từ 0 đến 255');
  }
  return [...new Set(list)];
}
export function canCaptureLocation(detail) {
  return Boolean(
    canCaptureMap(detail)
    && Number.isInteger(detail?.zone_id) && detail.zone_id >= 0 && detail.zone_id <= 127
    && Number.isInteger(detail?.x) && detail.x >= 0
    && Number.isInteger(detail?.y) && detail.y >= 0,
  );
}
export function captureTrichXuatLocation(draft, detail) {
  if (!canCaptureLocation(detail)) throw new Error('Cần acc Online với dữ liệu Map, Khu và tọa độ (X, Y) hợp lệ');
  Object.assign(draft.auto_trich_xuat, {
    use_saved_location: true,
    saved_map_id: detail.map_id,
    saved_map_name: detail.map_name,
    saved_zone_id: detail.zone_id,
    saved_x: detail.x,
    saved_y: detail.y,
  });
  return draft;
}
export function groupBagConsumables(detail) {
  const map = new Map();
  for (const item of detail?.bag?.slots || []) {
    if (!item || !Number.isInteger(item.template_id) || item.template_id < 0) continue;
    const qty = Math.max(0, Number(item.quantity || 0));
    const existing = map.get(item.template_id);
    if (existing) {
      existing.total_quantity += qty;
    } else {
      const rawName = String(item.info || item.content || '').split('\n')[0].trim();
      const cleanName = rawName ? rawName.slice(0, 48) : `Item #${item.template_id}`;
      map.set(item.template_id, { template_id: item.template_id, name: cleanName, total_quantity: qty });
    }
  }
  return [...map.values()];
}
export function parseDurationSeconds(raw, defaultMinutes = false, minSeconds = 5) {
  const text = String(raw || '').trim().toLocaleLowerCase('vi');
  if (!text) throw new Error('Hãy nhập thời gian delay');
  let multiplier = defaultMinutes ? 60 : 1;
  let numPart = text;
  if (text.endsWith('h') || text.endsWith('g')) { multiplier = 3600; numPart = text.slice(0, -1).trim(); }
  else if (text.endsWith('p') || text.endsWith('m')) { multiplier = 60; numPart = text.slice(0, -1).trim(); }
  else if (text.endsWith('s')) { multiplier = 1; numPart = text.slice(0, -1).trim(); }
  const num = Number(numPart.replace(',', '.'));
  if (!numPart || !Number.isFinite(num) || num <= 0) throw new Error('Thời gian không hợp lệ (vd: 60, 2p, 1h)');
  const sec = Math.round(num * multiplier);
  if (sec < minSeconds || sec > 86400) throw new Error(`Delay item phải từ ${minSeconds} giây đến 86.400 giây (24h)`);
  return sec;
}
export function formatShortDuration(totalSeconds) {
  const s = Math.max(0, Math.trunc(Number(totalSeconds || 0)));
  if (s >= 3600 && s % 3600 === 0) return `${s / 3600}h`;
  if (s >= 60 && s % 60 === 0) return `${s / 60}p`;
  if (s >= 3600) return `${Math.floor(s / 3600)}h${Math.floor((s % 3600) / 60)}p`;
  if (s >= 60) return `${Math.floor(s / 60)}p${s % 60}s`;
  return `${s}s`;
}
export function upsertTrichXuatItem(list = [], entry, minSeconds = 5) {
  const id = Number(entry?.item_id);
  if (!Number.isInteger(id) || id < 0 || id > 32767) throw new Error('ID item không hợp lệ (0..32767)');
  const delay = Math.max(minSeconds, Math.min(86400, Math.trunc(Number(entry?.delay_seconds || 3600))));
  const name = String(entry?.item_name || '').trim() || `ID ${id}`;
  const enabled = entry?.enabled ?? true;
  const idx = (list || []).findIndex(it => Number(it.item_id) === id);
  const next = [...(list || [])];
  const item = { item_id: id, item_name: name, delay_seconds: delay, enabled };
  if (idx >= 0) next[idx] = item;
  else next.push(item);
  return next;
}
export function parseDurationMs(raw, defaultMinutes = false, minMs = 5) {
  const text = String(raw || '').trim().toLocaleLowerCase('vi');
  if (!text) throw new Error('Hãy nhập thời gian delay');
  let multiplier = defaultMinutes ? 60000 : 1000;
  let numPart = text;
  if (text.endsWith('ms')) { multiplier = 1; numPart = text.slice(0, -2).trim(); }
  else if (text.endsWith('h') || text.endsWith('g')) { multiplier = 3600000; numPart = text.slice(0, -1).trim(); }
  else if (text.endsWith('p') || text.endsWith('m')) { multiplier = 60000; numPart = text.slice(0, -1).trim(); }
  else if (text.endsWith('s')) { multiplier = 1000; numPart = text.slice(0, -1).trim(); }
  const num = Number(numPart.replace(',', '.'));
  if (!numPart || !Number.isFinite(num) || num <= 0) throw new Error('Thời gian không hợp lệ (vd: 500ms, 2s, 30p, 1h)');
  const ms = Math.round(num * multiplier);
  if (ms < minMs || ms > 86400000) throw new Error(`Delay item phải từ ${minMs}ms đến 24h`);
  return ms;
}
export function formatShortDurationMs(totalMs) {
  const ms = Math.max(0, Math.trunc(Number(totalMs || 0)));
  if (ms < 1000) return `${ms}ms`;
  if (ms % 1000 === 0) return formatShortDuration(ms / 1000);
  if (ms < 60000) return `${ms}ms`;
  return formatShortDuration(Math.floor(ms / 1000));
}
export function itemDelayMs(item) {
  const ms = Number(item?.delay_ms);
  if (Number.isFinite(ms) && ms > 0) return Math.trunc(ms);
  const sec = Number(item?.delay_seconds);
  if (Number.isFinite(sec) && sec > 0) return Math.trunc(sec) * 1000;
  return 3600000;
}
export function applyFarmQuaiItemDelay(item, ms) {
  const clamped = Math.max(5, Math.min(86400000, Math.trunc(Number(ms))));
  item.delay_seconds = Math.max(1, Math.ceil(clamped / 1000));
  if (clamped < 1000 || clamped % 1000 !== 0) {
    item.delay_ms = clamped;
  } else {
    delete item.delay_ms;
  }
  return clamped;
}
export function upsertFarmQuaiItem(list = [], entry) {
  const id = Number(entry?.item_id);
  if (!Number.isInteger(id) || id < 0 || id > 32767) throw new Error('ID item không hợp lệ (0..32767)');
  const name = String(entry?.item_name || '').trim() || `ID ${id}`;
  const enabled = entry?.enabled ?? true;
  const item = { item_id: id, item_name: name, delay_seconds: 3600, enabled };
  const rawMs = entry?.delay_ms !== undefined && entry?.delay_ms !== null
    ? Number(entry.delay_ms)
    : Number(entry?.delay_seconds || 3600) * 1000;
  applyFarmQuaiItemDelay(item, rawMs);
  const idx = (list || []).findIndex(it => Number(it.item_id) === id);
  const next = [...(list || [])];
  if (idx >= 0) next[idx] = item;
  else next.push(item);
  return next;
}
export function removeTrichXuatItem(list = [], itemId) {
  return (list || []).filter(it => Number(it.item_id) !== Number(itemId));
}
export function formatCountdownSecs(secs) {
  if (secs === null || secs === undefined) return '—';
  const n = Number(secs);
  if (!Number.isFinite(n)) return '—';
  const s = Math.max(0, Math.trunc(n));
  if (s >= 3600) {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return `${h}h ${m}m`;
  }
  if (s >= 60) {
    const m = Math.floor(s / 60);
    const rem = s % 60;
    return `${m}m ${rem}s`;
  }
  return `${s}s`;
}
export function hoursToMinutes(raw) {
  const text = String(raw ?? '').trim().replace(',', '.');
  if (!text) throw new Error('Hãy nhập số giờ online (vd: 5 hoặc 1.5)');
  const num = Number(text);
  if (!Number.isFinite(num) || num <= 0) throw new Error('Số giờ phải lớn hơn 0 (vd: 0.5, 5)');
  const mins = Math.round(num * 60);
  if (mins < 1 || mins > 10080) throw new Error('Thời gian hẹn giờ phải từ 1 phút đến 168 giờ (7 ngày)');
  return mins;
}
export function minutesToHoursText(minutes) {
  const m = Number(minutes);
  if (!Number.isFinite(m) || m <= 0) return '5';
  return String(Number((m / 60).toFixed(2)));
}
export function toggleDisconnectOnHaoTai(settings, enabled) {
  if (!settings || typeof settings !== 'object') return settings;
  const flag = Boolean(enabled);
  settings.disconnect_on_hao_tai = flag;
  if (flag) {
    for (const key of ['auto_san_boss', 'auto_san_qua_noel', 'auto_san_van_khi']) {
      if (settings[key] && typeof settings[key] === 'object') {
        settings[key].skip_hao_tai = false;
      }
    }
  }
  return settings;
}
export function filterCounts(accounts = []) {
  const counts = { all: 0, online: 0, running: 0, paused: 0, error: 0, offline: 0 };
  for (const a of accounts || []) {
    counts.all++;
    const tag = autoTag(a.auto_status);
    if (a.online) {
      counts.online++;
      if (tag === 'Running') counts.running++;
    } else {
      counts.offline++;
    }
    if (tag === 'Paused') counts.paused++;
    if (a.is_dead || stateTag(a.connection) === 'Error') counts.error++;
  }
  return counts;
}
export function hpPercent(current, max) {
  const c = Number(current);
  const m = Number(max);
  if (!Number.isFinite(c) || !Number.isFinite(m) || m <= 0 || c <= 0) return 0;
  if (c >= m) return 100;
  return Math.max(0, Math.min(100, Math.round((c / m) * 100)));
}
export function statusTone(account) {
  if (!account) return 'neutral';
  const conn = stateTag(account.connection);
  const auto = autoTag(account.auto_status);
  if (account.is_dead || conn === 'Error') return 'bad';
  if (account.online && auto !== 'Paused') return 'good';
  if (account.online || ['Connecting', 'Reconnecting', 'ReconnectWaiting', 'DragonWaiting', 'Waiting'].includes(conn)) return 'wait';
  return 'neutral';
}
export const BOOTSTRAP_POST_AUTOS = [
  ['None', 'Không (chỉ dừng)'],
  ['AutoGop', 'Auto Gộp'],
  ['AutoFarmQuai', 'Auto Farm Quái'],
  ['AutoTrichXuat', 'Auto Trích Xuất TT'],
  ['AutoSanBoss', 'Auto Săn Boss'],
  ['AutoSanQuaNoel', 'Auto Săn Quà Noel'],
  ['AutoSanVanKhi', 'Auto Săn Vận Khí'],
  ['AutoDungNhanh', 'Auto Dùng Nhanh'],
  ['AutoMuaNhieu', 'Auto Mua Nhiều'],
  ['AutoRongThan', 'Auto Gọi Rồng Thần'],
  ['NpcMenuHelper', 'NPC Menu Helper'],
];
export function computeItemTotalPerReceiver(rule) {
  const q = Math.max(0, Math.trunc(Number(rule?.qty_per_trade || 0)));
  const n = Math.max(1, Math.trunc(Number(rule?.trade_count || 1)));
  return q * n;
}
export function computeMultiTradeTurns(items = [], bagCounts = {}, mode = 'ManyToOne') {
  if (!Array.isArray(items) || !items.length) return 0;
  if (mode === 'OneToMany') {
    return items.reduce((max, r) => Math.max(max, Math.max(1, Math.trunc(Number(r?.trade_count || 1)))), 0);
  }
  return items.reduce((max, r) => {
    const bag = Number(bagCounts?.[r.item_id] ?? 0);
    const avail = computeTradeTurns(bag, r.keep_qty, r.qty_per_trade);
    const lim = Math.trunc(Number(r?.trade_count || 0));
    const turns = lim > 0 ? Math.min(avail, lim) : avail;
    return Math.max(max, turns);
  }, 0);
}
export function computeDistributeNeeded(items = [], receiverCount = 1) {
  const count = Math.max(1, Math.trunc(Number(receiverCount || 0)));
  return (items || []).map(r => {
    const perReceiver = computeItemTotalPerReceiver(r);
    const totalNeeded = perReceiver * count;
    const keepQty = Math.max(0, Math.trunc(Number(r?.keep_qty || 0)));
    return {
      item_id: Number(r?.item_id || 0),
      per_receiver: perReceiver,
      total_needed: totalNeeded,
      keep_qty: keepQty,
      min_sender_bag: totalNeeded + keepQty,
    };
  });
}
export function bootstrapStepBadge(step) {
  switch (step) {
    case 'Step1ExitHouse': return { label: 'B1 · Ra làng', tone: 'wait' };
    case 'Step1BuyCapsule': return { label: 'B1 · Mua Capsule', tone: 'wait' };
    case 'Step2TravelTrade': return { label: 'B2 · Bay tới GD', tone: 'wait' };
    case 'Step2WaitQueue': return { label: 'B2 · Chờ lượt GD', tone: 'wait' };
    case 'Step2Trading': return { label: 'B2 · Đang GD', tone: 'good' };
    case 'Step3TravelKame': return { label: 'B3 · Bay Đảo Kamê', tone: 'wait' };
    case 'Step3ExchangeZeno': return { label: 'B3 · Đổi vé Zeno', tone: 'good' };
    case 'Completed': return { label: 'Hoàn tất', tone: 'good' };
    case 'Failed': return { label: 'Lỗi', tone: 'bad' };
    default: return { label: 'Chờ chạy', tone: 'neutral' };
  }
}
export function normalizeSettings(raw, defaults) {
  const isPlain = v => Boolean(v) && typeof v === 'object' && !Array.isArray(v);
  if (!isPlain(defaults)) return raw == null ? {} : clone(raw);
  const mergeNode = (base, src) => {
    if (Array.isArray(base)) return Array.isArray(src) ? clone(src) : clone(base);
    if (isPlain(base)) {
      const source = isPlain(src) ? src : {};
      const out = {};
      for (const key of Object.keys(base)) {
        out[key] = Object.prototype.hasOwnProperty.call(source, key) && source[key] !== undefined && source[key] !== null
          ? mergeNode(base[key], source[key])
          : clone(base[key]);
      }
      for (const key of Object.keys(source)) {
        if (!Object.prototype.hasOwnProperty.call(out, key) && source[key] !== undefined) {
          out[key] = clone(source[key]);
        }
      }
      return out;
    }
    return src !== undefined ? src : base;
  };
  return mergeNode(defaults, raw);
}
export function presetSummary(settings) {
  const s = settings || {};
  const sb = s.auto_san_boss || {};
  const tx = s.auto_trich_xuat || {};
  const fq = s.auto_farm_quai || {};
  const rt = s.auto_rong_than || {};
  const sbNormal = (sb.selected_bosses_normal || []).length;
  const sbVip = (sb.selected_bosses_vip || []).length;
  const sbSkills = (sb.selected_skill_ids || []).length;
  const sbMode = sb.fast_hunt_mode === false ? 'Cũ' : 'Mới';
  const txItems = (tx.items || []).length;
  const txLoc = tx.use_saved_location ? ` · Map ${tx.saved_map_name || tx.saved_map_id} K${tx.saved_zone_id >= 0 ? tx.saved_zone_id : '*'}` : '';
  const fqMap = fq.return_to_saved_map ? `Map ${fq.saved_map_name || fq.saved_map_id}` : 'Tại chỗ';
  const fqItems = (fq.items || []).length ? ` · ${fq.items.length} item` : '';
  const rtMap = rt.target_map_name || `Map ${rt.target_map_id ?? 7}`;
  const rtWish = (DRAGON_WISH_OPTIONS.find(([k]) => k === rt.wish) || [])[1] || rt.wish || '+20 Khí Vận';
  const parts = [
    `Săn Boss: ${sbNormal} thường / ${sbVip} VIP · ${sbSkills ? `${sbSkills} skill` : 'Skill tự động'} · Cơ chế ${sbMode}`,
    `Trích Xuất: ${txItems} item${txLoc}`,
    `Farm Quái: ${fqMap}${fqItems}`,
    `Rồng Thần: ${rtMap} (${rtWish})`,
  ];
  const disc = [];
  if (s.auto_disconnect_hours_enabled) disc.push(`${minutesToHoursText(s.auto_disconnect_minutes ?? 300)}h`);
  if (s.disconnect_on_hao_tai) disc.push('Hao Tài');
  if (disc.length) parts.push(`Tự ngắt: ${disc.join(' + ')}`);
  return parts.join(' | ');
}
