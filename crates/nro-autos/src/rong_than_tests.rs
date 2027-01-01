use super::*;
use crate::automation::{AutoContext, AutoEvent};
use crate::rong_than::{parse_dragon_cooldown_secs, RongThanRunner};
use nro_protocol::{
    BagItem, CapsuleDestination, DragonEffectEvent, MapCharEntry, NpcMenuPacket, ZoneInfo,
};

fn item(slot: usize, id: i16, qty: i32) -> Option<BagItem> {
    Some(BagItem {
        index_ui: slot,
        template_id: id,
        quantity: qty,
        info: String::new(),
        content: String::new(),
        options: Vec::new(),
    })
}

fn full_dragon_bag(nr1_qty: i32) -> Vec<Option<BagItem>> {
    vec![
        item(0, 14, nr1_qty),
        item(1, 15, 1),
        item(2, 16, 1),
        item(3, 17, 1),
        item(4, 18, 1),
        item(5, 19, 1),
        item(6, 20, 1),
        item(7, 194, 1),
    ]
}

fn ctx<'a>(bag: &'a [Option<BagItem>], map_id: u8, map_chars: &'a [MapCharEntry]) -> AutoContext<'a> {
    AutoContext {
        bag,
        npcs: &[],
        mobs: &[],
        waypoints: &[],
        x: 200,
        y: 336,
        map_id,
        map_name: "",
        is_dead: false,
        bulk_buy_enabled: false,
        focused_npc: None,
        char_id: 1001,
        gender: 1,
        zone_id: 4,
        hp: 1000,
        hp_full: 1000,
        mp: 1000,
        mp_full: 1000,
        map_chars,
        item_maps: &[],
        active_item_times: &[],
        skills: &[],
    }
}

#[test]
fn cooldown_parser_handles_variants_and_rejects_boss_messages() {
    assert_eq!(parse_dragon_cooldown_secs("Còn 300 giây nữa mới gọi được"), Some(300));
    assert_eq!(
        parse_dragon_cooldown_secs("Vui lòng đợi 14 phút 52 giây để gọi Rồng Thần"),
        Some(892)
    );
    assert_eq!(parse_dragon_cooldown_secs("Chờ 15p nữa mới có thể gọi"), Some(900));
    assert_eq!(parse_dragon_cooldown_secs("Còn 14p 52s"), Some(892));
    assert_eq!(parse_dragon_cooldown_secs("Còn 10s nữa"), Some(10));
    assert_eq!(parse_dragon_cooldown_secs("|red|Còn 5 phút 5 giây"), Some(305));

    // Reject Boss announcements and unrelated numbers
    assert_eq!(
        parse_dragon_cooldown_secs("Ma Thú Lịch Luyện - Ngũ Trọng - Lịch Luyện 1 - 7s"),
        None
    );
    assert_eq!(
        parse_dragon_cooldown_secs("Boss Fide vừa xuất hiện tại Thung lũng Nappa - 12s"),
        None
    );
    assert_eq!(parse_dragon_cooldown_secs("Bạn nhận được 2000000 vàng"), None);
}

#[test]
fn stops_when_missing_any_dragon_ball_from_14_to_20() {
    let bag = vec![item(0, 14, 1), item(1, 15, 1)]; // missing 3s..7s
    let mut runner = RongThanRunner::new(AutoRongThanConfig::default());
    let out = runner.tick(5_000, &ctx(&bag, 7, &[]));
    assert!(out.stopped);
    match out.status {
        AutoRunStatus::Stopped { reason, .. } => {
            assert!(reason.contains("3s"));
            assert!(reason.contains("7s"));
        }
        other => panic!("expected Stopped, got {other:?}"),
    }
}

