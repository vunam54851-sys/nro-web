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
            map_name: "",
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

fn boss_stats(runner: &AutoRunner, now: u64, w: &BossWorld) -> crate::SanBossTelemetry {
    let Some(crate::automation::AutoDisplayTelemetry::SanBoss(stats)) =
        runner.display_telemetry(now, &w.ctx())
    else {
        panic!("missing boss telemetry");
    };
    stats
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

    // Arrive tick -> transitions to FightBoss AND immediately selects skill template 0 + attacks boss -777
    let arrive_out = runner.tick(1200, &w.ctx(), &settings);
    assert_eq!(arrive_out.packets.len(), 2);
    assert_eq!(arrive_out.packets[0].cmd, 34);
    assert_eq!(arrive_out.packets[0].reader().read_i16().unwrap(), 0);
    assert_eq!(arrive_out.packets[1].cmd, -60);
    assert_eq!(arrive_out.packets[1].reader().read_i32().unwrap(), -777);

    // Next fight tick after cooldown (400 + 5ms) -> attacks again without re-sending cmd 34
    let out = runner.tick(1610, &w.ctx(), &settings);
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, -60);
    assert_eq!(out.packets[0].reader().read_i32().unwrap(), -777);

    // Boss dies & drops item
    w.map_chars.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 55,
        template_id: 557,
        x: 115,
        y: 200,
        player_id: -1,
    });
    let out = runner.tick(1700, &w.ctx(), &settings);
    assert_eq!(boss_stats(&runner, 1700, &w).killed_count, 1);
    assert!(out.san_boss_stats.is_none());
    assert!(!out.logs.is_empty());

    // Picks item 55 immediately without waiting full drop grace
    let out = runner.tick(1750, &w.ctx(), &settings);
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
    runner.tick(2250, &w.ctx(), &settings);
    runner.tick(2510, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 2510, &w)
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
    runner.tick(6350, &w.ctx(), &settings); // >= 5s -> skipped!
    let stats = boss_stats(&runner, 6350, &w);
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
    assert!(!parsed.auto_san_boss.auto_attack_ak);
    assert_eq!(parsed.auto_san_boss.attack_after_pk_delay_ms, 0);
    assert!(parsed.auto_san_boss.pause_on_early_attack_penalty);
    assert_eq!(parsed.auto_san_boss.early_attack_penalty_wait_ms, 5100);
    assert!(parsed.auto_san_boss.fast_hunt_mode);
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
    assert!(!boss_stats(&runner, 15_500, &w).boss_queue[0].ready);

    // Lúc t=16000 (còn <= 1s tới mốc 17000 của Boss B, trong khi Boss A còn 3s) -> mở lại máy dò ngay trong cùng tick!
    let wake_trigger = runner.tick(16_000, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 16_000, &w).boss_queue[0].ready);
    assert_eq!(wake_trigger.packets.len(), 1);
    assert_eq!(wake_trigger.packets[0].cmd, -43);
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
        boss_stats(&runner, 1200, &w).damage_elapsed_ms,
        0
    );

    // Tick tiếp theo vẫn spam đánh khi type_pk == 0 mà không làm hao timeout quá dame
    let spam_out = runner.tick(1400, &w.ctx(), &settings);
    assert!(spam_out.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner, 1400, &w).damage_elapsed_ms, 0);

    // Khi server bật type_pk = 5 và boss tụt máu -> tính thời gian dame & kết thúc khi boss chết
    w.map_chars[0].type_pk = 5;
    w.map_chars[0].hp = 900_000;
    let dmg_out = runner.tick(1600, &w.ctx(), &settings);
    assert!(dmg_out.packets.iter().any(|p| p.cmd == -60));
    runner.tick(1900, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 1900, &w).damage_elapsed_ms > 0);
    w.map_chars.clear();
    runner.tick(2000, &w.ctx(), &settings);
    assert_eq!(boss_stats(&runner, 2000, &w).killed_count, 1);

    // Trường hợp 2: tắt auto_attack_ak = false -> boss type_pk = 0 áp sát & chọn skill sẵn nhưng KHÔNG gửi đòn đánh (-60)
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
    assert!(wait_out.packets.iter().all(|p| p.cmd != -60));
    assert!(wait_out.packets.iter().any(|p| p.cmd == 34));
    let still_wait = off_runner.tick(1400, &w2.ctx(), &off_settings);
    assert!(still_wait.packets.iter().all(|p| p.cmd != -60));

    // Khi type_pk đổi thành 5 -> bắt đầu vào đánh NGAY lập tức ở tick chuyển sang FightBoss
    w2.map_chars[0].type_pk = 5;
    let enter_fight = off_runner.tick(1600, &w2.ctx(), &off_settings);
    assert!(enter_fight.packets.iter().any(|p| p.cmd == -60));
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
    runner.tick(14_400, &w.ctx(), &settings);
    assert!(!boss_stats(&runner, 14_400, &w).boss_queue[0].ready);
    runner.tick(14_500, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 14_500, &w).boss_queue[0].ready);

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
    runner.tick(2200, &w.ctx(), &settings);
    assert_eq!(boss_stats(&runner, 2200, &w).phap_tac_done_count, 1);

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
    let stats = boss_stats(&runner, 3500, &w);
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

#[test]
fn smart_detector_ordering_and_50ms_switch_pacing() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        use_detector_vip: true,
        go_home_when_empty: false,
        home_rescan_delay_ms: 8000,
        selected_bosses_normal: vec!["Boss Thường".into()],
        selected_bosses_vip: vec!["Boss VIP".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let w = BossWorld::new();

    // Initial scan on both detectors
    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![dead_entry(0, 1, "Boss Thường")])),
        &settings,
    );
    // 50ms pacing switches from normal (1296) to VIP (1728)
    let switch_out = runner.tick(1100, &w.ctx(), &settings);
    assert_eq!(switch_out.packets.len(), 1);
    assert_eq!(switch_out.packets[0].cmd, -43);
    assert_eq!(switch_out.packets[0].reader().read_i8().unwrap(), 0);
    runner.on_event(
        1150,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss VIP", vec![dead_entry(0, 1, "Boss VIP")])),
        &settings,
    );

    // Boss VIP spawns earlier (t=2000 -> ready 17000) than Boss Thường (t=4000 -> ready 19000)
    runner.on_event(
        2000,
        &w.ctx(),
        AutoEvent::Info("BOSS Boss VIP vừa xuất hiện tại Map 1"),
        &settings,
    );
    runner.on_event(
        4000,
        &w.ctx(),
        AutoEvent::Info("BOSS Boss Thường vừa xuất hiện tại Map 2"),
        &settings,
    );

    // When waking up at 16000 (lead 1000ms), must scan VIP detector (slot 1) FIRST!
    let wake = runner.tick(16_000, &w.ctx(), &settings);
    assert_eq!(wake.packets.len(), 1);
    let mut r = wake.packets[0].reader();
    let _action = r.read_i8().unwrap();
    let _where = r.read_i8().unwrap();
    let slot = r.read_i8().unwrap();
    assert_eq!(slot, 1, "Phải ưu tiên quét máy dò VIP (slot 1) trước");
}

#[test]
fn skips_go_home_capsule_when_upcoming_boss_within_15s_and_wakes_without_500ms_guard() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        go_home_when_empty: true,
        home_rescan_delay_ms: 10_000,
        boss_teleport_lead_ms: 1000,
        selected_bosses_normal: vec!["Fide".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    // Initial scan: dead -> goes home or stays if we set initial map=21; here start at map 21 for initial scan, then move to map 5
    w.map_id = 21;
    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![dead_entry(0, 1, "Fide")])),
        &settings,
    );

    // Move to map 5 (non-home) and Fide spawns at t=1100 (ready at 16100).
    // Rescan at 14_800 -> TopList at 14_850 (1170ms left <= 15s, > 1000ms lead):
    // MUST stay in map 5 (WaitAtHome) instead of entering GoHomeCapsule!
    let mut w_field = BossWorld::new();
    w_field.map_id = 5;
    runner.on_event(
        1100,
        &w_field.ctx(),
        AutoEvent::Info("BOSS Fide vừa xuất hiện tại Map 1"),
        &settings,
    );
    runner.tick(14_800, &w_field.ctx(), &settings); // ScanBoss
    let top_res = runner.on_event(
        14_850,
        &w_field.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Fide")])),
        &settings,
    );
    assert!(top_res.packets.is_empty());

    // At 14_900: must NOT send Capsule (-43) to go home!
    let stay_tick = runner.tick(14_900, &w_field.ctx(), &settings);
    assert!(
        stay_tick.packets.is_empty(),
        "Boss sắp ra <=15s không được mở Capsule về nhà"
    );

    // At 15_050 (only 200ms after entering WaitAtHome at 14_850, < 500ms!), Fide hits 1000ms lead (16100 - 15050 = 1050? Wait: 16100 - 15100 = 1000!)
    // At 15_100 (only 250ms after 14_850, < 500ms!): must wake up immediately without waiting 500ms!
    let wake_fast = runner.tick(15_100, &w_field.ctx(), &settings);
    assert_eq!(wake_fast.packets.len(), 1);
    assert_eq!(wake_fast.packets[0].cmd, -43);
}

