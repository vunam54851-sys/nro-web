use super::*;
use nro_protocol::{build_client_input, build_use_item, ClientInputPacket, MsgWriter};

fn setup(
    kind: AutoKind,
) -> (
    AccountSnapshot,
    AccountConfig,
    ServerEndpoint,
    AutoKind,
    Option<AutoRunner>,
) {
    let config = super::tests::test_account();
    let endpoint = ServerEndpoint {
        host: "127.0.0.1".into(),
        port: 1,
    };
    let mut snap = AccountSnapshot::new(
        "test".into(),
        "mock".into(),
        "test".into(),
        "default_farm".into(),
        ToolSettings::default(),
    );
    snap.connection = ConnectionStatus::Online;
    snap.char_id = 1;
    snap.map_name = "Map".into();
    snap.map_id = 5;
    snap.settings.auto_mua_nhieu.target_item_id = 1581;
    snap.settings.auto_mua_nhieu.target_batches = 2;
    snap.focused_npc = Some(56);
    let runner = AutoRunner::new(kind, &snap.settings);
    (snap, config, endpoint, kind, runner)
}

fn died() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0).write_i16(100).write_i16(200);
    Message::from_writer(-17, w)
}

fn hp(value: i32) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(5).write_i32(value);
    Message::from_writer(-30, w)
}

fn deliver(
    msg: &Message,
    snap: &mut AccountSnapshot,
    config: &AccountConfig,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
) -> Vec<Message> {
    handle_server_message(
        msg,
        &mut SessionCipher::new(),
        config,
        snap,
        active,
        runner,
        &mut 0,
    )
}

#[test]
fn death_packets_and_hp_zero_start_one_recovery_without_resetting_deadline() {
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::AutoMuaNhieu);
    assert!(deliver(&died(), &mut snap, &config, &mut active, &mut runner).is_empty());
    let sent = Instant::now();
    let (packets, reconnect) = death_recovery_tick(sent, &mut snap, &mut active, &mut runner);
    assert_eq!(packets, [build_wake_up_from_dead()]);
    assert!(!reconnect);
    record_sent_packet(&packets[0], &mut snap);
    assert!(snap.focused_npc.is_none());
    assert!(matches!(snap.auto_status, AutoRunStatus::Paused { .. }));
    deliver(&died(), &mut snap, &config, &mut active, &mut runner);
    deliver(&hp(0), &mut snap, &config, &mut active, &mut runner);
    let (packets, reconnect) = death_recovery_tick(
        sent + Duration::from_millis(2001),
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert_eq!(packets, [build_return_town_from_dead()]);
    assert!(!reconnect);
    record_sent_packet(&packets[0], &mut snap);
    assert!(
        !death_recovery_tick(
            sent + Duration::from_millis(4999),
            &mut snap,
            &mut active,
            &mut runner
        )
        .1
    );
    assert!(
        death_recovery_tick(
            sent + Duration::from_millis(5001),
            &mut snap,
            &mut active,
            &mut runner
        )
        .1
    );
    assert!(runner.is_some());
    assert_eq!(active, AutoKind::AutoMuaNhieu);
    assert!(snap.death_recovery.waiting_login());

    let (mut fresh, config, _, mut active, mut runner) = setup(AutoKind::None);
    deliver(&hp(0), &mut fresh, &config, &mut active, &mut runner);
    assert_eq!(
        death_recovery_tick(sent, &mut fresh, &mut active, &mut runner).0,
        [build_wake_up_from_dead()]
    );
}

#[test]
fn return_and_reconnect_block_auto_events_until_fresh_life_and_map_then_preserve_quota() {
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::AutoMuaNhieu);
    snap.bulk_buy_enabled = true;
    let out = run_auto_tick(0, &mut snap, &mut active, &mut runner);
    assert_eq!(out[0].cmd, 6);
    let form = ClientInputPacket {
        title: "Số lượng".into(),
        field_names: vec!["Số lượng".into()],
    };
    let out = runner.as_mut().unwrap().on_event(
        1,
        &auto_context(&snap),
        AutoEvent::Input(&form),
        &snap.settings,
    );
    assert_eq!(
        apply_auto_output(out, &mut snap, &mut active, &mut runner),
        [build_client_input(&["1000"])]
    );
    deliver(&died(), &mut snap, &config, &mut active, &mut runner);
    let started = Instant::now();
    let (out, _) = death_recovery_tick(started, &mut snap, &mut active, &mut runner);
    record_sent_packet(&out[0], &mut snap);
    let (out, _) = death_recovery_tick(
        started + Duration::from_millis(2001),
        &mut snap,
        &mut active,
        &mut runner,
    );
    record_sent_packet(&out[0], &mut snap);
    deliver(
        &Message::empty(-16),
        &mut snap,
        &config,
        &mut active,
        &mut runner,
    );
    assert!(run_auto_tick(10000, &mut snap, &mut active, &mut runner).is_empty());
    assert!(
        !death_recovery_tick(
            started + Duration::from_secs(3),
            &mut snap,
            &mut active,
            &mut runner
        )
        .1
    );
    snap.death_recovery.note_map(22);
    snap.map_id = 22;
    death_recovery_tick(
        started + Duration::from_secs(3),
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert!(!snap.death_recovery.is_blocking());
    // No VIP at home: keep the run and expose an explicit retry, without spam.
    assert!(run_auto_tick(500_000, &mut snap, &mut active, &mut runner).is_empty());
    assert!(
        matches!(&snap.auto_status, AutoRunStatus::Paused { reason, .. } if reason.contains("194"))
    );
    assert!(snap.travel_retry_available);
    assert!(runner.is_some());
    assert_eq!(active, AutoKind::AutoMuaNhieu);
}

