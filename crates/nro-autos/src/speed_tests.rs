use crate::automation_tests::{input, menu, shop, World};
use crate::*;
use nro_protocol::*;
use std::collections::VecDeque;

#[test]
fn fast_delays_preserve_quantities_targets_routes_and_already_faster_settings() {
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.batch_quantity = 17;
    settings.auto_mua_nhieu.target_batches = 3;
    settings.auto_gop.run_tab = 2;
    settings.auto_gop.route_target_tab_hn = 3;
    settings.auto_gop.target_workflow_loops = 7;
    settings.auto_gop.batch_qty_banh = 31;
    settings.auto_gop.delay_zeno_ms = 50;
    settings.auto_gop.route_delay_hn_ms = 0;
    settings.auto_dung_nhanh.item_ids = vec![1581, 1337];
    settings.auto_dung_nhanh.delay_ms = 50;
    let before = settings.clone();
    settings.apply_fast_auto_delays();
    assert_eq!(settings.auto_mua_nhieu.delay_ms, 100);
    assert_eq!(settings.auto_gop.delay_buy_banh_ms, 200);
    assert_eq!(settings.auto_gop.delay_zeno_ms, 50);
    assert_eq!(settings.auto_gop.route_delay_hn_ms, 0);
    assert_eq!(settings.auto_dung_nhanh.delay_ms, 50);
    // Restore only pacing and require the entire settings snapshot to match.
    settings.auto_mua_nhieu.delay_ms = before.auto_mua_nhieu.delay_ms;
    settings.auto_dung_nhanh.delay_ms = before.auto_dung_nhanh.delay_ms;
    let cfg = &mut settings.auto_gop;
    let old = &before.auto_gop;
    cfg.delay_buy_banh_ms = old.delay_buy_banh_ms;
    cfg.delay_buy_hn_ms = old.delay_buy_hn_ms;
    cfg.delay_use_banh_ms = old.delay_use_banh_ms;
    cfg.delay_diem_ms = old.delay_diem_ms;
    cfg.delay_zeno_ms = old.delay_zeno_ms;
    cfg.delay_between_tabs_ms = old.delay_between_tabs_ms;
    cfg.route_delay_hn_ms = old.route_delay_hn_ms;
    cfg.route_delay_zeno_ms = old.route_delay_zeno_ms;
    assert_eq!(settings, before);
}

#[derive(Clone, Copy)]
enum Reply {
    Menu,
    Shop,
    Input,
}

// A fake server only returns a quantity form after a purchase request. It
// deliberately does not fabricate received goods or successful transactions.
fn purchase_timeline(kind: AutoKind, tick_ms: u64, fast: bool, reply_ms: u64) -> (u64, Vec<u64>) {
    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.target_batches = 3;
    settings.auto_mua_nhieu.batch_quantity = 17;
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.stop_condition_banh = 1;
    settings.auto_gop.target_batches_banh = 3;
    settings.auto_gop.batch_qty_banh = 17;
    if fast {
        settings.apply_fast_auto_delays();
    }
    let delay = if kind == AutoKind::AutoMuaNhieu {
        settings.auto_mua_nhieu.delay_ms
    } else {
        settings.auto_gop.delay_buy_banh_ms
    } as u64;
    let mut runner = AutoRunner::new(kind, &settings).unwrap();
    let mut pending = VecDeque::new();
    let mut requests = Vec::new();
    let mut submissions = Vec::new();
    let root = menu(92, &["Cửa hàng"]);
    let mut items = shop();
    items.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    let form = input();
    for now in 0..10_000 {
        let mut outputs = Vec::new();
        if pending.front().is_some_and(|&(due, _)| due == now) {
            let (_, reply) = pending.pop_front().unwrap();
            let event = match reply {
                Reply::Menu => AutoEvent::Menu(&root),
                Reply::Shop => AutoEvent::Shop(&items),
                Reply::Input => AutoEvent::Input(&form),
            };
            outputs.push(runner.on_event(now, &world.ctx(), event, &settings));
        }
        let stopped = outputs.iter().any(|out| out.stopped);
        if now % tick_ms == 0 && !stopped {
            outputs.push(runner.tick(now, &world.ctx(), &settings));
        }
        let stopped = outputs.iter().any(|out| out.stopped);
        for out in outputs {
            for packet in out.packets {
                match packet.cmd {
                    33 => pending.push_back((now + reply_ms, Reply::Menu)),
                    32 => pending.push_back((now + reply_ms, Reply::Shop)),
                    6 => {
                        // Never request the next form before submitting the last.
                        assert_eq!(requests.len(), submissions.len());
                        if let Some(&previous) = submissions.last() {
                            assert!(now >= previous + delay);
                        }
                        requests.push(now);
                        pending.push_back((now + reply_ms, Reply::Input));
                    }
                    -125 => {
                        assert_eq!(packet, build_client_input(&["17"]));
                        submissions.push(now);
                    }
                    other => panic!("unexpected packet {other}"),
                }
            }
        }
        if stopped {
            assert_eq!(submissions.len(), 3);
            assert_eq!(requests.len(), 3);
            assert!(pending.is_empty());
            assert!(runner
                .tick(now + 60_000, &world.ctx(), &settings)
                .packets
                .is_empty());
            return (now, submissions);
        }
    }
    panic!("purchase run did not finish");
}