#[test]
fn full_summon_and_khi_van_wish_flow_across_panels_a_and_b() {
    let mut bag = full_dragon_bag(3);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        target_map_name: "Làng Mori".into(),
        post_wish_delay_ms: 5000,
        ..Default::default()
    });

    // 1. Tick at target map -> Probe uses NR 1s (slot 0, cmd -43)
    let out1 = runner.tick(1_000, &ctx(&bag, 7, &[]));
    assert_eq!(out1.packets.len(), 1);
    assert_eq!(out1.packets[0].cmd, -43);

    // 2. Server opens summon menu -> choose index 1 "Gọi Rồng Thần 1 Sao"
    let summon_menu = NpcMenuPacket {
        npc_id: 0,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };
    let out2 = runner.on_event(1_100, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert_eq!(out2.packets.len(), 1);
    let mut r2 = out2.packets[0].reader();
    assert_eq!(r2.read_i16().unwrap(), 0);
    assert_eq!(r2.read_i8().unwrap(), 1);

    // 3. Panel A -> pick "Điều ước khác" (index 4)
    let panel_a = NpcMenuPacket {
        npc_id: 0,
        say: "Ta sẽ ban cho ngươi 1 điều ước, ngươi có 5 phút, hãy suy nghĩ thật kỹ trước khi quyết định".into(),
        options: vec![
            "Giàu có +2 Tỷ Vàng".into(),
            "Găng tay đang mang lên 1 cấp".into(),
            "Chí mạng Gốc +2%".into(),
            "Thay Chiêu 2-3 Đệ tử".into(),
            "Điều ước khác".into(),
        ],
    };
    let out3 = runner.on_event(1_200, &ctx(&bag, 7, &[]), AutoEvent::Menu(&panel_a));
    assert_eq!(out3.packets.len(), 1);
    assert_eq!(out3.packets[0].reader().read_i16().unwrap(), 0);
    let mut r3 = out3.packets[0].reader();
    r3.read_i16().unwrap();
    assert_eq!(r3.read_i8().unwrap(), 4);

    // 4. Panel B -> pick "+20 Khí Vận" (index 4)
    let panel_b = NpcMenuPacket {
        npc_id: 0,
        say: "Ta sẽ ban cho ngươi 1 điều ước, ngươi có 5 phút, hãy suy nghĩ thật kỹ trước khi quyết định".into(),
        options: vec![
            "Đẹp trai nhất Vũ trụ".into(),
            "Thay Chiêu 4 Đệ tử".into(),
            "+2 Tỷ Sức mạnh và tiềm năng".into(),
            "Găng tay đệ đang mang lên 1 cấp".into(),
            "+20 Khí Vận".into(),
            "Điều ước khác".into(),
        ],
    };
    let out4 = runner.on_event(1_300, &ctx(&bag, 7, &[]), AutoEvent::Menu(&panel_b));
    assert_eq!(out4.packets.len(), 1);
    let mut r4 = out4.packets[0].reader();
    assert_eq!(r4.read_i16().unwrap(), 0);
    assert_eq!(r4.read_i8().unwrap(), 4);

    // 5. Confirm panel -> pick "+20 Khí Vận" (index 0)
    let confirm_menu = NpcMenuPacket {
        npc_id: 0,
        say: "Ngươi có chắc muốn ước?".into(),
        options: vec!["+20 Khí Vận".into(), "Từ chối".into()],
    };
    let out5 = runner.on_event(1_400, &ctx(&bag, 7, &[]), AutoEvent::Menu(&confirm_menu));
    assert_eq!(out5.packets.len(), 1);
    let mut r5 = out5.packets[0].reader();
    assert_eq!(r5.read_i16().unwrap(), 0);
    assert_eq!(r5.read_i8().unwrap(), 0);

    // 6. NR 1s quantity decreases from 3 -> 2 on next tick -> completes wish & delays 5s
    bag[0].as_mut().unwrap().quantity = 2;
    let out6 = runner.tick(1_500, &ctx(&bag, 7, &[]));
    assert!(!out6.stopped);
    assert_eq!(out6.rong_than_stats.as_ref().unwrap().success_count, 1);
    let completed = out6.dragon_wish_completed.expect("wish should complete");
    assert_eq!(completed.success_count, 1);
    assert_eq!(completed.wish_label, "+20 Khí Vận");

    // 7. Before 5000ms elapses, no packet sent
    let out7 = runner.tick(6_400, &ctx(&bag, 7, &[]));
    assert!(out7.packets.is_empty());

    // 8. After 5000ms elapses, auto-probes NR 1s again
    let out8 = runner.tick(6_600, &ctx(&bag, 7, &[]));
    assert_eq!(out8.packets.len(), 1);
    assert_eq!(out8.packets[0].cmd, -43);

    // 9. Server replies cooldown 895s -> runner triggers dragon_sleep_secs = Some(895)
    let out9 = runner.on_event(
        6_700,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 14 phút 55 giây để gọi Rồng Thần"),
    );
    assert_eq!(out9.dragon_cooldown_secs, Some(895));
    assert_eq!(out9.dragon_sleep_secs, Some(895));
}

