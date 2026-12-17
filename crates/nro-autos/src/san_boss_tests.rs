use crate::san_boss::{
    count_phap_tac_types, extract_spawned_boss_name, is_hao_tai_boss_name,
    parse_phap_tac_progress_pct, phap_tac_text_lacks_orbs, phap_tac_text_lacks_ruby,
    select_phap_tac_discard_types, server_info_mentions_hao_tai_spawn, SanBossState,
    PHAP_TAC_ITEM_END, PHAP_TAC_ITEM_START, PHAP_TAC_MAP_ID, PHAP_TAC_NPC_ID,
};
use crate::{AutoContext, AutoEvent, AutoKind, AutoRunner, AutoSanBossConfig, ToolSettings};
use nro_protocol::{
    BagItem, CapsuleDestination, ItemActionRequest, MapCharEntry, MapItemEntry, MapWaypointEntry,
    NpcEntry, NpcMenuPacket, SkillInfo, TopBossEntry, TopListPacket, ITEM_ID_BOSS_DETECTOR_NORMAL,
    ITEM_ID_BOSS_DETECTOR_VIP, ITEM_ID_CAPSULE_VIP, ITEM_ID_RUONG_HONG_NGOC,
};

struct BossWorld {
    bag: Vec<Option<BagItem>>,
    npcs: Vec<NpcEntry>,
    waypoints: Vec<MapWaypointEntry>,
    map_id: u8,
    zone_id: i8,
    x: i16,
    y: i16,
    hp: i32,
    hp_full: i32,
    mp: i32,
    mp_full: i32,
    map_chars: Vec<MapCharEntry>,
    item_maps: Vec<MapItemEntry>,
    skills: Vec<SkillInfo>,
}

impl BossWorld {
    fn new() -> Self {
        Self {
            bag: vec![
                Some(BagItem {
                    index_ui: 0,
                    template_id: ITEM_ID_BOSS_DETECTOR_NORMAL,
                    quantity: 1,
                    info: String::new(),
                    content: String::new(),
                    options: vec![],
                }),
                Some(BagItem {
                    index_ui: 1,
                    template_id: ITEM_ID_BOSS_DETECTOR_VIP,
                    quantity: 1,
                    info: String::new(),
                    content: String::new(),
                    options: vec![],
                }),
                Some(BagItem {
                    index_ui: 2,
                    template_id: ITEM_ID_CAPSULE_VIP,
                    quantity: 1,
                    info: String::new(),
                    content: String::new(),
                    options: vec![],
                }),
                Some(BagItem {
                    index_ui: 3,
                    template_id: 60, // Đậu thần
                    quantity: 5,
                    info: String::new(),
                    content: String::new(),
                    options: vec![],
                }),
            ],
            npcs: vec![],
            waypoints: vec![],
            map_id: 5,
            zone_id: 1,
            x: 100,
            y: 200,
            hp: 100_000,
            hp_full: 100_000,
            mp: 50_000,
            mp_full: 50_000,
            map_chars: vec![],
            item_maps: vec![],
            skills: vec![
                SkillInfo {
                    skill_id: 1,
                    template_id: 0,
                    name: "Đấm Dragon".into(),
                    point: 7,
                    skill_type: 1,
                    mana_use_type: 0,
                    mana_use: 10,
                    cool_down: 400,
                    dx: 60,
                    dy: 40,
                },
                SkillInfo {
                    skill_id: 2,
                    template_id: 17,
                    name: "Liên hoàn".into(),
                    point: 5,
                    skill_type: 1,
                    mana_use_type: 0,
                    mana_use: 50,
                    cool_down: 900,
                    dx: 60,
                    dy: 40,
                },
            ],
        }
    }

    fn ctx(&self) -> AutoContext<'_> {
        AutoContext {
            bag: &self.bag,
            npcs: &self.npcs,
            mobs: &[],
            waypoints: &self.waypoints,
            x: self.x,
            y: self.y,
            map_id: self.map_id,
            is_dead: self.hp <= 0,
            bulk_buy_enabled: false,
            focused_npc: None,
            char_id: 1234,
            gender: 0,
            zone_id: self.zone_id,
            hp: self.hp,
            hp_full: self.hp_full,
            mp: self.mp,
            mp_full: self.mp_full,
            map_chars: &self.map_chars,
            item_maps: &self.item_maps,
            active_item_times: &[],
            skills: &self.skills,
        }
    }
}

fn boss_top(name: &str, entries: Vec<TopBossEntry>) -> TopListPacket {
    TopListPacket {
        type_top: 1,
        top_name: name.to_string(),
        entries,
    }
}

fn alive_entry(index: usize, rank: i32, name: &str) -> TopBossEntry {
    TopBossEntry {
        index,
        rank,
        p_id: 100 + index as i32,
        head_id: 1,
        name: name.to_string(),
        info: "HP: 10.000.000".to_string(),
        info2: "Map X - Khu 2".to_string(),
    }
}

fn dead_entry(index: usize, rank: i32, name: &str) -> TopBossEntry {
    TopBossEntry {
        index,
        rank,
        p_id: 100 + index as i32,
        head_id: 1,
        name: name.to_string(),
        info: "Đã chết".to_string(),
        info2: "Chờ hồi sinh".to_string(),
    }
}

