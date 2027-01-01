import test from 'node:test';
import assert from 'node:assert/strict';
import {AUTO_NAMES,BOOTSTRAP_POST_AUTOS,DRAGON_VILLAGE_PRESETS,DRAGON_WISH_OPTIONS,FARM_QUAI_MAP_PRESETS,visibleAccounts,totals,nextId,cleanSelection,parseField,manualAllowed,getPath,setPath,applyFastDelays,applyUseSpeedLevel,applyFastGopBuy,computeTradeTurns,computeItemTotalPerReceiver,computeMultiTradeTurns,computeDistributeNeeded,bootstrapStepBadge,canRetryTravel,canCaptureMap,captureDestination,chooseShopItem,isNumericField,isSanBossActive,isSanQuaNoelActive,isSanVanKhiActive,parseNoelItemIds,toggleNoelItemId,bagItemCount,countPhapTacTypes,isBossAlive,isAttackSkill,mergeBossRows,toggleBossName,toggleSkillId,selectAllLiveBosses,isTrichXuatActive,isFarmQuaiActive,isRongThanActive,canCaptureLocation,captureTrichXuatLocation,captureFarmQuaiLocation,captureFarmQuaiMapOnly,selectFarmQuaiPresetMap,parseMobTemplateFilter,groupBagConsumables,parseDurationSeconds,formatShortDuration,upsertTrichXuatItem,parseDurationMs,formatShortDurationMs,itemDelayMs,applyFarmQuaiItemDelay,upsertFarmQuaiItem,removeTrichXuatItem,formatCountdownSecs,hoursToMinutes,minutesToHoursText,toggleDisconnectOnHaoTai,filterCounts,hpPercent,statusTone,normalizeSettings,presetSummary} from './model.mjs';
const rows=[{id:'acc_01',name:'Alpha',username:'a',server:'PROJ1',online:true,ruby:10,coupon:2,auto_status:{Running:{step:'Dùng'}}},{id:'acc_03',name:'Beta',username:'b',server:'PROJ2',online:false,ruby:3,coupon:4,auto_status:{Paused:{reason:'Chờ'}}}];
test('account filters, totals and selection reflect real snapshots',()=>{assert.equal(visibleAccounts(rows,'running','').length,1);assert.equal(visibleAccounts(rows,'offline','proj2')[0].id,'acc_03');assert.deepEqual(totals(rows),{online:1,running:1,paused:1,ruby:13,coupon:6});assert.equal(nextId(rows),'acc_02');assert.deepEqual([...cleanSelection(new Set(['acc_01','gone']),rows)],['acc_01']);});
test('manual interaction is blocked for running and paused autos',()=>{assert.equal(manualAllowed({connection:'Online',auto_status:{Running:{}}}),false);assert.equal(manualAllowed({connection:'Online',auto_status:{Paused:{}}}),false);assert.equal(manualAllowed({connection:'Online',auto_status:{Stopped:{}}}),true);assert.equal(manualAllowed({connection:'Offline',auto_status:'Idle'}),false);});
test('blank numeric input cannot silently become zero',()=>{assert.throws(()=>parseField('','number'));assert.throws(()=>parseField('  ','number'));assert.equal(parseField('0','number'),0);});
test('capsule retry requires online and an explicit recoverable travel pause',()=>{assert.equal(canRetryTravel({connection:'Online',travel_retry_available:true}),true);assert.equal(canRetryTravel({connection:'Offline',travel_retry_available:true}),false);assert.equal(canRetryTravel({connection:'Online',travel_retry_available:false}),false);assert.equal(canRetryTravel(null),false);});
test('optional NPC id stays null when blank and uses numeric input validation',()=>{assert.equal(parseField('','nullable_number'),null);assert.equal(parseField('56','nullable_number'),56);assert.equal(parseField('0','nullable_number'),0);assert.throws(()=>parseField('1.2','nullable_number'));assert.equal(isNumericField({type:'nullable_number'}),true);});
test('capture current map changes only selected auto draft and requires fresh online map',()=>{const original={auto_mua_nhieu:{destination:{map_id:5,map_name:'Đảo Kamê'},batch_quantity:17},npc_menu_helper:{destination:{map_id:5,map_name:'Đảo Kamê'}}};const draft=structuredClone(original), detail={connection:'Online',map_id:255,map_name:'Map đích'};captureDestination(draft,'auto_mua_nhieu',detail);assert.equal(draft.auto_mua_nhieu.destination.map_id,255);assert.equal(original.auto_mua_nhieu.destination.map_id,5);assert.equal(draft.npc_menu_helper.destination.map_id,5);assert.equal(draft.auto_mua_nhieu.batch_quantity,17);assert.throws(()=>captureDestination(draft,'auto_gop',detail));assert.equal(canCaptureMap({...detail,map_id:0}),true);for(const invalid of [{...detail,connection:'Offline'},{...detail,map_id:256},{...detail,map_name:''}])assert.throws(()=>captureDestination(draft,'npc_menu_helper',invalid));});
test('choosing shop item captures NPC and capsule map without resetting quotas or delay',()=>{const draft={auto_mua_nhieu:{batch_quantity:17,target_batches:3,delay_ms:600}},detail={connection:'Online',auto_status:'Idle',map_id:24,map_name:'Làng Aru',focused_npc:56};chooseShopItem(draft,detail,{template_id:1581,buy_type:3});assert.deepEqual(draft.auto_mua_nhieu.destination,{map_id:24,map_name:'Làng Aru'});assert.equal(draft.auto_mua_nhieu.target_npc_id,56);assert.equal(draft.auto_mua_nhieu.batch_quantity,17);assert.equal(draft.auto_mua_nhieu.target_batches,3);assert.equal(draft.auto_mua_nhieu.delay_ms,600);assert.throws(()=>chooseShopItem(draft,{...detail,auto_status:{Running:{}}},{template_id:1581,buy_type:3}));assert.throws(()=>chooseShopItem(draft,detail,{template_id:1581,buy_type:8}));chooseShopItem(draft,{...detail,focused_npc:null},{template_id:1337,buy_type:0});assert.equal(draft.auto_mua_nhieu.target_npc_id,null);});
test('editing a draft never changes another account settings object',()=>{const current={auto_gop:{batch_qty_banh:17}};const draft=structuredClone(current);setPath(draft,'auto_gop.batch_qty_banh',31);assert.equal(getPath(current,'auto_gop.batch_qty_banh'),17);assert.equal(getPath(draft,'auto_gop.batch_qty_banh'),31);assert.deepEqual(parseField('1581, 459 1581','array'),[1581,459]);assert.throws(()=>parseField('NaN','number'));assert.throws(()=>parseField('123,wrong','array'));assert.throws(()=>parseField('0.5','number'));});
test('fast button only caps delay fields and preserves quotas and fast settings',()=>{const gop={delay_buy_banh_ms:600,delay_buy_hn_ms:600,delay_use_banh_ms:200,delay_diem_ms:350,delay_zeno_ms:350,delay_between_tabs_ms:500,route_delay_hn_ms:0,route_delay_zeno_ms:500,target_batches_banh:50};const draft={auto_gop:gop,auto_mua_nhieu:{delay_ms:50,batch_quantity:17},auto_dung_nhanh:{delay_ms:600,item_ids:[1581]}};const fast={auto_gop:Object.fromEntries(Object.keys(gop).map(k=>[k,150])),auto_mua_nhieu:{delay_ms:100},auto_dung_nhanh:{delay_ms:100}};applyFastDelays(draft,fast);assert.equal(draft.auto_gop.route_delay_hn_ms,0);assert.equal(draft.auto_gop.target_batches_banh,50);assert.equal(draft.auto_mua_nhieu.delay_ms,50);assert.equal(draft.auto_mua_nhieu.batch_quantity,17);assert.equal(draft.auto_dung_nhanh.delay_ms,100);});
test('use speed level buttons set 5ms and batch 1 or 2 only for selected section',()=>{const draft={auto_dung_nhanh:{delay_ms:200,batch_size:1},auto_gop:{delay_use_banh_ms:200,use_banh_batch_size:1,delay_buy_banh_ms:600,delay_buy_hn_ms:600,pipeline_buy_banh_hn:false}};applyUseSpeedLevel(draft,'auto_dung_nhanh',1);assert.deepEqual(draft.auto_dung_nhanh,{delay_ms:5,batch_size:1});assert.equal(draft.auto_gop.delay_use_banh_ms,200);applyUseSpeedLevel(draft,'auto_dung_nhanh',2);assert.deepEqual(draft.auto_dung_nhanh,{delay_ms:5,batch_size:2});applyUseSpeedLevel(draft,'auto_gop',2);assert.equal(draft.auto_gop.delay_use_banh_ms,5);assert.equal(draft.auto_gop.use_banh_batch_size,2);assert.equal(draft.auto_gop.delay_buy_banh_ms,600);applyFastGopBuy(draft);assert.equal(draft.auto_gop.delay_buy_banh_ms,520);assert.equal(draft.auto_gop.delay_buy_hn_ms,520);assert.equal(draft.auto_gop.pipeline_buy_banh_hn,true);});
test('computeTradeTurns uses floor((bag - keep) / perTrade)',()=>{assert.equal(computeTradeTurns(1300000,400000,200000),4);assert.equal(computeTradeTurns(600000,400000,200000),1);assert.equal(computeTradeTurns(599999,400000,200000),0);assert.equal(computeTradeTurns(300000,400000,200000),0);assert.equal(computeTradeTurns(1300000,400000,0),0);});
test('san boss helpers classify status, bags, live/saved boss merge and toggles',()=>{
  assert.equal(AUTO_NAMES.AutoSanBoss,'Săn Boss');
  assert.equal(isSanBossActive({Running:{kind:'AutoSanBoss',step:'Săn'}}),true);
  assert.equal(isSanBossActive({Paused:{kind:'AutoSanBoss',reason:'Kẹt'}}),true);
  assert.equal(isSanBossActive({Running:{kind:'AutoGop',step:'Gộp'}}),false);
  assert.equal(isSanBossActive({Stopped:{kind:'AutoSanBoss',reason:'Dừng'}}),false);
  assert.equal(bagItemCount({bag:{slots:[{template_id:1296,quantity:1},null,{template_id:1296,quantity:2},{template_id:1728,quantity:5}]}},1296),3);
  assert.equal(isBossAlive({info:'HP: 50.000.000 - Đảo Kamê'}),true);
  assert.equal(isBossAlive({info:'Đã chết'}),false);
  assert.equal(isAttackSkill({skill_type:1}),true);
  assert.equal(isAttackSkill({skill_type:2}),false);
  const live=[{name:'Fide Đại Đế',info:'HP: 1000',info2:'Khu 3'},{name:'fide đại đế',info:'Chết',info2:''},{name:'Xen Bọ Hung',info:'Chết',info2:'0m'}];
  const merged=mergeBossRows(live,['FIDE ĐẠI ĐẾ','Super Broly'],'');
  assert.equal(merged.length,3);
  assert.equal(merged[0].selected,true);
  assert.equal(merged[0].alive,true);
  assert.equal(merged[1].alive,false);
  assert.equal(merged[2].live,false);
  assert.equal(mergeBossRows(live,['Super Broly'],'broly').length,1);
  assert.deepEqual(toggleBossName(['Fide'],'fide',false),[]);
  assert.deepEqual(toggleBossName(['Fide'],'Xen',true),['Fide','Xen']);
  assert.deepEqual(selectAllLiveBosses(['Super Broly'],live),['Super Broly','Fide Đại Đế','Xen Bọ Hung']);
  assert.deepEqual(toggleSkillId([0,4],4,false),[0]);
  assert.deepEqual(toggleSkillId([0],7,true),[0,7]);
});
test('trich xuat helpers capture location, parse durations, group bag items and manage items',()=>{
  assert.equal(AUTO_NAMES.AutoTrichXuat,'Trích Xuất TT');
  assert.equal(isTrichXuatActive({Running:{kind:'AutoTrichXuat',step:'Trích'}}),true);
  assert.equal(isTrichXuatActive({Running:{kind:'AutoSanBoss',step:'Săn'}}),false);
  const onlineLoc={connection:'Online',map_id:5,map_name:'Đảo Kamê',zone_id:7,x:180,y:336};
  assert.equal(canCaptureLocation(onlineLoc),true);
  assert.equal(canCaptureLocation({...onlineLoc,zone_id:-1}),false);
  assert.equal(canCaptureLocation({...onlineLoc,connection:'Offline'}),false);
  const draft={auto_trich_xuat:{use_saved_location:false,saved_map_id:0,saved_map_name:'',saved_zone_id:-1,saved_x:-1,saved_y:-1,items:[]}};
  captureTrichXuatLocation(draft,onlineLoc);
  assert.deepEqual(draft.auto_trich_xuat,{use_saved_location:true,saved_map_id:5,saved_map_name:'Đảo Kamê',saved_zone_id:7,saved_x:180,saved_y:336,items:[]});
  assert.throws(()=>captureTrichXuatLocation(draft,{...onlineLoc,zone_id:-1}));
  assert.equal(parseDurationSeconds('1h'),3600);
  assert.equal(parseDurationSeconds('2p'),120);
  assert.equal(parseDurationSeconds('45s'),45);
  assert.equal(parseDurationSeconds('30',true),1800);
  assert.throws(()=>parseDurationSeconds('2s'));
  assert.equal(formatShortDuration(3600),'1h');
  assert.equal(formatShortDuration(90),'1p30s');
  const grouped=groupBagConsumables({bag:{slots:[{template_id:1800,quantity:5,info:'Bình Ngưng Khí\nMô tả'},null,{template_id:1800,quantity:7,info:''}]}});
  assert.deepEqual(grouped,[{template_id:1800,name:'Bình Ngưng Khí',total_quantity:12}]);
  let list=upsertTrichXuatItem([],{item_id:2001,item_name:'Đan A',delay_seconds:600,enabled:true});
  list=upsertTrichXuatItem(list,{item_id:2001,item_name:'Đan A2',delay_seconds:900,enabled:false});
  assert.equal(list.length,1);
  assert.equal(list[0].delay_seconds,900);
  assert.equal(removeTrichXuatItem(list,2001).length,0);
});
test('auto-disconnect countdown formatting, decimal hours parsing, and Hao Tai mutual exclusion',()=>{
  assert.equal(formatCountdownSecs(null),'—');
  assert.equal(formatCountdownSecs(45),'45s');
  assert.equal(formatCountdownSecs(750),'12m 30s');
  assert.equal(formatCountdownSecs(17940),'4h 59m');
  assert.equal(hoursToMinutes('5'),300);
  assert.equal(hoursToMinutes('1.5'),90);
  assert.equal(hoursToMinutes('2,5'),150);
  assert.throws(()=>hoursToMinutes(''));
  assert.throws(()=>hoursToMinutes('0'));
  assert.throws(()=>hoursToMinutes('-1'));
  assert.throws(()=>hoursToMinutes('200'));
  assert.equal(minutesToHoursText(300),'5');
  assert.equal(minutesToHoursText(90),'1.5');
  assert.equal(minutesToHoursText(45),'0.75');
  const s={disconnect_on_hao_tai:false,auto_san_boss:{skip_hao_tai:true}};
  toggleDisconnectOnHaoTai(s,true);
  assert.equal(s.disconnect_on_hao_tai,true);
  assert.equal(s.auto_san_boss.skip_hao_tai,false);
  toggleDisconnectOnHaoTai(s,false);
  assert.equal(s.disconnect_on_hao_tai,false);
  assert.equal(s.auto_san_boss.skip_hao_tai,false);
});
test('farm quai helpers detect active state, capture location and parse mob filter',()=>{
  assert.equal(AUTO_NAMES.AutoFarmQuai,'Farm Quái');
  assert.equal(isFarmQuaiActive({Running:{kind:'AutoFarmQuai'}}),true);
  assert.equal(isFarmQuaiActive({Running:{kind:'AutoTrichXuat'}}),false);
  const draft={auto_farm_quai:{return_to_saved_map:false,saved_map_id:5,saved_map_name:'',saved_zone_id:-1,saved_x:-1,saved_y:-1}};
  captureFarmQuaiLocation(draft,{connection:'Online',map_id:81,map_name:'Hang quỷ chim',zone_id:15,x:324,y:336});
  assert.equal(draft.auto_farm_quai.return_to_saved_map,true);
  assert.equal(draft.auto_farm_quai.saved_map_id,81);
  assert.equal(draft.auto_farm_quai.saved_zone_id,15);
  captureFarmQuaiMapOnly(draft,{connection:'Online',map_id:190,map_name:'Cổ Mộ 1',zone_id:-1,x:-1,y:-1});
  assert.equal(draft.auto_farm_quai.return_to_saved_map,true);
  assert.equal(draft.auto_farm_quai.saved_map_id,190);
  assert.equal(draft.auto_farm_quai.saved_map_name,'Cổ Mộ 1');
  assert.equal(draft.auto_farm_quai.saved_zone_id,-1);
  assert.equal(FARM_QUAI_MAP_PRESETS.length,2);
  selectFarmQuaiPresetMap(draft,'co_mo_1');
  assert.equal(draft.auto_farm_quai.saved_map_name,'Cổ Mộ 1');
  assert.equal(draft.auto_farm_quai.saved_map_id,255);
  assert.equal(draft.auto_farm_quai.saved_zone_id,-1);
  selectFarmQuaiPresetMap(draft,'tay_thanh_dia');
  assert.equal(draft.auto_farm_quai.saved_map_name,'Tây thánh địa');
  assert.equal(draft.auto_farm_quai.saved_map_id,156);
  assert.equal(draft.auto_farm_quai.saved_zone_id,-1);
  assert.deepEqual(parseMobTemplateFilter('50, 53 50 54'),[50,53,54]);
  assert.deepEqual(parseMobTemplateFilter(''),[]);
  assert.throws(()=>parseMobTemplateFilter('300'));
  assert.equal(parseDurationSeconds('1s',true,1),1);
  assert.equal(parseDurationSeconds('4s',true,1),4);
  assert.throws(()=>parseDurationSeconds('0s',true,1));
  assert.equal(upsertTrichXuatItem([],{item_id:2075,item_name:'ID 2075',delay_seconds:1,enabled:true},1)[0].delay_seconds,1);
  assert.equal(parseDurationMs('500ms',true,5),500);
  assert.equal(parseDurationMs('5ms',true,5),5);
  assert.equal(parseDurationMs('1500ms',true,5),1500);
  assert.equal(parseDurationMs('1.5s',true,5),1500);
  assert.equal(parseDurationMs('0.5s',true,5),500);
  assert.equal(parseDurationMs('2m',true,5),120000);
  assert.equal(parseDurationMs('30',true,5),1800000);
  assert.throws(()=>parseDurationMs('4ms',true,5));
  assert.throws(()=>parseDurationMs('0ms',true,5));
  assert.equal(formatShortDurationMs(500),'500ms');
  assert.equal(formatShortDurationMs(1000),'1s');
  assert.equal(formatShortDurationMs(1500),'1500ms');
  assert.equal(formatShortDurationMs(90000),'1p30s');
  assert.equal(formatShortDurationMs(3600000),'1h');
  const fqList=upsertFarmQuaiItem([],{item_id:2075,item_name:'ID 2075',delay_ms:500,enabled:true});
  assert.equal(fqList[0].delay_ms,500);
  assert.equal(fqList[0].delay_seconds,1);
  assert.equal(itemDelayMs(fqList[0]),500);
  applyFarmQuaiItemDelay(fqList[0],2000);
  assert.equal(fqList[0].delay_seconds,2);
  assert.equal('delay_ms' in fqList[0],false);
});
test('filterCounts, hpPercent and statusTone support dashboard UI states',()=>{
  const sample=[
    {id:'a1',online:true,is_dead:false,connection:'Online',auto_status:{Running:{step:'Farm'}}},
    {id:'a2',online:true,is_dead:false,connection:'Online',auto_status:{Paused:{reason:'Chờ'}}},
    {id:'a3',online:true,is_dead:true,connection:'Online',auto_status:{Paused:{reason:'Chết'}}},
    {id:'a4',online:false,is_dead:false,connection:{Reconnecting:{attempt:1}},auto_status:'Idle'},
    {id:'a5',online:false,is_dead:false,connection:{Error:{message:'Sai MK'}},auto_status:'Idle'},
    {id:'a6',online:false,is_dead:false,connection:'Offline',auto_status:'Idle'},
  ];
  assert.deepEqual(filterCounts(sample),{all:6,online:3,running:1,paused:2,error:2,offline:3});
  assert.equal(hpPercent(0,100),0);
  assert.equal(hpPercent(-10,100),0);
  assert.equal(hpPercent(50,0),0);
  assert.equal(hpPercent(NaN,100),0);
  assert.equal(hpPercent(250,100),100);
  assert.equal(hpPercent(45,100),45);
  assert.equal(statusTone(sample[0]),'good');
  assert.equal(statusTone(sample[1]),'wait');
  assert.equal(statusTone(sample[2]),'bad');
  assert.equal(statusTone(sample[3]),'wait');
  assert.equal(statusTone(sample[4]),'bad');
  assert.equal(statusTone(sample[5]),'neutral');
  assert.equal(statusTone({online:true,is_dead:false,connection:'Online',auto_status:'Idle'}),'good');
});
test('rong than helpers expose villages, 9 wishes, active state and DragonWaiting tone',()=>{
  assert.equal(AUTO_NAMES.AutoRongThan,'Gọi Rồng Thần');
  assert.equal(DRAGON_WISH_OPTIONS.length,9);
  assert.equal(DRAGON_WISH_OPTIONS[0][0],'KhiVan20');
  assert.equal(DRAGON_VILLAGE_PRESETS.some(v=>v.map_id===0 && v.map_name==='Làng Aru'),true);
  assert.equal(DRAGON_VILLAGE_PRESETS.some(v=>v.map_id===7 && v.map_name==='Làng Mori'),true);
  assert.equal(DRAGON_VILLAGE_PRESETS.some(v=>v.map_id===14 && v.map_name==='Làng Kakarot'),true);
  assert.equal(isRongThanActive({Running:{kind:'AutoRongThan',step:'Chờ'}}),true);
  assert.equal(isRongThanActive({Running:{kind:'AutoFarmQuai',step:'Farm'}}),false);
  assert.equal(statusTone({online:false,is_dead:false,connection:{DragonWaiting:{remaining_secs:120,login_in_secs:108}},auto_status:'Running'}),'wait');
  assert.equal(statusTone({online:false,is_dead:false,connection:{ReconnectWaiting:{remaining_secs:60}},auto_status:'Idle'}),'wait');
});
test('countPhapTacTypes counts unique Thần Châu items 1802..1819 with positive qty',()=>{
  const slots=[null,{template_id:1801,quantity:1},{template_id:1802,quantity:1},{template_id:1802,quantity:1},{template_id:1803,quantity:0},{template_id:1819,quantity:2},{template_id:1820,quantity:1}];
  assert.equal(countPhapTacTypes({bag:{slots}}),2);
  const full=Array.from({length:18},(_,i)=>({template_id:1802+i,quantity:1}));
  assert.equal(countPhapTacTypes({bag:{slots:full}}),18);
  assert.equal(countPhapTacTypes(null),0);
});
test('two-way multi-item trade and bootstrap helpers compute totals, turns and badges',()=>{
  const rules=[{item_id:1,keep_qty:0,qty_per_trade:100,trade_count:1},{item_id:2,keep_qty:10,qty_per_trade:10,trade_count:2}];
  assert.equal(computeItemTotalPerReceiver(rules[0]),100);
  assert.equal(computeItemTotalPerReceiver(rules[1]),20);
  assert.equal(computeMultiTradeTurns(rules,{},'OneToMany'),2);
  assert.equal(computeMultiTradeTurns([{item_id:1,keep_qty:0,qty_per_trade:100,trade_count:0},{item_id:2,keep_qty:10,qty_per_trade:10,trade_count:0}],{1:500,2:25},'ManyToOne'),5);
  assert.equal(computeMultiTradeTurns(rules,{1:500,2:25},'ManyToOne'),1);
  assert.equal(computeMultiTradeTurns([{item_id:1,keep_qty:0,qty_per_trade:100,trade_count:3}],{1:500},'ManyToOne'),3);
  assert.deepEqual(computeDistributeNeeded(rules,2),[
    {item_id:1,per_receiver:100,total_needed:200,keep_qty:0,min_sender_bag:200},
    {item_id:2,per_receiver:20,total_needed:40,keep_qty:10,min_sender_bag:50},
  ]);
  assert.equal(BOOTSTRAP_POST_AUTOS[0][0],'None');
  assert.deepEqual(bootstrapStepBadge('Step1BuyCapsule'),{label:'B1 · Mua Capsule',tone:'wait'});
  assert.deepEqual(bootstrapStepBadge('Step3ExchangeZeno'),{label:'B3 · Đổi vé Zeno',tone:'good'});
  assert.deepEqual(bootstrapStepBadge('Completed'),{label:'Hoàn tất',tone:'good'});
  assert.deepEqual(bootstrapStepBadge('Failed'),{label:'Lỗi',tone:'bad'});
});
test('normalizeSettings fills missing nested defaults without overwriting falsy values or arrays',()=>{
  const defaults={
    reconnect_wait_minutes:5,
    auto_disconnect_hours_enabled:false,
    auto_mua_nhieu:{target_npc_id:null,destination:{map_id:5,map_name:'Đảo Kamê'}},
    auto_san_boss:{fast_hunt_mode:true,selected_bosses_normal:['Default'],boss_teleport_lead_ms:1000},
    auto_farm_quai:{attack_delay_ms:180,items:[]},
  };
  const partial={
    reconnect_wait_minutes:0,
    auto_disconnect_hours_enabled:false,
    auto_mua_nhieu:{target_npc_id:56,destination:{map_id:0,map_name:''}},
    auto_san_boss:{fast_hunt_mode:false,selected_bosses_normal:[]},
  };
  const normalized=normalizeSettings(partial,defaults);
  assert.equal(normalized.reconnect_wait_minutes,0);
  assert.equal(normalized.auto_disconnect_hours_enabled,false);
  assert.equal(normalized.auto_mua_nhieu.target_npc_id,56);
  assert.equal(normalized.auto_mua_nhieu.destination.map_id,0);
  assert.equal(normalized.auto_mua_nhieu.destination.map_name,'');
  assert.equal(normalized.auto_san_boss.fast_hunt_mode,false);
  assert.equal(normalized.auto_san_boss.boss_teleport_lead_ms,1000);
  assert.deepEqual(normalized.auto_san_boss.selected_bosses_normal,[]);
  assert.deepEqual(normalized.auto_farm_quai,{attack_delay_ms:180,items:[]});
  assert.equal(partial.auto_san_boss.boss_teleport_lead_ms,undefined);
});
test('presetSummary formats san boss, trich xuat, farm quai, rong than and auto disconnect',()=>{
  const summary=presetSummary({
    auto_disconnect_hours_enabled:true,
    auto_disconnect_minutes:90,
    disconnect_on_hao_tai:true,
    auto_san_boss:{selected_bosses_normal:['A','B'],selected_bosses_vip:['C'],selected_skill_ids:[0],fast_hunt_mode:false},
    auto_trich_xuat:{items:[{item_id:1800}],use_saved_location:true,saved_map_name:'Kamê',saved_zone_id:5},
    auto_farm_quai:{return_to_saved_map:true,saved_map_name:'Hang',items:[{item_id:1},{item_id:2}]},
    auto_rong_than:{target_map_name:'Làng Aru',wish:'KhiVan20'},
  });
  assert.equal(summary.includes('2 thường / 1 VIP'),true);
  assert.equal(summary.includes('1 skill'),true);
  assert.equal(summary.includes('Cơ chế Cũ'),true);
  assert.equal(summary.includes('Trích Xuất: 1 item · Map Kamê K5'),true);
  assert.equal(summary.includes('Farm Quái: Map Hang · 2 item'),true);
  assert.equal(summary.includes('Rồng Thần: Làng Aru (+20 Khí Vận (Panel B))'),true);
  assert.equal(summary.includes('1.5h + Hao Tài'),true);
});
test('noel and van khi helpers handle active state, item id parsing/toggling, and Hao Tai mutual exclusion',()=>{
  assert.equal(AUTO_NAMES.AutoSanQuaNoel,'Săn Quà Noel');
  assert.equal(AUTO_NAMES.AutoSanVanKhi,'Săn Vận Khí');
  assert.equal(isSanQuaNoelActive({Running:{kind:'AutoSanQuaNoel',step:'Nhặt'}}),true);
  assert.equal(isSanQuaNoelActive({Paused:{kind:'AutoSanQuaNoel',reason:'Chờ'}}),true);
  assert.equal(isSanQuaNoelActive({Running:{kind:'AutoSanBoss',step:'Săn'}}),false);
  assert.equal(isSanVanKhiActive({Running:{kind:'AutoSanVanKhi',step:'Theo'}}),true);
  assert.equal(isSanVanKhiActive({Running:{kind:'AutoSanQuaNoel',step:'Săn'}}),false);
  assert.deepEqual(parseNoelItemIds('1900, 1901 1900; 1902'),[1900,1901,1902]);
  assert.deepEqual(parseNoelItemIds(''),[]);
  assert.throws(()=>parseNoelItemIds('-5'));
  assert.throws(()=>parseNoelItemIds('abc'));
  assert.deepEqual(toggleNoelItemId([1900,1901],1901,false),[1900]);
  assert.deepEqual(toggleNoelItemId([1900],1902,true),[1900,1902]);
  const s={
    disconnect_on_hao_tai:false,
    auto_san_boss:{skip_hao_tai:true},
    auto_san_qua_noel:{skip_hao_tai:true},
    auto_san_van_khi:{skip_hao_tai:true},
  };
  toggleDisconnectOnHaoTai(s,true);
  assert.equal(s.disconnect_on_hao_tai,true);
  assert.equal(s.auto_san_boss.skip_hao_tai,false);
  assert.equal(s.auto_san_qua_noel.skip_hao_tai,false);
  assert.equal(s.auto_san_van_khi.skip_hao_tai,false);
});