#[test]
fn gang_tay_variants_do_not_collide() {
    assert!(DragonWishKind::GangTayLen1Cap.matches_option("gang tay dang mang len 1 cap"));
    assert!(!DragonWishKind::GangTayLen1Cap.matches_option("gang tay de dang mang len 1 cap"));
    assert!(DragonWishKind::GangTayDeLen1Cap.matches_option("gang tay de dang mang len 1 cap"));
    assert!(!DragonWishKind::GangTayDeLen1Cap.matches_option("gang tay dang mang len 1 cap"));
}

#[test]
fn steals_during_spam_triggers_resleep() {
    let bag = full_dragon_bag(2);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        pre_login_secs: 12,
        spam_delay_ms: 100,
        ..Default::default()
    });
    runner.prepare_dragon_sleep();

    // First tick after waking up jumps directly into Spamming
    let out1 = runner.tick(10_000, &ctx(&bag, 7, &[]));
    assert_eq!(out1.packets.len(), 1);
    assert_eq!(out1.packets[0].cmd, -43);

    // Another player summons dragon
    let _ = runner.on_event(
        10_050,
        &ctx(&bag, 7, &[]),
        AutoEvent::DragonEffect(&DragonEffectEvent::Summoned {
            map_id: 7,
            zone_id: 4,
            char_id: 9999,
            is_namek: false,
        }),
    );

    // Server reports fresh 898s cooldown -> back to sleep
    let out2 = runner.on_event(
        10_100,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Còn 898 giây nữa mới gọi được Rồng Thần"),
    );
    assert_eq!(out2.dragon_sleep_secs, Some(898));
    assert!(out2.log.unwrap().contains("người khác gọi mất"));
}

#[test]
fn travels_to_target_village_and_switches_empty_zone_when_enabled() {
    let bag = full_dragon_bag(1);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 0,
        target_map_name: "Làng Aru".into(),
        switch_to_empty_zone: true,
        ..Default::default()
    });

    // Starts at map 5 (Đảo Kamê) -> uses Capsule VIP 194
    let out1 = runner.tick(1_000, &ctx(&bag, 5, &[]));
    assert_eq!(out1.packets.len(), 1);
    assert_eq!(out1.packets[0].cmd, -43);

    // Capsule list returns Làng Aru at index 0
    let caps = vec![CapsuleDestination {
        map_name: "Làng Aru".into(),
        planet_name: "Trái Đất".into(),
    }];
    let out2 = runner.on_event(1_100, &ctx(&bag, 5, &[]), AutoEvent::CapsuleMaps(&caps));
    assert_eq!(out2.packets.len(), 1);
    assert_eq!(out2.packets[0].cmd, -91);

    // Arrives at map 0 with another player present -> requests zone list (cmd 29)
    runner.on_map_changed(0);
    let other_player = vec![MapCharEntry {
        char_id: 2002,
        clan_id: -1,
        name: "Player2".into(),
        x: 100,
        y: 336,
        hp: 100,
        hp_full: 100,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    }];
    let out3 = runner.tick(1_200, &ctx(&bag, 0, &other_player));
    assert_eq!(out3.packets.len(), 1);
    assert_eq!(out3.packets[0].cmd, 29);

    // Zone list returns zone 2 with 0 players -> switches to zone 2 (cmd 21)
    let zones = vec![
        ZoneInfo {
            zone_id: 4,
            pts: 0,
            num_players: 2,
            max_players: 15,
        },
        ZoneInfo {
            zone_id: 2,
            pts: 0,
            num_players: 0,
            max_players: 15,
        },
    ];
    let out4 = runner.on_event(1_300, &ctx(&bag, 0, &other_player), AutoEvent::ZoneList(&zones));
    assert_eq!(out4.packets.len(), 1);
    assert_eq!(out4.packets[0].cmd, 21);
    assert_eq!(out4.packets[0].reader().read_i8().unwrap(), 2);
}

