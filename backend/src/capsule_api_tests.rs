use super::*;
use nro_protocol::{
    encode_frame, is_big_command, read_frame_async, Message, MsgWriter, SessionCipher,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ORIGIN: &str = "https://frontend.example";

#[tokio::test]
async fn capsule_settings_roundtrip_presets_legacy_defaults_and_optional_npc_validation() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    for id in ["a", "b"] {
        assert_eq!(
            call(
                &state,
                Method::POST,
                "/api/accounts",
                ident,
                Some(account(id)),
                ORIGIN
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let mut cfg = serde_json::to_value(ToolSettings::default()).unwrap();
    cfg["auto_mua_nhieu"]["destination"] = json!({"map_id":24,"map_name":"Làng Aru"});
    cfg["auto_mua_nhieu"]["target_npc_id"] = json!(56);
    cfg["npc_menu_helper"]["destination"] = json!({"map_id":7,"map_name":"Làng Mori"});
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/presets/travel",
            ident,
            Some(json!({"label":"Capsule","settings":cfg})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/apply-preset",
            ident,
            Some(json!({"ids":["a","b"],"name":"travel"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let stored = state.vault.load().unwrap();
    for account in &stored.accounts.accounts {
        let settings = stored.core().effective_settings(account);
        assert_eq!(settings.auto_mua_nhieu.destination.map_id, 24);
        assert_eq!(settings.auto_mua_nhieu.target_npc_id, Some(56));
        assert_eq!(settings.npc_menu_helper.destination.map_name, "Làng Mori");
    }
    cfg["auto_mua_nhieu"]["target_npc_id"] = Value::Null;
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["a"],"settings":cfg})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        state.vault.load().unwrap().accounts.accounts[0]
            .overrides
            .as_ref()
            .unwrap()
            .auto_mua_nhieu
            .target_npc_id,
        None
    );
    cfg["auto_mua_nhieu"]["target_npc_id"] = json!(-1);
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["a"],"settings":cfg})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        state.vault.load().unwrap().accounts.accounts[0]
            .overrides
            .as_ref()
            .unwrap()
            .auto_mua_nhieu
            .target_npc_id,
        None
    );
    // Old web configs omit these fields and must receive desktop-compatible defaults.
    cfg["auto_mua_nhieu"]
        .as_object_mut()
        .unwrap()
        .remove("destination");
    cfg["auto_mua_nhieu"]
        .as_object_mut()
        .unwrap()
        .remove("target_npc_id");
    cfg["npc_menu_helper"]
        .as_object_mut()
        .unwrap()
        .remove("destination");
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["a"],"settings":cfg})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let settings = state.vault.load().unwrap().accounts.accounts[0]
        .overrides
        .clone()
        .unwrap();
    assert_eq!(settings.auto_mua_nhieu.destination.map_id, 5);
    assert_eq!(settings.npc_menu_helper.destination.map_name, "Đảo Kamê");
    let mut invalid = settings.clone();
    invalid.auto_mua_nhieu.destination.map_name = "x".repeat(1001);
    assert!(validate_settings(&invalid).is_err());
    for id in [0, 255] {
        let mut edge = settings.clone();
        edge.auto_mua_nhieu.destination.map_id = id;
        validate_settings(&edge).unwrap();
    }
}

fn frame(msg: &Message, cipher: &mut SessionCipher) -> Vec<u8> {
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
fn character() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0)
        .write_i32(123)
        .write_i8(0)
        .write_i8(1)
        .write_i16(1)
        .write_utf("Synthetic character")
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
        .write_u8(0)
        .write_u8(0);
    Message::from_writer(-30, w)
}
fn map() -> Message {
    let mut w = MsgWriter::new();
    w.write_u8(21)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_i8(0)
        .write_utf("Nhà")
        .write_i8(2)
        .write_i16(100)
        .write_i16(200)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0)
        .write_u8(0);
    Message::from_writer(-24, w)
}
async fn next(game: &mut tokio::net::TcpStream, cipher: &mut SessionCipher) -> Message {
    tokio::time::timeout(Duration::from_secs(3), read_frame_async(game, cipher))
        .await
        .unwrap()
        .unwrap()
}
async fn wait(state: &AppState, predicate: impl Fn(&nro_core::AccountSnapshot) -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if state
                .world
                .lock()
                .await
                .manager
                .snapshot("a")
                .is_some_and(|snap| predicate(&snap))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("API account state did not update");
}