#[test]
fn manual_commands_start_timer_after_send_and_stop_disconnect_and_disable_cancel_correctly() {
    for command in [AccountCommand::ReviveOnSpot, AccountCommand::ReturnTown] {
        let (mut snap, mut config, mut endpoint, mut active, mut runner) =
            setup(AutoKind::AutoDungNhanh);
        snap.is_dead = true;
        let packets = handle_online_command(
            command,
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner,
        );
        assert!(
            !snap.death_recovery.is_blocking(),
            "constructing a packet must not start the clock"
        );
        record_sent_packet(&packets[0], &mut snap);
        assert!(snap.death_recovery.is_blocking());
        handle_online_command(
            AccountCommand::StopAuto("stop".into()),
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner,
        );
        assert!(runner.is_none());
        deliver(
            &Message::empty(-16),
            &mut snap,
            &config,
            &mut active,
            &mut runner,
        );
        snap.death_recovery.note_map(21);
        death_recovery_tick(Instant::now(), &mut snap, &mut active, &mut runner);
        assert!(run_auto_tick(10000, &mut snap, &mut active, &mut runner).is_empty());
        assert!(matches!(snap.auto_status, AutoRunStatus::Stopped { .. }));
        let mut keep = true;
        handle_offline_command(
            AccountCommand::Disconnect,
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner,
            &mut keep,
            &mut 0,
        );
        assert!(!keep);
        assert!(!snap.death_recovery.is_blocking());
    }
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::None);
    snap.settings.auto_recover_stuck_dead = false;
    snap.settings.auto_revive_on_dead = true;
    assert_eq!(
        deliver(&died(), &mut snap, &config, &mut active, &mut runner),
        [build_wake_up_from_dead()]
    );
    assert!(
        death_recovery_tick(Instant::now(), &mut snap, &mut active, &mut runner)
            .0
            .is_empty()
    );
}

#[test]
fn normal_unknown_hp_does_not_trigger_recovery_and_revive_success_resumes_existing_use_count() {
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::AutoDungNhanh);
    snap.bag.set_full_bag(vec![Some(nro_protocol::BagItem {
        index_ui: 0,
        template_id: 1581,
        quantity: 5,
        info: String::new(),
        content: String::new(),
        options: vec![],
    })]);
    assert_eq!(snap.hp, 0);
    assert!(
        death_recovery_tick(Instant::now(), &mut snap, &mut active, &mut runner)
            .0
            .is_empty()
    );
    assert_eq!(
        run_auto_tick(10, &mut snap, &mut active, &mut runner),
        [build_use_item(0, 1, 0, -1)]
    );
    deliver(&died(), &mut snap, &config, &mut active, &mut runner);
    let (out, _) = death_recovery_tick(Instant::now(), &mut snap, &mut active, &mut runner);
    record_sent_packet(&out[0], &mut snap);
    deliver(&hp(100), &mut snap, &config, &mut active, &mut runner);
    death_recovery_tick(Instant::now(), &mut snap, &mut active, &mut runner);
    assert!(run_auto_tick(10000, &mut snap, &mut active, &mut runner).is_empty());
    assert_eq!(
        run_auto_tick(11500, &mut snap, &mut active, &mut runner),
        [build_use_item(0, 1, 0, -1)]
    );
    assert!(
        matches!(&snap.auto_status, AutoRunStatus::Running { progress, .. } if progress.contains("Đã dùng: 2"))
    );
}

