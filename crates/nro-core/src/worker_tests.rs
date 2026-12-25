use super::*;
use nro_protocol::{is_big_command, MsgWriter};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

#[path = "capsule_worker_tests.rs"]
mod capsule_tests;

#[tokio::test]
async fn inventory_display_revision_keeps_trade_ack_independent() {
    let (mut server, _cmd, mut state, task, _) = start_worker(ToolSettings::default()).await;
    let mut cipher = mock_login(&mut server).await;
    server.write_all(&server_frame(&character(), &mut cipher)).await.unwrap();
    let _ = next_client_frame(&mut server, &mut cipher).await;
    wait_snapshot(&mut state, |s| s.bag_view_seq == 1).await;
    assert_eq!(state.borrow().bag_seq, 0);

    let mut full = MsgWriter::new();
    full.write_i8(0).write_u8(1).write_i16(459).write_i32(2)
        .write_utf("").write_utf("").write_u8(0);
    let mut quantity = MsgWriter::new();
    quantity.write_i8(2).write_u8(0).write_i32(1);
    for (msg, revision, ack, count) in [
        (Message::from_writer(-36, full), 2, 1, 2),
        (Message::from_writer(-36, quantity), 3, 2, 1),
        (Message::new(-18, vec![0]), 4, 2, 0),
    ] {
        server.write_all(&server_frame(&msg, &mut cipher)).await.unwrap();
        wait_snapshot(&mut state, |s| s.bag_view_seq == revision).await;
        let snap = state.borrow();
        assert_eq!(snap.bag.count_item(459), count);
        assert_eq!(snap.bag_seq, ack);
        let json = serde_json::to_value(&*snap).unwrap();
        assert_eq!(json["bag_view_seq"], revision);
        assert!(json.get("bag_seq").is_none());
    }
    task.abort();
}

