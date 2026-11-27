use crate::automation_tests::{input, menu, shop, stopped_reason, World};
use crate::*;
use nro_protocol::*;

fn maps(names: &[&str]) -> Vec<CapsuleDestination> {
    names
        .iter()
        .map(|name| CapsuleDestination {
            map_name: (*name).into(),
            planet_name: "Trái Đất".into(),
        })
        .collect()
}

fn away(world: &World) -> AutoContext<'_> {
    let mut ctx = world.ctx();
    ctx.map_id = 21;
    ctx.npcs = &[];
    ctx
}

#[test]
fn map_matching_uses_live_index_exact_names_accents_and_previous_place() {
    use crate::travel::select_destination as select;
    assert_eq!(
        select(
            &maps(&["Về chỗ cũ: Đảo Kamê", "Đảo Kamê VIP", "ĐẢO KAME"]),
            " Đảo   Kamê "
        ),
        Some(2)
    );
    assert_eq!(select(&maps(&["Về chỗ cũ: Đảo Kamê"]), "Đảo Kame"), Some(0));
    assert_eq!(
        select(&maps(&["Về chỗ cũ: Đảo Kamê - Khu 5"]), "Đảo Kamê"),
        Some(0)
    );
    assert_eq!(
        select(&maps(&["Về chỗ cũ: Đảo Kamê (Khu 12)"]), "Đảo Kamê"),
        Some(0)
    );
    assert_eq!(select(&maps(&["Đảo Kame VIP", "Nhà"]), "Đảo Kame"), None);
    assert_eq!(select(&maps(&["Đảo Kamê", "Đảo Kame"]), "Đảo Kamê"), None);
    assert_eq!(select(&maps(&["Đảo Kamê"]), ""), None);
    assert_eq!(
        select(&maps(&["Đa\u{0309}o Kame\u{0302}"]), "Đảo Kamê"),
        Some(0)
    );

    // Đích là map Nhà (21..=23, vd "Nhà Gôhan") tự khớp mục "Về nhà" trong Capsule
    let mut world = World::new();
    world.item(194, 1);
    let mut settings = ToolSettings::default();
    settings.npc_menu_helper.destination = MapDestination {
        map_id: 21,
        map_name: "Nhà Gôhan".into(),
    };
    let mut runner = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    assert_eq!(runner.tick(0, &world.ctx(), &settings).packets.len(), 1);
    assert_eq!(
        runner
            .on_event(
                1,
                &world.ctx(),
                AutoEvent::CapsuleMaps(&maps(&["Về nhà", "Đảo Kamê"])),
                &settings
            )
            .packets,
        [build_capsule_select(0)]
    );
}

#[test]
fn npc_autos_travel_from_every_other_map_even_when_npc_is_present() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    for kind in [
        AutoKind::AutoGop,
        AutoKind::AutoMuaNhieu,
        AutoKind::NpcMenuHelper,
    ] {
        for map_id in 0..=u8::MAX {
            if map_id == 5 {
                continue;
            }
            let mut ctx = world.ctx();
            ctx.map_id = map_id;
            let mut runner = AutoRunner::new(kind, &settings).unwrap();
            let out = runner.tick(0, &ctx, &settings);
            assert!(!out.stopped);
            assert_eq!(
                out.packets,
                [build_use_item(0, 1, 0, -1)],
                "{kind:?} map {map_id}"
            );
        }
    }
}

#[test]
fn correct_map_does_not_use_capsule_and_dung_nhanh_has_no_destination() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    for kind in [
        AutoKind::AutoGop,
        AutoKind::AutoMuaNhieu,
        AutoKind::NpcMenuHelper,
    ] {
        let mut runner = AutoRunner::new(kind, &settings).unwrap();
        assert!(!runner
            .tick(0, &world.ctx(), &settings)
            .packets
            .iter()
            .any(|p| p.cmd == -43));
    }
    world.item(1581, 10);
    let mut settings = settings;
    settings.auto_dung_nhanh.item_ids = vec![1581];
    let mut runner = AutoRunner::new(AutoKind::AutoDungNhanh, &settings).unwrap();
    let out = runner.tick(0, &away(&world), &settings);
    assert!(!matches!(out.status, AutoRunStatus::Paused { .. }));
    assert_eq!(out.packets, [build_use_item(0, 1, 0, -1)]);
}