#[test]
fn mua_and_gop_send_same_quota_faster_without_overlapping_server_forms() {
    for kind in [AutoKind::AutoMuaNhieu, AutoKind::AutoGop] {
        for reply_ms in [10, 450] {
            let (old, _) = purchase_timeline(kind, 100, false, reply_ms);
            let (fine, _) = purchase_timeline(kind, 20, false, reply_ms);
            let (fast, _) = purchase_timeline(kind, 20, true, reply_ms);
            assert!(
                fine <= old,
                "{kind:?}: finer timer must not slow down requests"
            );
            assert!(
                fast < old,
                "{kind:?}: fast={fast}, old={old}, reply={reply_ms}"
            );
        }
    }
}

#[test]
fn dung_nhanh_fast_delays_double_requested_uses_without_mutating_server_bag() {
    let mut world = World::new();
    world.item(1581, 100);
    let mut settings = ToolSettings::default();
    for expected in [5, 10] {
        if expected == 10 {
            settings.apply_fast_auto_delays();
        }
        let mut runner = AutoDungNhanhRunner::new(&settings.auto_dung_nhanh);
        let mut sent = 0;
        for now in (0..1000).step_by(20) {
            sent += runner
                .tick(now, false, world.ctx().bag, &settings.auto_dung_nhanh)
                .packets
                .len();
        }
        assert_eq!(sent, expected);
        assert_eq!(world.ctx().count(1581), 100);
    }
}

#[test]
fn zero_timestamp_fast_ticks_and_stalls_never_bypass_dung_delay_or_replay_actions() {
    let mut world = World::new();
    world.item(1581, 100);
    let mut cfg = AutoDungNhanhConfig::default();
    cfg.delay_ms = 50;
    let mut runner = AutoDungNhanhRunner::new(&cfg);
    assert_eq!(
        runner.tick(0, false, world.ctx().bag, &cfg).packets.len(),
        1
    );
    for now in [0, 20, 40, 49] {
        assert!(runner
            .tick(now, false, world.ctx().bag, &cfg)
            .packets
            .is_empty());
    }
    assert_eq!(
        runner.tick(50, false, world.ctx().bag, &cfg).packets.len(),
        1
    );
    assert!(runner
        .tick(100, true, world.ctx().bag, &cfg)
        .packets
        .is_empty());
    assert_eq!(
        runner
            .tick(10_000, false, world.ctx().bag, &cfg)
            .packets
            .len(),
        1
    );
    assert!(runner
        .tick(10_000, false, world.ctx().bag, &cfg)
        .packets
        .is_empty());
}

