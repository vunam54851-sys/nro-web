use super::*;
use nro_protocol::{is_big_command, MsgWriter};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

fn test_account_offline(id: &str) -> AccountConfig {
    AccountConfig {
        id: id.into(),
        server: "mock".into(),
        username: "test_user".into(),
        password: "test_only".into(),
        preset: "default_farm".into(),
        auto_connect: false,
        overrides: None,
    }
}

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

async fn next_client_frame(server: &mut TcpStream, cipher: &mut SessionCipher) -> Message {
    timeout(Duration::from_secs(4), read_frame_async(server, cipher))
        .await
        .unwrap()
        .unwrap()
}

async fn accept_and_login(listener: &TcpListener) -> (TcpStream, SessionCipher) {
    let (mut server, _) = timeout(Duration::from_secs(4), listener.accept())
        .await
        .unwrap()
        .unwrap();
    server.set_nodelay(true).unwrap();
    let mut initial = [0; 3];
    server.read_exact(&mut initial).await.unwrap();
    assert_eq!(initial, [229, 0, 0]);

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
        next_client_frame(&mut server, &mut cipher).await,
        build_set_client_type("2.4.8")
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_login("test_user", "test_only", "2.4.8", 0)
    );
    server
        .write_all(&server_frame(&Message::new(-28, vec![4]), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_client_ok()
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_finish_update()
    );
    (server, cipher)
}

fn char_with_7_dragon_balls() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0)
        .write_i32(123)
        .write_i8(0)
        .write_i8(1)
        .write_i16(1)
        .write_utf("Whis")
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
        .write_u8(7);
    for id in 14i16..=20 {
        w.write_i16(id)
            .write_i32(2)
            .write_utf("")
            .write_utf("")
            .write_u8(0);
    }
    w.write_u8(0);
    Message::from_writer(-30, w)
}

fn map_mori() -> Message {
    let mut w = MsgWriter::new();
    w.write_u8(7)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_utf("Làng Mori")
        .write_i8(4)
        .write_i16(200)
        .write_i16(336)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0);
    Message::from_writer(-24, w)
}

async fn send_char_and_map(server: &mut TcpStream, cipher: &mut SessionCipher) {
    for message in [char_with_7_dragon_balls(), map_mori()] {
        server
            .write_all(&server_frame(&message, cipher))
            .await
            .unwrap();
        next_client_frame(server, cipher).await;
    }
}