#[test]
fn separate_boss_lists_for_normal_and_vip_detectors() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        use_detector_vip: true,
        selected_bosses_normal: vec!["Fide Đại Đế".to_string()],
        selected_bosses_vip: vec!["Broly".to_string()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let w = BossWorld::new();

    // Tick 1: uses normal detector (slot 0 -> 1296)
    let out = runner.tick(1000, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -43);

    // Server returns normal boss list: Broly is alive, Fide is dead -> must NOT pick Broly from normal list!
    let top_normal = boss_top(
        "Boss",
        vec![alive_entry(0, 1, "Broly"), dead_entry(1, 2, "Fide Đại Đế")],
    );
    let out = runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&top_normal), &settings);
    assert!(out.packets.is_empty());

    // After 350ms, switches to VIP detector (slot 1 -> 1728)
    let out = runner.tick(1500, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -43);

    // Server returns VIP boss list: Broly is alive -> selected!
    let top_vip = boss_top("Boss VIP", vec![alive_entry(0, 1, "Broly")]);
    let out = runner.on_event(1600, &w.ctx(), AutoEvent::TopList(&top_vip), &settings);
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -96);
}

#[test]
fn fight_skill_selection_kill_loot_and_stats() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        use_detector_vip: false,
        selected_bosses_normal: vec!["Fide".to_string()],
        selected_skill_ids: vec![0], // Explicitly pick skill template_id 0 ("Đấm Dragon")
        auto_pick: true,
        verify_loot_pickup: true,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    // Scan & pick Fide
    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Fide")]);
    runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&top), &settings);

    // Simulate map change + boss spawn nearby (map change must NOT reset SanBossRunner!)
    w.map_id = 30;
    w.zone_id = 3;
    runner.prepare_map_change(&w.ctx());
    w.map_chars.push(MapCharEntry {
        char_id: -777,
        clan_id: -1,
        name: "Fide".into(),
        hp: 500_000,
        hp_full: 500_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Arrive tick -> transitions to FightBoss
    runner.tick(1200, &w.ctx(), &settings);
    // Fight tick -> selects skill template 0 (cmd 34) and attacks boss -777 (cmd -60)
    let out = runner.tick(1350, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 2);
    assert_eq!(out.packets[0].cmd, 34);
    assert_eq!(out.packets[0].reader().read_i16().unwrap(), 0);
    assert_eq!(out.packets[1].cmd, -60);
    assert_eq!(out.packets[1].reader().read_i32().unwrap(), -777);

    // Boss dies & drops item
    w.map_chars.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 55,
        template_id: 557,
        x: 115,
        y: 200,
        player_id: -1,
    });
    let out = runner.tick(1500, &w.ctx(), &settings);
    assert_eq!(out.san_boss_stats.as_ref().unwrap().killed_count, 1);
    assert!(!out.logs.is_empty());

    // After 500ms drop grace, picks item 55
    let out = runner.tick(2050, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -20);
    assert_eq!(out.packets[0].reader().read_i16().unwrap(), 55);

    // Server removes item
    w.item_maps.clear();
    runner.on_event(
        2100,
        &w.ctx(),
        AutoEvent::ItemRemoved {
            item_map_id: 55,
            by_me: true,
        },
        &settings,
    );
    runner.tick(2150, &w.ctx(), &settings);
    let out = runner.tick(2450, &w.ctx(), &settings);
    assert!(out
        .san_boss_stats
        .unwrap()
        .state_label
        .contains("Chuyển boss"));
}

#[test]
fn timeout_skips_boss_and_eat_pean_and_go_home() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Cooler".to_string()],
        boss_damage_timeout_sec: 5,
        eat_pean_percent: 50,
        auto_eat_pean: true,
        go_home_when_empty: true,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.hp = 40_000; // <= 50% -> should eat pean

    let out = runner.tick(1000, &w.ctx(), &settings);
    assert!(out.packets.iter().any(|p| p.cmd == -43)); // pean + detector

    let top = boss_top("Boss", vec![alive_entry(0, 1, "Cooler")]);
    runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 30;
    w.hp = 100_000;
    w.map_chars.push(MapCharEntry {
        char_id: -888,
        clan_id: -1,
        name: "Cooler".into(),
        hp: 9_000_000,
        hp_full: 9_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(1200, &w.ctx(), &settings); // WaitArrive -> FightBoss
    runner.tick(1350, &w.ctx(), &settings); // Attacks -> damage_started_at = 1350
    let out = runner.tick(6350, &w.ctx(), &settings); // >= 5s -> skipped!
    let stats = out.san_boss_stats.unwrap();
    assert_eq!(stats.skipped_count, 1);
    assert_eq!(stats.active_skip_count, 1);

    // Next scan returns empty -> triggers Capsule home
    runner.tick(7500, &w.ctx(), &settings); // DelayNextBoss -> ScanBoss
    let scan_out = runner.tick(7550, &w.ctx(), &settings); // ScanBoss -> WaitBossList (uses detector)
    assert_eq!(scan_out.packets.len(), 1);
    let empty_top = boss_top("Boss", vec![dead_entry(0, 1, "Cooler")]);
    runner.on_event(7600, &w.ctx(), AutoEvent::TopList(&empty_top), &settings);
    let out = runner.tick(7700, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 1); // use capsule
    let out = runner.on_event(
        7800,
        &w.ctx(),
        AutoEvent::CapsuleMaps(&[
            CapsuleDestination {
                map_name: "Đảo Kame".into(),
                planet_name: "Trái Đất".into(),
            },
            CapsuleDestination {
                map_name: "Nhà Gôhan".into(),
                planet_name: "Trái Đất".into(),
            },
        ]),
        &settings,
    );
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -91);
}

