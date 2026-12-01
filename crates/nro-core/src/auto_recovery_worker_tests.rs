use super::*;

#[test]
fn coupon_failure_backoff_survives_automatic_restart_but_manual_stop_clears_it() {
    let (mut snap, mut config, mut endpoint) = fixture();
    snap.map_id = 5;
    snap.settings.auto_gop.coupon_refill_enabled = true;
    let mut active = AutoKind::None;
    let mut runner = None;
    handle_online_command(
        AccountCommand::StartAuto(AutoKind::AutoGop),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    run_auto_tick(0, &mut snap, &mut active, &mut runner);
    assert_eq!(runner.as_ref().unwrap().coupon_retry_after(), 60000);
    apply_auto_output(
        nro_autos::AutoTickOutput {
            stopped: true,
            status: AutoRunStatus::Stopped {
                kind: active,
                reason: "fixture stop".into(),
            },
            ..Default::default()
        },
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert_eq!(snap.coupon_refill_retry_at, 60000);
    let now = Instant::now();
    auto_recovery_tick(now, &mut snap, &mut active, &mut runner);
    auto_recovery_tick(
        now + Duration::from_secs(20),
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert_eq!(runner.as_ref().unwrap().coupon_retry_after(), 60000);
    handle_online_command(
        AccountCommand::StopAuto("manual".into()),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    assert_eq!(snap.coupon_refill_retry_at, 0);
}

fn fixture() -> (AccountSnapshot, AccountConfig, ServerEndpoint) {
    let config = AccountConfig {
        id: "test".into(),
        server: "mock".into(),
        username: "fixture".into(),
        password: "synthetic-only".into(),
        preset: "default_farm".into(),
        auto_connect: false,
        overrides: None,
    };
    let endpoint = ServerEndpoint {
        host: "127.0.0.1".into(),
        port: 1,
    };
    let mut snap = AccountSnapshot::new(
        config.id.clone(),
        config.server.clone(),
        config.username.clone(),
        config.preset.clone(),
        Default::default(),
    );
    snap.connection = ConnectionStatus::Online;
    snap.char_id = 1;
    snap.map_name = "fixture".into();
    (snap, config, endpoint)
}

#[test]
fn self_stop_restarts_twice_then_reconnects_with_new_runner_and_manual_stop_cancels() {
    let (mut snap, mut config, mut endpoint) = fixture();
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
    let mut now = Instant::now();
    for reconnect in [false, false, true] {
        let output = nro_autos::AutoTickOutput {
            stopped: true,
            packets: vec![],
            log: None,
            status: AutoRunStatus::Stopped {
                kind: active,
                reason: "Completed batch quota".into(),
            },
            ..Default::default()
        };
        apply_auto_output(output, &mut snap, &mut active, &mut runner);
        assert!(runner.is_none());
        assert!(!auto_recovery_tick(
            now,
            &mut snap,
            &mut active,
            &mut runner
        ));
        now += Duration::from_secs(20);
        assert_eq!(
            auto_recovery_tick(now, &mut snap, &mut active, &mut runner),
            reconnect
        );
        assert_eq!(active, AutoKind::AutoMuaNhieu);
        assert!(runner.is_some());
        assert!(matches!(snap.auto_status, AutoRunStatus::Paused { .. }));
    }
    handle_online_command(
        AccountCommand::StopAuto("manual".into()),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    assert!(!auto_recovery_tick(
        now,
        &mut snap,
        &mut active,
        &mut runner
    ));
    assert!(!auto_recovery_tick(
        now + Duration::from_secs(60),
        &mut snap,
        &mut active,
        &mut runner
    ));
    assert!(runner.is_none());
}

#[test]
fn disconnect_cancels_pending_restart_and_death_pauses_timer() {
    let (mut snap, mut config, mut endpoint) = fixture();
    let mut active = AutoKind::None;
    let mut runner = None;
    handle_online_command(
        AccountCommand::StartAuto(AutoKind::AutoGop),
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
    );
    snap.auto_status = AutoRunStatus::Stopped {
        kind: active,
        reason: "fixture".into(),
    };
    let now = Instant::now();
    auto_recovery_tick(now, &mut snap, &mut active, &mut runner);
    snap.is_dead = true;
    assert!(!auto_recovery_tick(
        now + Duration::from_secs(60),
        &mut snap,
        &mut active,
        &mut runner
    ));
    let mut connected = true;
    let mut attempts = 0;
    handle_offline_command(
        AccountCommand::Disconnect,
        &mut snap,
        &mut config,
        &mut endpoint,
        &mut active,
        &mut runner,
        &mut connected,
        &mut attempts,
    );
    snap.is_dead = false;
    snap.connection = ConnectionStatus::Online;
    auto_recovery_tick(
        now + Duration::from_secs(61),
        &mut snap,
        &mut active,
        &mut runner,
    );
    assert!(!auto_recovery_tick(
        now + Duration::from_secs(100),
        &mut snap,
        &mut active,
        &mut runner
    ));
    assert!(runner.is_none());
    assert!(!connected);
}