#[test]
fn stops_after_reaching_target_wishes() {
    let mut bag = full_dragon_bag(5);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_wishes: 1,
        ..Default::default()
    });

    // Confirm wish
    let confirm_menu = NpcMenuPacket {
        npc_id: 0,
        say: "Ngươi có chắc muốn ước?".into(),
        options: vec!["+20 Khí Vận".into(), "Từ chối".into()],
    };
    let _ = runner.on_event(1_000, &ctx(&bag, 7, &[]), AutoEvent::Menu(&confirm_menu));
    bag[0].as_mut().unwrap().quantity = 4;
    let out = runner.tick(1_100, &ctx(&bag, 7, &[]));
    assert!(out.stopped);
    assert_eq!(out.dragon_wish_completed.unwrap().success_count, 1);
}

#[test]
fn cooldown_after_confirm_summon_menu_triggers_sleep_and_fast_spam_rearm() {
    let bag = full_dragon_bag(3);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        target_map_name: "Làng Mori".into(),
        pre_login_secs: 12,
        spam_delay_ms: 100,
        ..Default::default()
    });

    // 1. Initial probe uses NR 1s -> server opens NPC 5 summon menu
    let p1 = runner.tick(1_000, &ctx(&bag, 7, &[]));
    assert_eq!(p1.packets.len(), 1);
    assert_eq!(p1.packets[0].cmd, -43);

    let summon_menu = NpcMenuPacket {
        npc_id: 5,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };
    let m1 = runner.on_event(1_050, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert_eq!(m1.packets, vec![nro_protocol::build_confirm_menu(5, 1)]);

    // 2. After confirming #1, server replies cooldown 566s (> 12s) -> must trigger sleep immediately!
    let cd1 = runner.on_event(
        1_100,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 566 giây để gọi rồng"),
    );
    assert_eq!(cd1.dragon_cooldown_secs, Some(566));
    assert_eq!(cd1.dragon_sleep_secs, Some(566));

    // 3. Simulate waking up at <= 12s -> spam sends NR 1s at t=10_000
    runner.prepare_dragon_sleep();
    let s1 = runner.tick(10_000, &ctx(&bag, 7, &[]));
    assert_eq!(s1.packets.len(), 1);
    assert_eq!(s1.packets[0].cmd, -43);

    // Server opens NPC 5 summon menu -> runner sends confirm_menu(5, 1)
    let sm2 = runner.on_event(10_020, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert_eq!(sm2.packets, vec![nro_protocol::build_confirm_menu(5, 1)]);

    // Server replies 8s cooldown (<= 12s): must NOT sleep and stays quiet until <= 5.5s calibration window!
    let cd2 = runner.on_event(
        10_040,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 8 giây để gọi rồng"),
    );
    assert_eq!(cd2.dragon_cooldown_secs, Some(8));
    assert_eq!(cd2.dragon_sleep_secs, None);

    // During Quiet Wait (> 5.5s left from est_zero=18_030, e.g. at 10_500 and 12_000) -> stays silent
    assert!(runner.tick(10_500, &ctx(&bag, 7, &[])).packets.is_empty());
    assert!(runner.tick(12_000, &ctx(&bag, 7, &[])).packets.is_empty());

    // Once inside calibration window (<= 5.5s left, at 12_530) -> fires pipelined [NR 1s, confirm_menu(5, 1)]!
    let s2 = runner.tick(12_530, &ctx(&bag, 7, &[]));
    assert_eq!(s2.packets.len(), 2);
    assert_eq!(s2.packets[0].cmd, -43);
    assert_eq!(s2.packets[1], nro_protocol::build_confirm_menu(5, 1));

    // If someone else steals dragon during calibration/spam (e.g. 895s), sleeps again!
    let cd3 = runner.on_event(
        12_550,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 895 giây để gọi rồng"),
    );
    assert_eq!(cd3.dragon_sleep_secs, Some(895));
}

#[test]
fn spam_keeps_firing_every_100ms_without_server_info_and_honors_menu_timeout() {
    let bag = full_dragon_bag(2);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        target_map_name: "Làng Mori".into(),
        pre_login_secs: 12,
        spam_delay_ms: 100,
        menu_timeout_secs: 3,
        ..Default::default()
    });

    // Wake up into spam mode
    runner.prepare_dragon_sleep();
    let s1 = runner.tick(1_000, &ctx(&bag, 7, &[]));
    assert_eq!(s1.packets.len(), 1);
    assert!(s1.rong_than_stats.is_none());
    assert_eq!(runner.telemetry().spam_count, 1);

    let summon_menu = NpcMenuPacket {
        npc_id: 5,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };

    // Server opens NPC 5 menu -> runner caches (5, 1), clicks #1, and at +100ms pipelines [NR 1s, confirm_menu(5, 1)]!
    let c1 = runner.on_event(1_020, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert_eq!(c1.packets, vec![nro_protocol::build_confirm_menu(5, 1)]);

    assert!(runner.tick(1_090, &ctx(&bag, 7, &[])).packets.is_empty());
    let s2 = runner.tick(1_105, &ctx(&bag, 7, &[]));
    assert_eq!(s2.packets.len(), 2);
    assert_eq!(s2.packets[0].cmd, -43);
    assert_eq!(s2.packets[1], nro_protocol::build_confirm_menu(5, 1));
    assert!(s2.rong_than_stats.is_none());
    assert_eq!(runner.telemetry().spam_count, 2);

    // Server echoes summon_menu from the pipelined NR 1s -> suppressed (no duplicate confirm_menu!)
    let echo_suppressed = runner.on_event(1_115, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert!(echo_suppressed.packets.is_empty());

    // When own DragonEffect::Summoned arrives, stops spamming and waits for Panel A (3s custom timeout)
    let eff = DragonEffectEvent::Summoned {
        map_id: 7,
        zone_id: 4,
        char_id: 1001, // matches ctx().char_id
        is_namek: false,
    };
    let ev_out = runner.on_event(1_120, &ctx(&bag, 7, &[]), AutoEvent::DragonEffect(&eff));
    assert!(ev_out.log.unwrap().contains("thành công"));

    // No spam packet while waiting for Panel A before 3s timeout
    assert!(runner.tick(3_000, &ctx(&bag, 7, &[])).packets.is_empty());

    // After custom 3s menu_timeout_secs (1_120 + 3_000 = 4_120), times out and re-probes
    let to_out = runner.tick(4_150, &ctx(&bag, 7, &[]));
    assert!(to_out.log.unwrap().contains("3s"));
}

#[test]
fn subsecond_edge_calibration_preopens_menu_and_fires_sniper_at_rtt_lead() {
    let bag = full_dragon_bag(2);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        pre_login_secs: 12,
        spam_delay_ms: 100,
        ..Default::default()
    });
    let summon_menu = NpcMenuPacket {
        npc_id: 5,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };

    // Learn summon menu (5, 1) and measure 40ms RTT via initial probe
    assert_eq!(runner.tick(1_000, &ctx(&bag, 7, &[])).packets.len(), 1);
    assert_eq!(
        runner
            .on_event(1_040, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu))
            .packets,
        vec![nro_protocol::build_confirm_menu(5, 1)]
    );
    // At t=1_080: RTT=40ms, one_way=20ms -> est_zero = 1080 - 20 + 8000 = 9060
    let cd_init = runner.on_event(
        1_080,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Còn 8 giây nữa mới gọi được Rồng Thần"),
    );
    assert_eq!(cd_init.dragon_cooldown_secs, Some(8));
    assert!(cd_init.packets.is_empty()); // Quiet wait (> 5.5s left)

    // Quiet wait through t=3_500
    assert!(runner.tick(3_500, &ctx(&bag, 7, &[])).packets.is_empty());

    // Calibration window starts at 9060 - 5500 = 3560 -> fires pipelined calibration probe at 3_600
    let cal1 = runner.tick(3_600, &ctx(&bag, 7, &[]));
    assert_eq!(cal1.packets.len(), 2);
    assert_eq!(cal1.packets[0].cmd, -43);
    assert_eq!(cal1.packets[1], nro_protocol::build_confirm_menu(5, 1));
    // Menu echo suppressed, RTT=40ms
    assert!(runner
        .on_event(3_620, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu))
        .packets
        .is_empty());
    // Server reports 5s at 3_640 -> last_reported_secs = 5
    assert!(runner
        .on_event(
            3_640,
            &ctx(&bag, 7, &[]),
            AutoEvent::Info("Còn 5 giây nữa mới gọi được Rồng Thần"),
        )
        .packets
        .is_empty());

    // Suppose server second edge (5 -> 4) happens right at server T=5000ms (arrives client at 5020ms, probe sent at 5000ms? wait: probe at 4_990 -> 4s arrives at 5_030, RTT=40ms -> est_zero = 5030 - 20 + 4000 = 9010!)
    let cal_edge = runner.tick(4_990, &ctx(&bag, 7, &[]));
    assert_eq!(cal_edge.packets.len(), 2);
    assert!(runner
        .on_event(5_010, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu))
        .packets
        .is_empty());
    assert!(runner
        .on_event(
            5_030,
            &ctx(&bag, 7, &[]),
            AutoEvent::Info("Còn 4 giây nữa mới gọi được Rồng Thần"),
        )
        .packets
        .is_empty());
    // edge_locked = true! Calibration probes MUST stop now (silent until Pre-Open at <= 1800ms)!
    assert!(runner.tick(5_500, &ctx(&bag, 7, &[])).packets.is_empty());
    assert!(runner.tick(6_500, &ctx(&bag, 7, &[])).packets.is_empty());

    // Pre-Open window: T_zero=9010 -> <= 1800ms starts at 7210. At 7250 sends 1 single NR 1s (no confirm_menu!)
    let pre = runner.tick(7_250, &ctx(&bag, 7, &[]));
    assert_eq!(pre.packets.len(), 1);
    assert_eq!(pre.packets[0].cmd, -43);

    // Server opens summon menu at 7_290 -> runner HOLDS menu open (returns 0 packets!)
    let hold = runner.on_event(7_290, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    assert!(hold.packets.is_empty(), "Phải giữ menu mở sẵn, chưa xác nhận trước giờ G");

    // Still quiet right before fire_at = 9013 - (17 + 25) = 8971
    assert!(runner.tick(8_965, &ctx(&bag, 7, &[])).packets.is_empty());

    // At 8_971 (T_zero - RTT/2 - 25ms) -> fires 1-packet 0.5 RTT confirm_menu(5, 1)!
    let sniper = runner.tick(8_971, &ctx(&bag, 7, &[]));
    assert_eq!(sniper.packets, vec![nro_protocol::build_confirm_menu(5, 1)]);
}