#[test]
fn stuck_detector_timeouts_stop_for_auto_recovery_reconnect() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss.use_detector_normal = true;
    settings.auto_san_boss.home_rescan_delay_ms = 200;
    settings.auto_san_boss.go_home_when_empty = false;
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let w = BossWorld::new();
    let mut t = 1000u64;
    let mut stopped_output = None;
    for _ in 0..40 {
        let out = runner.tick(t, &w.ctx(), &settings);
        if out.stopped {
            stopped_output = Some(out);
            break;
        }
        t += 3100;
    }
    let out = stopped_output.expect("stuck scan cycles must trigger stopped for AutoRecovery");
    assert!(out.stopped);
    let _ = SanBossState::ScanBoss;
}

#[test]
fn legacy_tool_settings_json_without_san_boss_lists_deserializes() {
    let legacy = r#"{"auto_san_boss":{"use_detector_normal":true,"use_detector_vip":true,"delay_switch_boss_ms":750}}"#;
    let parsed: ToolSettings = serde_json::from_str(legacy).unwrap();
    assert!(parsed.auto_san_boss.use_detector_vip);
    assert_eq!(parsed.auto_san_boss.delay_switch_boss_ms, 750);
    assert!(parsed.auto_san_boss.selected_bosses_normal.is_empty());
    assert!(parsed.auto_san_boss.selected_bosses_vip.is_empty());
    assert!(parsed.auto_san_boss.selected_skill_ids.is_empty());
    assert!(!parsed.auto_disconnect_hours_enabled);
    assert_eq!(parsed.auto_disconnect_minutes, 300);
    assert!(!parsed.disconnect_on_hao_tai);
    assert!(!parsed.auto_san_boss.skip_hao_tai);
    assert!(parsed.auto_san_boss.auto_attack_ak);
    assert_eq!(parsed.auto_san_boss.boss_teleport_lead_ms, 1000);
}

#[test]
fn hao_tai_name_and_spawn_announcement_detection() {
    assert!(is_hao_tai_boss_name("Hao Tài"));
    assert!(is_hao_tai_boss_name("Hao Tài 1"));
    assert!(is_hao_tai_boss_name("  hao tai  42 "));
    assert!(!is_hao_tai_boss_name("Hao Tài X"));
    assert!(!is_hao_tai_boss_name("Fide Đại Đế"));

    assert_eq!(
        extract_spawned_boss_name("BOSS Fide Đại Đế vừa xuất hiện tại Đảo Kamê").as_deref(),
        Some("Fide Đại Đế")
    );
    assert_eq!(
        extract_spawned_boss_name("|2|BOSS Hao Tài 3 vừa xuất hiện tại Siêu thị").as_deref(),
        Some("Hao Tài 3")
    );
    assert!(server_info_mentions_hao_tai_spawn(
        "BOSS Hao Tài 7 vừa xuất hiện tại Thành phố Vegeta"
    ));
    assert!(!server_info_mentions_hao_tai_spawn(
        "BOSS Cooler vừa xuất hiện tại Thung lũng Namếc"
    ));
}

#[test]
fn fifteen_second_queue_orders_soonest_and_blocks_teleport_until_ready() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        go_home_when_empty: false,
        home_rescan_delay_ms: 8500,
        selected_bosses_normal: vec!["Boss A".into(), "Boss B".into(), "Hao Tài 2".into()],
        skip_hao_tai: true,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let w = BossWorld::new();

    // Quét lần đầu: cả 3 con đều đang chết (nên không bỏ qua mốc 15s)
    runner.tick(1000, &w.ctx(), &settings);
    let init_top = boss_top(
        "Boss",
        vec![
            dead_entry(0, 1, "Boss A"),
            dead_entry(1, 2, "Boss B"),
            dead_entry(2, 3, "Hao Tài 2"),
        ],
    );
    runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&init_top), &settings);

    // Server thông báo Boss B xuất hiện ở t=2000 (sẵn sàng 17000) và Boss A ở t=4000 (sẵn sàng 19000)
    // Kèm Hao Tài 2 xuất hiện ở t=2500 -> phải bị bỏ qua khỏi queue vì skip_hao_tai = true!
    runner.on_event(
        2000,
        &w.ctx(),
        AutoEvent::Info("BOSS Boss B vừa xuất hiện tại Map 1"),
        &settings,
    );
    runner.on_event(
        2500,
        &w.ctx(),
        AutoEvent::Info("BOSS Hao Tài 2 vừa xuất hiện tại Map 2"),
        &settings,
    );
    let after_a = runner.on_event(
        4000,
        &w.ctx(),
        AutoEvent::Info("BOSS Boss A vừa xuất hiện tại Map 3"),
        &settings,
    );
    let queue = &after_a.san_boss_stats.unwrap().boss_queue;
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0].name, "Boss B"); // sắp hết 15s trước -> đứng đầu
    assert!(!queue[0].ready);
    assert_eq!(queue[1].name, "Boss A");

    // Lúc t=9650..9700 quét lại -96 ở t=10000: cả Boss A và Boss B đều đang sống nhưng chưa qua 15s -> KHÔNG được bay!
    runner.tick(9650, &w.ctx(), &settings);
    runner.tick(9700, &w.ctx(), &settings);
    let live_early = boss_top(
        "Boss",
        vec![
            alive_entry(0, 1, "Boss A"),
            alive_entry(1, 2, "Boss B"),
            alive_entry(2, 3, "Hao Tài 2"),
        ],
    );
    let early_out = runner.on_event(10_000, &w.ctx(), AutoEvent::TopList(&live_early), &settings);
    assert!(early_out.packets.is_empty());

    // Lúc t=15500 (còn 1.5s > 1s): vẫn CHƯA được coi là sẵn sàng để bay sớm
    let before_lead = runner.tick(15_500, &w.ctx(), &settings);
    assert!(before_lead.packets.is_empty());
    assert!(!before_lead.san_boss_stats.unwrap().boss_queue[0].ready);

    // Lúc t=16000 (còn <= 1s tới mốc 17000 của Boss B, trong khi Boss A còn 3s) -> sẵn sàng bay tới Boss B (index 1) luôn!
    let wake_trigger = runner.tick(16_000, &w.ctx(), &settings);
    assert!(wake_trigger.san_boss_stats.unwrap().boss_queue[0].ready);
    let wake_out = runner.tick(16_020, &w.ctx(), &settings);
    assert_eq!(wake_out.packets.len(), 1); // mở lại máy dò ngay khi <= 1s
    let ready_out = runner.on_event(16_050, &w.ctx(), AutoEvent::TopList(&live_early), &settings);
    assert_eq!(ready_out.packets.len(), 1);
    assert_eq!(ready_out.packets[0].cmd, -96);
    assert!(ready_out
        .san_boss_stats
        .unwrap()
        .state_label
        .contains("Boss B"));
}