#[test]
fn vip_only_missing_item_pauses_until_explicit_retry_and_never_subtracts_bag() {
    let mut world = World::new();
    world.item(193, 10);
    let settings = ToolSettings::default();
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    let out = runner.tick(0, &away(&world), &settings);
    assert!(!out.stopped);
    assert!(out.packets.is_empty());
    assert!(runner.travel_retry_available());
    world.item(194, 1);
    assert!(runner
        .tick(50_000, &away(&world), &settings)
        .packets
        .is_empty());
    assert!(runner.retry_travel());
    assert_eq!(
        runner.tick(50_001, &away(&world), &settings).packets,
        [build_use_item(0, 1, 0, -1)]
    );
    assert!(!runner.retry_travel());
    assert_eq!(world.ctx().count(194), 1);
}

#[test]
fn three_attempts_share_ten_second_deadline_and_cannot_restart_after_reconnect() {
    for with_list in [false, true] {
        let mut world = World::new();
        world.item(194, 1);
        let settings = ToolSettings::default();
        let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
        for start in [0, 10_000, 20_000] {
            assert_eq!(
                runner.tick(start, &away(&world), &settings).packets,
                [build_use_item(0, 1, 0, -1)]
            );
            if with_list {
                assert_eq!(
                    runner
                        .on_event(
                            start + 9_000,
                            &away(&world),
                            AutoEvent::CapsuleMaps(&maps(&["Nhà", "Đảo Kamê"])),
                            &settings
                        )
                        .packets,
                    [build_capsule_select(1)]
                );
            }
            assert!(runner
                .tick(start + 9_999, &away(&world), &settings)
                .packets
                .is_empty());
        }
        let out = runner.tick(30_000, &away(&world), &settings);
        assert!(out.packets.is_empty());
        assert!(!out.stopped);
        assert!(runner.travel_retry_available());
        runner.prepare_reconnect(&away(&world));
        assert!(runner
            .tick(u64::MAX, &away(&world), &settings)
            .packets
            .is_empty());
        assert!(runner.retry_travel());
        assert_eq!(
            runner
                .tick(u64::MAX, &away(&world), &settings)
                .packets
                .len(),
            1
        );
    }
}

#[test]
fn stale_duplicate_malformed_destination_and_missing_destination_never_select_wrong_map() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    let list = maps(&["Nhà", "Đảo Kame"]);
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    // An unsolicited list starts a fresh request, never selects from the old list.
    assert_eq!(
        runner
            .on_event(0, &away(&world), AutoEvent::CapsuleMaps(&list), &settings)
            .packets,
        [build_use_item(0, 1, 0, -1)]
    );
    assert!(runner
        .on_event(
            10_000,
            &away(&world),
            AutoEvent::CapsuleMaps(&list),
            &settings
        )
        .packets
        .is_empty());
    runner.tick(10_000, &away(&world), &settings);
    assert_eq!(
        runner
            .on_event(
                10_001,
                &away(&world),
                AutoEvent::CapsuleMaps(&list),
                &settings
            )
            .packets,
        [build_capsule_select(1)]
    );
    assert!(runner
        .on_event(
            10_002,
            &away(&world),
            AutoEvent::CapsuleMaps(&list),
            &settings
        )
        .packets
        .is_empty());
    assert!(runner
        .on_event(10_003, &away(&world), AutoEvent::Input(&input()), &settings)
        .packets
        .is_empty());
    runner.tick(20_000, &away(&world), &settings);
    assert!(runner
        .on_event(
            20_001,
            &away(&world),
            AutoEvent::CapsuleMaps(&maps(&["Nhà"])),
            &settings
        )
        .packets
        .is_empty());
    assert!(runner.travel_retry_available());
}

#[test]
fn confirmed_id_and_stabilization_gate_resume_and_dead_character_never_uses_capsule() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    let mut runner = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    let mut dead = away(&world);
    dead.is_dead = true;
    assert!(runner.tick(0, &dead, &settings).packets.is_empty());
    assert!(runner
        .on_event(
            0,
            &dead,
            AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê"])),
            &settings
        )
        .packets
        .is_empty());
    runner.tick(1, &away(&world), &settings);
    runner.on_event(
        2,
        &away(&world),
        AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê"])),
        &settings,
    );
    assert!(runner
        .tick(100, &away(&world), &settings)
        .packets
        .is_empty());
    assert!(runner.tick(101, &world.ctx(), &settings).packets.is_empty());
    assert!(runner
        .on_event(102, &world.ctx(), AutoEvent::Input(&input()), &settings)
        .packets
        .is_empty());
    assert!(runner
        .tick(1600, &world.ctx(), &settings)
        .packets
        .is_empty());
    assert_eq!(
        runner.tick(1601, &world.ctx(), &settings).packets,
        [build_open_menu(66)]
    );
    // The next unrelated map change has a fresh budget.
    assert_eq!(
        runner.tick(1602, &away(&world), &settings).packets,
        [build_use_item(0, 1, 0, -1)]
    );
}

