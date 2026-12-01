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
