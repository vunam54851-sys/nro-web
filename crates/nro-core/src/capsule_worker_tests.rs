use super::*;
use nro_protocol::{
    build_buy_item, build_capsule_select, build_client_input, build_confirm_menu, build_open_menu,
};

fn vip_bag() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0)
        .write_u8(1)
        .write_i16(194)
        .write_i32(1)
        .write_utf("")
        .write_utf("")
        .write_u8(0);
    Message::from_writer(-36, w)
}

fn capsule_list() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(2)
        .write_utf("Về chỗ cũ: Nhà")
        .write_utf("Trái Đất")
        .write_utf("Đảo Kamê")
        .write_utf("Trái Đất")
        // Giả lập byte metadata phụ ở cuối gói -91 giống server thật
        .write_u8(1)
        .write_i16(5);
    Message::from_writer(-91, w)
}

#[tokio::test]
async fn tcp_capsule_uses_vip_selects_live_index_waits_for_map_then_reopens_shop() {
    let mut settings = ToolSettings::default();
    settings.auto_mua_nhieu.target_item_id = 1581;
    settings.auto_mua_nhieu.target_npc_id = Some(56);
    settings.auto_mua_nhieu.target_batches = 1;
    let (mut server, cmd, mut state, task, _) = start_worker(settings).await;
    let mut cipher = mock_login(&mut server).await;
    for msg in [character(), map(), vip_bag()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
    }
    assert_eq!(next_client_frame(&mut server, &mut cipher).await.cmd, -41);
    assert_eq!(next_client_frame(&mut server, &mut cipher).await.cmd, -39);
    wait_snapshot(&mut state, |s| {
        s.connection.is_online() && s.bag.count_item(194) == 1
    })
    .await;
    cmd.send(AccountCommand::StartAuto(AutoKind::AutoMuaNhieu))
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_use_item(0, 1, 0, -1)
    );
    // Late old quantity form must never be submitted during travel.
    for msg in [quantity_form(), capsule_list()] {
        server
            .write_all(&server_frame(&msg, &mut cipher))
            .await
            .unwrap();
    }
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_capsule_select(1)
    );
    assert!(timeout(Duration::from_millis(100), server.read_u8())
        .await
        .is_err());
    server
        .write_all(&server_frame(&map_with_shop_npc(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(next_client_frame(&mut server, &mut cipher).await.cmd, -39);
    wait_snapshot(&mut state, |s| s.map_id == 5).await;
    assert!(state.borrow().client_input.is_none());
    assert!(timeout(Duration::from_millis(1000), server.read_u8())
        .await
        .is_err());
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_chat("muanhieu")
    );
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_open_menu(56)
    );
    server
        .write_all(&server_frame(&shop_menu(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_confirm_menu(56, 0)
    );
    server
        .write_all(&server_frame(&shop_packet(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_buy_item(3, 1581, 0)
    );
    server
        .write_all(&server_frame(&quantity_form(), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next_client_frame(&mut server, &mut cipher).await,
        build_client_input(&["1000"])
    );
    let snap = wait_snapshot(&mut state, |s| {
        matches!(s.auto_status, AutoRunStatus::Stopped { .. })
    })
    .await;
    assert_eq!(snap.bag.count_item(194), 1);
    assert_eq!(snap.bag.ruong_hong_ngoc_count(), 0);
    assert_eq!(snap.zone_id, 0);
    cmd.send(AccountCommand::Shutdown).unwrap();
    timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
}

#[test]
fn worker_capsule_pause_retry_stop_and_disconnect_never_recreate_runner() {
    for disconnect in [false, true] {
        let config = test_account();
        let mut snap = AccountSnapshot::new(
            "test".into(),
            "mock".into(),
            "test".into(),
            "default".into(),
            ToolSettings::default(),
        );
        snap.connection = ConnectionStatus::Online;
        snap.char_id = 1;
        snap.map_id = 21;
        snap.map_name = "Nhà".into();
        let mut active = AutoKind::AutoGop;
        let mut runner = AutoRunner::new(active, &snap.settings);
        assert!(run_auto_tick(now_millis(), &mut snap, &mut active, &mut runner).is_empty());
        assert!(snap.travel_retry_available);
        let mut config = config;
        let mut endpoint = ServerEndpoint {
            host: "127.0.0.1".into(),
            port: 1,
        };
        snap.bag.set_full_bag(
            nro_protocol::parse_bag_update(&vip_bag())
                .map(|bag| match bag {
                    BagUpdate::Full(slots) => slots,
                    _ => unreachable!(),
                })
                .unwrap(),
        );
        handle_online_command(
            AccountCommand::RetryTravel,
            &mut snap,
            &mut config,
            &mut endpoint,
            &mut active,
            &mut runner,
        );
        assert!(!snap.travel_retry_available);
        assert_eq!(
            run_auto_tick(now_millis(), &mut snap, &mut active, &mut runner),
            [build_use_item(0, 1, 0, -1)]
        );
        let mut keep = true;
        if disconnect {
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
        } else {
            handle_online_command(
                AccountCommand::StopAuto("stop".into()),
                &mut snap,
                &mut config,
                &mut endpoint,
                &mut active,
                &mut runner,
            );
        }
        assert!(runner.is_none());
        assert_eq!(active, AutoKind::None);
        assert!(!snap.travel_retry_available);
        assert!(handle_server_message(
            &capsule_list(),
            &mut SessionCipher::new(),
            &config,
            &mut snap,
            &mut active,
            &mut runner,
            &mut 0
        )
        .is_empty());
        assert!(
            run_auto_tick(now_millis() + 100000, &mut snap, &mut active, &mut runner).is_empty()
        );
    }
}