async fn wait_snapshot(
    rx: &mut watch::Receiver<AccountSnapshot>,
    predicate: impl Fn(&AccountSnapshot) -> bool,
) -> AccountSnapshot {
    timeout(Duration::from_secs(6), async {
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

#[tokio::test]
async fn start_offline_auto_connects_sleeps_on_cooldown_wakes_and_spams_then_persists() {
    let temp_dir = std::env::temp_dir().join(format!(
        "nro_rt_worker_test_{}_{}",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut settings = ToolSettings::default();
    settings.auto_rong_than.target_map_id = 7;
    settings.auto_rong_than.target_map_name = "Làng Mori".into();
    settings.auto_rong_than.pre_login_secs = 4;
    settings.auto_rong_than.spam_delay_ms = 50;

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, mut state_rx) = watch::channel(AccountSnapshot::new(
        "acc_rt".into(),
        "mock".into(),
        "test_user".into(),
        "default_farm".into(),
        settings.clone(),
    ));
    let task = spawn_account_worker_with_data_dir(
        test_account_offline("acc_rt"),
        ServerEndpoint {
            host: "127.0.0.1".into(),
            port,
        },
        settings.clone(),
        cmd_rx,
        state_tx,
        Some(temp_dir.clone()),
    );

    // StartAuto from Offline triggers login automatically
    cmd_tx
        .send(AccountCommand::StartAuto(AutoKind::AutoRongThan))
        .unwrap();
    let (mut s1, mut c1) = accept_and_login(&listener).await;
    send_char_and_map(&mut s1, &mut c1).await;

    // Worker probes NR 1s (cmd -43)
    let probe_pkt = next_client_frame(&mut s1, &mut c1).await;
    assert_eq!(probe_pkt.cmd, -43);

    // Server sends 6s cooldown (> pre_login_secs 4s) -> worker disconnects & enters DragonWaiting
    let mut info = MsgWriter::new();
    info.write_utf("Vui lòng đợi 6 giây nữa để gọi Rồng Thần");
    s1.write_all(&server_frame(&Message::from_writer(-25, info), &mut c1))
        .await
        .unwrap();

    wait_snapshot(&mut state_rx, |s| {
        matches!(s.connection, ConnectionStatus::DragonWaiting { .. })
    })
    .await;

    // Socket closes cleanly (EOF)
    let mut buf = [0u8; 1];
    assert_eq!(
        timeout(Duration::from_secs(2), s1.read(&mut buf))
            .await
            .unwrap()
            .unwrap(),
        0
    );

    // After ~2s, worker wakes up at <= 4s and reconnects!
    let (mut s2, mut c2) = accept_and_login(&listener).await;
    send_char_and_map(&mut s2, &mut c2).await;

    // Spams NR 1s immediately
    let spam_pkt = next_client_frame(&mut s2, &mut c2).await;
    assert_eq!(spam_pkt.cmd, -43);

    // Complete wish flow through cmd 32 menus
    let mut m1 = MsgWriter::new();
    m1.write_i16(0)
        .write_utf("Bạn muốn gọi rồng thần ?")
        .write_u8(2)
        .write_utf("Hướng dẫn thêm (mới)")
        .write_utf("Gọi Rồng Thần 1 Sao");
    s2.write_all(&server_frame(&Message::from_writer(32, m1), &mut c2))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut s2, &mut c2).await,
        nro_protocol::build_confirm_menu(0, 1)
    );

    let mut m2 = MsgWriter::new();
    m2.write_i16(0)
        .write_utf("Ta sẽ ban cho ngươi 1 điều ước")
        .write_u8(5)
        .write_utf("Giàu có +2 Tỷ Vàng")
        .write_utf("Găng tay đang mang lên 1 cấp")
        .write_utf("Chí mạng Gốc +2%")
        .write_utf("Thay Chiêu 2-3 Đệ tử")
        .write_utf("Điều ước khác");
    s2.write_all(&server_frame(&Message::from_writer(32, m2), &mut c2))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut s2, &mut c2).await,
        nro_protocol::build_confirm_menu(0, 4)
    );

    let mut m3 = MsgWriter::new();
    m3.write_i16(0)
        .write_utf("Ta sẽ ban cho ngươi 1 điều ước")
        .write_u8(5)
        .write_utf("Đẹp trai nhất Vũ trụ")
        .write_utf("Thay Chiêu 4 Đệ tử")
        .write_utf("+2 Tỷ Sức mạnh và tiềm năng")
        .write_utf("Găng tay đệ đang mang lên 1 cấp")
        .write_utf("+20 Khí Vận");
    s2.write_all(&server_frame(&Message::from_writer(32, m3), &mut c2))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut s2, &mut c2).await,
        nro_protocol::build_confirm_menu(0, 4)
    );

    let mut m4 = MsgWriter::new();
    m4.write_i16(0)
        .write_utf("Ngươi có chắc muốn ước?")
        .write_u8(2)
        .write_utf("+20 Khí Vận")
        .write_utf("Từ chối");
    s2.write_all(&server_frame(&Message::from_writer(32, m4), &mut c2))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut s2, &mut c2).await,
        nro_protocol::build_confirm_menu(0, 0)
    );

    // Server consumes 1 NR 1s via -36 quantity update -> recorded persistently
    let mut bag_upd = MsgWriter::new();
    bag_upd.write_i8(2).write_u8(0).write_i32(1);
    s2.write_all(&server_frame(&Message::from_writer(-36, bag_upd), &mut c2))
        .await
        .unwrap();

    let snap_done = wait_snapshot(&mut state_rx, |s| s.rong_than_stats.success_count == 1).await;
    assert_eq!(snap_done.rong_than_stats.last_wish_name, "+20 Khí Vận");
    assert_eq!(snap_done.rong_than_stats.recent_history.len(), 1);

    cmd_tx.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();

    // New worker loads persisted count from disk and ResetRongThanStats clears it
    let (cmd_tx2, cmd_rx2) = mpsc::unbounded_channel();
    let (state_tx2, mut state_rx2) = watch::channel(AccountSnapshot::new(
        "acc_rt".into(),
        "mock".into(),
        "test_user".into(),
        "default_farm".into(),
        settings.clone(),
    ));
    let task2 = spawn_account_worker_with_data_dir(
        test_account_offline("acc_rt"),
        ServerEndpoint {
            host: "127.0.0.1".into(),
            port,
        },
        settings,
        cmd_rx2,
        state_tx2,
        Some(temp_dir.clone()),
    );
    wait_snapshot(&mut state_rx2, |s| s.rong_than_stats.success_count == 1).await;
    cmd_tx2.send(AccountCommand::ResetRongThanStats).unwrap();
    wait_snapshot(&mut state_rx2, |s| s.rong_than_stats.success_count == 0).await;
    cmd_tx2.send(AccountCommand::Shutdown).unwrap();
    task2.await.unwrap();
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn stop_auto_during_dragon_waiting_cancels_sleep_and_stays_offline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut settings = ToolSettings::default();
    settings.auto_rong_than.target_map_id = 7;
    settings.auto_rong_than.pre_login_secs = 12;

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, mut state_rx) = watch::channel(AccountSnapshot::new(
        "acc_stop".into(),
        "mock".into(),
        "test_user".into(),
        "default_farm".into(),
        settings.clone(),
    ));
    let task = spawn_account_worker(
        test_account_offline("acc_stop"),
        ServerEndpoint {
            host: "127.0.0.1".into(),
            port,
        },
        settings,
        cmd_rx,
        state_tx,
    );

    cmd_tx
        .send(AccountCommand::StartAuto(AutoKind::AutoRongThan))
        .unwrap();
    let (mut s1, mut c1) = accept_and_login(&listener).await;
    send_char_and_map(&mut s1, &mut c1).await;
    let _ = next_client_frame(&mut s1, &mut c1).await;

    let mut info = MsgWriter::new();
    info.write_utf("Còn 120 giây nữa mới gọi được");
    s1.write_all(&server_frame(&Message::from_writer(-25, info), &mut c1))
        .await
        .unwrap();

    wait_snapshot(&mut state_rx, |s| {
        matches!(s.connection, ConnectionStatus::DragonWaiting { .. })
    })
    .await;

    cmd_tx
        .send(AccountCommand::StopAuto("Người dùng dừng".into()))
        .unwrap();
    let stopped = wait_snapshot(&mut state_rx, |s| {
        matches!(s.connection, ConnectionStatus::Offline)
            && matches!(s.auto_status, AutoRunStatus::Stopped { .. })
    })
    .await;
    assert_eq!(stopped.rong_than_stats.cooldown_remaining_secs, None);

    // Must not reconnect while stopped
    assert!(timeout(Duration::from_millis(250), listener.accept())
        .await
        .is_err());

    cmd_tx.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn cooldown_after_summon_menu_confirm_disconnects_sleeps_and_loops() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut settings = ToolSettings::default();
    settings.auto_rong_than.target_map_id = 7;
    settings.auto_rong_than.target_map_name = "Làng Mori".into();
    settings.auto_rong_than.pre_login_secs = 4;
    settings.auto_rong_than.spam_delay_ms = 50;

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, mut state_rx) = watch::channel(AccountSnapshot::new(
        "acc_menu_cd".into(),
        "mock".into(),
        "test_user".into(),
        "default_farm".into(),
        settings.clone(),
    ));
    let task = spawn_account_worker(
        test_account_offline("acc_menu_cd"),
        ServerEndpoint {
            host: "127.0.0.1".into(),
            port,
        },
        settings,
        cmd_rx,
        state_tx,
    );

    cmd_tx
        .send(AccountCommand::StartAuto(AutoKind::AutoRongThan))
        .unwrap();
    let (mut s1, mut c1) = accept_and_login(&listener).await;
    send_char_and_map(&mut s1, &mut c1).await;

    // 1. Worker probes NR 1s -> server opens NPC 5 menu -> worker picks #1
    assert_eq!(next_client_frame(&mut s1, &mut c1).await.cmd, -43);
    let mut m1 = MsgWriter::new();
    m1.write_i16(5)
        .write_utf("Bạn muốn gọi rồng thần ?")
        .write_u8(2)
        .write_utf("Hướng dẫn thêm (mới)")
        .write_utf("Gọi Rồng Thần 1 Sao");
    s1.write_all(&server_frame(&Message::from_writer(32, m1), &mut c1))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut s1, &mut c1).await,
        nro_protocol::build_confirm_menu(5, 1)
    );

    // 2. Server replies cooldown AFTER menu confirm -> worker must disconnect & enter DragonWaiting!
    let mut info = MsgWriter::new();
    info.write_utf("Vui lòng đợi 6 giây để gọi rồng");
    s1.write_all(&server_frame(&Message::from_writer(-25, info), &mut c1))
        .await
        .unwrap();

    wait_snapshot(&mut state_rx, |s| {
        matches!(s.connection, ConnectionStatus::DragonWaiting { .. })
    })
    .await;

    let mut buf = [0u8; 1];
    assert_eq!(
        timeout(Duration::from_secs(2), s1.read(&mut buf))
            .await
            .unwrap()
            .unwrap(),
        0
    );

    // 3. Worker wakes up at <= 4s, logs back in, and starts spamming NR 1s in the next loop!
    let (mut s2, mut c2) = accept_and_login(&listener).await;
    send_char_and_map(&mut s2, &mut c2).await;
    assert_eq!(next_client_frame(&mut s2, &mut c2).await.cmd, -43);

    cmd_tx.send(AccountCommand::Shutdown).unwrap();
    task.await.unwrap();
}