#[test]
fn equal_power_skill_rotation_dx_dy_batch_move_and_close_range_fallback() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_pick: false,
        selected_bosses_normal: vec!["Cooler".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills = vec![
        SkillInfo {
            skill_id: 10,
            template_id: 0,
            name: "Đấm gần".into(),
            point: 7,
            skill_type: 1,
            mana_use_type: 0,
            mana_use: 10,
            cool_down: 300,
            dx: 48,
            dy: 40,
        },
        SkillInfo {
            skill_id: 20,
            template_id: 1,
            name: "Kame xa".into(),
            point: 7,
            skill_type: 1,
            mana_use_type: 0,
            mana_use: 10,
            cool_down: 600,
            dx: 200,
            dy: 100,
        },
    ];

    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Cooler")])),
        &settings,
    );

    // Boss spawns 120px away: within 85% of Kame (170px), outside Đấm gần (48px)
    w.map_id = 33;
    w.zone_id = 2;
    w.x = 100;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -700,
        clan_id: -1,
        name: "Cooler".into(),
        hp: 5_000_000,
        hp_full: 5_000_000,
        x: 220,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Must pick Kame (skill 1) and attack immediately WITHOUT sending move (-7)!
    let t1 = runner.tick(1200, &w.ctx(), &settings);
    assert_eq!(t1.packets.len(), 2);
    assert_eq!(t1.packets[0].cmd, 34);
    assert_eq!(t1.packets[0].reader().read_i16().unwrap(), 1);
    assert_eq!(t1.packets[1].cmd, -60);

    // 60ms later (>= ATTACK_PACING_MS 50ms, >= MOVE_PACING_MS 60ms): Kame is on cooldown (600ms), Đấm gần (skill 0) is out of range!
    // Must batch [Move(-7), SelectSkill(34 -> 0), Attack(-60)] in ONE tick!
    let t2 = runner.tick(1260, &w.ctx(), &settings);
    assert_eq!(t2.packets.len(), 3);
    assert_eq!(t2.packets[0].cmd, -7);
    assert_eq!(t2.packets[1].cmd, 34);
    assert_eq!(t2.packets[1].reader().read_i16().unwrap(), 0);
    assert_eq!(t2.packets[2].cmd, -60);

    // Test 1000ms ranged no-damage fallback: reset runner at 120px distance with only Kame (dx=200)
    let mut runner2 = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w2 = BossWorld::new();
    w2.skills = vec![w.skills[1].clone()];
    runner2.tick(1000, &w2.ctx(), &settings);
    runner2.on_event(
        1050,
        &w2.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Cooler")])),
        &settings,
    );
    w2.map_id = 33;
    w2.zone_id = 2;
    w2.x = 100;
    w2.y = 200;
    w2.map_chars.push(w.map_chars[0].clone());

    let r1 = runner2.tick(1200, &w2.ctx(), &settings);
    assert!(!r1.packets.iter().any(|p| p.cmd == -7)); // first ranged attack without move
    // After 1050ms with HP still unchanged -> force_close_range activates and sends move (-7) + attack (-60)!
    let r2 = runner2.tick(2250, &w2.ctx(), &settings);
    assert!(r2.packets.iter().any(|p| p.cmd == -7));
    assert!(r2.packets.iter().any(|p| p.cmd == -60));
}