#[test]
fn san_boss_stuck_death_triggers_return_then_reconnect_and_resumes_after_login() {
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::AutoSanBoss);
    snap.settings.auto_recover_stuck_dead = false;
    snap.settings.auto_san_boss.return_home_on_dead = true;
    snap.settings.auto_san_boss.revive_in_place_on_dead = false;
    snap.bag.set_full_bag(vec![Some(nro_protocol::BagItem {
        index_ui: 0,
        template_id: 1296,
        quantity: 1,
        info: String::new(),
        content: String::new(),
        options: vec![],
    })]);

    deliver(&died(), &mut snap, &config, &mut active, &mut runner);
    let sent = Instant::now();
    let (packets, reconnect) = death_recovery_tick(sent, &mut snap, &mut active, &mut runner);
    assert_eq!(packets, [build_return_town_from_dead()]);
    assert!(!reconnect);
    record_sent_packet(&packets[0], &mut snap);
    assert!(matches!(snap.auto_status, AutoRunStatus::Paused { .. }));

    // After 5s stuck dead, worker forces reconnect while preserving AutoSanBoss
    let (_, reconnect) = death_recovery_tick(
        sent + Duration::from_millis(5001),
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert!(reconnect);
    assert_eq!(active, AutoKind::AutoSanBoss);
    assert!(runner.is_some());
    assert!(snap.death_recovery.waiting_login());
}

#[test]
fn trich_xuat_worker_resumes_capsule_zone_coords_and_handles_npc_say_packet_38() {
    let mut settings = ToolSettings::default();
    settings.auto_trich_xuat.use_saved_location = true;
    settings.auto_trich_xuat.saved_map_id = 5;
    settings.auto_trich_xuat.saved_map_name = "Đảo Kamê".into();
    settings.auto_trich_xuat.saved_zone_id = 7;
    settings.auto_trich_xuat.saved_x = 180;
    settings.auto_trich_xuat.saved_y = 336;

    let mut snap = AccountSnapshot::new(
        "tx".into(),
        "mock".into(),
        "tx".into(),
        "default_farm".into(),
        settings,
    );
    let config = super::tests::test_account();
    snap.connection = ConnectionStatus::Online;
    snap.char_id = 1;
    snap.map_id = 0; // Đang ở map khác sau reconnect
    snap.map_name = "Làng Aru".into();
    snap.zone_id = 1;
    snap.bag.set_full_bag(vec![
        Some(nro_protocol::BagItem {
            index_ui: 0,
            template_id: nro_protocol::ITEM_ID_CAPSULE_VIP,
            quantity: 1,
            info: String::new(),
            content: String::new(),
            options: vec![],
        }),
        None,
    ]);
    let mut active = AutoKind::AutoTrichXuat;
    let mut runner = AutoRunner::new(active, &snap.settings);

    // 1. Tick ở map 0 -> dùng Capsule VIP 194
    let out = run_auto_tick(100, &mut snap, &mut active, &mut runner);
    assert_eq!(out, [build_use_item(0, 1, 0, -1)]);

    // 2. Chọn Đảo Kamê từ gói -91
    let mut w_cap = MsgWriter::new();
    w_cap.write_i8(1).write_utf("Đảo Kamê").write_utf("Trái Đất");
    let cap_out = deliver(
        &Message::from_writer(-91, w_cap),
        &mut snap,
        &config,
        &mut active,
        &mut runner,
    );
    assert_eq!(cap_out, [build_capsule_select(0)]);

    // 3. Về map 5 khu 1 -> ổn định 1500ms -> gửi đổi khu 7
    snap.map_id = 5;
    snap.map_name = "Đảo Kamê".into();
    snap.zone_id = 1;
    snap.npcs = vec![nro_protocol::NpcEntry {
        index: 0,
        status: 0,
        x: 500,
        y: 336,
        template_id: 21,
        avatar: 0,
    }];
    runner.as_mut().unwrap().prepare_map_change(&auto_context(&snap));
    assert!(run_auto_tick(1000, &mut snap, &mut active, &mut runner).is_empty());
    let zone_out = run_auto_tick(2600, &mut snap, &mut active, &mut runner);
    assert_eq!(zone_out, [build_request_change_zone(7, -1)]);

    // 4. Vào khu 7 -> tự di chuyển về (180, 336) rồi tới gần NPC 21 và mở menu (33)
    snap.zone_id = 7;
    let move_open = run_auto_tick(2700, &mut snap, &mut active, &mut runner);
    assert!(move_open.iter().any(|m| m.cmd == -7));
    assert!(move_open.iter().any(|m| m.cmd == 33));

    // 5. Nhận menu chính -> menu xác nhận NPC ảo -> NpcSay packet 38 thành công
    let mut w_m1 = MsgWriter::new();
    w_m1.write_i16(21)
        .write_utf("Bà Hạt Mít")
        .write_u8(2)
        .write_utf("Trích xuất Tiên Thiên")
        .write_utf("Đóng");
    let c1 = deliver(
        &Message::from_writer(32, w_m1),
        &mut snap,
        &config,
        &mut active,
        &mut runner,
    );
    assert_eq!(c1.len(), 1);

    let mut w_m2 = MsgWriter::new();
    w_m2.write_i16(99)
        .write_utf("Cần: 100.000 linh khí + 1 Bình Ngưng Khí (có 50)\nLinh khí hiện tại: 150.000")
        .write_u8(2)
        .write_utf("Trích xuất")
        .write_utf("Từ chối");
    let c2 = deliver(
        &Message::from_writer(32, w_m2),
        &mut snap,
        &config,
        &mut active,
        &mut runner,
    );
    assert_eq!(c2.len(), 1);

    let mut w_say = MsgWriter::new();
    w_say
        .write_i16(99)
        .write_utf("Trích xuất thành công 1 viên Tiên Thiên Chi Khí!");
    let after_say = deliver(
        &Message::from_writer(38, w_say),
        &mut snap,
        &config,
        &mut active,
        &mut runner,
    );
    for pkt in &after_say {
        record_sent_packet(pkt, &mut snap);
    }
    assert_eq!(snap.trich_xuat_stats.extracts_done, 1);
    assert_eq!((snap.x, snap.y), (180, 336));
}

