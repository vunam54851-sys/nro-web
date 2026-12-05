use crate::san_boss::{
    extract_spawned_boss_name, is_hao_tai_boss_name, server_info_mentions_hao_tai_spawn,
    SanBossState,
};
use crate::{AutoContext, AutoEvent, AutoKind, AutoRunner, AutoSanBossConfig, ToolSettings};
use nro_protocol::{
    BagItem, CapsuleDestination, MapCharEntry, MapItemEntry, SkillInfo, TopBossEntry,
    TopListPacket, ITEM_ID_BOSS_DETECTOR_NORMAL, ITEM_ID_BOSS_DETECTOR_VIP,
    ITEM_ID_CAPSULE_VIP,
};

struct BossWorld {
    bag: Vec<Option<BagItem>>,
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
            npcs: &[],
            mobs: &[],
            waypoints: &[],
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
