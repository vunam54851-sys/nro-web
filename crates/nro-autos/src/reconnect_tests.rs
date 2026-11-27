use super::automation_tests::{input, menu, shop, stopped_reason, World};
use crate::*;
use nro_protocol::*;

fn reconnect(
    runner: &mut AutoRunner,
    world: &World,
    settings: &ToolSettings,
    now: u64,
) -> AutoTickOutput {
    runner.prepare_reconnect(&world.ctx());
    runner.prepare_reconnect(&world.ctx()); // Failed TCP attempts must be idempotent.
    assert!(runner
        .on_event(now, &world.ctx(), AutoEvent::Input(&input()), settings)
        .packets
        .is_empty());
    assert!(matches!(
        runner.tick(now, &world.ctx(), settings).status,
        AutoRunStatus::Paused { .. }
    ));
    assert!(runner
        .tick(now + 1499, &world.ctx(), settings)
        .packets
        .is_empty());
    runner.tick(now + 1500, &world.ctx(), settings)
}

#[test]
fn buy_many_reconnect_reopens_shop_keeps_quota_and_ignores_old_form() {
    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.target_batches = 2;
    let mut r = AutoRunner::new(AutoKind::AutoMuaNhieu, &settings).unwrap();
    r.tick(1, &world.ctx(), &settings);
    assert_eq!(
        r.on_event(2, &world.ctx(), AutoEvent::Input(&input()), &settings)
            .packets,
        [build_client_input(&["1000"])]
    );
    let out = reconnect(&mut r, &world, &settings, 10000);
    assert_eq!(out.packets, [build_open_menu(56)]);
    assert!(r
        .on_event(11501, &world.ctx(), AutoEvent::Input(&input()), &settings)
        .packets
        .is_empty());
    assert_eq!(
        r.on_event(
            11502,
            &world.ctx(),
            AutoEvent::Menu(&menu(56, &["Shop"])),
            &settings
        )
        .packets,
        [build_confirm_menu(56, 0)]
    );
    assert_eq!(
        r.on_event(11503, &world.ctx(), AutoEvent::Shop(&shop()), &settings)
            .packets,
        [build_buy_item(3, 1581, 0)]
    );
    let out = r.on_event(11504, &world.ctx(), AutoEvent::Input(&input()), &settings);
    assert!(stopped_reason(&out).contains("2 đợt"));
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
}

#[test]
fn buy_many_reconnect_reenables_bulk_mode_before_reopening_shop() {
    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    let mut r = AutoRunner::new(AutoKind::AutoMuaNhieu, &settings).unwrap();
    r.tick(1, &world.ctx(), &settings);
    r.prepare_reconnect(&world.ctx());
    let mut ctx = world.ctx();
    ctx.bulk_buy_enabled = false;
    r.tick(100, &ctx, &settings);
    assert_eq!(
        r.tick(1600, &ctx, &settings).packets,
        [build_chat("muanhieu")]
    );
    assert!(r.tick(1949, &ctx, &settings).packets.is_empty());
    assert_eq!(r.tick(1950, &ctx, &settings).packets, [build_open_menu(56)]);
}