#[test]
fn configured_destination_and_run_config_remain_frozen_during_travel() {
    let mut world = World::new();
    world.item(194, 1);
    for kind in [AutoKind::AutoMuaNhieu, AutoKind::NpcMenuHelper] {
        let mut settings = ToolSettings::default();
        let destination = MapDestination {
            map_id: 24,
            map_name: "Làng Aru".into(),
        };
        settings.auto_mua_nhieu.destination = destination.clone();
        settings.npc_menu_helper.destination = destination;
        settings.auto_mua_nhieu.target_item_id = 1581;
        settings.auto_mua_nhieu.target_npc_id = Some(56);
        let mut runner = AutoRunner::new(kind, &settings).unwrap();
        assert_eq!(runner.tick(0, &world.ctx(), &settings).packets.len(), 1);
        settings.auto_mua_nhieu.destination = MapDestination::default();
        settings.npc_menu_helper.destination = MapDestination::default();
        runner.sync_config(&settings);
        assert_eq!(
            runner
                .on_event(
                    1,
                    &world.ctx(),
                    AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê", "Làng Aru"])),
                    &settings
                )
                .packets,
            [build_capsule_select(1)]
        );
        let mut arrived = world.ctx();
        arrived.map_id = 24;
        assert!(runner.tick(2, &arrived, &settings).packets.is_empty());
        assert!(!runner.tick(1502, &arrived, &settings).packets.is_empty());
    }
}

#[test]
fn buy_progress_survives_pause_retry_and_shop_reopen_without_repeating_completed_batch() {
    let mut world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.target_batches = 2;
    let mut runner = AutoRunner::new(AutoKind::AutoMuaNhieu, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.on_event(1, &world.ctx(), AutoEvent::Input(&input()), &settings);
    assert!(runner.tick(2, &away(&world), &settings).packets.is_empty());
    assert!(runner.travel_retry_available());
    world.item(194, 1);
    assert!(runner.retry_travel());
    runner.tick(3, &away(&world), &settings);
    runner.on_event(
        4,
        &away(&world),
        AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê"])),
        &settings,
    );
    runner.tick(5, &world.ctx(), &settings);
    assert_eq!(
        runner.tick(1505, &world.ctx(), &settings).packets,
        [build_open_menu(56)]
    );
    runner.on_event(
        1506,
        &world.ctx(),
        AutoEvent::Menu(&menu(56, &["Shop"])),
        &settings,
    );
    runner.on_event(1507, &world.ctx(), AutoEvent::Shop(&shop()), &settings);
    let out = runner.on_event(1508, &world.ctx(), AutoEvent::Input(&input()), &settings);
    assert!(stopped_reason(&out).contains("2 đợt"));
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
    assert_eq!(world.ctx().count(194), 1);
}

#[test]
fn capsule_reconnect_retains_attempt_budget_but_discards_old_socket_list() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &away(&world), &settings);
    runner.prepare_reconnect(&away(&world));
    runner.prepare_reconnect(&away(&world));
    assert_eq!(
        runner
            .on_event(
                1,
                &away(&world),
                AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê"])),
                &settings
            )
            .packets,
        [build_use_item(0, 1, 0, -1)]
    );
    assert_eq!(
        runner.tick(10_001, &away(&world), &settings).packets.len(),
        1
    );
    assert!(runner
        .tick(20_001, &away(&world), &settings)
        .packets
        .is_empty());
    assert!(runner.travel_retry_available());
}

