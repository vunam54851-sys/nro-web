use super::*;

type Scheduled = (bool, AccountSnapshot, bool, u32, AutoKind, bool);

fn start_wait(
    retries: u32,
    kind: AutoKind,
    settings: ToolSettings,
) -> (
    mpsc::UnboundedSender<AccountCommand>,
    watch::Receiver<AccountSnapshot>,
    tokio::task::JoinHandle<Scheduled>,
) {
    let mut config = super::tests::test_account();
    let mut endpoint = ServerEndpoint {
        host: "127.0.0.1".into(),
        port: 1,
    };
    let mut snap = AccountSnapshot::new(
        "test".into(),
        "mock".into(),
        "test_user".into(),
        "default_farm".into(),
        settings,
    );
    let (cmd, mut cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, state_rx) = watch::channel(snap.clone());
    let task = tokio::spawn(async move {
        let mut active = kind;
        let mut runner = AutoRunner::new(kind, &snap.settings);
        let mut keep = true;
        let mut retries = retries;
        let result = schedule_reconnect(
            &mut snap,
            &mut keep,
            &mut retries,
            &state_tx,
            &mut cmd_rx,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner,
        )
        .await;
        (result, snap, keep, retries, active, runner.is_some())
    });
    (cmd, state_rx, task)
}

