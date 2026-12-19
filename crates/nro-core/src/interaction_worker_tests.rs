use super::*;
use nro_protocol::{
    build_buy_item, build_chat, build_client_input, build_confirm_menu, ClientInputPacket,
    MsgWriter, NpcMenuPacket,
};

fn setup() -> (AccountSnapshot, AccountConfig, ServerEndpoint) {
    let config = AccountConfig {
        id: "test".into(),
        server: "mock".into(),
        username: "test".into(),
        password: "test_only".into(),
        preset: "default_farm".into(),
        auto_connect: false,
        overrides: None,
    };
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
    snap.map_id = 5;
    snap.map_name = "Kame".into();
    snap.settings.auto_mua_nhieu.target_item_id = 1581;
    snap.settings.auto_mua_nhieu.target_batches = 1;
    (snap, config, endpoint)
}

#[test]
fn worker_purchase_dispatches_input_once_stops_and_retains_server_bag() {
    let (mut snap, mut config, mut endpoint) = setup();
    let mut active = AutoKind::None;
    let mut runner = None;
    let mut cipher = SessionCipher::new();
    let mut retries = 0;
    handle_online_command(
        AccountCommand::StartAutoTracked { kind: AutoKind::AutoMuaNhieu, generation: 19 },
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    assert_eq!(
        run_auto_tick(1000, &mut snap, &mut active, &mut runner),
        [build_chat("muanhieu")]
    );
    assert!(snap.bulk_buy_enabled);
    assert_eq!(
        run_auto_tick(1350, &mut snap, &mut active, &mut runner),
        [build_buy_item(3, 1581, 0)]
    );
    let mut w = MsgWriter::new();
    w.write_utf("Nhập số lượng")
        .write_u8(1)
        .write_utf("Số lượng")
        .write_i8(0);
    let msg = Message::from_writer(-125, w);
    assert_eq!(
        handle_server_message(
            &msg,
            &mut cipher,
            &config,
            &mut snap,
            &mut active,
            &mut runner,
            &mut retries
        ),
        [build_client_input(&["1000"])]
    );
    assert_eq!(active, AutoKind::None);
    assert!(runner.is_none());
    assert_eq!(snap.auto_restart_generation, 19);
    assert_eq!(snap.auto_restart_record, None);
    assert!(snap.client_input.is_none());
    assert_eq!(snap.bag.ruong_hong_ngoc_count(), 0);
    assert!(handle_server_message(
        &msg,
        &mut cipher,
        &config,
        &mut snap,
        &mut active,
        &mut runner,
        &mut retries
    )
    .is_empty());
}

#[test]
fn worker_manual_interactions_validate_revision_and_reject_double_clicks_or_active_auto() {
    let (mut snap, mut config, mut endpoint) = setup();
    let mut active = AutoKind::None;
    let mut runner = None;
    snap.npc_menu = Some(NpcMenuPacket {
        npc_id: 66,
        say: "".into(),
        options: vec!["Đổi điểm".into()],
    });
    snap.interaction_revision = 8;
    let old = AccountCommand::ConfirmNpcMenu {
        npc_id: 66,
        option: 0,
        revision: 7,
    };
    assert!(handle_online_command(
        old,
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner
    )
    .is_empty());
    let valid = AccountCommand::ConfirmNpcMenu {
        npc_id: 66,
        option: 0,
        revision: 8,
    };
    assert_eq!(
        handle_online_command(
            valid.clone(),
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner
        ),
        [build_confirm_menu(66, 0)]
    );
    assert!(handle_online_command(
        valid,
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner
    )
    .is_empty());
    snap.client_input = Some(ClientInputPacket {
        title: "Số lượng".into(),
        field_names: vec!["Số lượng".into()],
    });
    let revision = snap.interaction_revision;
    let submit = AccountCommand::SubmitClientInput {
        values: vec!["1".into()],
        revision,
    };
    active = AutoKind::AutoMuaNhieu;
    assert!(handle_online_command(
        submit.clone(),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner
    )
    .is_empty());
    active = AutoKind::None;
    assert_eq!(
        handle_online_command(
            submit.clone(),
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner
        ),
        [build_client_input(&["1"])]
    );
    assert!(handle_online_command(
        submit,
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner
    )
    .is_empty());
}

#[test]
fn stop_auto_prevents_old_quantity_form_from_triggering_packets() {
    let (mut snap, mut config, mut endpoint) = setup();
    let mut active = AutoKind::None;
    let mut runner = None;
    handle_online_command(
        AccountCommand::StartAuto(AutoKind::AutoMuaNhieu),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    run_auto_tick(1000, &mut snap, &mut active, &mut runner);
    run_auto_tick(1350, &mut snap, &mut active, &mut runner);
    handle_online_command(
        AccountCommand::StopAuto("stop".into()),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    let mut w = MsgWriter::new();
    w.write_utf("Số lượng")
        .write_u8(1)
        .write_utf("Số lượng")
        .write_i8(0);
    assert!(handle_server_message(
        &Message::from_writer(-125, w),
        &mut SessionCipher::new(),
        &config,
        &mut snap,
        &mut active,
        &mut runner,
        &mut 0
    )
    .is_empty());
    assert_eq!(active, AutoKind::None);
}

#[test]
fn applying_settings_cannot_retarget_an_already_pending_purchase() {
    let (mut snap, mut config, mut endpoint) = setup();
    let mut active = AutoKind::None;
    let mut runner = None;
    handle_online_command(
        AccountCommand::StartAuto(AutoKind::AutoMuaNhieu),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    run_auto_tick(1000, &mut snap, &mut active, &mut runner);
    let mut next = snap.settings.clone();
    next.auto_mua_nhieu.target_item_id = 459;
    next.auto_mua_nhieu.batch_quantity = 9;
    handle_online_command(
        AccountCommand::UpdateSettings {
            settings: next,
            preset_name: None,
        },
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    assert_eq!(
        run_auto_tick(1350, &mut snap, &mut active, &mut runner),
        [build_buy_item(3, 1581, 0)]
    );
}

#[test]
fn ui_menu_requires_focused_npc_and_malformed_menu_clears_stale_choice() {
    let (mut snap, config, _) = setup();
    let mut runner = None;
    let mut active = AutoKind::None;
    let mut w = MsgWriter::new();
    w.write_utf("Đổi điểm");
    let msg = Message::from_writer(33, w);
    handle_server_message(
        &msg,
        &mut SessionCipher::new(),
        &config,
        &mut snap,
        &mut active,
        &mut runner,
        &mut 0,
    );
    assert!(snap.npc_menu.is_none());
    snap.focused_npc = Some(66);
    handle_server_message(
        &msg,
        &mut SessionCipher::new(),
        &config,
        &mut snap,
        &mut active,
        &mut runner,
        &mut 0,
    );
    assert_eq!(snap.npc_menu.as_ref().unwrap().npc_id, 66);
    handle_server_message(
        &Message::new(32, vec![0]),
        &mut SessionCipher::new(),
        &config,
        &mut snap,
        &mut active,
        &mut runner,
        &mut 0,
    );
    assert!(snap.npc_menu.is_none());
}

#[tokio::test]
async fn interrupted_auto_stops_when_auto_reconnect_is_disabled() {
    let (mut snap, mut config, mut endpoint) = setup();
    snap.settings.auto_reconnect = false;
    let mut active = AutoKind::AutoMuaNhieu;
    let mut runner = AutoRunner::new(active, &snap.settings);
    let mut keep = true;
    let mut retries = 0;
    let mut auto_cycle = false;
    let (state_tx, _rx) = watch::channel(snap.clone());
    let (_cmd, mut cmd_rx) = mpsc::unbounded_channel();
    assert!(
        schedule_reconnect(
            &mut snap,
            &mut keep,
            &mut retries,
            &mut auto_cycle,
            &state_tx,
            &mut cmd_rx,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner
        )
        .await
    );
    assert_eq!(active, AutoKind::None);
    assert!(runner.is_none());
    assert!(!keep);
    assert!(matches!(
        snap.auto_status,
        AutoRunStatus::Stopped {
            kind: AutoKind::AutoMuaNhieu,
            ..
        }
    ));
}

#[tokio::test(start_paused = true)]
async fn reconnect_retains_each_implemented_auto_and_stop_or_disconnect_cancels_resume() {
    for kind in [
        AutoKind::AutoDungNhanh,
        AutoKind::AutoMuaNhieu,
        AutoKind::NpcMenuHelper,
        AutoKind::AutoGop,
    ] {
        for action in [
            None,
            Some(AccountCommand::StopAuto("stop".into())),
            Some(AccountCommand::Disconnect),
        ] {
            let (mut snap, mut config, mut endpoint) = setup();
            snap.focused_npc = Some(56);
            let mut active = kind;
            let mut runner = AutoRunner::new(kind, &snap.settings);
            let mut keep = true;
            let mut retries = 0;
            let mut auto_cycle = false;
            let (state_tx, _rx) = watch::channel(snap.clone());
            let (cmd, mut cmd_rx) = mpsc::unbounded_channel();
            if let Some(action) = action.clone() {
                cmd.send(action).unwrap();
            }
            assert!(
                schedule_reconnect(
                    &mut snap,
                    &mut keep,
                    &mut retries,
                    &mut auto_cycle,
                    &state_tx,
                    &mut cmd_rx,
                    &mut config,
                    &mut endpoint,
                    &mut active,
                    &mut runner
                )
                .await
            );
            if action.is_none() {
                assert_eq!(active, kind);
                assert!(runner.is_some());
                assert!(keep);
                assert!(
                    matches!(snap.auto_status,AutoRunStatus::Paused { kind: k, .. } if k == kind)
                );
                assert!(snap.npc_menu.is_none());
                assert!(snap.client_input.is_none());
            } else {
                assert_eq!(active, AutoKind::None);
                assert!(runner.is_none());
                snap.connection = ConnectionStatus::Online;
                assert!(run_auto_tick(10000, &mut snap, &mut active, &mut runner).is_empty());
                if matches!(action, Some(AccountCommand::Disconnect)) {
                    assert!(!keep);
                }
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn retry_exhaustion_retains_auto_resume_and_completed_auto_is_not_restarted() {
    let (mut snap, mut config, mut endpoint) = setup();
    snap.settings.max_reconnect_retries = 1;
    let mut active = AutoKind::AutoMuaNhieu;
    let mut runner = AutoRunner::new(active, &snap.settings);
    let mut keep = true;
    let mut retries = 1;
    let mut auto_cycle = false;
    let (state_tx, _rx) = watch::channel(snap.clone());
    let (_cmd, mut cmd_rx) = mpsc::unbounded_channel();
    schedule_reconnect(
        &mut snap,
        &mut keep,
        &mut retries,
        &mut auto_cycle,
        &state_tx,
        &mut cmd_rx,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    )
    .await;
    assert!(keep);
    assert_eq!(active, AutoKind::AutoMuaNhieu);
    assert!(runner.is_some());
    assert_eq!(retries, 1);
    // A completed auto has no runner, and must stay completed through retries.
    active = AutoKind::None;
    runner = None;
    retries = 0;
    snap.auto_status = AutoRunStatus::Stopped {
        kind: AutoKind::AutoMuaNhieu,
        reason: "Đã đủ đợt".into(),
    };
    schedule_reconnect(
        &mut snap,
        &mut keep,
        &mut retries,
        &mut auto_cycle,
        &state_tx,
        &mut cmd_rx,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    )
    .await;
    assert!(runner.is_none());
    assert!(matches!(snap.auto_status, AutoRunStatus::Stopped { .. }));
}

#[test]
fn fresh_positive_hp_clears_old_dead_flag_before_auto_resumes() {
    let (mut snap, config, _) = setup();
    snap.is_dead = true;
    let mut w = MsgWriter::new();
    for value in [100, 100, 10, 100, 100, 90, 80] {
        w.write_i32(value);
    }
    w.write_i8(7)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_i32(10)
        .write_i32(1)
        .write_i8(0)
        .write_i64(0);
    handle_server_message(
        &Message::from_writer(-42, w),
        &mut SessionCipher::new(),
        &config,
        &mut snap,
        &mut AutoKind::None,
        &mut None,
        &mut 0,
    );
    assert!(!snap.is_dead);
    assert_eq!(snap.hp, 90);
}

#[test]
fn tracked_restore_never_replays_purchase_or_configured_item_timers() {
    let (mut snap, mut config, mut endpoint) = setup();
    let mut active = AutoKind::None;
    let mut runner = None;
    for (generation, kind) in [(7, AutoKind::AutoMuaNhieu), (8, AutoKind::AutoFarmQuai)] {
        snap.settings.auto_farm_quai.item_auto_enabled = true;
        assert!(handle_online_command(
            AccountCommand::RestoreAutoTracked { kind, review: false, generation },
            &mut snap, &mut config, &mut endpoint, &mut active, &mut runner,
        ).is_empty());
        assert_eq!(snap.auto_restart_generation, generation);
        assert_eq!(snap.auto_restart_record, Some(kind));
        assert_eq!(snap.active_auto_kind(), AutoKind::None);
        assert!(matches!(&snap.auto_status, AutoRunStatus::Stopped { reason, .. } if reason.contains("Chờ đối soát")));
        assert!(run_auto_tick(1000, &mut snap, &mut active, &mut runner).is_empty());
    }
}

#[test]
fn tracked_farm_restore_reconnects_offline_and_honors_saved_review() {
    let (mut snap, mut config, mut endpoint) = setup();
    snap.connection = ConnectionStatus::Offline;
    let (mut active, mut runner, mut connect, mut retries) = (AutoKind::None, None, false, 3);
    let store = RongThanStore::default();
    handle_offline_command_with_store(
        AccountCommand::RestoreAutoTracked { kind: AutoKind::AutoFarmQuai, review: true, generation: 7 },
        &mut snap, &mut config, &mut endpoint, &mut active, &mut runner, &mut connect, &mut retries, &store,
    );
    assert!(!connect);
    assert!(runner.is_none());
    handle_offline_command_with_store(
        AccountCommand::RestoreAutoTracked { kind: AutoKind::AutoFarmQuai, review: false, generation: 8 },
        &mut snap, &mut config, &mut endpoint, &mut active, &mut runner, &mut connect, &mut retries, &store,
    );
    assert!(connect);
    assert_eq!(retries, 0);
    assert_eq!(active, AutoKind::AutoFarmQuai);
    assert!(runner.is_some());
    assert_eq!(snap.auto_restart_generation, 8);
}