#[test]
fn golden_window_event_driven_retry_on_1s_and_0s_with_pipeline_suppression() {
    let bag = full_dragon_bag(2);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        pre_login_secs: 12,
        spam_delay_ms: 100,
        ..Default::default()
    });
    let summon_menu = NpcMenuPacket {
        npc_id: 5,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };

    // Setup cached menu + calibrated window near T_zero
    runner.tick(1_000, &ctx(&bag, 7, &[]));
    runner.on_event(1_040, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    // Report 1s left at 1_080 -> est_zero = 1080 - 20 + 1000 = 2060, fire_at = 2060 - 45 = 2015
    runner.on_event(
        1_080,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Còn 1 giây nữa mới gọi được"),
    );

    // At 2_015 (fire_at): fires first golden shot (pipelined [NR 1s, confirm(5, 1)])
    let b1 = runner.tick(2_015, &ctx(&bag, 7, &[]));
    assert_eq!(b1.packets.len(), 2);
    assert_eq!(b1.packets[0].cmd, -43);
    assert_eq!(b1.packets[1], nro_protocol::build_confirm_menu(5, 1));

    // Server echoes summon_menu -> suppressed (no duplicate confirm)
    assert!(runner
        .on_event(2_030, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu))
        .packets
        .is_empty());

    // Server replies "Còn 1 giây" at 2_045 (30ms >= 25ms min spacing) -> IMMEDIATELY fires pipelined retry on event!
    let retry_1s = runner.on_event(
        2_045,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 1 giây để gọi rồng"),
    );
    assert_eq!(retry_1s.packets.len(), 2);
    assert_eq!(retry_1s.packets[0].cmd, -43);
    assert_eq!(retry_1s.packets[1], nro_protocol::build_confirm_menu(5, 1));

    // Echo suppressed
    assert!(runner
        .on_event(2_060, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu))
        .packets
        .is_empty());

    // Server replies "Còn 0 giây" at 2_075 (30ms >= 25ms) -> IMMEDIATELY fires pipelined retry on 0s!
    let retry_0s = runner.on_event(
        2_075,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 0 giây để gọi rồng"),
    );
    assert_eq!(retry_0s.packets.len(), 2);
    assert_eq!(retry_0s.packets[0].cmd, -43);
    assert_eq!(retry_0s.packets[1], nro_protocol::build_confirm_menu(5, 1));
}