fn fly_back(runner: &mut AutoRunner, world: &World, settings: &ToolSettings) {
    assert_eq!(
        runner.tick(10_000, &away(world), settings).packets,
        [build_use_item(0, 1, 0, -1)]
    );
    assert_eq!(
        runner
            .on_event(
                10_001,
                &away(world),
                AutoEvent::CapsuleMaps(&maps(&["Đảo Kamê"])),
                settings
            )
            .packets,
        [build_capsule_select(0)]
    );
    runner.tick(10_002, &world.ctx(), settings);
    runner.tick(11_502, &world.ctx(), settings);
}

#[test]
fn npc_and_gop_keep_completed_batches_after_capsule_return() {
    let mut world = World::new();
    world.item(194, 1);
    let mut settings = ToolSettings::default();
    settings.npc_menu_helper.target_batches_banh = 2;
    let mut npc = AutoRunner::new(AutoKind::NpcMenuHelper, &settings).unwrap();
    npc.tick(0, &world.ctx(), &settings);
    npc.on_event(
        1,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    npc.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    fly_back(&mut npc, &world, &settings);
    npc.on_event(
        11_503,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    let out = npc.on_event(
        11_504,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    assert!(stopped_reason(&out).contains("2 đợt"));

    settings.auto_gop.run_tab = 2;
    settings.auto_gop.target_batches_hn = 2;
    settings.auto_gop.auto_use_hn = false;
    settings.auto_gop.enable_routing_hn = false;
    let mut gop = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    gop.tick(0, &world.ctx(), &settings);
    gop.tick(1, &world.ctx(), &settings);
    gop.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(56, &["Shop"])),
        &settings,
    );
    gop.on_event(3, &world.ctx(), AutoEvent::Shop(&shop()), &settings);
    gop.on_event(4, &world.ctx(), AutoEvent::Input(&input()), &settings);
    fly_back(&mut gop, &world, &settings);
    assert!(gop.tick(11_851, &world.ctx(), &settings).packets.is_empty());
    assert_eq!(
        gop.tick(11_852, &world.ctx(), &settings).packets,
        [build_open_menu(56)]
    );
    gop.on_event(
        11_853,
        &world.ctx(),
        AutoEvent::Menu(&menu(56, &["Shop"])),
        &settings,
    );
    gop.on_event(11_854, &world.ctx(), AutoEvent::Shop(&shop()), &settings);
    let out = gop.on_event(11_855, &world.ctx(), AutoEvent::Input(&input()), &settings);
    assert!(out.stopped);
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
}

#[test]
fn gop_keeps_workflow_loop_and_pending_tab_across_capsule_travel() {
    let mut world = World::new();
    world.item(194, 1);
    let mut settings = ToolSettings::default();
    let cfg = &mut settings.auto_gop;
    cfg.enable_banh = false;
    cfg.enable_hn = false;
    cfg.enable_zeno = false;
    cfg.target_workflow_loops = 2;
    cfg.target_batches_diem = 1;
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.tick(1, &world.ctx(), &settings);
    runner.on_event(
        2,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    runner.on_event(
        3,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    fly_back(&mut runner, &world, &settings);
    assert_eq!(
        runner.tick(12_002, &world.ctx(), &settings).packets,
        [build_open_menu(66)]
    );
    runner.on_event(
        12_003,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["Đổi điểm"])),
        &settings,
    );
    let out = runner.on_event(
        12_004,
        &world.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5K"])),
        &settings,
    );
    assert!(stopped_reason(&out).contains("2 vòng"));
}

#[test]
fn capsule_slot_boundaries_and_independent_accounts_do_not_share_attempts() {
    let mut world = World::new();
    world.item(194, 1);
    let settings = ToolSettings::default();
    let mut a = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    for now in [0, 10_000, 20_000, 30_000] {
        a.tick(now, &away(&world), &settings);
    }
    let mut b = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    assert_eq!(b.tick(30_000, &away(&world), &settings).packets.len(), 1);
    assert!(a.travel_retry_available());
    let item = BagItem {
        template_id: 194,
        index_ui: 0,
        quantity: 1,
        info: String::new(),
        content: String::new(),
        options: vec![],
    };
    for slot in [127, 128, 254, 255] {
        let mut bag = vec![None; slot + 1];
        bag[slot] = Some(item.clone());
        let mut ctx = world.ctx();
        ctx.bag = &bag;
        if slot == 255 {
            assert!(ctx.use_item(194).is_none());
        } else {
            assert_eq!(
                ctx.use_item(194),
                Some(build_use_item(0, 1, slot as u8 as i8, -1))
            );
        }
    }
}