#[test]
fn hao_tai_trigger_and_disconnect_timer_stop_auto_and_keep_account_offline() {
    let (mut snap, _, _, mut active, mut runner) = setup(AutoKind::AutoSanBoss);
    snap.settings.disconnect_on_hao_tai = true;
    snap.settings.auto_disconnect_hours_enabled = true;
    snap.settings.auto_disconnect_minutes = 60;

    // 1. -25 InfoMe phát hiện "BOSS Hao Tài 3 vừa xuất hiện..."
    let mut w_info = MsgWriter::new();
    w_info.write_utf("BOSS Hao Tài 3 vừa xuất hiện tại Siêu thị");
    assert_eq!(
        detect_hao_tai_trigger(&Message::from_writer(-25, w_info), &snap).as_deref(),
        Some("Hao Tài 3")
    );

    // 2. -25 boss thường không kích hoạt ngắt kết nối
    let mut w_other = MsgWriter::new();
    w_other.write_utf("BOSS Fide Đại Đế vừa xuất hiện tại Đảo Kamê");
    assert_eq!(
        detect_hao_tai_trigger(&Message::from_writer(-25, w_other), &snap),
        None
    );

    // 3. -96 TopList có Hao Tài 12 còn sống kích hoạt ngắt kết nối
    let mut w_top = MsgWriter::new();
    w_top
        .write_i8(1)
        .write_utf("Boss")
        .write_i16(1)
        .write_i32(1)
        .write_i32(101)
        .write_i16(1)
        .write_i16(2)
        .write_i16(3)
        .write_i16(4)
        .write_utf("Hao Tài 12")
        .write_utf("HP: 500.000")
        .write_utf("Map Y");
    assert_eq!(
        detect_hao_tai_trigger(&Message::from_writer(-96, w_top), &snap).as_deref(),
        Some("Hao Tài 12")
    );

    // 4. Hết giờ hẹn -> trả về true và disconnect_account_permanently tắt Auto + Offline hẳn
    let mut deadline = Some(Instant::now() + Duration::from_secs(60));
    assert!(!disconnect_timer_expired(Instant::now(), &mut snap, &mut deadline));
    assert!(disconnect_timer_expired(
        Instant::now() + Duration::from_secs(61),
        &mut snap,
        &mut deadline
    ));

    let mut stay = true;
    let mut alive = true;
    disconnect_account_permanently(
        &mut snap,
        &mut active,
        &mut runner,
        &mut stay,
        &mut alive,
        "Hết giờ hẹn online",
    );
    assert!(!stay);
    assert!(!alive);
    assert_eq!(active, AutoKind::None);
    assert!(runner.is_none());
    assert_eq!(snap.connection, ConnectionStatus::Offline);
    assert!(snap.auto_disconnect_remaining_secs.is_none());
}

#[test]
fn sub_command_35_updates_target_char_type_pk_in_map() {
    let (mut snap, config, _, mut active, mut runner) = setup(AutoKind::AutoSanBoss);
    snap.map_chars.push(nro_protocol::MapCharEntry {
        char_id: -500,
        clan_id: -1,
        name: "Boss B".into(),
        hp: 100_000,
        hp_full: 100_000,
        x: 120,
        y: 220,
        type_pk: 0,
        is_dead: false,
        is_invisible: false,
    });
    let mut w = MsgWriter::new();
    w.write_i8(35).write_i32(-500).write_i8(5);
    deliver(&Message::from_writer(-30, w), &mut snap, &config, &mut active, &mut runner);
    assert_eq!(snap.map_chars[0].type_pk, 5);
}