#[tokio::test]
async fn tcp_coupon_refill_waits_for_real_bag_then_starts_gop_shop() {
    use nro_protocol::{build_buy_item, build_client_input, build_confirm_menu, build_open_menu};
    let mut settings = ToolSettings::default();
    settings.auto_gop.coupon_refill_enabled = true;
    settings.auto_gop.coupon_target = 1000;
    settings.auto_gop.run_tab = 2;
    let (mut server, cmd, mut state, task, _) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    let mut santa = map_with_shop_npc();
    let npc_at = santa.data.len() - 3;
    santa.data[npc_at] = 39;
    assert_eq!(parse_map_info(&santa).unwrap().npcs[0].template_id, 39);
    for message in [character(), santa] {
        server
            .write_all(&server_frame(&message, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut server, &mut cipher).await;
    }
    let mut bag = MsgWriter::new();
    bag.write_i8(0).write_u8(0);
    server
        .write_all(&server_frame(&Message::from_writer(-36, bag), &mut cipher))
        .await
        .unwrap();
    wait_snapshot(&mut state, |s| s.bag.count_item(459) == 0).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoGop))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_chat("muanhieu")
    );
    let mut ack = MsgWriter::new();
    ack.write_utf("Bật auto mua số lượng lớn");
    server
        .write_all(&server_frame(&Message::from_writer(-25, ack), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_open_menu(39)
    );
    let mut menu = MsgWriter::new();
    menu.write_i16(39)
        .write_utf("Santa")
        .write_u8(2)
        .write_utf("Khác")
        .write_utf("Tiệm hồng ngọc");
    server
        .write_all(&server_frame(&Message::from_writer(32, menu), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_confirm_menu(39, 1)
    );
    let mut shop = MsgWriter::new();
    shop.write_i8(3)
        .write_u8(1)
        .write_utf("Quy đổi")
        .write_u8(1)
        .write_i16(459)
        .write_i16(1581)
        .write_i32(1)
        .write_u8(0)
        .write_i8(0)
        .write_i8(0);
    server
        .write_all(&server_frame(&Message::from_writer(-44, shop), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_buy_item(3, 459, 0)
    );
    server
        .write_all(&server_frame(&quantity_form(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_client_input(&["1000"])
    );
    assert_eq!(state.borrow().bag.count_item(459), 0);
    server
        .write_all(&server_frame(&quantity_form(), &mut cipher))
        .await
        .unwrap();
    assert!(timeout(Duration::from_millis(150), server.read_u8())
        .await
        .is_err());
    server
        .write_all(&server_frame(&map_with_shop_npc(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_load_map()
    );
    let mut bag = MsgWriter::new();
    bag.write_i8(0)
        .write_u8(1)
        .write_i16(459)
        .write_i32(1000)
        .write_utf("")
        .write_utf("")
        .write_u8(0);
    server
        .write_all(&server_frame(&Message::from_writer(-36, bag), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_open_menu(56)
    );
    wait_snapshot(&mut state, |s| s.bag.count_item(459) == 1000).await;
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn tcp_self_stop_retries_twice_then_reconnects_and_resumes_after_fresh_login() {
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.item_ids.clear();
    settings.auto_reconnect = false;
    let (mut server, cmd, mut state, task, listener) = start_worker(settings.clone()).await;
    let mut cipher = mock_login(&mut server).await;
    for message in [character(), map()] {
        server
            .write_all(&server_frame(&message, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut server, &mut cipher).await;
    }
    wait_snapshot(&mut state, |s| s.connection.is_online()).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    wait_snapshot(&mut state, |s| s.auto_restart_remaining_secs.is_some()).await;
    for expected in 1..=2 {
        tokio::time::pause();
        tokio::time::advance(Duration::from_millis(20100)).await;
        tokio::time::resume();
        wait_snapshot(&mut state, |s| {
            s.auto_restart_attempts == expected && s.auto_restart_remaining_secs.is_some()
        })
        .await;
    }
    // The reconnect creates a new run using the currently saved settings.
    settings.auto_dung_nhanh.item_ids = vec![1581];
    cmd.send(AccountCommand::UpdateSettings {
        settings,
        preset_name: None,
    })
    .unwrap();
    wait_snapshot(&mut state, |s| {
        s.settings.auto_dung_nhanh.item_ids == [1581]
    })
    .await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_millis(20100)).await;
    tokio::time::resume();
    let reconnect_started = Instant::now();
    wait_snapshot(&mut state, |s| {
        s.connection == ConnectionStatus::Reconnecting { attempt: 1, max: 5 }
    })
    .await;
    let (mut fresh, _) = timeout(Duration::from_secs(7), listener.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(reconnect_started.elapsed() >= Duration::from_millis(4800));
    let mut header = [0; 3];
    fresh.read_exact(&mut header).await.unwrap();
    assert_eq!(header, [229, 0, 0]);
    let mut fresh_cipher = mock_login(&mut fresh).await;
    assert!(timeout(Duration::from_millis(150), fresh.read_u8())
        .await
        .is_err());
    for message in [character(), map()] {
        fresh
            .write_all(&server_frame(&message, &mut fresh_cipher))
            .await
            .unwrap();
        next_client_frame(&mut fresh, &mut fresh_cipher).await;
    }
    assert_eq!(
        next_client_frame(&mut fresh, &mut fresh_cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    cmd.send(AccountCommand::StopAuto("manual".into())).unwrap();
    wait_snapshot(
        &mut state,
        |s| matches!(&s.auto_status, AutoRunStatus::Stopped { reason, .. } if reason == "manual"),
    )
    .await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(65)).await;
    tokio::time::resume();
    assert!(timeout(Duration::from_millis(150), fresh.read_u8())
        .await
        .is_err());
    assert!(timeout(Duration::from_millis(150), listener.accept())
        .await
        .is_err());
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn tcp_discard_requires_server_request_and_stop_cancels_confirmation() {
    let mut settings = ToolSettings::default();
    settings.auto_discard.enabled = true;
    settings.auto_dung_nhanh.item_ids = vec![1581];
    let (mut server, cmd, mut state, task, _) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for message in [character(), map()] {
        server
            .write_all(&server_frame(&message, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut server, &mut cipher).await;
    }
    let mut bag = MsgWriter::new();
    bag.write_i8(0)
        .write_u8(1)
        .write_i16(1436)
        .write_i32(99)
        .write_utf("")
        .write_utf("")
        .write_u8(0);
    server
        .write_all(&server_frame(&Message::from_writer(-36, bag), &mut cipher))
        .await
        .unwrap();
    wait_snapshot(&mut state, |s| s.bag.count_item(1436) == 99).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(1, 1, 0, -1)
    );
    let mut confirmation = MsgWriter::new();
    confirmation
        .write_i8(1)
        .write_i8(1)
        .write_i8(0)
        .write_utf("Discard fixture");
    let request = Message::from_writer(-43, confirmation);
    server
        .write_all(&server_frame(&request, &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(2, 1, 0, -1)
    );
    assert_eq!(state.borrow().bag.count_item(1436), 99);
    cmd.send(AccountCommand::StopAuto("manual".into())).unwrap();
    wait_snapshot(
        &mut state,
        |s| matches!(&s.auto_status,AutoRunStatus::Stopped {reason,..} if reason=="manual"),
    )
    .await;
    server
        .write_all(&server_frame(&request, &mut cipher))
        .await
        .unwrap();
    assert!(timeout(Duration::from_millis(200), server.read_u8())
        .await
        .is_err());
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

pub(super) fn test_account() -> AccountConfig {
    AccountConfig {
        id: "test".into(),
        server: "mock".into(),
        username: "test_user".into(),
        password: "test_only".into(),
        preset: "default_farm".into(),
        auto_connect: true,
        overrides: None,
    }
}

#[tokio::test(start_paused = true)]
async fn action_timer_runs_at_five_ms_and_skips_stalled_ticks_without_burst() {
    let mut timer = auto_tick_timer();
    let started = Instant::now();
    timer.tick().await;
    timer.tick().await;
    assert_eq!(Instant::now() - started, Duration::from_millis(5));
    tokio::time::advance(Duration::from_secs(1)).await;
    timer.tick().await;
    let after_stall = Instant::now();
    timer.tick().await;
    assert_eq!(Instant::now() - after_stall, Duration::from_millis(5));
}

async fn start_worker(
    settings: ToolSettings,
) -> (
    TcpStream,
    mpsc::UnboundedSender<AccountCommand>,
    watch::Receiver<AccountSnapshot>,
    tokio::task::JoinHandle<()>,
    TcpListener,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = test_account();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, state_rx) = watch::channel(AccountSnapshot::new(
        config.id.clone(),
        config.server.clone(),
        config.username.clone(),
        config.preset.clone(),
        settings.clone(),
    ));
    let task = spawn_account_worker(
        config,
        ServerEndpoint {
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
        },
        settings,
        cmd_rx,
        state_tx,
    );
    let (mut server, _) = timeout(Duration::from_secs(3), listener.accept())
        .await
        .unwrap()
        .unwrap();
    server.set_nodelay(true).unwrap();
    let mut initial = [0; 3];
    server.read_exact(&mut initial).await.unwrap();
    assert_eq!(initial, [229, 0, 0]);
    (server, cmd_tx, state_rx, task, listener)
}

async fn wait_snapshot(
    rx: &mut watch::Receiver<AccountSnapshot>,
    predicate: impl Fn(&AccountSnapshot) -> bool,
) -> AccountSnapshot {
    timeout(Duration::from_secs(5), async {
        loop {
            let snap = rx.borrow().clone();
            if predicate(&snap) {
                return snap;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("worker did not reach expected state")
}

// The server uses 3-byte lengths for big commands, unlike client frames.
fn server_frame(msg: &Message, cipher: &mut SessionCipher) -> Vec<u8> {
    if !is_big_command(msg.cmd) {
        return encode_frame(msg, cipher);
    }
    let mut bytes = vec![cipher.write_key(msg.cmd as u8)];
    for shift in [0, 8, 16] {
        bytes.push(cipher.write_key((((msg.data.len() >> shift) & 255) as i32 - 128) as i8 as u8));
    }
    bytes.extend(msg.data.iter().map(|&b| cipher.write_key(b)));
    bytes
}

async fn fragment(server: &mut TcpStream, bytes: &[u8]) {
    // Command, partial header and partial payload all cross multiple 100ms ticks.
    let splits = [1, 2, 4, bytes.len()];
    let mut pos = 0;
    for end in splits {
        let end = end.min(bytes.len());
        if end > pos {
            server.write_all(&bytes[pos..end]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(125)).await;
            pos = end;
        }
    }
}

fn character() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0)
        .write_i32(123)
        .write_i8(0)
        .write_i8(1)
        .write_i16(1)
        .write_utf("Nhân vật thử")
        .write_i8(0)
        .write_i8(0)
        .write_i64(1000)
        .write_i16(0)
        .write_i16(0)
        .write_i8(0)
        .write_u8(0)
        .write_i64(500)
        .write_i32(10)
        .write_i32(20)
        .write_u8(0)
        .write_u8(2);
    for (id, count) in [(1581, 7), (459, 11)] {
        w.write_i16(id)
            .write_i32(count)
            .write_utf("")
            .write_utf("")
            .write_u8(0);
    }
    w.write_u8(0);
    Message::from_writer(-30, w)
}

fn map() -> Message {
    let mut w = MsgWriter::new();
    w.write_u8(1)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_utf("Map thử")
        .write_i8(2)
        .write_i16(100)
        .write_i16(200)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0);
    Message::from_writer(-24, w)
}

async fn next_client_frame(server: &mut TcpStream, cipher: &mut SessionCipher) -> Message {
    timeout(Duration::from_secs(4), read_frame_async(server, cipher))
        .await
        .unwrap()
        .unwrap()
}

async fn mock_login(server: &mut TcpStream) -> SessionCipher {
    let key = [7, 19, 101];
    server
        .write_all(&encode_frame(
            &Message::new(-27, vec![3, 7, 19, 101]),
            &mut SessionCipher::new(),
        ))
        .await
        .unwrap();
    let mut cipher = SessionCipher::new();
    cipher.init_from_raw_key(&key);
    assert_eq!(
        next_client_frame(server, &mut cipher).await,
        build_set_client_type("2.4.8")
    );
    assert_eq!(
        next_client_frame(server, &mut cipher).await,
        build_login("test_user", "test_only", "2.4.8", 0)
    );
    server
        .write_all(&server_frame(&Message::new(-28, vec![4]), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(server, &mut cipher).await,
        build_client_ok()
    );
    assert_eq!(
        next_client_frame(server, &mut cipher).await,
        build_finish_update()
    );
    cipher
}

fn death_packet() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0).write_i16(100).write_i16(200);
    Message::from_writer(-17, w)
}

#[tokio::test]
async fn tcp_recovery_affects_only_dead_account_and_manual_disconnect_cancels_its_deadline() {
    let (mut a, a_cmd, mut a_state, a_task, a_listener) =
        start_worker(ToolSettings::default()).await;
    let (mut b, b_cmd, mut b_state, b_task, _) = start_worker(ToolSettings::default()).await;
    let mut a_cipher = mock_login(&mut a).await;
    let mut b_cipher = mock_login(&mut b).await;
    for msg in [character(), map()] {
        a.write_all(&server_frame(&msg, &mut a_cipher))
            .await
            .unwrap();
        b.write_all(&server_frame(&msg, &mut b_cipher))
            .await
            .unwrap();
        next_client_frame(&mut a, &mut a_cipher).await;
        next_client_frame(&mut b, &mut b_cipher).await;
    }
    wait_snapshot(&mut a_state, |s| s.connection.is_online()).await;
    wait_snapshot(&mut b_state, |s| s.connection.is_online()).await;
    a_cmd
        .send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut a, &mut a_cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    a.write_all(&server_frame(&death_packet(), &mut a_cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut a, &mut a_cipher).await,
        build_wake_up_from_dead()
    );
    a_cmd.send(AccountCommand::Disconnect).unwrap();
    wait_snapshot(&mut a_state, |s| s.connection == ConnectionStatus::Offline).await;
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(2), a.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    b_cmd
        .send(AccountCommand::SendChat("kiểm tra acc khác".into()))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut b, &mut b_cipher).await,
        build_chat("kiểm tra acc khác")
    );
    assert!(b_state.borrow().connection.is_online());
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(6)).await;
    assert!(timeout(Duration::from_millis(100), a_listener.accept())
        .await
        .is_err());
    tokio::time::resume();
    assert!(matches!(
        a_state.borrow().auto_status,
        AutoRunStatus::Stopped { .. }
    ));
    a_cmd.send(AccountCommand::Shutdown).unwrap();
    b_cmd.send(AccountCommand::Shutdown).unwrap();
    a_task.await.unwrap();
    b_task.await.unwrap();
}

fn hp_packet(hp: i32) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(5).write_i32(hp);
    Message::from_writer(-30, w)
}

#[tokio::test]
async fn tcp_stuck_death_reconnects_after_five_seconds_and_resumes_only_after_fresh_life_map() {
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.delay_ms = 5000;
    settings.auto_reconnect = false; // Explicit death recovery still gets its reconnect.
    let (mut server, cmd, mut state, task, listener) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for msg in [character(), map()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut server, &mut cipher).await;
    }
    wait_snapshot(&mut state, |s| s.connection.is_online()).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    server
        .write_all(&server_frame(&death_packet(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_wake_up_from_dead()
    );
    let started = Instant::now();
    // A repeated death must neither send another revive nor restart the clock.
    server
        .write_all(&server_frame(&death_packet(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_return_town_from_dead()
    );
    assert!(started.elapsed() >= Duration::from_millis(1800));
    let snap = wait_snapshot(&mut state, |s| {
        matches!(s.auto_status, AutoRunStatus::Paused { .. })
    })
    .await;
    assert!(snap.death_recovery.is_blocking());
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(4), server.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    assert!(started.elapsed() >= Duration::from_millis(4800));
    let reconnect_started = Instant::now();
    wait_snapshot(&mut state, |s| {
        s.connection == ConnectionStatus::Reconnecting { attempt: 1, max: 5 }
    })
    .await;
    let (mut fresh, _) = timeout(Duration::from_secs(7), listener.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(reconnect_started.elapsed() >= Duration::from_millis(4800));
    let mut header = [0; 3];
    fresh.read_exact(&mut header).await.unwrap();
    assert_eq!(header, [229, 0, 0]);
    let mut cipher = mock_login(&mut fresh).await;
    // Map and character alone cannot reuse the previous socket's life state.
    for msg in [map(), character()] {
        fresh
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut fresh, &mut cipher).await;
    }
    assert!(timeout(
        Duration::from_millis(200),
        read_frame_async(&mut fresh, &mut cipher)
    )
    .await
    .is_err());
    fresh
        .write_all(&server_frame(&hp_packet(90), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut fresh, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    wait_snapshot(&mut state, |s| matches!(&s.auto_status, AutoRunStatus::Running { progress, .. } if progress.contains("Đã dùng: 2"))).await;
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn tcp_return_home_suspends_auto_until_home_map_and_life_then_keeps_use_count() {
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.delay_ms = 1000;
    let (mut server, cmd, mut state, task, listener) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for msg in [character(), map()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
        next_client_frame(&mut server, &mut cipher).await;
    }
    wait_snapshot(&mut state, |s| s.connection.is_online()).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    server
        .write_all(&server_frame(&death_packet(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_wake_up_from_dead()
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_return_town_from_dead()
    );
    server
        .write_all(&server_frame(&Message::empty(-16), &mut cipher))
        .await
        .unwrap();
    assert!(timeout(
        Duration::from_millis(200),
        read_frame_async(&mut server, &mut cipher)
    )
    .await
    .is_err());
    let mut home = map();
    home.data[0] = 21;
    server
        .write_all(&server_frame(&home, &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_load_map()
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    wait_snapshot(&mut state, |s| matches!(&s.auto_status, AutoRunStatus::Running { progress, .. } if progress.contains("Đã dùng: 2"))).await;
    cmd.send(AccountCommand::StopAuto("stop".into())).unwrap();
    wait_snapshot(&mut state, |s| {
        matches!(s.auto_status, AutoRunStatus::Stopped { .. })
    })
    .await;
    assert!(timeout(Duration::from_millis(200), listener.accept())
        .await
        .is_err());
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn tcp_reconnect_resumes_existing_auto_only_after_full_login_and_preserves_counter() {
    let mut settings = ToolSettings::default();
    settings.auto_dung_nhanh.delay_ms = 1000;
    let (mut server, cmd, mut state, task, listener) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for msg in [character(), map()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
    }
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_update_caption(1)
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_load_map()
    );
    wait_snapshot(&mut state, |s| s.connection.is_online()).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoDungNhanh))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    wait_snapshot(&mut state,|s|matches!(&s.auto_status,AutoRunStatus::Running { progress,.. } if progress.contains("Đã dùng: 1"))).await;
    drop(server);
    wait_snapshot(&mut state, |s| {
        matches!(s.connection, ConnectionStatus::Reconnecting { .. })
    })
    .await;
    let (mut server, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut header = [0; 3];
    server.read_exact(&mut header).await.unwrap();
    assert_eq!(header, [229, 0, 0]);
    let mut cipher = mock_login(&mut server).await;
    // Character first: no map yet, so Auto must remain paused.
    server
        .write_all(&server_frame(&character(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_update_caption(1)
    );
    assert!(timeout(
        Duration::from_millis(200),
        read_frame_async(&mut server, &mut cipher)
    )
    .await
    .is_err());
    assert_eq!(state.borrow().connection, ConnectionStatus::LoggingIn);
    server
        .write_all(&server_frame(&map(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_load_map()
    );
    // A fresh login settles for 1.5s before sending a new Auto action.
    assert!(timeout(
        Duration::from_millis(400),
        read_frame_async(&mut server, &mut cipher)
    )
    .await
    .is_err());
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    wait_snapshot(&mut state,|s|matches!(&s.auto_status,AutoRunStatus::Running { progress,.. } if progress.contains("Đã dùng: 2"))).await;
    cmd.send(AccountCommand::Shutdown).unwrap();
    timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
}

fn map_with_shop_npc() -> Message {
    let mut w = MsgWriter::new();
    w.write_u8(5)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_utf("Kame")
        .write_i8(0)
        .write_i16(100)
        .write_i16(200)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0)
        .write_u8(1)
        .write_i8(0)
        .write_i16(100)
        .write_i16(200)
        .write_i8(56)
        .write_i16(0);
    Message::from_writer(-24, w)
}

fn shop_menu() -> Message {
    let mut w = MsgWriter::new();
    w.write_i16(56)
        .write_utf("Cửa hàng")
        .write_u8(1)
        .write_utf("Shop");
    Message::from_writer(32, w)
}

fn shop_packet() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(3)
        .write_u8(1)
        .write_utf("Shop")
        .write_u8(1)
        .write_i16(1581)
        .write_i16(459)
        .write_i32(1)
        .write_u8(0)
        .write_i8(0)
        .write_i8(0);
    Message::from_writer(-44, w)
}

fn quantity_form() -> Message {
    let mut w = MsgWriter::new();
    w.write_utf("Nhập số lượng")
        .write_u8(1)
        .write_utf("Số lượng")
        .write_i8(0);
    Message::from_writer(-125, w)
}

#[tokio::test]
async fn tcp_reconnect_reopens_purchase_shop_and_completes_only_remaining_batch() {
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.target_batches = 2;
    settings.auto_mua_nhieu.delay_ms = 1000;
    let (mut server, cmd, mut state, task, listener) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for msg in [character(), map_with_shop_npc()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
    }
    next_client_frame(&mut server, &mut cipher).await;
    next_client_frame(&mut server, &mut cipher).await;
    wait_snapshot(&mut state, |s| s.connection.is_online()).await;
    cmd.send(AccountCommand::OpenNpcMenu(56)).unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_open_menu(56)
    );
    server
        .write_all(&server_frame(&shop_menu(), &mut cipher))
        .await
        .unwrap();
    let snap = wait_snapshot(&mut state, |s| s.npc_menu.is_some()).await;
    cmd.send(AccountCommand::ConfirmNpcMenu {
        npc_id: 56,
        option: 0,
        revision: snap.interaction_revision,
    })
    .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_confirm_menu(56, 0)
    );
    server
        .write_all(&server_frame(&shop_packet(), &mut cipher))
        .await
        .unwrap();
    wait_snapshot(&mut state, |s| s.shop.is_some()).await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoMuaNhieu))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_chat("muanhieu")
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_buy_item(3, 1581, 0)
    );
    server
        .write_all(&server_frame(&quantity_form(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_client_input(&["1000"])
    );
    wait_snapshot(&mut state,|s|matches!(&s.auto_status,AutoRunStatus::Running { progress,.. } if progress.contains("1 đợt"))).await;
    drop(server);
    let (mut server, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut header = [0; 3];
    server.read_exact(&mut header).await.unwrap();
    assert_eq!(header, [229, 0, 0]);
    let mut cipher = mock_login(&mut server).await;
    // Reverse the order on the new login: map before character must work too.
    for msg in [map_with_shop_npc(), character()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
    }
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_load_map()
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_update_caption(1)
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_chat("muanhieu")
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_open_menu(56)
    );
    server
        .write_all(&server_frame(&shop_menu(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_confirm_menu(56, 0)
    );
    server
        .write_all(&server_frame(&shop_packet(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_buy_item(3, 1581, 0)
    );
    server
        .write_all(&server_frame(&quantity_form(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        nro_protocol::build_client_input(&["1000"])
    );
    wait_snapshot(&mut state,|s|matches!(&s.auto_status,AutoRunStatus::Stopped { kind: AutoKind::AutoMuaNhieu,reason } if reason.contains("2 đợt"))).await;
    assert!(timeout(
        Duration::from_millis(1200),
        read_frame_async(&mut server, &mut cipher)
    )
    .await
    .is_err());
    cmd.send(AccountCommand::Shutdown).unwrap();
    timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn fragmented_login_survives_ticks_commands_big_frames_and_enters_game() {
    let (mut server, cmd_tx, mut state, task, _) = start_worker(ToolSettings::default()).await;
    let key = [0x47, 0x2e, 0x1b, 0x1e, 7, 0x1e, 0x1b, 0x59, 2];
    let mut payload = vec![key.len() as u8];
    payload.extend(key);
    let plain = server_frame(&Message::new(-27, payload), &mut SessionCipher::new());
    let commands = tokio::spawn(async move {
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(40)).await;
            cmd_tx
                .send(AccountCommand::UpdateSettings {
                    settings: ToolSettings::default(),
                    preset_name: None,
                })
                .unwrap();
        }
        cmd_tx
    });
    fragment(&mut server, &plain).await;
    let mut cipher = SessionCipher::new();
    cipher.init_from_raw_key(&key);
    for expected in [
        build_set_client_type("2.4.8"),
        build_login("test_user", "test_only", "2.4.8", 0),
    ] {
        assert_eq!(
            timeout(
                Duration::from_secs(3),
                read_frame_async(&mut server, &mut cipher)
            )
            .await
            .unwrap()
            .unwrap(),
            expected
        );
    }
    fragment(
        &mut server,
        &server_frame(&Message::new(-74, vec![9; 300]), &mut cipher),
    )
    .await;
    fragment(
        &mut server,
        &server_frame(&Message::new(-28, vec![4]), &mut cipher),
    )
    .await;
    for expected in [build_client_ok(), build_finish_update()] {
        assert_eq!(
            read_frame_async(&mut server, &mut cipher).await.unwrap(),
            expected
        );
    }
    // Coalesced frames immediately following fragmented ones must stay aligned.
    let mut bytes = server_frame(&character(), &mut cipher);
    bytes.extend(server_frame(&map(), &mut cipher));
    server.write_all(&bytes).await.unwrap();
    let snap = wait_snapshot(&mut state, |s| s.char_id == 123 && s.map_id == 1).await;
    assert!(snap.connection.is_online());
    assert_eq!(snap.char_name, "Nhân vật thử");
    assert_eq!(snap.bag.ruong_hong_ngoc_count(), 7);
    assert_eq!(snap.bag.phieu_giam_gia_count(), 11);
    assert_eq!((snap.x, snap.y, snap.zone_id), (100, 200, 2));
    assert!(!snap
        .logs
        .iter()
        .any(|l| l.message.contains("cmd=0") || l.message.contains("Lỗi giải mã")));
    for expected in [build_update_caption(1), build_finish_load_map()] {
        assert_eq!(
            read_frame_async(&mut server, &mut cipher).await.unwrap(),
            expected
        );
    }
    let cmd_tx = commands.await.unwrap();
    cmd_tx.send(AccountCommand::Shutdown).unwrap();
    timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(2), server.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn login_rejection_stops_retries_preserves_reason_and_allows_manual_reconnect() {
    let (mut server, cmd, mut state, task, listener) = start_worker(ToolSettings::default()).await;
    let mut w = MsgWriter::new();
    w.write_utf("Thông tin tài khoản không chính xác");
    server
        .write_all(&server_frame(
            &Message::from_writer(-26, w),
            &mut SessionCipher::new(),
        ))
        .await
        .unwrap();
    let snap = wait_snapshot(&mut state, |s| {
        matches!(s.connection, ConnectionStatus::Error(_))
    })
    .await;
    assert_eq!(
        snap.connection,
        ConnectionStatus::Error("Thông tin tài khoản không chính xác".into())
    );
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(2), server.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    assert!(timeout(Duration::from_millis(150), listener.accept())
        .await
        .is_err());
    cmd.send(AccountCommand::Connect).unwrap();
    let (mut fresh, _) = timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut initial = [0; 3];
    fresh.read_exact(&mut initial).await.unwrap();
    assert_eq!(initial, [229, 0, 0]);
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn stalled_partial_login_times_out_and_closes_socket_without_reconnect() {
    let mut settings = ToolSettings::default();
    settings.auto_reconnect = false;
    let (mut server, cmd, mut state, task, _) = start_worker(settings).await;
    wait_snapshot(&mut state, |s| s.connection == ConnectionStatus::LoggingIn).await;
    server.write_all(&[229, 0]).await.unwrap();
    tokio::time::pause();
    tokio::time::advance(LOGIN_TIMEOUT + Duration::from_secs(1)).await;
    let snap = wait_snapshot(&mut state, |s| s.connection == ConnectionStatus::Offline).await;
    assert!(snap
        .logs
        .iter()
        .any(|l| l.message.contains("Hết thời gian đăng nhập")));
    tokio::time::resume();
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(2), server.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn temporary_server_rejection_retries_and_connect_skips_the_delay_on_real_socket() {
    let (mut server, cmd, mut state, task, listener) = start_worker(ToolSettings::default()).await;
    let mut w = MsgWriter::new();
    w.write_utf("Server đang bảo trì");
    server
        .write_all(&server_frame(
            &Message::from_writer(-26, w),
            &mut SessionCipher::new(),
        ))
        .await
        .unwrap();
    let snap = wait_snapshot(&mut state, |s| {
        matches!(
            s.connection,
            ConnectionStatus::Reconnecting { attempt: 1, .. }
        )
    })
    .await;
    assert_eq!(snap.last_server_info, "Server đang bảo trì");
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(2), server.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    cmd.send(AccountCommand::Connect).unwrap();
    let (mut fresh, _) = timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut initial = [0; 3];
    fresh.read_exact(&mut initial).await.unwrap();
    assert_eq!(initial, [229, 0, 0]);
    cmd.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn reconnect_limit_and_disconnect_during_backoff() {
    let config = test_account();
    let mut endpoint = ServerEndpoint {
        host: "127.0.0.1".into(),
        port: 1,
    };
    let mut config = config;
    let mut snap = AccountSnapshot::new(
        "test".into(),
        "mock".into(),
        "test".into(),
        "default_farm".into(),
        ToolSettings::default(),
    );
    snap.settings.max_reconnect_retries = 2;
    let (state_tx, _rx) = watch::channel(snap.clone());
    let (cmd, mut cmd_rx) = mpsc::unbounded_channel();
    let mut keep = true;
    let mut retries = 0;
    let mut auto_cycle = false;
    let mut active = AutoKind::None;
    let mut runner = None;
    for attempt in 1..=3 {
        let started = Instant::now();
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
        assert_eq!(retries, if attempt <= 2 { attempt } else { 1 });
        assert_eq!(
            Instant::now() - started,
            Duration::from_secs(if attempt <= 2 { 3 } else { 300 })
        );
    }
    assert!(keep);
    assert_eq!(
        snap.connection,
        ConnectionStatus::Reconnecting { attempt: 1, max: 2 }
    );
    keep = true;
    retries = 0;
    cmd.send(AccountCommand::Disconnect).unwrap();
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
    assert!(!keep);
    assert_eq!(snap.connection, ConnectionStatus::Offline);
}

#[tokio::test]
async fn invalid_handshake_fails_without_sending_login() {
    let (mut input, output) = tokio::io::duplex(64);
    let (tx, mut rx) = mpsc::channel(2);
    let task = tokio::spawn(receive_frames(output, tx));
    input.write_all(&[229, 0, 1, 0]).await.unwrap();
    assert!(timeout(Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap()
        .is_err());
    task.await.unwrap();
}

#[test]
fn parse_duration_ms_defaults_clamps_and_rejects_invalid() {
    assert_eq!(
        parse_duration_ms(None, 5, 5, 200),
        Duration::from_millis(5)
    );
    assert_eq!(
        parse_duration_ms(Some(" 25 "), 5, 5, 200),
        Duration::from_millis(25)
    );
    assert_eq!(
        parse_duration_ms(Some("1"), 5, 5, 200),
        Duration::from_millis(5)
    );
    assert_eq!(
        parse_duration_ms(Some("999"), 5, 5, 200),
        Duration::from_millis(200)
    );
    assert_eq!(
        parse_duration_ms(Some("abc"), 100, 100, 2000),
        Duration::from_millis(100)
    );
    assert_eq!(
        parse_duration_ms(Some("500"), 100, 100, 2000),
        Duration::from_millis(500)
    );
}