async fn waiting(rx: &mut watch::Receiver<AccountSnapshot>, seconds: u64) {
    loop {
        if rx.borrow().connection
            == (ConnectionStatus::ReconnectWaiting {
                remaining_secs: seconds,
            })
        {
            return;
        }
        rx.changed().await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn cooldown_counts_down_full_five_minutes_keeps_auto_and_restarts_at_one() {
    let (_cmd, mut state, task) = start_wait(20, AutoKind::AutoMuaNhieu, ToolSettings::default());
    waiting(&mut state, 300).await;
    assert!(matches!(
        state.borrow().auto_status,
        AutoRunStatus::Paused {
            kind: AutoKind::AutoMuaNhieu,
            ..
        }
    ));
    tokio::time::advance(Duration::from_secs(1)).await;
    waiting(&mut state, 299).await;
    tokio::time::advance(Duration::from_secs(298)).await;
    waiting(&mut state, 1).await;
    assert!(!task.is_finished());
    tokio::time::advance(Duration::from_secs(1)).await;
    let (result, snap, keep, retries, active, runner) = task.await.unwrap();
    assert!(result && keep && runner);
    assert_eq!(active, AutoKind::AutoMuaNhieu);
    assert_eq!(retries, 1);
    assert_eq!(
        snap.connection,
        ConnectionStatus::Reconnecting {
            attempt: 1,
            max: 20
        }
    );
}

#[tokio::test(start_paused = true)]
async fn repeated_rounds_use_configured_limit_and_wait_without_extra_attempt_or_overflow() {
    for limit in [1, 3, 20] {
        let mut settings = ToolSettings::default();
        settings.max_reconnect_retries = limit;
        settings.reconnect_wait_minutes = 2;
        let (cmd, mut state, task) = start_wait(0, AutoKind::None, settings);
        // The first retry still uses the short 3s delay.
        state.changed().await.unwrap();
        let (ok, mut snap, mut keep, mut retries, mut active, _) = task.await.unwrap();
        assert!(ok && keep);
        assert_eq!(retries, 1);
        let mut runner = None;
        let mut config = super::tests::test_account();
        let mut endpoint = ServerEndpoint {
            host: "127.0.0.1".into(),
            port: 1,
        };
        let (tx, _rx) = watch::channel(snap.clone());
        let (_more_cmd, mut rx) = mpsc::unbounded_channel();
        for _round in 0..3 {
            for attempt in 2..=limit {
                let started = Instant::now();
                assert!(
                    schedule_reconnect(
                        &mut snap,
                        &mut keep,
                        &mut retries,
                        &tx,
                        &mut rx,
                        &mut config,
                        &mut endpoint,
                        &mut active,
                        &mut runner
                    )
                    .await
                );
                assert_eq!(retries, attempt);
                assert_eq!(Instant::now() - started, Duration::from_secs(3));
            }
            let started = Instant::now();
            assert!(
                schedule_reconnect(
                    &mut snap,
                    &mut keep,
                    &mut retries,
                    &tx,
                    &mut rx,
                    &mut config,
                    &mut endpoint,
                    &mut active,
                    &mut runner
                )
                .await
            );
            assert_eq!(Instant::now() - started, Duration::from_secs(120));
            assert!(keep);
            assert_eq!(retries, 1);
        }
        drop(cmd);
    }
    let (_cmd, _state, task) = start_wait(u32::MAX, AutoKind::None, ToolSettings::default());
    assert_eq!(task.await.unwrap().3, 1);
}

#[tokio::test(start_paused = true)]
async fn connect_skips_both_short_delay_and_cooldown_resets_counter_keeps_auto() {
    for retries in [0, 20] {
        let (cmd, mut state, task) =
            start_wait(retries, AutoKind::AutoGop, ToolSettings::default());
        state.changed().await.unwrap();
        let started = Instant::now();
        cmd.send(AccountCommand::Connect).unwrap();
        let (result, snap, keep, retries, active, runner) = task.await.unwrap();
        assert_eq!(Instant::now(), started);
        assert!(result && keep && runner);
        assert_eq!(active, AutoKind::AutoGop);
        assert_eq!(retries, 0);
        assert_eq!(snap.connection, ConnectionStatus::Connecting);
    }
}

#[tokio::test(start_paused = true)]
async fn disconnect_disable_shutdown_and_deleted_account_interrupt_cooldown() {
    for action in 0..4 {
        let (cmd, mut state, task) = start_wait(20, AutoKind::AutoGop, ToolSettings::default());
        waiting(&mut state, 300).await;
        let started = Instant::now();
        match action {
            0 => cmd.send(AccountCommand::Disconnect).unwrap(),
            1 => {
                let mut settings = ToolSettings::default();
                settings.auto_reconnect = false;
                cmd.send(AccountCommand::UpdateSettings {
                    settings,
                    preset_name: None,
                })
                .unwrap();
            }
            2 => cmd.send(AccountCommand::Shutdown).unwrap(),
            _ => drop(cmd),
        }
        let (result, snap, keep, _, active, runner) = task.await.unwrap();
        assert_eq!(Instant::now(), started);
        if action < 2 {
            assert!(result);
            assert!(!keep && !runner);
            assert_eq!(active, AutoKind::None);
            assert_eq!(snap.connection, ConnectionStatus::Offline);
        } else {
            assert!(!result);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn stop_auto_during_cooldown_keeps_reconnect_but_never_restarts_completed_auto() {
    let (cmd, mut state, task) = start_wait(20, AutoKind::AutoMuaNhieu, ToolSettings::default());
    waiting(&mut state, 300).await;
    cmd.send(AccountCommand::StopAuto("Người dùng dừng".into()))
        .unwrap();
    let (_, snap, keep, retries, active, runner) = task.await.unwrap();
    assert!(keep);
    assert_eq!(retries, 1);
    assert_eq!(active, AutoKind::None);
    assert!(!runner);
    assert!(matches!(snap.auto_status, AutoRunStatus::Stopped { .. }));
}

#[tokio::test(start_paused = true)]
async fn changed_wait_uses_elapsed_time_and_invalid_minutes_are_bounded() {
    let (cmd, mut state, task) = start_wait(20, AutoKind::None, ToolSettings::default());
    waiting(&mut state, 300).await;
    tokio::time::advance(Duration::from_secs(30)).await;
    waiting(&mut state, 270).await;
    let mut settings = ToolSettings::default();
    settings.reconnect_wait_minutes = 1;
    cmd.send(AccountCommand::UpdateSettings {
        settings,
        preset_name: None,
    })
    .unwrap();
    waiting(&mut state, 30).await;
    tokio::time::advance(Duration::from_secs(29)).await;
    waiting(&mut state, 1).await;
    assert!(!task.is_finished());
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(task.await.unwrap().3, 1);
    for (minutes, expected_seconds) in [(0, 60), (u32::MAX, 86400)] {
        let mut settings = ToolSettings::default();
        settings.reconnect_wait_minutes = minutes;
        let (cmd, mut state, task) = start_wait(20, AutoKind::None, settings);
        waiting(&mut state, expected_seconds).await;
        cmd.send(AccountCommand::Disconnect).unwrap();
        assert!(!task.await.unwrap().2);
    }
}

#[test]
fn temporary_server_dialogs_retry_but_bad_password_locked_and_unknown_dialogs_stop() {
    for text in [
        "Server đang bảo trì",
        "Máy chủ quá tải",
        "Server full",
        "Maintenance",
    ] {
        assert!(retryable_login_dialog(text), "{text}");
    }
    for text in [
        "Sai mật khẩu",
        "Tài khoản bị khóa",
        "Thông tin tài khoản không chính xác",
        "Tài khoản bị khóa trong lúc bảo trì",
        "Invalid password; server busy",
        "Lỗi khác",
    ] {
        assert!(!retryable_login_dialog(text), "{text}");
    }
}