#[test]
fn safe_confirm_guard_cancels_wrong_wish_instead_of_confirming() {
    let bag = full_dragon_bag(3);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        wish: DragonWishKind::KhiVan20,
        ..Default::default()
    });

    // Suppose a stray packet picked "Găng tay đang mang lên 1 cấp" and server opened its confirm menu
    let wrong_confirm = NpcMenuPacket {
        npc_id: 5,
        say: "Ngươi có chắc muốn ước?".into(),
        options: vec![
            "Găng tay đang mang lên 1 cấp".into(),
            "Từ chối".into(),
        ],
    };
    let out = runner.on_event(1_000, &ctx(&bag, 7, &[]), AutoEvent::Menu(&wrong_confirm));
    assert_eq!(out.packets, vec![nro_protocol::build_confirm_menu(5, 1)]);
    assert!(out.log.unwrap().contains("sai điều ước"));
}

#[test]
fn other_player_summon_during_quiet_wait_probes_immediately_for_resleep() {
    let bag = full_dragon_bag(2);
    let mut runner = RongThanRunner::new(AutoRongThanConfig {
        target_map_id: 7,
        pre_login_secs: 12,
        ..Default::default()
    });
    let summon_menu = NpcMenuPacket {
        npc_id: 5,
        say: "Bạn muốn gọi rồng thần ?".into(),
        options: vec![
            "Hướng dẫn thêm (mới)".into(),
            "Gọi Rồng Thần 1 Sao".into(),
        ],
    };

    runner.tick(1_000, &ctx(&bag, 7, &[]));
    runner.on_event(1_040, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    // Enter quiet wait with 8s left
    runner.on_event(
        1_080,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Còn 8 giây nữa mới gọi được Rồng Thần"),
    );

    // Another player summons dragon during our quiet wait -> must immediately fire a probe!
    let steal_out = runner.on_event(
        2_000,
        &ctx(&bag, 7, &[]),
        AutoEvent::DragonEffect(&DragonEffectEvent::Summoned {
            map_id: 7,
            zone_id: 2,
            char_id: 8888,
            is_namek: false,
        }),
    );
    assert!(!steal_out.packets.is_empty());
    assert_eq!(steal_out.packets[0].cmd, -43);

    // Suppress echo, then server reports fresh 899s cooldown -> immediately sleeps!
    runner.on_event(2_020, &ctx(&bag, 7, &[]), AutoEvent::Menu(&summon_menu));
    let sleep_out = runner.on_event(
        2_040,
        &ctx(&bag, 7, &[]),
        AutoEvent::Info("Vui lòng đợi 899 giây để gọi Rồng Thần"),
    );
    assert_eq!(sleep_out.dragon_sleep_secs, Some(899));
    assert!(sleep_out.log.unwrap().contains("người khác gọi mất"));
}