#[test]
fn auto_attack_ak_pre_attacks_during_last_second_and_respects_toggle() {
    // Trường hợp 1: auto_attack_ak = true -> gặp boss còn type_pk = 0 vẫn vào FightBoss và đánh liên tục
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss AK".into()],
        selected_skill_ids: vec![0],
        auto_attack_ak: true,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100; // <= ATTACK_PACING_MS (120) so continuous ticks attack

    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss AK")]);
    runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&top), &settings);

    // Tới map khác khi boss vừa vào giây cuối (type_pk = 0)
    w.map_id = 31;
    w.zone_id = 2;
    w.map_chars.push(MapCharEntry {
        char_id: -901,
        clan_id: -1,
        name: "Boss AK".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    });
    let arrive_out = runner.tick(1200, &w.ctx(), &settings);
    assert!(arrive_out.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(
        arrive_out.san_boss_stats.as_ref().unwrap().damage_elapsed_ms,
        0
    );

    // Tick tiếp theo vẫn spam đánh khi type_pk == 0 mà không làm hao timeout quá dame
    let spam_out = runner.tick(1400, &w.ctx(), &settings);
    assert!(spam_out.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(spam_out.san_boss_stats.as_ref().unwrap().damage_elapsed_ms, 0);

    // Khi server bật type_pk = 5 và boss tụt máu -> tính thời gian dame & kết thúc khi boss chết
    w.map_chars[0].type_pk = 5;
    w.map_chars[0].hp = 900_000;
    let dmg_out = runner.tick(1600, &w.ctx(), &settings);
    assert!(dmg_out.packets.iter().any(|p| p.cmd == -60));
    let elapsed_out = runner.tick(1900, &w.ctx(), &settings);
    assert!(elapsed_out.san_boss_stats.unwrap().damage_elapsed_ms > 0);
    w.map_chars.clear();
    let kill_out = runner.tick(2000, &w.ctx(), &settings);
    assert_eq!(kill_out.san_boss_stats.unwrap().killed_count, 1);

    // Trường hợp 2: tắt auto_attack_ak = false -> boss type_pk = 0 chưa đánh sớm
    let mut off_settings = settings.clone();
    off_settings.auto_san_boss.auto_attack_ak = false;
    let mut off_runner = AutoRunner::new(AutoKind::AutoSanBoss, &off_settings).unwrap();
    let mut w2 = BossWorld::new();
    off_runner.tick(1000, &w2.ctx(), &off_settings);
    off_runner.on_event(1100, &w2.ctx(), AutoEvent::TopList(&top), &off_settings);
    w2.map_id = 31;
    w2.zone_id = 2;
    w2.map_chars.push(MapCharEntry {
        char_id: -902,
        clan_id: -1,
        name: "Boss AK".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    });
    let wait_out = off_runner.tick(1200, &w2.ctx(), &off_settings);
    assert!(wait_out.packets.is_empty());
    let still_wait = off_runner.tick(1400, &w2.ctx(), &off_settings);
    assert!(still_wait.packets.is_empty());

    // Khi type_pk đổi thành 5 -> bắt đầu vào đánh
    w2.map_chars[0].type_pk = 5;
    let enter_fight = off_runner.tick(1600, &w2.ctx(), &off_settings);
    assert!(enter_fight.packets.is_empty());
    let attack_out = off_runner.tick(1750, &w2.ctx(), &off_settings);
    assert!(attack_out.packets.iter().any(|p| p.cmd == -60));
}

#[test]
fn skip_hao_tai_ignores_hao_tai_even_inside_same_map_and_respects_custom_lead_ms() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        go_home_when_empty: false,
        home_rescan_delay_ms: 8500,
        boss_teleport_lead_ms: 2500,
        selected_bosses_normal: vec!["Boss Thường".into()],
        skip_hao_tai: true,
        auto_attack_ak: true,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    // Quét lần đầu để đánh dấu initial scan xong
    runner.tick(1000, &w.ctx(), &settings);
    let init_top = boss_top("Boss", vec![dead_entry(0, 1, "Boss Thường")]);
    runner.on_event(1100, &w.ctx(), AutoEvent::TopList(&init_top), &settings);

    // Boss Thường vừa xuất hiện ở t=2000 (ready_at = 17000). Với lead=2500ms -> sẵn sàng ở 14500!
    runner.on_event(
        2000,
        &w.ctx(),
        AutoEvent::Info("BOSS Boss Thường vừa xuất hiện tại Map 1"),
        &settings,
    );
    let before = runner.tick(14_400, &w.ctx(), &settings);
    assert!(!before.san_boss_stats.unwrap().boss_queue[0].ready);
    let at_lead = runner.tick(14_500, &w.ctx(), &settings);
    assert!(at_lead.san_boss_stats.unwrap().boss_queue[0].ready);

    // Bay tới Boss Thường, nhưng khi tới map chỉ có Hao Tài 5 đứng cạnh -> TUYỆT ĐỐI không được đánh Hao Tài 5
    runner.tick(14_520, &w.ctx(), &settings);
    let live_top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Thường")]);
    runner.on_event(14_550, &w.ctx(), AutoEvent::TopList(&live_top), &settings);

    w.map_id = 33;
    w.zone_id = 4;
    w.map_chars.push(MapCharEntry {
        char_id: -950,
        clan_id: -1,
        name: "Hao Tài 5".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    let only_ht_arrive = runner.tick(14_700, &w.ctx(), &settings);
    assert!(only_ht_arrive.packets.is_empty());
    let only_ht_wait = runner.tick(14_900, &w.ctx(), &settings);
    assert!(only_ht_wait.packets.is_empty());

    // Nếu trong map có thêm Boss Thường -> chỉ đánh Boss Thường (-951), không đánh Hao Tài 5 (-950)
    w.map_chars.push(MapCharEntry {
        char_id: -951,
        clan_id: -1,
        name: "Boss Thường".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 115,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(15_000, &w.ctx(), &settings);
    let atk = runner.tick(15_200, &w.ctx(), &settings);
    let mut attacked_ids = Vec::new();
    for p in atk.packets {
        if p.cmd == -60 {
            attacked_ids.push(p.reader().read_i32().unwrap());
        }
    }
    assert_eq!(attacked_ids, vec![-951]);
}

fn orb_slot(index_ui: usize, template_id: i16) -> Option<BagItem> {
    Some(BagItem {
        index_ui,
        template_id,
        quantity: 1,
        info: format!("Thần Châu {template_id}"),
        content: String::new(),
        options: vec![],
    })
}

fn reindex_bag(bag: &mut [Option<BagItem>]) {
    for (idx, slot) in bag.iter_mut().enumerate() {
        if let Some(it) = slot.as_mut() {
            it.index_ui = idx;
        }
    }
}

fn consume_one_phap_tac_set(bag: &mut [Option<BagItem>]) {
    for tid in PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END {
        if let Some(pos) = bag
            .iter()
            .position(|s| s.as_ref().is_some_and(|it| it.template_id == tid && it.quantity > 0))
        {
            bag[pos] = None;
        }
    }
}

#[test]
fn phap_tac_parsers_handle_color_tags_and_vietnamese_diacritics() {
    let menu1 = "Pháp Tắc Thiên Địa vận hành khắp vũ trụ, kẻ đủ duyên mới lĩnh ngộ được.\nTiến độ lĩnh hội: 67% / 100%";
    assert_eq!(parse_phap_tac_progress_pct(menu1), Some(67));
    assert!(!phap_tac_text_lacks_ruby(menu1));
    assert!(!phap_tac_text_lacks_orbs(menu1));

    let menu2_ok = "== LĨNH HỘI PHÁP TẮC THIÊN ĐỊA ==\n\
        Hiến tế 18 viên Thần Châu khác nhau và 10 Tỷ Hồng Ngọc để nhận 1% tiến độ Lĩnh Hội.\n\
        • Tiến độ lĩnh hội hiện tại: 100% / 100%\n\
        |1|• 18 Thần Châu trong túi: |2|Đủ (18/18 loại)\n\
        |1|• Hồng ngọc (tổng dự trữ): |2|Đủ (2.323.653.527.386 / 10 Tỷ)";
    assert_eq!(parse_phap_tac_progress_pct(menu2_ok), Some(100));
    assert!(!phap_tac_text_lacks_ruby(menu2_ok));
    assert!(!phap_tac_text_lacks_orbs(menu2_ok));

    let menu2_lack_ruby = "|1|• 18 Thần Châu trong túi: |2|Đủ (18/18 loại)\n\
        |1|• Hồng ngọc (tổng dự trữ): |2|Thiếu (0 / 10 Tỷ)";
    assert!(phap_tac_text_lacks_ruby(menu2_lack_ruby));
    assert!(!phap_tac_text_lacks_orbs(menu2_lack_ruby));

    let menu2_lack_orbs = "|1|• 18 Thần Châu trong túi: |2|Thiếu (17/18 loại)\n\
        |1|• Hồng ngọc (tổng dự trữ): |2|Đủ (50 / 10 Tỷ)";
    assert!(phap_tac_text_lacks_orbs(menu2_lack_orbs));
    assert!(!phap_tac_text_lacks_ruby(menu2_lack_orbs));

    assert!(phap_tac_text_lacks_ruby("Không đủ hồng ngọc để lĩnh hội!"));
}

#[test]
fn phap_tac_waits_for_loot_then_travels_and_loops_until_sets_exhausted() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_pick: true,
        verify_loot_pickup: false,
        auto_linh_hoi_phap_tac: true,
        selected_bosses_normal: vec!["Fide Đại Đế".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    // Nạp thiếu 1802 (17/18) để boss hunt bắt đầu bình thường; sau khi hạ boss sẽ nhặt đủ 2 bộ 18/18
    for tid in (PHAP_TAC_ITEM_START + 1)..=PHAP_TAC_ITEM_END {
        w.bag.push(orb_slot(w.bag.len(), tid));
        w.bag.push(orb_slot(w.bag.len(), tid));
    }
    assert_eq!(count_phap_tac_types(&w.bag), 17);

    // Đang săn boss & hạ boss có đồ rơi -> phải nhặt xong mới được về lĩnh hội!
    runner.tick(100, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Fide Đại Đế")]);
    runner.on_event(150, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 33;
    w.zone_id = 2;
    w.map_chars.push(MapCharEntry {
        char_id: -701,
        clan_id: -1,
        name: "Fide Đại Đế".into(),
        hp: 1000,
        hp_full: 1000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(500, &w.ctx(), &settings);
    // Boss chết, rơi 1802 ở map -> trong khi đang LootItems dù có đủ 18/18 vẫn phải nhặt sạch đồ trước
    w.map_chars.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 90,
        template_id: 1802,
        x: 105,
        y: 200,
        player_id: 1234,
    });
    w.bag.push(orb_slot(w.bag.len(), 1802));
    w.bag.push(orb_slot(w.bag.len(), 1802));
    assert_eq!(count_phap_tac_types(&w.bag), 18);
    runner.tick(600, &w.ctx(), &settings); // vào LootItems
    let loot_pick = runner.tick(1200, &w.ctx(), &settings);
    assert!(
        loot_pick.packets.iter().any(|p| p.cmd == -20),
        "Phải nhặt đồ trước khi về lĩnh hội"
    );
    assert_ne!(w.map_id, PHAP_TAC_MAP_ID);

    // Đồ đã nhặt sạch -> hết loot -> kích hoạt bay về Vách núi đen (20)
    w.item_maps.clear();
    runner.tick(1500, &w.ctx(), &settings);
    let open_cap = runner.tick(1600, &w.ctx(), &settings);
    assert_eq!(open_cap.packets.len(), 1);
    assert_eq!(open_cap.packets[0].cmd, -43); // Mở Capsule VIP 194

    // Capsule trả về có Vách núi đen -> chọn bay thẳng
    let cap_list = vec![
        CapsuleDestination {
            map_name: "Đảo Kamê".into(),
            planet_name: "Trái Đất".into(),
        },
        CapsuleDestination {
            map_name: "Vách núi đen".into(),
            planet_name: "Xayda".into(),
        },
    ];
    let sel_cap = runner.on_event(1700, &w.ctx(), AutoEvent::CapsuleMaps(&cap_list), &settings);
    assert_eq!(sel_cap.packets.len(), 1);
    assert_eq!(sel_cap.packets[0].cmd, -91);

    // Đã tới map 20 có NPC Vua Vegeta (15)
    w.map_id = PHAP_TAC_MAP_ID;
    w.npcs.push(NpcEntry {
        index: 0,
        template_id: PHAP_TAC_NPC_ID as i8,
        x: 300,
        y: 200,
        status: 0,
        avatar: 0,
    });
    runner.notify_farm_map_changed(PHAP_TAC_MAP_ID);
    runner.tick(1800, &w.ctx(), &settings); // chuyển sang PhapTacOpenNpc
    let open_npc = runner.tick(1900, &w.ctx(), &settings);
    assert!(open_npc.packets.iter().any(|p| p.cmd == 33));

    // Vòng 1: Panel 1 (67%) -> chọn index 0 -> Panel 2 -> Đồng ý index 0
    let p1 = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "Tiến độ lĩnh hội: 67% / 100%".into(),
        options: vec!["Lĩnh hội Pháp Tắc".into(), "Đóng".into()],
    };
    let sel0 = runner.on_event(2000, &w.ctx(), AutoEvent::Menu(&p1), &settings);
    assert_eq!(sel0.packets.len(), 1);
    assert_eq!(sel0.packets[0].cmd, 32);
    assert_eq!(sel0.packets[0].reader().read_i16().unwrap(), PHAP_TAC_NPC_ID);

    let p2 = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "• Tiến độ lĩnh hội hiện tại: 67% / 100%\n|1|• Hồng ngọc (tổng dự trữ): |2|Đủ (500 / 10 Tỷ)".into(),
        options: vec!["Đồng ý".into(), "Từ chối".into()],
    };
    let confirm0 = runner.on_event(2100, &w.ctx(), AutoEvent::Menu(&p2), &settings);
    assert_eq!(confirm0.packets.len(), 1);
    assert_eq!(confirm0.packets[0].cmd, 32);

    // Server trừ 1 bộ 18/18 -> vẫn còn 1 bộ nữa!
    consume_one_phap_tac_set(&mut w.bag);
    assert_eq!(count_phap_tac_types(&w.bag), 18);
    let after_c1 = runner.tick(2200, &w.ctx(), &settings);
    assert_eq!(after_c1.san_boss_stats.as_ref().unwrap().phap_tac_done_count, 1);

    // Sau settle 350ms, tự động lặp lại mở NPC 15 cho bộ thứ 2 (dù đạt 100%)
    runner.tick(2600, &w.ctx(), &settings);
    let open_npc_2 = runner.tick(2700, &w.ctx(), &settings);
    assert!(open_npc_2.packets.iter().any(|p| p.cmd == 33));

    let p1_full = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "Tiến độ lĩnh hội: 100% / 100%".into(),
        options: vec!["Lĩnh hội Pháp Tắc".into()],
    };
    runner.on_event(2800, &w.ctx(), AutoEvent::Menu(&p1_full), &settings);
    let p2_full = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "• Tiến độ lĩnh hội hiện tại: 100% / 100%\n|1|• Hồng ngọc: |2|Đủ".into(),
        options: vec!["Đồng ý".into(), "Từ chối".into()],
    };
    runner.on_event(2900, &w.ctx(), AutoEvent::Menu(&p2_full), &settings);

    // Trừ hết bộ thứ 2 -> còn 0/18 -> quay lại dò boss!
    consume_one_phap_tac_set(&mut w.bag);
    assert_eq!(count_phap_tac_types(&w.bag), 0);
    runner.tick(3000, &w.ctx(), &settings);
    runner.tick(3400, &w.ctx(), &settings);
    let back_to_boss = runner.tick(3500, &w.ctx(), &settings);
    assert!(back_to_boss.packets.iter().any(|p| p.cmd == -43)); // Dùng lại máy dò boss
    let stats = back_to_boss.san_boss_stats.unwrap();
    assert_eq!(stats.phap_tac_done_count, 2);
    assert_eq!(stats.phap_tac_progress_pct, Some(100));
    assert_eq!(stats.phap_tac_types_owned, 0);
}

#[test]
fn phap_tac_xmap_fallback_from_vegeta_to_map_20() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_linh_hoi_phap_tac: true,
        selected_bosses_normal: vec!["Fide Đại Đế".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    for tid in PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END {
        w.bag.push(orb_slot(w.bag.len(), tid));
    }

    // Tick -> kích hoạt bay map 20 -> mở Capsule
    runner.tick(100, &w.ctx(), &settings);
    let cap_open = runner.tick(200, &w.ctx(), &settings);
    assert_eq!(cap_open.packets[0].cmd, -43);

    // Capsule chỉ có Thành phố Vegeta (19), không có Vách núi đen (20)
    let cap_list = vec![
        CapsuleDestination {
            map_name: "Đảo Kamê".into(),
            planet_name: "Trái Đất".into(),
        },
        CapsuleDestination {
            map_name: "Thành phố Vegeta".into(),
            planet_name: "Xayda".into(),
        },
    ];
    let fly_19 = runner.on_event(300, &w.ctx(), AutoEvent::CapsuleMaps(&cap_list), &settings);
    assert_eq!(fly_19.packets[0].cmd, -91);

    // Tới map 19, có cổng tới map 20 ("Vách núi đen")
    w.map_id = 19;
    w.waypoints.push(MapWaypointEntry {
        min_x: 10,
        min_y: 180,
        max_x: 40,
        max_y: 220,
        is_enter: true,
        is_offline: false,
        name: "Vách núi đen".into(),
    });
    runner.notify_farm_map_changed(19);
    let walk_20 = runner.tick(400, &w.ctx(), &settings);
    assert!(walk_20.packets.iter().any(|p| p.cmd == -7)); // Request change map

    // Sang tới map 20 -> mở NPC 15
    w.map_id = PHAP_TAC_MAP_ID;
    w.waypoints.clear();
    w.npcs.push(NpcEntry {
        index: 0,
        template_id: PHAP_TAC_NPC_ID as i8,
        x: 300,
        y: 200,
        status: 0,
        avatar: 0,
    });
    runner.notify_farm_map_changed(PHAP_TAC_MAP_ID);
    runner.tick(500, &w.ctx(), &settings);
    let open_npc = runner.tick(600, &w.ctx(), &settings);
    assert!(open_npc.packets.iter().any(|p| p.cmd == 33));
}

#[test]
fn phap_tac_bag_full_discards_top_k_excess_and_preserves_min_keep() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_linh_hoi_phap_tac: true,
        linh_hoi_discard_types_count: 2,
        linh_hoi_min_keep_per_item: 2,
        selected_bosses_normal: vec!["Fide Đại Đế".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    // 5x 1802, 4x 1803, 3x 1804, 2x 1805, 1x 1806 -> đầy 100% túi (< 18/18 loại)
    for _ in 0..5 {
        w.bag.push(orb_slot(w.bag.len(), 1802));
    }
    for _ in 0..4 {
        w.bag.push(orb_slot(w.bag.len(), 1803));
    }
    for _ in 0..3 {
        w.bag.push(orb_slot(w.bag.len(), 1804));
    }
    for _ in 0..2 {
        w.bag.push(orb_slot(w.bag.len(), 1805));
    }
    w.bag.push(orb_slot(w.bag.len(), 1806));
    reindex_bag(&mut w.bag);

    assert_eq!(
        select_phap_tac_discard_types(&w.bag, 2, 2),
        vec![1802, 1803]
    );

    // Bắt đầu dọn: chỉ được vứt 3 viên 1802 và 2 viên 1803 (giữ min=2 mỗi loại, không đụng 1804/1805/1806)
    runner.tick(100, &w.ctx(), &settings);
    let mut t = 200;
    let mut discarded_tids = Vec::new();
    for _ in 0..10 {
        let out = runner.tick(t, &w.ctx(), &settings);
        if let Some(pkt) = out.packets.iter().find(|p| p.cmd == -43) {
            let mut r = pkt.reader();
            let action = r.read_i8().unwrap();
            let where_loc = r.read_i8().unwrap();
            let slot = r.read_i8().unwrap() as u8 as usize;
            assert_eq!(action, 1);
            assert_eq!(where_loc, 1);
            let tid = w.bag[slot].as_ref().unwrap().template_id;
            discarded_tids.push(tid);

            // Server gửi ItemActionRequest -> AutoRunner chuyển cho SanBossRunner xác nhận action=2
            let req = ItemActionRequest {
                action: 1,
                where_loc: 1,
                slot: slot as i8,
                info: "Bạn muốn vứt bỏ vật phẩm?".into(),
            };
            let confirm =
                runner.on_event(t + 50, &w.ctx(), AutoEvent::ItemAction(&req), &settings);
            assert_eq!(confirm.packets.len(), 1);
            let mut cr = confirm.packets[0].reader();
            assert_eq!(cr.read_i8().unwrap(), 2);
            assert_eq!(cr.read_i8().unwrap(), 1);
            assert_eq!(cr.read_i8().unwrap() as u8 as usize, slot);

            w.bag[slot] = None;
            // Tick xác nhận túi đã trừ slot, rồi chờ qua pacing 250ms trước ô tiếp theo
            runner.tick(t + 100, &w.ctx(), &settings);
            t += 400;
        } else {
            break;
        }
    }

    assert_eq!(discarded_tids.iter().filter(|&&id| id == 1802).count(), 3);
    assert_eq!(discarded_tids.iter().filter(|&&id| id == 1803).count(), 2);
    assert_eq!(discarded_tids.len(), 5);
    assert_eq!(
        w.bag
            .iter()
            .flatten()
            .filter(|i| i.template_id == 1802)
            .count(),
        2
    );
    assert_eq!(
        w.bag
            .iter()
            .flatten()
            .filter(|i| i.template_id == 1803)
            .count(),
        2
    );
    assert_eq!(
        w.bag
            .iter()
            .flatten()
            .filter(|i| i.template_id == 1804)
            .count(),
        3
    );

    // Sau khi dọn xong -> tiếp tục quét máy dò Boss!
    let next_scan = runner.tick(t + 500, &w.ctx(), &settings);
    assert!(next_scan.packets.iter().any(|p| p.cmd == -43));

    // Trường hợp túi đầy nhưng KHÔNG có loại nào > min_keep -> ghi log cảnh báo, không vứt nhầm
    let mut w_min = BossWorld::new();
    w_min.bag.push(orb_slot(w_min.bag.len(), 1802));
    w_min.bag.push(orb_slot(w_min.bag.len(), 1802));
    w_min.bag.push(orb_slot(w_min.bag.len(), 1803));
    reindex_bag(&mut w_min.bag);
    let mut runner2 = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let res = runner2.tick(100, &w_min.ctx(), &settings);
    assert!(res
        .logs
        .iter()
        .any(|l| l.contains("không có Thần Châu nào vượt mức giữ tối thiểu")));
    assert_eq!(
        w_min
            .bag
            .iter()
            .flatten()
            .filter(|i| i.template_id == 1802)
            .count(),
        2
    );
}

#[test]
fn phap_tac_ruby_shortage_opens_1581_then_retries_and_suspends_when_empty() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_linh_hoi_phap_tac: true,
        linh_hoi_ruby_box_use_qty: 3,
        selected_bosses_normal: vec!["Fide Đại Đế".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.map_id = PHAP_TAC_MAP_ID;
    w.npcs.push(NpcEntry {
        index: 0,
        template_id: PHAP_TAC_NPC_ID as i8,
        x: 300,
        y: 200,
        status: 0,
        avatar: 0,
    });
    w.bag.push(Some(BagItem {
        index_ui: w.bag.len(),
        template_id: ITEM_ID_RUONG_HONG_NGOC,
        quantity: 10,
        info: "Hộp Hồng Ngọc SSS".into(),
        content: String::new(),
        options: vec![],
    }));
    for tid in PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END {
        w.bag.push(orb_slot(w.bag.len(), tid));
    }

    // Vào thẳng NPC 15 -> Panel 1 -> Panel 2 báo Thiếu Hồng Ngọc
    runner.tick(100, &w.ctx(), &settings);
    runner.tick(200, &w.ctx(), &settings);
    let p1 = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "Tiến độ lĩnh hội: 67% / 100%".into(),
        options: vec!["Lĩnh hội Pháp Tắc".into()],
    };
    runner.on_event(300, &w.ctx(), AutoEvent::Menu(&p1), &settings);
    let p2_short = NpcMenuPacket {
        npc_id: PHAP_TAC_NPC_ID,
        say: "|1|• 18 Thần Châu trong túi: |2|Đủ (18/18 loại)\n\
              |1|• Hồng ngọc (tổng dự trữ): |2|Thiếu (0 / 10 Tỷ)"
            .into(),
        options: vec!["Đồng ý".into(), "Từ chối".into()],
    };
    runner.on_event(400, &w.ctx(), AutoEvent::Menu(&p2_short), &settings);

    // Mở đúng 3 hộp 1581
    let use_boxes = runner.tick(500, &w.ctx(), &settings);
    assert_eq!(use_boxes.packets.len(), 3);
    assert!(use_boxes.packets.iter().all(|p| p.cmd == -43));
    let box_slot = w
        .bag
        .iter()
        .position(|s| {
            s.as_ref()
                .is_some_and(|i| i.template_id == ITEM_ID_RUONG_HONG_NGOC)
        })
        .unwrap();
    w.bag[box_slot].as_mut().unwrap().quantity -= 3;

    // Xong 3 hộp -> tự quay lại mở NPC 15 để thử lĩnh hội tiếp
    runner.tick(600, &w.ctx(), &settings);
    let retry_npc = runner.tick(700, &w.ctx(), &settings);
    assert!(retry_npc.packets.iter().any(|p| p.cmd == 33));

    // Nếu giờ hộp 1581 = 0 và vẫn báo thiếu Hồng Ngọc -> tạm bỏ qua Lĩnh Hội, không dừng Auto Săn Boss!
    w.bag[box_slot] = None;
    runner.on_event(800, &w.ctx(), AutoEvent::Menu(&p1), &settings);
    let suspend_out = runner.on_event(900, &w.ctx(), AutoEvent::Menu(&p2_short), &settings);
    assert!(!suspend_out.stopped);
    assert!(suspend_out
        .logs
        .iter()
        .any(|l| l.contains("Hết Hộp Hồng Ngọc SSS (1581)")));
    let back_to_hunt = runner.tick(1000, &w.ctx(), &settings);
    assert!(!back_to_hunt.stopped);
    assert!(back_to_hunt.packets.iter().any(|p| p.cmd == -43)); // Quét máy dò Boss tiếp!
}