#[test]
fn fast_gop_still_waits_for_bag_confirmation_and_resource_errors_stop_fast_mua() {
    let mut world = World::new();
    world.item(1337, 2);
    let mut settings = ToolSettings::default();
    settings.apply_fast_auto_delays();
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.stop_condition_banh = 2;
    settings.auto_gop.target_item_count_banh = 2;
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    let mut sent = 0;
    for now in (0..1000).step_by(20) {
        sent += runner.tick(now, &world.ctx(), &settings).packets.len();
    }
    assert_eq!(sent, 1, "unchanged bag must block the next use");
    world.item(1337, 1);
    assert_eq!(runner.tick(1000, &world.ctx(), &settings).packets.len(), 1);
    assert!(runner
        .tick(1020, &world.ctx(), &settings)
        .packets
        .is_empty());
    let out = runner.tick(4500, &world.ctx(), &settings);
    assert!(out.stopped, "missing second acknowledgement must stop");
    assert!(out.packets.is_empty());

    settings.auto_mua_nhieu.target_item_id = 1581;
    let mut runner = AutoRunner::new(AutoKind::AutoMuaNhieu, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    let out = runner.on_event(
        1,
        &world.ctx(),
        AutoEvent::Info("Hành trang đã đầy"),
        &settings,
    );
    assert!(out.stopped);
    assert!(out.packets.is_empty());
}

#[test]
fn gop_drain_supports_five_ms_delay_and_batch_size_within_bag_and_defaults() {
    let legacy: AutoGopConfig = serde_json::from_str(r#"{"delay_use_banh_ms":200}"#).unwrap();
    assert_eq!(legacy.use_banh_batch_size, 1);

    let mut world = World::new();
    world.item(1337, 5);
    let mut settings = ToolSettings::default();
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.stop_condition_banh = 2;
    settings.auto_gop.target_item_count_banh = 5;
    settings.auto_gop.delay_use_banh_ms = 5;
    settings.auto_gop.use_banh_batch_size = 2;
    settings.auto_gop.target_workflow_loops = 1;

    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings); // Start -> Transition
    runner.tick(0, &world.ctx(), &settings); // Transition -> Drain (at=0)

    // Chưa đủ 5ms -> chưa bắn
    assert!(runner.tick(4, &world.ctx(), &settings).packets.is_empty());

    // Đủ 5ms -> bắn 2 gói
    let out1 = runner.tick(5, &world.ctx(), &settings);
    assert_eq!(out1.packets.len(), 2);

    // Chế độ nhanh (5ms / batch > 1) bắn nối tiếp không bị kẹt bởi ping trước khi -36 về
    let out_pipelined = runner.tick(10, &world.ctx(), &settings);
    assert_eq!(out_pipelined.packets.len(), 2);

    // Server xác nhận giảm còn 1 cái -> reset watchdog và bắn tiếp chỉ 1 gói (không vượt túi)
    world.item(1337, 1);
    let out2 = runner.tick(15, &world.ctx(), &settings);
    assert_eq!(out2.packets.len(), 1);

    // Nếu 3.5s liền server không cập nhật túi -> tự dừng an toàn
    let out_stall = runner.tick(3520, &world.ctx(), &settings);
    assert!(out_stall.stopped);
    assert!(out_stall.packets.is_empty());

    // Khi túi về 0 -> hoàn tất
    let mut runner2 = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    world.item(1337, 5);
    runner2.tick(0, &world.ctx(), &settings);
    runner2.tick(0, &world.ctx(), &settings);
    assert_eq!(runner2.tick(5, &world.ctx(), &settings).packets.len(), 2);
    world.item(1337, 0);
    let out3 = runner2.tick(10, &world.ctx(), &settings);
    assert!(out3.stopped);
}

#[test]
fn gop_pipeline_buy_sends_buy_and_input_together_and_ignores_late_form() {
    let legacy: AutoGopConfig = serde_json::from_str(r#"{"delay_buy_banh_ms":600}"#).unwrap();
    assert!(!legacy.pipeline_buy_banh_hn);

    let world = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.stop_condition_banh = 1;
    settings.auto_gop.target_batches_banh = 2;
    settings.auto_gop.batch_qty_banh = 1000;
    settings.auto_gop.delay_buy_banh_ms = 520;
    settings.auto_gop.pipeline_buy_banh_hn = true;
    settings.auto_gop.auto_chat_mua_nhieu = false;

    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.tick(1, &world.ctx(), &settings);
    runner.on_event(2, &world.ctx(), AutoEvent::Menu(&menu(92, &["Cửa hàng"])), &settings);
    let mut items = shop();
    items.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    let out1 = runner.on_event(3, &world.ctx(), AutoEvent::Shop(&items), &settings);
    assert_eq!(
        out1.packets,
        vec![
            build_buy_item(3, 1337, 0),
            build_client_input(&["1000"]),
        ]
    );
    assert!(!out1.stopped);

    // Form -125 đến trễ từ server bị bỏ qua an toàn
    let late = runner.on_event(100, &world.ctx(), AutoEvent::Input(&input()), &settings);
    assert!(late.packets.is_empty());
    assert!(!late.stopped);

    // Chưa đủ 520ms -> chưa bắn đợt 2
    assert!(runner.tick(522, &world.ctx(), &settings).packets.is_empty());

    // Đủ 520ms -> bắn đợt 2 (gồm cả 6 + -125) và hoàn tất đủ 2 đợt
    let out2 = runner.tick(523, &world.ctx(), &settings);
    assert_eq!(
        out2.packets,
        vec![
            build_buy_item(3, 1337, 0),
            build_client_input(&["1000"]),
        ]
    );
    assert!(out2.stopped);
}

#[test]
fn gop_parallel_ruby_box_never_overuses_and_buys_concurrently() {
    let legacy: AutoGopConfig = serde_json::from_str(r#"{"auto_use_ruby_box_banh":true}"#).unwrap();
    assert!(!legacy.parallel_ruby_box_banh);

    let mut world = World::new();
    world.item(1581, 20);
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.follow_banh = true;
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.auto_chat_mua_nhieu = false;
    settings.auto_gop.pipeline_buy_banh_hn = true;
    settings.auto_gop.delay_buy_banh_ms = 520;
    settings.auto_gop.delay_use_banh_ms = 5;
    settings.auto_gop.use_banh_batch_size = 2;
    settings.auto_gop.auto_use_ruby_box_banh = true;
    settings.auto_gop.ruby_box_use_quantity_banh = 5;
    settings.auto_gop.parallel_ruby_box_banh = true;
    settings.auto_gop.stop_condition_banh = 2;
    settings.auto_gop.target_item_count_banh = 10_000;

    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.tick(1, &world.ctx(), &settings);
    runner.on_event(2, &world.ctx(), AutoEvent::Menu(&menu(92, &["Cửa hàng"])), &settings);
    let mut items = shop();
    items.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    assert_eq!(
        runner.on_event(3, &world.ctx(), AutoEvent::Shop(&items), &settings).packets,
        vec![build_buy_item(3, 1337, 0), build_client_input(&["1000"])]
    );

    // Server báo thiếu Hồng Ngọc tại t=10 -> nạp 5 rương, tạm lùi nhịp mua tới t=1010.
    assert!(runner
        .on_event(10, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings)
        .packets
        .is_empty());

    // Bắn 2 + 2 + 1 = 5 gói use_item(1581), sau đó khóa cứng dù -36 chưa về.
    assert_eq!(runner.tick(15, &world.ctx(), &settings).packets, vec![build_use_item(0, 1, 0, -1); 2]);
    assert_eq!(runner.tick(20, &world.ctx(), &settings).packets, vec![build_use_item(0, 1, 0, -1); 2]);
    assert_eq!(runner.tick(25, &world.ctx(), &settings).packets, vec![build_use_item(0, 1, 0, -1); 1]);
    assert!(runner.tick(30, &world.ctx(), &settings).packets.is_empty());

    // Chưa tới t=1010 không gửi mua dù đã qua delay_buy_banh_ms (520ms).
    assert!(runner.tick(600, &world.ctx(), &settings).packets.is_empty());

    // Xác nhận dùng hết 5 rương trong túi -> vẫn không bắn thêm gói thứ 6.
    world.item(1581, 15);
    assert!(runner.tick(650, &world.ctx(), &settings).packets.is_empty());

    // Tới t=1010 tự mua bánh tiếp bình thường.
    assert_eq!(
        runner.tick(1010, &world.ctx(), &settings).packets,
        vec![build_buy_item(3, 1337, 0), build_client_input(&["1000"])]
    );
}

#[test]
fn gop_parallel_ruby_box_ignores_duplicate_ruby_errors_and_cancels_on_drain() {
    let mut world = World::new();
    world.item(1581, 20);
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.follow_banh = true;
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.auto_chat_mua_nhieu = false;
    settings.auto_gop.pipeline_buy_banh_hn = true;
    settings.auto_gop.delay_buy_banh_ms = 520;
    settings.auto_gop.delay_use_banh_ms = 5;
    settings.auto_gop.use_banh_batch_size = 2;
    settings.auto_gop.auto_use_ruby_box_banh = true;
    settings.auto_gop.ruby_box_use_quantity_banh = 10;
    settings.auto_gop.parallel_ruby_box_banh = true;
    settings.auto_gop.stop_condition_banh = 2;
    settings.auto_gop.target_item_count_banh = 500;

    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.tick(1, &world.ctx(), &settings);
    runner.on_event(2, &world.ctx(), AutoEvent::Menu(&menu(92, &["Cửa hàng"])), &settings);
    let mut items = shop();
    items.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    runner.on_event(3, &world.ctx(), AutoEvent::Shop(&items), &settings);
    runner.on_event(10, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings);

    let mut total_use_1581 = 0usize;
    total_use_1581 += runner.tick(15, &world.ctx(), &settings).packets.len();
    total_use_1581 += runner.tick(20, &world.ctx(), &settings).packets.len();
    // Server xác nhận đã dùng 4 rương -> còn 6 rương cần dùng.
    world.item(1581, 16);
    total_use_1581 += runner.tick(25, &world.ctx(), &settings).packets.len();

    // Tới t=1010: vẫn còn rương đang mở song song -> cùng 1 nhịp tick bắn cả mua bánh lẫn dùng rương 1581!
    let concurrent = runner.tick(1010, &world.ctx(), &settings);
    assert_eq!(
        concurrent.packets,
        vec![
            build_buy_item(3, 1337, 0),
            build_client_input(&["1000"]),
            build_use_item(0, 1, 0, -1),
            build_use_item(0, 1, 0, -1),
        ]
    );
    total_use_1581 += 2;

    // Lượt mua ở t=1010 bị báo thiếu HN lần nữa khi refill_left > 0 -> không được reset lại 10.
    runner.on_event(1015, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings);
    world.item(1581, 12);
    total_use_1581 += runner.tick(1020, &world.ctx(), &settings).packets.len();
    assert_eq!(total_use_1581, 10);
    assert!(runner.tick(1025, &world.ctx(), &settings).packets.is_empty());

    // Bắt đầu đợt refill thứ 2 (còn 12 rương, nạp 10), nhưng bánh đạt mốc 500 -> hủy refill ngay, chuyển sang Drain ăn bánh 1337.
    world.item(1581, 10);
    assert!(runner.tick(1030, &world.ctx(), &settings).packets.is_empty());
    runner.on_event(2020, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings);
    assert_eq!(runner.tick(2025, &world.ctx(), &settings).packets.len(), 2);

    world.item(1337, 500);
    // Đủ delay_buy_banh_ms từ t=1010 -> chuyển Drain, không bắn thêm 1581.
    let to_drain = runner.tick(2030, &world.ctx(), &settings);
    assert!(to_drain.packets.is_empty());
    assert!(!to_drain.stopped);
    assert!(matches!(
        &to_drain.status,
        AutoRunStatus::Running { step, .. } if step == "Tab 1 / Dùng bánh đạt mốc"
    ));

    let drain_use = runner.tick(2035, &world.ctx(), &settings);
    assert_eq!(drain_use.packets, vec![build_use_item(0, 1, 0, -1); 2]);
}

#[test]
fn gop_parallel_ruby_box_handles_empty_boxes_and_non_pipelined_buy() {
    let mut world = World::new();
    world.item(1581, 1);
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.follow_banh = true;
    settings.auto_gop.run_tab = 1;
    settings.auto_gop.auto_chat_mua_nhieu = false;
    settings.auto_gop.pipeline_buy_banh_hn = false;
    settings.auto_gop.delay_buy_banh_ms = 520;
    settings.auto_gop.delay_use_banh_ms = 5;
    settings.auto_gop.use_banh_batch_size = 1;
    settings.auto_gop.auto_use_ruby_box_banh = true;
    settings.auto_gop.ruby_box_use_quantity_banh = 5;
    settings.auto_gop.parallel_ruby_box_banh = true;
    settings.auto_gop.stop_condition_banh = 1;
    settings.auto_gop.target_batches_banh = 0;

    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    runner.tick(0, &world.ctx(), &settings);
    runner.tick(1, &world.ctx(), &settings);
    runner.on_event(2, &world.ctx(), AutoEvent::Menu(&menu(92, &["Cửa hàng"])), &settings);
    let mut items = shop();
    items.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    assert_eq!(
        runner.on_event(3, &world.ctx(), AutoEvent::Shop(&items), &settings).packets,
        vec![build_buy_item(3, 1337, 0)]
    );

    // Server báo thiếu HN ngay khi đang ở Phase::Input.
    runner.on_event(10, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings);
    assert_eq!(runner.tick(15, &world.ctx(), &settings).packets, vec![build_use_item(0, 1, 0, -1)]);

    // Hết rương (về 0) -> nhánh refill tự dừng, tới t=1010 vẫn mua nốt số HN còn lại.
    world.item(1581, 0);
    assert!(runner.tick(20, &world.ctx(), &settings).packets.is_empty());
    assert_eq!(runner.tick(1010, &world.ctx(), &settings).packets, vec![build_buy_item(3, 1337, 0)]);

    // Lại báo thiếu HN khi rương đã 0 -> dừng sạch.
    let stop_out = runner.on_event(1020, &world.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"), &settings);
    assert!(stop_out.stopped);
    assert!(stop_out.packets.is_empty());
}