#[test]
fn npc_exchange_reconnect_keeps_completed_count_and_restarts_menu_chain() {
    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.npc_menu_helper.target_batches_banh = 2;
    let mut r = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    r.tick(1, &world.ctx(), &settings);
    r.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    r.on_event(
        3,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    assert_eq!(
        reconnect(&mut r, &world, &settings, 10000).packets,
        [build_open_menu(66)]
    );
    assert!(
        r.on_event(
            11501,
            &world.ctx(),
            AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
            &settings
        )
        .stopped
    );
    // A fresh independent run exercises the successful resume path.
    let mut r = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    r.tick(1, &world.ctx(), &settings);
    r.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    r.on_event(
        3,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    reconnect(&mut r, &world, &settings, 10000);
    r.on_event(
        11501,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    let out = r.on_event(
        11502,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    assert!(stopped_reason(&out).contains("2 đợt"));
    assert_eq!(out.packets, [build_confirm_menu(66, 1)]);
}

#[test]
fn gop_reconnect_keeps_tab_batch_limit_and_frozen_settings() {
    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_gop.run_tab = 2;
    settings.auto_gop.target_batches_hn = 2;
    settings.auto_gop.auto_use_hn = false;
    settings.auto_gop.enable_routing_hn = false;
    let mut r = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    r.tick(0, &world.ctx(), &settings);
    r.tick(1, &world.ctx(), &settings);
    r.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(56, &["Shop"])),
        &settings,
    );
    r.on_event(3, &world.ctx(), AutoEvent::Shop(&shop()), &settings);
    r.on_event(4, &world.ctx(), AutoEvent::Input(&input()), &settings);
    let mut changed = settings.clone();
    changed.auto_gop.target_batches_hn = 100;
    r.sync_config(&changed);
    reconnect(&mut r, &world, &changed, 10000);
    assert_eq!(
        r.tick(11850, &world.ctx(), &changed).packets,
        [build_open_menu(56)]
    );
    r.on_event(
        11851,
        &world.ctx(),
        AutoEvent::Menu(&menu(56, &["Shop"])),
        &changed,
    );
    r.on_event(11852, &world.ctx(), AutoEvent::Shop(&shop()), &changed);
    let out = r.on_event(11853, &world.ctx(), AutoEvent::Input(&input()), &changed);
    assert!(out.stopped);
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
}

#[test]
fn gop_reconnect_preserves_next_tab_and_workflow_loop_count() {
    let world = World::new();
    let mut settings = ToolSettings::default();
    let cfg = &mut settings.auto_gop;
    cfg.enable_banh = false;
    cfg.enable_hn = false;
    cfg.enable_zeno = false;
    cfg.target_workflow_loops = 2;
    cfg.target_batches_diem = 1;
    let mut r = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    r.tick(0, &world.ctx(), &settings);
    r.tick(1, &world.ctx(), &settings);
    r.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    r.on_event(
        3,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    reconnect(&mut r, &world, &settings, 10000);
    assert_eq!(
        r.tick(12000, &world.ctx(), &settings).packets,
        [build_open_menu(66)]
    );
    r.on_event(
        12001,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    let out = r.on_event(
        12002,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    assert!(stopped_reason(&out).contains("2 vòng"));
}

#[test]
fn gop_reconnect_reconciles_pending_refill_use_against_fresh_bag_once() {
    let mut world = World::new();
    world.item(1581, 2);
    let mut settings = ToolSettings::default();
    let cfg = &mut settings.auto_gop;
    cfg.run_tab = 1;
    cfg.auto_use_ruby_box_banh = true;
    cfg.ruby_box_use_quantity_banh = 1;
    cfg.delay_use_banh_ms = 50;
    settings.auto_dung_nhanh.follow_banh = true;
    let mut r = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    r.tick(0, &world.ctx(), &settings);
    r.tick(1, &world.ctx(), &settings);
    r.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(92, &["Shop"])),
        &settings,
    );
    let mut s = shop();
    s.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    r.on_event(3, &world.ctx(), AutoEvent::Shop(&s), &settings);
    r.on_event(
        4,
        &world.ctx(),
        AutoEvent::Info("Bạn không đủ hồng ngọc"),
        &settings,
    );
    assert_eq!(
        r.tick(54, &world.ctx(), &settings).packets,
        [build_use_item(0, 1, 0, -1)]
    );
    r.prepare_reconnect(&world.ctx());
    world.item(1581, 1);
    r.tick(10000, &world.ctx(), &settings);
    r.tick(11500, &world.ctx(), &settings);
    assert_eq!(
        r.tick(11550, &world.ctx(), &settings).packets,
        [build_buy_item(3, 1337, 0)]
    );
    assert_eq!(world.ctx().count(1581), 1);
}

#[test]
fn dead_character_postpones_resume_until_alive_and_missing_npc_reports_failure() {
    let world = World::new();
    let settings = ToolSettings::default();
    let mut r = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    r.tick(1, &world.ctx(), &settings);
    r.prepare_reconnect(&world.ctx());
    let mut ctx = world.ctx();
    ctx.is_dead = true;
    assert!(r.tick(1000, &ctx, &settings).packets.is_empty());
    assert!(r.tick(5000, &ctx, &settings).packets.is_empty());
    ctx.is_dead = false;
    assert!(r.tick(5001, &ctx, &settings).packets.is_empty());
    assert_eq!(r.tick(6501, &ctx, &settings).packets, [build_open_menu(66)]);
    let mut empty = World::new();
    empty.npcs.clear();
    r.prepare_reconnect(&ctx);
    r.tick(10000, &empty.ctx(), &settings);
    let out = r.tick(11500, &empty.ctx(), &settings);
    assert!(out.stopped);
    assert!(!out.log.unwrap_or_default().contains("Đã tự tiếp tục"));
}

#[test]
fn death_recovery_keeps_all_npc_autos_waiting_until_correct_npc_returns() {
    for kind in [
        AutoKind::AutoMuaNhieu,
        AutoKind::AutoGop,
        AutoKind::NpcMenuHelper,
    ] {
        let mut world = World::new();
        let mut settings = ToolSettings::default();
        settings.auto_mua_nhieu.target_item_id = 1581;
        settings.auto_gop.run_tab = 1;
        let mut runner = AutoRunner::new(kind, &settings).unwrap();
        runner.tick(0, &world.ctx(), &settings);
        runner.prepare_death_recovery(&world.ctx());
        world.npcs.clear();
        for now in [10000, 11500, 1000000] {
            let out = runner.tick(now, &world.ctx(), &settings);
            assert!(!out.stopped);
            assert!(out.packets.is_empty());
            assert!(matches!(out.status, AutoRunStatus::Paused { .. }));
        }
        assert!(runner
            .on_event(1000001, &world.ctx(), AutoEvent::Input(&input()), &settings)
            .packets
            .is_empty());
        world.npcs = World::new().npcs;
        assert!(runner
            .tick(1000010, &world.ctx(), &settings)
            .packets
            .is_empty());
        let out = runner.tick(1001510, &world.ctx(), &settings);
        assert!(!out.stopped);
        // Gop may first complete an already queued zero-delay transition.
        if out.packets.is_empty() {
            assert!(!runner
                .tick(1001511, &world.ctx(), &settings)
                .packets
                .is_empty());
        }
    }
}