#[tokio::test]
async fn api_retry_uses_existing_capsule_runner_and_exposes_live_pause_state() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    call(
        &state,
        Method::PUT,
        "/api/servers/MOCK",
        ident,
        Some(json!({"host":"127.0.0.1","port":port})),
        ORIGIN,
    )
    .await;
    let mut acc = account("a");
    acc["server"] = json!("MOCK");
    call(
        &state,
        Method::POST,
        "/api/accounts",
        ident,
        Some(acc),
        ORIGIN,
    )
    .await;
    let retry = json!({"ids":["a"],"action":"retry_travel"});
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            None,
            Some(retry.clone()),
            ORIGIN
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(retry.clone()),
            ORIGIN
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    call(
        &state,
        Method::POST,
        "/api/commands",
        ident,
        Some(json!({"ids":["a"],"action":"connect"})),
        ORIGIN,
    )
    .await;
    let (mut game, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut handshake = [0; 3];
    game.read_exact(&mut handshake).await.unwrap();
    assert_eq!(handshake, [229, 0, 0]);
    game.write_all(&encode_frame(
        &Message::new(-27, vec![3, 7, 19, 101]),
        &mut SessionCipher::new(),
    ))
    .await
    .unwrap();
    let mut cipher = SessionCipher::new();
    cipher.init_from_raw_key(&[7, 19, 101]);
    assert_eq!(next(&mut game, &mut cipher).await.cmd, -29);
    assert_eq!(next(&mut game, &mut cipher).await.cmd, -29);
    game.write_all(&frame(&Message::new(-28, vec![4]), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next(&mut game, &mut cipher).await,
        nro_protocol::build_client_ok()
    );
    assert_eq!(
        next(&mut game, &mut cipher).await,
        nro_protocol::build_finish_update()
    );
    for msg in [character(), map()] {
        game.write_all(&frame(&msg, &mut cipher)).await.unwrap();
    }
    assert_eq!(next(&mut game, &mut cipher).await.cmd, -41);
    assert_eq!(next(&mut game, &mut cipher).await.cmd, -39);
    wait(&state, |s| s.connection.is_online()).await;
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["a"],"action":"start","kind":"AutoGop"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    wait(&state, |s| s.travel_retry_available).await;
    let (_, _, world) = call(
        &state,
        Method::GET,
        "/api/world?account=a",
        ident,
        None,
        ORIGIN,
    )
    .await;
    assert_eq!(world["detail"]["travel_retry_available"], true);
    assert_eq!(world["detail"]["auto_status"]["Paused"]["kind"], "AutoGop");
    // Add a synthetic VIP only on this localhost game server, then retry from HTTP.
    let mut w = MsgWriter::new();
    w.write_i8(0)
        .write_u8(1)
        .write_i16(194)
        .write_i32(1)
        .write_utf("")
        .write_utf("")
        .write_u8(0);
    game.write_all(&frame(&Message::from_writer(-36, w), &mut cipher))
        .await
        .unwrap();
    wait(&state, |s| s.bag.count_item(194) == 1).await;
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            Some((&token, "bad-csrf")),
            Some(retry.clone()),
            ORIGIN
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["a","missing"],"action":"retry_travel"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), game.read_u8())
            .await
            .is_err()
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(retry.clone()),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        next(&mut game, &mut cipher).await,
        nro_protocol::build_use_item(0, 1, 0, -1)
    );
    let mut w = MsgWriter::new();
    w.write_i8(2)
        .write_utf("Về nhà")
        .write_utf("Trái Đất")
        .write_utf("Đảo Kamê")
        .write_utf("Trái Đất")
        .write_u8(1);
    game.write_all(&frame(&Message::from_writer(-91, w), &mut cipher))
        .await
        .unwrap();
    assert_eq!(
        next(&mut game, &mut cipher).await,
        nro_protocol::build_capsule_select(1)
    );
    call(
        &state,
        Method::POST,
        "/api/commands",
        ident,
        Some(json!({"ids":["a"],"action":"stop"})),
        ORIGIN,
    )
    .await;
    wait(&state, |s| {
        !s.travel_retry_available
            && matches!(s.auto_status, nro_autos::AutoRunStatus::Stopped { .. })
    })
    .await;
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(retry),
            ORIGIN
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    call(
        &state,
        Method::POST,
        "/api/accounts/delete",
        ident,
        Some(json!({"ids":["a"]})),
        ORIGIN,
    )
    .await;
}