#[test]
fn clean_ak_preserves_other_skills_and_type_pk_event_triggers_immediate_burst() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_attack_ak: true,
        auto_pick: false,
        selected_bosses_normal: vec!["Boss AK".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    // Skill 0 (fast probe, 400ms cd) & Skill 17 (700ms cd)
    w.skills[0].cool_down = 400;
    w.skills[1].cool_down = 700;

    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Boss AK")])),
        &settings,
    );
    w.map_id = 33;
    w.zone_id = 2;
    w.map_chars.push(MapCharEntry {
        char_id: -801,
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

    // At 1200: AK fires fast probe (skill 0)
    let ak1 = runner.tick(1200, &w.ctx(), &settings);
    assert_eq!(ak1.packets.len(), 2);
    assert_eq!(ak1.packets[0].cmd, 34);
    assert_eq!(ak1.packets[0].reader().read_i16().unwrap(), 0);
    assert_eq!(ak1.packets[1].cmd, -60);

    // At 1260 (probe skill 0 is still on 400ms cooldown): AK MUST NOT burn skill 17!
    let ak2 = runner.tick(1260, &w.ctx(), &settings);
    assert!(ak2.packets.is_empty(), "AK không được đốt cooldown của skill khác khi thăm dò");

    // At 1280 (only 20ms later, < ATTACK_PACING_MS from 1200? wait: 80ms from 1200, or test < 50ms at 1230!):
    // Server flips type_pk = 5 at 1230 -> CharTypePkChanged clears last_attack_at and fires fresh skill 17 IMMEDIATELY!
    w.map_chars[0].type_pk = 5;
    let burst = runner.on_event(
        1230,
        &w.ctx(),
        AutoEvent::CharTypePkChanged {
            char_id: -801,
            type_pk: 5,
        },
        &settings,
    );
    assert_eq!(burst.packets.len(), 2);
    assert_eq!(burst.packets[0].cmd, 34);
    assert_eq!(burst.packets[0].reader().read_i16().unwrap(), 17);
    assert_eq!(burst.packets[1].cmd, -60);
}

#[test]
fn fast_mode_picks_immediately_on_drop_and_keeps_500ms_grace_for_delayed_drops_without_skipping_player_id(
) {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_pick: true,
        verify_loot_pickup: true,
        fast_hunt_mode: true,
        selected_bosses_normal: vec!["Fide".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Fide")])),
        &settings,
    );
    w.map_id = 33;
    w.zone_id = 2;
    w.map_chars.push(MapCharEntry {
        char_id: -850,
        clan_id: -1,
        name: "Fide".into(),
        hp: 1000,
        hp_full: 1000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(1100, &w.ctx(), &settings);

    // Boss dies at t=1200 with NO drops yet -> enters LootItems and MUST wait full 500ms grace!
    w.map_chars.clear();
    runner.tick(1200, &w.ctx(), &settings);
    assert_eq!(boss_stats(&runner, 1200, &w).killed_count, 1);

    // At 1450 (250ms) and 1650 (450ms): MUST stay in LootItems waiting for delayed drops!
    runner.tick(1450, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 1450, &w)
        .state_label
        .contains("nhặt đồ"));
    runner.tick(1650, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 1650, &w)
        .state_label
        .contains("nhặt đồ"));

    // Delayed drop arrives at 1660 (460ms after death) with non-matching player_id (e.g. 9999) -> MUST NOT skip it!
    // MapItemAdded triggers immediate pick (-20)!
    w.item_maps.push(MapItemEntry {
        item_map_id: 22,
        template_id: 1802,
        x: 105,
        y: 200,
        player_id: 9999,
    });
    let pick_now = runner.on_event(
        1660,
        &w.ctx(),
        AutoEvent::MapItemAdded { item_map_id: 22 },
        &settings,
    );
    assert_eq!(pick_now.packets.len(), 1);
    assert_eq!(pick_now.packets[0].cmd, -20);
    assert_eq!(pick_now.packets[0].reader().read_i16().unwrap(), 22);

    // If server rejects item 22 as another player's item, runner marks it rejected and moves on after verify!
    runner.on_event(
        1680,
        &w.ctx(),
        AutoEvent::Info("Vật phẩm của người khác"),
        &settings,
    );
    let after_reject = runner.tick(1700, &w.ctx(), &settings);
    assert!(after_reject.packets.is_empty());
    runner.tick(1960, &w.ctx(), &settings);
    assert!(boss_stats(&runner, 1960, &w)
        .state_label
        .to_lowercase()
        .contains("chuyển boss"));
}

#[test]
fn classic_mode_toggle_restores_original_san_boss_behavior() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        use_detector_vip: true,
        fast_hunt_mode: false,
        go_home_when_empty: true,
        home_rescan_delay_ms: 8000,
        selected_bosses_normal: vec!["Fide".into()],
        selected_bosses_vip: vec!["Broly".into()],
        auto_pick: true,
        verify_loot_pickup: true,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.map_id = 21; // at home for initial queue test

    // 1. Classic detector order: normal (slot 0) -> 350ms pacing -> VIP (slot 1) even if VIP boss is soonest!
    let s1 = runner.tick(1000, &w.ctx(), &settings);
    assert_eq!(s1.packets.len(), 1);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![dead_entry(0, 1, "Fide")])),
        &settings,
    );
    // At 1200 (150ms < 350ms): must NOT switch yet in classic mode!
    assert!(runner.tick(1200, &w.ctx(), &settings).packets.is_empty());
    // At 1410 (>= 350ms): switches to VIP detector (slot 1)
    let s2 = runner.tick(1410, &w.ctx(), &settings);
    assert_eq!(s2.packets.len(), 1);
    runner.on_event(
        1450,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss VIP", vec![dead_entry(0, 1, "Broly")])),
        &settings,
    );

    // Broly spawns at 1500 (ready at 16500); move away from home and rescan at 9500
    w.map_id = 5;
    runner.on_event(
        1500,
        &w.ctx(),
        AutoEvent::Info("BOSS Broly vừa xuất hiện tại Map 1"),
        &settings,
    );
    // In classic mode, WaitAtHome transitions to ScanBoss on tick 9500 (no packet), then tick 9520 uses slot 0 (normal 1296 first!)
    let wake_classic = runner.tick(9500, &w.ctx(), &settings);
    assert!(wake_classic.packets.is_empty());
    let scan_n = runner.tick(9520, &w.ctx(), &settings);
    assert_eq!(scan_n.packets.len(), 1);
    let mut r_n = scan_n.packets[0].reader();
    let _ = r_n.read_i8().unwrap();
    let _ = r_n.read_i8().unwrap();
    assert_eq!(r_n.read_i8().unwrap(), 0);
    runner.on_event(
        9550,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![dead_entry(0, 1, "Fide")])),
        &settings,
    );
    // Wait 350ms -> slot 1 VIP
    runner.tick(9910, &w.ctx(), &settings);
    runner.on_event(
        9950,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss VIP", vec![alive_entry(0, 1, "Broly")])),
        &settings,
    );
    // Classic mode MUST still enter GoHomeCapsule even though Broly unlocks in < 15s (at 16500)!
    let cap_out = runner.tick(9960, &w.ctx(), &settings);
    assert_eq!(cap_out.packets.len(), 1);
    assert_eq!(cap_out.packets[0].cmd, -43);

    // Complete going home right before Broly lead (15500), then test classic WaitAtHome 500ms guard
    w.map_id = 21;
    runner.tick(15_400, &w.ctx(), &settings); // WaitCapsuleHome -> WaitAtHome (state_entered_at = 15_400)
    // At 15_600 (200ms < 500ms guard): Broly is already ready (16500 - 15600 <= 1000), but classic WaitAtHome enforces 500ms guard!
    assert!(runner.tick(15_600, &w.ctx(), &settings).packets.is_empty());
    // At 15_910 (510ms >= 500ms): enters ScanBoss, then 15_920 sends detector!
    runner.tick(15_910, &w.ctx(), &settings);
    let scan_after_guard = runner.tick(15_920, &w.ctx(), &settings);
    assert_eq!(scan_after_guard.packets.len(), 1);

    // Test classic combat + loot in a fresh classic runner
    let mut settings2 = ToolSettings::default();
    settings2.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        fast_hunt_mode: false,
        auto_pick: true,
        verify_loot_pickup: true,
        selected_bosses_normal: vec!["Cooler".into()],
        ..Default::default()
    };
    let mut r2 = AutoRunner::new(AutoKind::AutoSanBoss, &settings2).unwrap();
    let mut w2 = BossWorld::new();
    w2.skills = vec![
        SkillInfo {
            skill_id: 10,
            template_id: 0,
            name: "Đấm".into(),
            point: 7,
            skill_type: 1,
            mana_use_type: 0,
            mana_use: 10,
            cool_down: 300,
            dx: 48,
            dy: 40,
        },
        SkillInfo {
            skill_id: 20,
            template_id: 1,
            name: "Kame".into(),
            point: 7,
            skill_type: 1,
            mana_use_type: 0,
            mana_use: 10,
            cool_down: 900,
            dx: 200,
            dy: 100,
        },
    ];
    r2.tick(1000, &w2.ctx(), &settings2);
    r2.on_event(
        1050,
        &w2.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Cooler")])),
        &settings2,
    );
    w2.map_id = 33;
    w2.zone_id = 2;
    w2.x = 100;
    w2.y = 200;
    w2.map_chars.push(MapCharEntry {
        char_id: -700,
        clan_id: -1,
        name: "Cooler".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 220, // > 48px away
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Classic mode ignores MapCharAdded event
    let ev_add = r2.on_event(
        1100,
        &w2.ctx(),
        AutoEvent::MapCharAdded { char_id: -700 },
        &settings2,
    );
    assert!(ev_add.packets.is_empty());

    // Classic WaitArriveBoss transitions to FightBoss WITHOUT attacking on arrival tick!
    let arrive = r2.tick(1150, &w2.ctx(), &settings2);
    assert!(arrive.packets.is_empty());

    // Classic FightBoss checks 48px distance, sends ONLY move (-7) and returns false (no attack in same tick)!
    let mv_only = r2.tick(1200, &w2.ctx(), &settings2);
    assert_eq!(mv_only.packets.len(), 1);
    assert_eq!(mv_only.packets[0].cmd, -7);

    // Once within 48px, classic pick_best_skill_classic chooses longest cooldown (skill 1, 900ms)!
    w2.x = 210;
    let atk = r2.tick(1350, &w2.ctx(), &settings2);
    assert_eq!(atk.packets.len(), 2);
    assert_eq!(atk.packets[0].cmd, 34);
    assert_eq!(atk.packets[0].reader().read_i16().unwrap(), 1);
    assert_eq!(atk.packets[1].cmd, -60);

    // Classic ignores MapCharGone event
    w2.map_chars.clear();
    w2.item_maps.push(MapItemEntry {
        item_map_id: 55,
        template_id: 1802,
        x: 210,
        y: 200,
        player_id: -1,
    });
    assert!(r2
        .on_event(
            1400,
            &w2.ctx(),
            AutoEvent::MapCharGone { char_id: -700 },
            &settings2
        )
        .packets
        .is_empty());

    // Boss kill via tick enters LootItems at 1450; even with item present, classic waits full 500ms drop grace!
    r2.tick(1450, &w2.ctx(), &settings2);
    assert!(r2.tick(1600, &w2.ctx(), &settings2).packets.is_empty());
    assert!(r2
        .on_event(
            1650,
            &w2.ctx(),
            AutoEvent::MapItemAdded { item_map_id: 55 },
            &settings2
        )
        .packets
        .is_empty());
    let classic_pick = r2.tick(1960, &w2.ctx(), &settings2);
    assert_eq!(classic_pick.packets.len(), 1);
    assert_eq!(classic_pick.packets[0].cmd, -20);
}

#[test]
fn event_driven_map_char_added_and_gone_transition_immediately() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        auto_pick: false,
        delay_switch_boss_ms: 50,
        selected_bosses_normal: vec!["Cell".into()],
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(
        1050,
        &w.ctx(),
        AutoEvent::TopList(&boss_top("Boss", vec![alive_entry(0, 1, "Cell")])),
        &settings,
    );

    w.map_id = 35;
    w.zone_id = 1;
    runner.prepare_map_change(&w.ctx());
    w.map_chars.push(MapCharEntry {
        char_id: -990,
        clan_id: -1,
        name: "Cell".into(),
        hp: 100_000,
        hp_full: 100_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // MapCharAdded immediately enters FightBoss and attacks!
    let add_out = runner.on_event(
        1100,
        &w.ctx(),
        AutoEvent::MapCharAdded { char_id: -990 },
        &settings,
    );
    assert!(add_out.packets.iter().any(|p| p.cmd == -60));

    // Boss removed -> MapCharGone immediately counts kill and moves to DelayNextBoss
    w.map_chars.clear();
    let gone_out = runner.on_event(
        1200,
        &w.ctx(),
        AutoEvent::MapCharGone { char_id: -990 },
        &settings,
    );
    let stats = gone_out.san_boss_stats.unwrap();
    assert_eq!(stats.killed_count, 1);
    assert!(stats.state_label.to_lowercase().contains("chuyển boss"));
}

#[test]
fn pre_position_moves_and_waits_attack_after_pk_delay_before_firing() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Chi Ton".into()],
        selected_skill_ids: vec![0],
        auto_attack_ak: false,
        attack_after_pk_delay_ms: 200,
        boss_damage_timeout_sec: 2,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;

    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Chi Ton")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);

    // Boss ở xa & đang bảo hộ (type_pk = 0)
    w.map_id = 40;
    w.zone_id = 3;
    w.x = 100;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -950,
        clan_id: -1,
        name: "Chi Ton".into(),
        hp: 500_000,
        hp_full: 500_000,
        x: 350,
        y: 200,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    });
    let pos_out = runner.tick(1100, &w.ctx(), &settings);
    assert!(pos_out.packets.iter().any(|p| p.cmd == -7), "phải di chuyển áp sát sẵn");
    assert!(pos_out.packets.iter().any(|p| p.cmd == 34), "phải chọn skill sẵn");
    assert!(pos_out.packets.iter().all(|p| p.cmd != -60), "không được bắn sớm");

    // Đứng chờ quá boss_damage_timeout_sec (2s) khi type_pk = 0 -> KHÔNG được skip oan
    w.x = 340;
    let wait_long = runner.tick(5000, &w.ctx(), &settings);
    assert!(wait_long.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(boss_stats(&runner, 5000, &w).skipped_count, 0);
    assert_eq!(boss_stats(&runner, 5000, &w).damage_elapsed_ms, 0);

    // Boss mở PK tại t=5200 -> với delay 200ms, tại +100ms chưa bắn, tại +200ms bắn ngay!
    w.map_chars[0].type_pk = 5;
    let pk_ev = runner.on_event(
        5200,
        &w.ctx(),
        AutoEvent::CharTypePkChanged {
            char_id: -950,
            type_pk: 5,
        },
        &settings,
    );
    assert!(pk_ev.packets.iter().all(|p| p.cmd != -60));

    let early_tick = runner.tick(5300, &w.ctx(), &settings);
    assert!(early_tick.packets.iter().all(|p| p.cmd != -60));

    let fire_tick = runner.tick(5400, &w.ctx(), &settings);
    assert!(fire_tick.packets.iter().any(|p| p.cmd == -60));
}

#[test]
fn early_attack_penalty_pauses_configured_ms_and_excludes_from_damage_timeout() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Phat".into()],
        selected_skill_ids: vec![0],
        boss_damage_timeout_sec: 4,
        pause_on_early_attack_penalty: true,
        early_attack_penalty_wait_ms: 5100,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;

    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Phat")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.map_chars.push(MapCharEntry {
        char_id: -960,
        clan_id: -1,
        name: "Boss Phat".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Bắt đầu đánh tại t=1100
    let start_out = runner.tick(1100, &w.ctx(), &settings);
    assert!(start_out.packets.iter().any(|p| p.cmd == -60));

    // Tại t=2100 (đã đánh được 1000ms), nhận -25 phạt đánh sớm
    runner.on_event(
        2100,
        &w.ctx(),
        AutoEvent::Info("Đánh boss quá sớm! Ngừng đánh 5 giây rồi đánh lại"),
        &settings,
    );

    // Trong suốt 5100ms (tới t=7199): KHÔNG bắn, thời gian dame đứng yên ở 1000ms, KHÔNG skip dù >4s thực
    for t in [2500u64, 4500, 6500, 7199] {
        let out = runner.tick(t, &w.ctx(), &settings);
        assert!(out.packets.iter().all(|p| p.cmd != -60), "t={t} không được đánh");
        let st = boss_stats(&runner, t, &w);
        assert_eq!(st.damage_elapsed_ms, 1000, "t={t} damage_elapsed_ms phải đóng băng ở 1000ms");
        assert_eq!(st.skipped_count, 0, "t={t} không được skip khi đang chờ phạt");
    }

    // Đúng t=7200 (2100 + 5100): bắn lại ngay và damage_elapsed_ms tiếp tục từ 1000ms
    let resume_out = runner.tick(7200, &w.ctx(), &settings);
    assert!(resume_out.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner, 7200, &w).damage_elapsed_ms, 1000);
    assert_eq!(boss_stats(&runner, 7200, &w).skipped_count, 0);

    // Kiểm tra bắt qua gói cmd 44 ChatMap
    runner.on_event(
        7500,
        &w.ctx(),
        AutoEvent::ChatMap {
            char_id: 1234,
            text: "Đánh boss quá sớm! Ngừng đánh 5 giây rồi đánh lại",
        },
        &settings,
    );
    let paused_chat = runner.tick(7600, &w.ctx(), &settings);
    assert!(paused_chat.packets.iter().all(|p| p.cmd != -60));

    // Khi tắt checkbox pause_on_early_attack_penalty -> không ngừng đánh
    let mut off_settings = settings.clone();
    off_settings.auto_san_boss.pause_on_early_attack_penalty = false;
    let mut off_runner = AutoRunner::new(AutoKind::AutoSanBoss, &off_settings).unwrap();
    let mut w2 = BossWorld::new();
    w2.skills[0].cool_down = 100;
    off_runner.tick(1000, &w2.ctx(), &off_settings);
    off_runner.on_event(1050, &w2.ctx(), AutoEvent::TopList(&top), &off_settings);
    w2.map_id = 41;
    w2.zone_id = 1;
    w2.map_chars.push(MapCharEntry {
        char_id: -961,
        clan_id: -1,
        name: "Boss Phat".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    off_runner.tick(1100, &w2.ctx(), &off_settings);
    off_runner.on_event(
        1150,
        &w2.ctx(),
        AutoEvent::Info("Đánh boss quá sớm! Ngừng đánh 5 giây rồi đánh lại"),
        &off_settings,
    );
    let still_attack = off_runner.tick(1300, &w2.ctx(), &off_settings);
    assert!(still_attack.packets.iter().any(|p| p.cmd == -60));
}

#[test]
fn kill_attribution_separates_own_kills_from_ks_and_skips_loot_on_confirmed_ks() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss A".into(), "Boss B".into(), "Boss C".into()],
        selected_skill_ids: vec![0],
        auto_pick: true,
        verify_loot_pickup: true,
        delay_switch_boss_ms: 50,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;

    // 1. Boss A bị người khác kết liễu (-60 attacker_id = 9999) -> ks_count = 1, bỏ qua LootItems
    runner.tick(1000, &w.ctx(), &settings);
    let top_a = boss_top(
        "Boss",
        vec![
            alive_entry(0, 1, "Boss A"),
            alive_entry(1, 2, "Boss B"),
            alive_entry(2, 3, "Boss C"),
        ],
    );
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top_a), &settings);
    w.map_id = 50;
    w.zone_id = 1;
    w.map_chars.push(MapCharEntry {
        char_id: -970,
        clan_id: -1,
        name: "Boss A".into(),
        hp: 1000,
        hp_full: 1000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(1100, &w.ctx(), &settings);
    w.map_chars.clear();
    runner.on_event(
        1150,
        &w.ctx(),
        AutoEvent::CharDamaged {
            attacker_id: 9999,
            target_char_id: -970,
            damage: 1000,
            is_die: true,
        },
        &settings,
    );
    let ks_out = runner.on_event(
        1150,
        &w.ctx(),
        AutoEvent::MapCharGone { char_id: -970 },
        &settings,
    );
    let st_a = ks_out.san_boss_stats.unwrap();
    assert_eq!(st_a.killed_count, 0);
    assert_eq!(st_a.ks_count, 1);
    assert!(st_a.state_label.to_lowercase().contains("bị ks"));

    // 2. Boss B do mình hạ (-60 attacker_id = my_char_id) -> killed_count = 1, vào LootItems nhặt đồ
    runner.tick(1250, &w.ctx(), &settings); // DelayNextBoss -> ScanBoss
    runner.tick(1260, &w.ctx(), &settings); // ScanBoss -> WaitBossList
    let top_b = boss_top(
        "Boss",
        vec![alive_entry(0, 2, "Boss B"), alive_entry(1, 3, "Boss C")],
    );
    runner.on_event(1300, &w.ctx(), AutoEvent::TopList(&top_b), &settings);
    w.map_id = 51;
    w.zone_id = 2;
    w.map_chars.push(MapCharEntry {
        char_id: -971,
        clan_id: -1,
        name: "Boss B".into(),
        hp: 1000,
        hp_full: 1000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(1350, &w.ctx(), &settings);
    w.map_chars.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 77,
        template_id: 557,
        x: 112,
        y: 200,
        player_id: 1234,
    });
    runner.on_event(
        1400,
        &w.ctx(),
        AutoEvent::CharDamaged {
            attacker_id: 1234,
            target_char_id: -971,
            damage: 1000,
            is_die: true,
        },
        &settings,
    );
    let own_out = runner.on_event(
        1400,
        &w.ctx(),
        AutoEvent::MapCharGone { char_id: -971 },
        &settings,
    );
    let st_b = own_out.san_boss_stats.unwrap();
    assert_eq!(st_b.killed_count, 1);
    assert_eq!(st_b.ks_count, 1);
    assert!(st_b.state_label.to_lowercase().contains("nhặt đồ"));
    // Hoàn tất nhặt đồ Boss B
    w.item_maps.clear();
    runner.tick(2000, &w.ctx(), &settings);
    runner.tick(2300, &w.ctx(), &settings);

    // 3. Boss C mơ hồ (-6 về không kèm -60), sau đó server báo "Không thể nhặt vật phẩm của người khác" -> chuyển sang KS
    runner.tick(2400, &w.ctx(), &settings); // DelayNextBoss -> ScanBoss
    runner.tick(2410, &w.ctx(), &settings); // ScanBoss -> WaitBossList
    let top_c = boss_top("Boss", vec![alive_entry(0, 3, "Boss C")]);
    runner.on_event(2450, &w.ctx(), AutoEvent::TopList(&top_c), &settings);
    w.map_id = 52;
    w.zone_id = 1;
    w.map_chars.push(MapCharEntry {
        char_id: -972,
        clan_id: -1,
        name: "Boss C".into(),
        hp: 1000,
        hp_full: 1000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    runner.tick(2500, &w.ctx(), &settings);
    w.map_chars.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 88,
        template_id: 557,
        x: 112,
        y: 200,
        player_id: -1,
    });
    runner.on_event(
        2550,
        &w.ctx(),
        AutoEvent::MapCharGone { char_id: -972 },
        &settings,
    );
    assert_eq!(boss_stats(&runner, 2550, &w).killed_count, 2);
    // Thử nhặt item 88 rồi bị từ chối "người khác"
    let pick_c = runner.tick(2600, &w.ctx(), &settings);
    assert!(pick_c.packets.iter().any(|p| p.cmd == -20));
    runner.on_event(
        2650,
        &w.ctx(),
        AutoEvent::Info("Không thể nhặt vật phẩm của người khác"),
        &settings,
    );
    let st_c = boss_stats(&runner, 2650, &w);
    assert_eq!(st_c.killed_count, 1);
    assert_eq!(st_c.ks_count, 2);
}

#[test]
fn fight_until_boss_dead_and_large_damage_timeout_do_not_skip_prematurely() {
    // Case A: fight_until_boss_dead = true, boss_damage_timeout_sec = 2
    let mut settings_a = ToolSettings::default();
    settings_a.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Ben".into()],
        selected_skill_ids: vec![0],
        boss_damage_timeout_sec: 2,
        fight_until_boss_dead: true,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner_a = AutoRunner::new(AutoKind::AutoSanBoss, &settings_a).unwrap();
    let mut w_a = BossWorld::new();
    w_a.skills[0].cool_down = 100;

    runner_a.tick(1000, &w_a.ctx(), &settings_a);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Ben")]);
    runner_a.on_event(1050, &w_a.ctx(), AutoEvent::TopList(&top), &settings_a);
    w_a.map_id = 41;
    w_a.zone_id = 1;
    w_a.map_chars.push(MapCharEntry {
        char_id: -980,
        clan_id: -1,
        name: "Boss Ben".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Chưa gây dame, chờ quá 600s -> KHÔNG skip
    let first_no_dmg = runner_a.tick(1100, &w_a.ctx(), &settings_a);
    assert!(first_no_dmg.packets.iter().any(|p| p.cmd == -60));
    let late_out = runner_a.tick(650_000, &w_a.ctx(), &settings_a);
    assert!(late_out.packets.iter().any(|p| p.cmd == -60));
    let st_late = boss_stats(&runner_a, 650_000, &w_a);
    assert_eq!(st_late.skipped_count, 0);
    assert!(
        st_late.state_label.contains("tới chết"),
        "expected tới chết in state_label, got {}",
        st_late.state_label
    );

    // Đã hạ boss bằng đòn của mình -> killed_count == 1
    w_a.map_chars.clear();
    runner_a.on_event(
        650_100,
        &w_a.ctx(),
        AutoEvent::CharDamaged {
            attacker_id: 1234,
            target_char_id: -980,
            damage: 1_000_000,
            is_die: true,
        },
        &settings_a,
    );
    let dead_out = runner_a.on_event(
        650_100,
        &w_a.ctx(),
        AutoEvent::MapCharGone { char_id: -980 },
        &settings_a,
    );
    let st_dead = dead_out.san_boss_stats.unwrap();
    assert_eq!(st_dead.killed_count, 1);
    assert_eq!(st_dead.skipped_count, 0);

    // Case B: fight_until_boss_dead = false, boss_damage_timeout_sec = 99_999
    let mut settings_b = ToolSettings::default();
    settings_b.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Lon".into()],
        selected_skill_ids: vec![0],
        boss_damage_timeout_sec: 99_999,
        fight_until_boss_dead: false,
        auto_pick: false,
        ..Default::default()
    };
    let mut runner_b = AutoRunner::new(AutoKind::AutoSanBoss, &settings_b).unwrap();
    let mut w_b = BossWorld::new();
    w_b.skills[0].cool_down = 100;

    runner_b.tick(1000, &w_b.ctx(), &settings_b);
    let top_b = boss_top("Boss", vec![alive_entry(0, 1, "Boss Lon")]);
    runner_b.on_event(1050, &w_b.ctx(), AutoEvent::TopList(&top_b), &settings_b);
    w_b.map_id = 41;
    w_b.zone_id = 1;
    w_b.map_chars.push(MapCharEntry {
        char_id: -981,
        clan_id: -1,
        name: "Boss Lon".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    let start_b = runner_b.tick(1100, &w_b.ctx(), &settings_b);
    assert!(start_b.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner_b, 1100, &w_b).damage_timeout_sec, 99_999);

    // Ở mốc 200s (vượt giới hạn 120s cũ) -> KHÔNG được skip
    let mid_b = runner_b.tick(201_100, &w_b.ctx(), &settings_b);
    assert!(mid_b.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner_b, 201_100, &w_b).skipped_count, 0);

    // Khi đủ 99_999s -> skip đúng hẹn
    runner_b.tick(1100 + 99_999_000, &w_b.ctx(), &settings_b);
    assert_eq!(
        boss_stats(&runner_b, 1100 + 99_999_000, &w_b).skipped_count,
        1
    );
}

#[test]
fn pick_while_fighting_instantly_loots_bursts_returns_to_boss_and_ignores_others() {
    let read_move = |m: &nro_protocol::Message| -> (i16, i16) {
        assert_eq!(m.cmd, -7);
        let mut r = m.reader();
        let _fly = r.read_i8().unwrap();
        (r.read_i16().unwrap(), r.read_i16().unwrap())
    };
    let read_pick = |m: &nro_protocol::Message| -> i16 {
        assert_eq!(m.cmd, -20);
        m.reader().read_i16().unwrap()
    };

    // 1. Khi pick_while_fighting = false -> KHÔNG gửi -20 trong lúc đánh boss (kể cả MapItemAdded)
    let mut off_settings = ToolSettings::default();
    off_settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Loot".into()],
        selected_skill_ids: vec![0],
        auto_pick: true,
        pick_while_fighting: false,
        ..Default::default()
    };
    let mut off_runner = AutoRunner::new(AutoKind::AutoSanBoss, &off_settings).unwrap();
    let mut w_off = BossWorld::new();
    w_off.skills[0].cool_down = 100;
    off_runner.tick(1000, &w_off.ctx(), &off_settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Loot")]);
    off_runner.on_event(1050, &w_off.ctx(), AutoEvent::TopList(&top), &off_settings);
    w_off.map_id = 41;
    w_off.zone_id = 1;
    w_off.x = 110;
    w_off.y = 200;
    w_off.map_chars.push(MapCharEntry {
        char_id: -990,
        clan_id: -1,
        name: "Boss Loot".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    w_off.item_maps.push(MapItemEntry {
        item_map_id: 11,
        template_id: 557,
        x: 112,
        y: 200,
        player_id: -1,
    });
    let off_tick = off_runner.tick(1100, &w_off.ctx(), &off_settings);
    assert!(off_tick.packets.iter().any(|p| p.cmd == -60));
    assert!(off_tick.packets.iter().all(|p| p.cmd != -20));
    let off_ev = off_runner.on_event(
        1110,
        &w_off.ctx(),
        AutoEvent::MapItemAdded { item_map_id: 11 },
        &off_settings,
    );
    assert!(off_ev.packets.iter().all(|p| p.cmd != -20));

    // 2. Khi pick_while_fighting = true
    let mut settings = off_settings.clone();
    settings.auto_san_boss.pick_while_fighting = true;
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;
    runner.tick(1000, &w.ctx(), &settings);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.x = 110;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -990,
        clan_id: -1,
        name: "Boss Loot".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    // 2a. Tick đánh boss gửi cả -60 và burst -20 cho đồ tự do (-1) + đồ của mình (1234), bỏ qua đồ người khác (9999)
    w.item_maps = vec![
        MapItemEntry {
            item_map_id: 21,
            template_id: 557,
            x: 115,
            y: 200,
            player_id: -1,
        },
        MapItemEntry {
            item_map_id: 22,
            template_id: 558,
            x: 120,
            y: 200,
            player_id: 1234,
        },
        MapItemEntry {
            item_map_id: 23,
            template_id: 559,
            x: 112,
            y: 200,
            player_id: 9999,
        },
    ];
    let combat_out = runner.tick(1100, &w.ctx(), &settings);
    assert!(combat_out.packets.iter().any(|p| p.cmd == -60));
    let picked_ids: Vec<i16> = combat_out
        .packets
        .iter()
        .filter(|p| p.cmd == -20)
        .map(read_pick)
        .collect();
    assert_eq!(picked_ids, vec![21, 22]);

    // 2b. MapItemAdded đồ ở xa (350, 200) -> gửi ngay [move(350,200), pick(30), move(110,200)]
    w.item_maps.clear();
    w.item_maps.push(MapItemEntry {
        item_map_id: 30,
        template_id: 560,
        x: 350,
        y: 200,
        player_id: -1,
    });
    let far_out = runner.on_event(
        1150,
        &w.ctx(),
        AutoEvent::MapItemAdded { item_map_id: 30 },
        &settings,
    );
    assert_eq!(far_out.packets.len(), 3);
    assert_eq!(read_move(&far_out.packets[0]), (350, 200));
    assert_eq!(read_pick(&far_out.packets[1]), 30);
    assert_eq!(read_move(&far_out.packets[2]), (110, 200));

    // 2c. Server từ chối "người khác" -> blacklist item 30 trong FightBoss, KHÔNG tăng ks_count, KHÔNG nhặt lại
    runner.on_event(
        1200,
        &w.ctx(),
        AutoEvent::Info("Không thể nhặt vật phẩm của người khác"),
        &settings,
    );
    let retry_out = runner.tick(1600, &w.ctx(), &settings);
    assert!(retry_out.packets.iter().all(|p| p.cmd != -20));
    assert_eq!(boss_stats(&runner, 1600, &w).ks_count, 0);

    // 2d. Khi đang chờ mở PK (type_pk = 0, auto_attack_ak = false) vẫn nhặt nhanh ngay mà KHÔNG gửi -60
    let mut pre_runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w_pre = BossWorld::new();
    w_pre.skills[0].cool_down = 100;
    pre_runner.tick(1000, &w_pre.ctx(), &settings);
    pre_runner.on_event(1050, &w_pre.ctx(), AutoEvent::TopList(&top), &settings);
    w_pre.map_id = 41;
    w_pre.zone_id = 1;
    w_pre.x = 110;
    w_pre.y = 200;
    w_pre.map_chars.push(MapCharEntry {
        char_id: -990,
        clan_id: -1,
        name: "Boss Loot".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    });
    w_pre.item_maps.push(MapItemEntry {
        item_map_id: 41,
        template_id: 561,
        x: 118,
        y: 200,
        player_id: -1,
    });
    let pre_out = pre_runner.tick(1100, &w_pre.ctx(), &settings);
    assert!(pre_out.packets.iter().all(|p| p.cmd != -60));
    let pre_picks: Vec<i16> = pre_out
        .packets
        .iter()
        .filter(|p| p.cmd == -20)
        .map(read_pick)
        .collect();
    assert_eq!(pre_picks, vec![41]);
}

#[test]
fn noel_priority_loot_pauses_attack_compensates_timeout_and_picks_during_early_penalty() {
    let read_pick = |m: &nro_protocol::Message| -> i16 {
        assert_eq!(m.cmd, -20);
        m.reader().read_i16().unwrap()
    };

    let mut settings = ToolSettings::default();
    settings.auto_san_qua_noel = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Noel".into()],
        selected_skill_ids: vec![0],
        boss_damage_timeout_sec: 5,
        fight_until_boss_dead: false,
        auto_pick: true,
        pick_while_fighting: true,
        noel_auto_pick_all: true,
        noel_item_ids: vec![],
        pause_on_early_attack_penalty: true,
        early_attack_penalty_wait_ms: 5100,
        ..Default::default()
    };

    let mut runner = AutoRunner::new(AutoKind::AutoSanQuaNoel, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;
    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Noel")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.x = 110;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -991,
        clan_id: -1,
        name: "Boss Noel".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Bắt đầu đánh boss tại t=1100 (damage_started_at = 1100)
    let first_hit = runner.tick(1100, &w.ctx(), &settings);
    assert!(first_hit.packets.iter().any(|p| p.cmd == -60));

    // Có quà Noel rơi trong map -> ưu tiên nhặt quà, KHÔNG gửi -60
    w.item_maps.push(MapItemEntry {
        item_map_id: 77,
        template_id: 1999,
        x: 300,
        y: 200,
        player_id: -1,
    });
    let loot_out = runner.tick(2000, &w.ctx(), &settings);
    assert!(loot_out.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(
        loot_out
            .packets
            .iter()
            .filter(|p| p.cmd == -20)
            .map(read_pick)
            .collect::<Vec<_>>(),
        vec![77]
    );

    // Giữ trạng thái nhặt quà thêm 4 giây (t=2000 -> t=6000) để vượt quá timeout 5s nếu không bù giờ
    let _ = runner.tick(6000, &w.ctx(), &settings);
    w.item_maps.clear();
    runner.on_event(
        6050,
        &w.ctx(),
        AutoEvent::ItemRemoved { item_map_id: 77, by_me: true },
        &settings,
    );
    assert_eq!(boss_stats(&runner, 6050, &w).picked_item_count, 1);

    // Sau khi nhặt xong tại t=6100, tổng thời gian đánh thực tế chỉ ~1s nên KHÔNG được skip, phải đánh tiếp!
    let resume_hit = runner.tick(6100, &w.ctx(), &settings);
    assert!(resume_hit.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner, 6100, &w).skipped_count, 0);

    // Nhận thông báo đánh sớm -> vào cửa sổ phạt 5.1s
    runner.on_event(
        6200,
        &w.ctx(),
        AutoEvent::Info("Đánh boss quá sớm! Ngừng đánh 5 giây rồi đánh lại"),
        &settings,
    );
    // Quà mới xuất hiện trong lúc chờ phạt -> vẫn nhặt quà nhưng KHÔNG đánh boss (-60)
    w.item_maps.push(MapItemEntry {
        item_map_id: 78,
        template_id: 2000,
        x: 150,
        y: 200,
        player_id: -1,
    });
    let during_penalty = runner.tick(7000, &w.ctx(), &settings);
    assert!(during_penalty.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(
        during_penalty
            .packets
            .iter()
            .filter(|p| p.cmd == -20)
            .map(read_pick)
            .collect::<Vec<_>>(),
        vec![78]
    );
    w.item_maps.clear();
    runner.on_event(
        7050,
        &w.ctx(),
        AutoEvent::ItemRemoved { item_map_id: 78, by_me: true },
        &settings,
    );
    assert_eq!(boss_stats(&runner, 7050, &w).picked_item_count, 2);

    // Hết thời gian chờ phạt -> đánh lại boss bình thường
    let after_penalty = runner.tick(11_400, &w.ctx(), &settings);
    assert!(after_penalty.packets.iter().any(|p| p.cmd == -60));
    assert_eq!(boss_stats(&runner, 11_400, &w).skipped_count, 0);
}

#[test]
fn noel_custom_item_ids_filters_mid_fight_and_post_boss_and_skips_rejected() {
    let read_pick = |m: &nro_protocol::Message| -> i16 {
        assert_eq!(m.cmd, -20);
        m.reader().read_i16().unwrap()
    };

    let mut settings = ToolSettings::default();
    settings.auto_san_qua_noel = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Quà".into()],
        selected_skill_ids: vec![0],
        auto_pick: true,
        pick_while_fighting: true,
        noel_auto_pick_all: false,
        noel_item_ids: vec![1900, 1901],
        ..Default::default()
    };

    let mut runner = AutoRunner::new(AutoKind::AutoSanQuaNoel, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;
    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Quà")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.x = 110;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -992,
        clan_id: -1,
        name: "Boss Quà".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Item 50 (template 557 không nằm trong filter), item 51 (template 1900 hợp lệ), item 52 (template 1901 hợp lệ)
    w.item_maps = vec![
        MapItemEntry {
            item_map_id: 50,
            template_id: 557,
            x: 112,
            y: 200,
            player_id: -1,
        },
        MapItemEntry {
            item_map_id: 51,
            template_id: 1900,
            x: 118,
            y: 200,
            player_id: -1,
        },
    ];

    let out1 = runner.tick(1100, &w.ctx(), &settings);
    assert!(out1.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(
        out1.packets
            .iter()
            .filter(|p| p.cmd == -20)
            .map(read_pick)
            .collect::<Vec<_>>(),
        vec![51]
    );

    // Server báo hành trang đầy -> bỏ qua item 51 và quay lại đánh boss thay vì kẹt lặp vô hạn
    runner.on_event(
        1200,
        &w.ctx(),
        AutoEvent::Info("Hành trang đầy"),
        &settings,
    );
    let out2 = runner.tick(1600, &w.ctx(), &settings);
    assert!(out2.packets.iter().all(|p| p.cmd != -20));
    assert!(out2.packets.iter().any(|p| p.cmd == -60));

    // Boss chết -> sang LootItems vẫn tôn trọng filter noel_item_ids (không nhặt template 557, chỉ nhặt 1901)
    w.map_chars[0].hp = 0;
    w.map_chars[0].is_dead = true;
    w.item_maps = vec![
        MapItemEntry {
            item_map_id: 50,
            template_id: 557,
            x: 112,
            y: 200,
            player_id: -1,
        },
        MapItemEntry {
            item_map_id: 52,
            template_id: 1901,
            x: 130,
            y: 200,
            player_id: -1,
        },
    ];
    let _ = runner.tick(1800, &w.ctx(), &settings);
    let post_loot = runner.tick(2000, &w.ctx(), &settings);
    let post_picks: Vec<i16> = post_loot
        .packets
        .iter()
        .filter(|p| p.cmd == -20)
        .map(read_pick)
        .collect();
    assert_eq!(post_picks, vec![52]);
}

#[test]
fn van_khi_follow_only_tracks_boss_without_attack_or_timeout_and_loots_mid_follow_and_post_death() {
    let read_move = |m: &nro_protocol::Message| -> (i16, i16) {
        assert_eq!(m.cmd, -7);
        let mut r = m.reader();
        let _fly = r.read_i8().unwrap();
        (r.read_i16().unwrap(), r.read_i16().unwrap())
    };
    let read_pick = |m: &nro_protocol::Message| -> i16 {
        assert_eq!(m.cmd, -20);
        m.reader().read_i16().unwrap()
    };

    let mut settings = ToolSettings::default();
    settings.auto_san_van_khi = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Vận Khí Boss".into()],
        selected_skill_ids: vec![0],
        boss_damage_timeout_sec: 1,
        fight_until_boss_dead: false,
        follow_only_no_attack: true,
        auto_pick: true,
        pick_while_fighting: false,
        ..Default::default()
    };

    let mut runner = AutoRunner::new(AutoKind::AutoSanVanKhi, &settings).unwrap();
    let mut w = BossWorld::new();
    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Vận Khí Boss")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.x = 100;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -993,
        clan_id: -1,
        name: "Vận Khí Boss".into(),
        hp: 5_000_000,
        hp_full: 5_000_000,
        x: 320,
        y: 220,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    // Tick đầu: di chuyển tới boss nhưng KHÔNG gửi -60
    let follow1 = runner.tick(1100, &w.ctx(), &settings);
    assert!(follow1.packets.iter().all(|p| p.cmd != -60));
    assert!(follow1.packets.iter().any(|p| p.cmd == -7 && read_move(p) == (320, 220)));

    // Giả lập boss di chuyển xa và qua rất lâu (> boss_damage_timeout_sec = 1s)
    w.x = 320;
    w.y = 220;
    w.map_chars[0].x = 580;
    w.map_chars[0].y = 240;
    let follow2 = runner.tick(11_100, &w.ctx(), &settings);
    assert!(follow2.packets.iter().all(|p| p.cmd != -60));
    assert!(follow2.packets.iter().any(|p| p.cmd == -7 && read_move(p) == (580, 240)));
    assert_eq!(boss_stats(&runner, 11_100, &w).skipped_count, 0);

    // Đồ rơi trong lúc chỉ tele theo -> vẫn nhặt ngay (auto_pick = true) mà không đánh boss
    w.x = 580;
    w.y = 240;
    w.item_maps.push(MapItemEntry {
        item_map_id: 91,
        template_id: 600,
        x: 590,
        y: 240,
        player_id: -1,
    });
    let loot_mid = runner.tick(11_500, &w.ctx(), &settings);
    assert!(loot_mid.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(
        loot_mid
            .packets
            .iter()
            .filter(|p| p.cmd == -20)
            .map(read_pick)
            .collect::<Vec<_>>(),
        vec![91]
    );
    w.item_maps.clear();
    runner.on_event(
        11_550,
        &w.ctx(),
        AutoEvent::ItemRemoved { item_map_id: 91, by_me: true },
        &settings,
    );
    assert_eq!(boss_stats(&runner, 11_550, &w).picked_item_count, 1);

    // Boss chết -> KHÔNG bị coi là KS (skip_loot_due_to_ks = false), vẫn nhặt đồ sau khi boss chết
    w.map_chars[0].hp = 0;
    w.map_chars[0].is_dead = true;
    w.item_maps.push(MapItemEntry {
        item_map_id: 92,
        template_id: 601,
        x: 600,
        y: 240,
        player_id: -1,
    });
    let _ = runner.tick(12_000, &w.ctx(), &settings);
    let loot_after = runner.tick(12_200, &w.ctx(), &settings);
    assert_eq!(
        loot_after
            .packets
            .iter()
            .filter(|p| p.cmd == -20)
            .map(read_pick)
            .collect::<Vec<_>>(),
        vec![92]
    );
    assert_eq!(boss_stats(&runner, 12_200, &w).ks_count, 0);
}

#[test]
fn van_khi_with_follow_only_disabled_attacks_boss_normally() {
    let mut settings = ToolSettings::default();
    settings.auto_san_van_khi = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Vận Khí Chiến".into()],
        selected_skill_ids: vec![0],
        follow_only_no_attack: false,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanVanKhi, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;
    runner.tick(1000, &w.ctx(), &settings);
    let top = boss_top("Boss", vec![alive_entry(0, 1, "Vận Khí Chiến")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    w.x = 110;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -994,
        clan_id: -1,
        name: "Vận Khí Chiến".into(),
        hp: 1_000_000,
        hp_full: 1_000_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });

    let out = runner.tick(1100, &w.ctx(), &settings);
    assert!(out.packets.iter().any(|p| p.cmd == -60));
}

#[test]
fn detector_reroll_retries_same_boss_until_found_and_respects_50ms_min_delay() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Roll".into(), "Boss Khác".into()],
        selected_skill_ids: vec![0],
        detector_reroll: true,
        reroll_check_delay_ms: 50,
        max_reroll_attempts: 5,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();
    w.skills[0].cool_down = 100;

    // Quét lần đầu -> chọn "Boss Roll"
    let scan1 = runner.tick(1000, &w.ctx(), &settings);
    assert!(scan1.packets.iter().any(|p| p.cmd == -43));
    let top = boss_top(
        "Boss",
        vec![
            alive_entry(0, 1, "Boss Roll"),
            alive_entry(1, 2, "Boss Khác"),
        ],
    );
    let tp1 = runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);
    assert_eq!(tp1.packets.len(), 1);
    assert_eq!(tp1.packets[0].cmd, -96); // send_top

    // Vào map 41 khu 1 nhưng KHÔNG có boss
    w.map_id = 41;
    w.zone_id = 1;
    runner.on_event(1100, &w.ctx(), AutoEvent::Info(""), &settings);
    let check0 = runner.tick(1100, &w.ctx(), &settings);
    assert!(check0.packets.is_empty());

    // Chưa đủ 50ms -> chưa dò lại
    let check_early = runner.tick(1140, &w.ctx(), &settings);
    assert!(check_early.packets.is_empty());

    // Đủ 50ms -> chuyển về ScanBoss để dò lại khu (1/5)
    runner.tick(1150, &w.ctx(), &settings);
    let stats_mid = boss_stats(&runner, 1150, &w);
    assert_eq!(stats_mid.reroll_attempt_count, 1);
    assert_eq!(stats_mid.total_reroll_count, 1);

    // Tick tiếp -> mở lại máy dò thường (slot 0)
    let rescan = runner.tick(1160, &w.ctx(), &settings);
    assert!(rescan.packets.iter().any(|p| p.cmd == -43));

    // TopList mới vẫn có "Boss Roll" -> giữ nguyên mục tiêu "Boss Roll"
    let top_reroll = boss_top(
        "Boss",
        vec![
            alive_entry(0, 2, "Boss Khác"),
            alive_entry(1, 1, "Boss Roll"),
        ],
    );
    let tp2 = runner.on_event(1200, &w.ctx(), AutoEvent::TopList(&top_reroll), &settings);
    assert_eq!(tp2.packets.len(), 1);
    assert_eq!(boss_stats(&runner, 1200, &w).active_boss_name, "Boss Roll");

    // Vào khu 7 có đúng "Boss Roll" -> đánh ngay & reset reroll_attempt_count nhưng giữ total_reroll_count
    w.zone_id = 7;
    w.x = 110;
    w.y = 200;
    w.map_chars.push(MapCharEntry {
        char_id: -880,
        clan_id: -1,
        name: "Boss Roll".into(),
        hp: 500_000,
        hp_full: 500_000,
        x: 110,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    let fight = runner.tick(1250, &w.ctx(), &settings);
    assert!(fight.packets.iter().any(|p| p.cmd == -60));
    let stats_done = boss_stats(&runner, 1250, &w);
    assert_eq!(stats_done.reroll_attempt_count, 0);
    assert_eq!(stats_done.total_reroll_count, 1);
}

#[test]
fn detector_reroll_switches_boss_when_target_vanishes_or_max_attempts_reached() {
    let mut settings = ToolSettings::default();
    settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss A".into(), "Boss B".into()],
        selected_skill_ids: vec![0],
        detector_reroll: true,
        reroll_check_delay_ms: 50,
        max_reroll_attempts: 2,
        ..Default::default()
    };
    let mut runner = AutoRunner::new(AutoKind::AutoSanBoss, &settings).unwrap();
    let mut w = BossWorld::new();

    // 1. Khi boss đang quét biến mất (die) trong lúc reroll -> tự chuyển sang Boss B
    runner.tick(1000, &w.ctx(), &settings);
    let top_ab = boss_top("Boss", vec![alive_entry(0, 1, "Boss A"), alive_entry(1, 2, "Boss B")]);
    runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top_ab), &settings);
    w.map_id = 41;
    w.zone_id = 1;
    runner.tick(1100, &w.ctx(), &settings); // stamp map_loaded_at = 1100
    runner.tick(1150, &w.ctx(), &settings); // reroll 1/2 -> ScanBoss
    runner.tick(1160, &w.ctx(), &settings); // WaitBossList
    let top_only_b = boss_top("Boss", vec![alive_entry(0, 2, "Boss B")]);
    runner.on_event(1200, &w.ctx(), AutoEvent::TopList(&top_only_b), &settings);
    assert_eq!(boss_stats(&runner, 1200, &w).active_boss_name, "Boss B");
    assert_eq!(boss_stats(&runner, 1200, &w).reroll_attempt_count, 0);

    // 2. Khi vượt max_reroll_attempts = 2 cho Boss B -> skip Boss B và sang DelayNextBoss
    w.zone_id = 2;
    runner.tick(1250, &w.ctx(), &settings); // map_loaded_at = 1250
    runner.tick(1300, &w.ctx(), &settings); // reroll 1/2
    runner.tick(1310, &w.ctx(), &settings); // ScanBoss -> WaitBossList
    runner.on_event(1350, &w.ctx(), AutoEvent::TopList(&top_only_b), &settings);
    w.zone_id = 3;
    runner.tick(1400, &w.ctx(), &settings); // map_loaded_at = 1400
    runner.tick(1450, &w.ctx(), &settings); // reroll 2/2
    runner.tick(1460, &w.ctx(), &settings); // ScanBoss -> WaitBossList
    runner.on_event(1500, &w.ctx(), AutoEvent::TopList(&top_only_b), &settings);
    w.zone_id = 4;
    runner.tick(1550, &w.ctx(), &settings); // map_loaded_at = 1550
    runner.tick(1600, &w.ctx(), &settings); // hết lượt dò lại -> DelayNextBoss + skip
    let stats = boss_stats(&runner, 1600, &w);
    assert_eq!(stats.active_skip_count, 1);
    assert_eq!(stats.reroll_attempt_count, 0);
    assert_eq!(stats.total_reroll_count, 3);
}

#[test]
fn multi_acc_scout_publishes_zone_and_main_jumps_with_cooldown_fallback_to_reroll() {
    let bus = std::sync::Arc::new(crate::BossSyncBus::new());
    let mut scout_settings = ToolSettings::default();
    scout_settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Team".into()],
        selected_skill_ids: vec![0],
        detector_reroll: true,
        reroll_check_delay_ms: 50,
        max_reroll_attempts: 5,
        multi_acc_role: 1, // Trinh sát
        multi_acc_group: 3,
        ..Default::default()
    };
    let mut main_settings = ToolSettings::default();
    main_settings.auto_san_boss = AutoSanBossConfig {
        use_detector_normal: true,
        selected_bosses_normal: vec!["Boss Team".into()],
        selected_skill_ids: vec![0],
        detector_reroll: true,
        reroll_check_delay_ms: 50,
        max_reroll_attempts: 5,
        multi_acc_role: 2, // Săn chính
        multi_acc_group: 3,
        ..Default::default()
    };

    let mut scout = AutoRunner::new(AutoKind::AutoSanBoss, &scout_settings).unwrap();
    scout.set_boss_sync_bus(bus.clone());
    let mut main = AutoRunner::new(AutoKind::AutoSanBoss, &main_settings).unwrap();
    main.set_boss_sync_bus(bus.clone());

    let top = boss_top("Boss", vec![alive_entry(0, 1, "Boss Team")]);

    // Trinh sát tìm thấy Boss Team tại Map 41 Khu 7 -> báo lên bus, KHÔNG đánh, quay về ScanBoss
    let mut ws = BossWorld::new();
    scout.tick(1000, &ws.ctx(), &scout_settings);
    scout.on_event(1050, &ws.ctx(), AutoEvent::TopList(&top), &scout_settings);
    ws.map_id = 41;
    ws.zone_id = 7;
    ws.map_chars.push(MapCharEntry {
        char_id: -771,
        clan_id: -1,
        name: "Boss Team".into(),
        hp: 900_000,
        hp_full: 900_000,
        x: 150,
        y: 200,
        type_pk: 5,
        is_dead: false,
        is_invisible: false,
    });
    let scout_out = scout.tick(1100, &ws.ctx(), &scout_settings);
    assert!(scout_out.packets.iter().all(|p| p.cmd != -60));
    assert_eq!(boss_stats(&scout, 1100, &ws).reported_boss_count, 1);

    // Săn chính vào Map 41 Khu 2 (không thấy boss) -> poll bus -> gửi cmd 21 nhảy sang Khu 7
    let mut wm = BossWorld::new();
    main.tick(1150, &wm.ctx(), &main_settings);
    main.on_event(1200, &wm.ctx(), AutoEvent::TopList(&top), &main_settings);
    wm.map_id = 41;
    wm.zone_id = 2;
    let jump_out = main.tick(1250, &wm.ctx(), &main_settings);
    let z_pkt = jump_out
        .packets
        .iter()
        .find(|p| p.cmd == 21)
        .expect("main must request zone change to scouted zone 7");
    assert_eq!(z_pkt.reader().read_i8().unwrap(), 7);

    // Server từ chối đổi khu ("Vui lòng đợi 8 giây") -> parse cooldown & fallback sang reroll máy dò
    assert_eq!(
        crate::BossSyncBus::parse_zone_cooldown_ms("Vui lòng đợi 8 giây", 10_200),
        8_150
    );
    main.on_event(
        1300,
        &wm.ctx(),
        AutoEvent::Info("Vui lòng đợi 8 giây"),
        &main_settings,
    );
    let reroll_out = main.tick(1320, &wm.ctx(), &main_settings);
    assert!(reroll_out.packets.iter().any(|p| p.cmd == -43));
    assert_eq!(boss_stats(&main, 1320, &wm).reroll_attempt_count, 1);
}

#[test]
fn strict_target_boss_matching_ignores_other_boss_and_rerolls_across_all_modes() {
    for kind in [
        AutoKind::AutoSanBoss,
        AutoKind::AutoSanQuaNoel,
        AutoKind::AutoSanVanKhi,
    ] {
        let mut settings = ToolSettings::default();
        let cfg = AutoSanBossConfig {
            use_detector_normal: true,
            selected_bosses_normal: vec!["Fide".into()],
            selected_skill_ids: vec![0],
            detector_reroll: true,
            reroll_check_delay_ms: 50,
            max_reroll_attempts: 5,
            auto_pick: true,
            pick_while_fighting: true,
            follow_only_no_attack: kind == AutoKind::AutoSanVanKhi,
            ..Default::default()
        };
        match kind {
            AutoKind::AutoSanBoss => settings.auto_san_boss = cfg,
            AutoKind::AutoSanQuaNoel => settings.auto_san_qua_noel = cfg,
            AutoKind::AutoSanVanKhi => settings.auto_san_van_khi = cfg,
            _ => unreachable!(),
        }

        let mut runner = AutoRunner::new(kind, &settings).unwrap();
        let mut w = BossWorld::new();
        w.skills[0].cool_down = 100;
        runner.tick(1000, &w.ctx(), &settings);
        let top = boss_top("Boss", vec![alive_entry(0, 1, "Fide")]);
        runner.on_event(1050, &w.ctx(), AutoEvent::TopList(&top), &settings);

        // Vào map 41 khu 1 nhưng CHỈ có boss khác ("Boss Lạ") + 1 món đồ trên đất
        w.map_id = 41;
        w.zone_id = 1;
        w.x = 100;
        w.y = 200;
        w.map_chars.push(MapCharEntry {
            char_id: -600,
            clan_id: -1,
            name: "Boss Lạ".into(),
            hp: 1_000_000,
            hp_full: 1_000_000,
            x: 110,
            y: 200,
            type_pk: 5,
            is_dead: false,
            is_invisible: false,
        });
        w.item_maps.push(MapItemEntry {
            item_map_id: 88,
            template_id: 1999,
            x: 112,
            y: 200,
            player_id: -1,
        });

        // Không được đánh (-60), không được bám theo (-7), không được nhặt đồ (-20) như thể đã thấy boss mục tiêu
        let arrive = runner.tick(1100, &w.ctx(), &settings);
        assert!(
            arrive.packets.iter().all(|p| p.cmd != -60 && p.cmd != -7 && p.cmd != -20),
            "{kind:?} must ignore wrong boss 'Boss Lạ'"
        );

        // Sau 50ms -> phải tự dò lại máy dò (-43) để tìm đúng "Fide"
        runner.tick(1150, &w.ctx(), &settings);
        let rescan = runner.tick(1160, &w.ctx(), &settings);
        assert!(
            rescan.packets.iter().any(|p| p.cmd == -43),
            "{kind:?} must reroll detector when only wrong boss is present"
        );
        assert_eq!(boss_stats(&runner, 1160, &w).reroll_attempt_count, 1);

        // Khi vào khu có cả "Fide Đại Đế" (gần hơn) lẫn "Fide" (khớp chính xác) -> phải ưu tiên đúng "Fide" (-602)!
        runner.on_event(1200, &w.ctx(), AutoEvent::TopList(&top), &settings);
        w.zone_id = 5;
        w.map_chars = vec![
            MapCharEntry {
                char_id: -601,
                clan_id: -1,
                name: "Fide Đại Đế".into(),
                hp: 1_000_000,
                hp_full: 1_000_000,
                x: 105,
                y: 200,
                type_pk: 5,
                is_dead: false,
                is_invisible: false,
            },
            MapCharEntry {
                char_id: -602,
                clan_id: -1,
                name: "Fide".into(),
                hp: 1_000_000,
                hp_full: 1_000_000,
                x: 350,
                y: 200,
                type_pk: 5,
                is_dead: false,
                is_invisible: false,
            },
        ];
        w.item_maps.clear();
        let exact_out = runner.tick(1250, &w.ctx(), &settings);
        if kind == AutoKind::AutoSanVanKhi {
            // Vận khí chỉ tele theo -> phải bay tới x=350 (chỗ "Fide"), KHÔNG phải x=105 ("Fide Đại Đế")
            let mv = exact_out
                .packets
                .iter()
                .find(|p| p.cmd == -7)
                .expect("van khi must move toward exact boss Fide");
            let mut r = mv.reader();
            let _fly = r.read_i8().unwrap();
            assert_eq!(r.read_i16().unwrap(), 350);
        } else {
            // Săn Boss & Săn Quà Noel -> phải đánh đúng char_id -602 ("Fide"), KHÔNG đánh -601 ("Fide Đại Đế")
            let atk = exact_out
                .packets
                .iter()
                .find(|p| p.cmd == -60)
                .expect("must attack exact boss Fide");
            assert_eq!(atk.reader().read_i32().unwrap(), -602);
        }
        assert_eq!(boss_stats(&runner, 1250, &w).reroll_attempt_count, 0);
    }
}
