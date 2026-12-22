use super::*;

const ORIGIN: &str = "https://frontend.example";

#[tokio::test]
async fn recovery_intents_require_auth_and_restart_farm_and_purchase_runners() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/servers/MOCK",
            ident,
            Some(json!({"host":"127.0.0.1","port":port})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    for id in ["safe", "buyer", "removed"] {
        let mut item = account(id);
        item["server"] = json!("MOCK");
        assert_eq!(
            call(
                &state,
                Method::POST,
                "/api/accounts",
                ident,
                Some(item),
                ORIGIN
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let farm =
        json!({"ids":["safe", "removed", "safe"],"action":"start","kind":AutoKind::AutoFarmQuai});
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            None,
            Some(farm.clone()),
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
            Some((&token, "wrong")),
            Some(farm.clone()),
            ORIGIN
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert!(state.vault.load().unwrap().auto_restart_intents.is_empty());
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(farm),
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
            "/api/commands",
            ident,
            Some(json!({"ids":["buyer"],"action":"start","kind":AutoKind::AutoMuaNhieu})),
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
            "/api/commands",
            ident,
            Some(json!({"ids":["removed"],"action":"disconnect"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let stored = state.vault.load().unwrap();
    assert_eq!(stored.auto_restart_intents.len(), 2);
    assert_eq!(
        stored.auto_restart_intents["safe"].kind,
        AutoKind::AutoFarmQuai
    );
    assert_eq!(
        stored.auto_restart_intents["buyer"].kind,
        AutoKind::AutoMuaNhieu
    );
    drop(state);

    let vault = Vault::open(&dir, &dir.join("key")).unwrap();
    let stored = vault.load().unwrap();
    let restarted = AppState::new(
        vault,
        stored,
        WebConfig::new("http://127.0.0.1:8080", ORIGIN).unwrap(),
    );
    use tokio::io::AsyncReadExt;
    // Both restored workers connect to the local mock, including the buyer.
    let mut sessions = Vec::new();
    for _ in 0..2 {
        let (mut game, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await.unwrap().unwrap();
        let mut header = [0; 3];
        tokio::time::timeout(Duration::from_secs(2), game.read_exact(&mut header))
            .await.unwrap().unwrap();
        assert_eq!(header, [229, 0, 0]);
        sessions.push(game);
    }

    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let world = restarted.world.lock().await;
            let buyer = world.manager.snapshot("buyer").unwrap();
            if buyer.auto_restart_record == Some(AutoKind::AutoMuaNhieu) {
                assert_eq!(buyer.active_auto_kind(), AutoKind::AutoMuaNhieu);
                assert_eq!(
                    world
                        .manager
                        .snapshot("removed")
                        .unwrap()
                        .auto_restart_generation,
                    0
                );
                break;
            }
            drop(world);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(150), listener.accept())
            .await
            .is_err()
    );
    assert!(restarted
        .vault
        .load()
        .unwrap()
        .auto_restart_intents
        .contains_key("buyer"));
    let (token, csrf) = identity(&restarted).await;
    assert_eq!(
        call(
            &restarted,
            Method::POST,
            "/api/commands",
            Some((&token, &csrf)),
            Some(json!({"ids":["buyer", "safe"],"action":"stop"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert!(restarted
        .vault
        .load()
        .unwrap()
        .auto_restart_intents
        .is_empty());
}

#[tokio::test]
async fn failed_vault_save_does_not_dispatch_explicit_start() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            ident,
            Some(account("a")),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    // A local vault bound to a missing directory makes the save fail without
    // modifying the original vault or depending on the randomly named temp file.
    let original = state;
    let state = AppState::new(
        Vault::open(&dir.join("missing"), &dir.join("key")).unwrap(),
        original.vault.load().unwrap(),
        original.config.clone(),
    );
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["a"],"action":"start","kind":AutoKind::AutoFarmQuai})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let world = state.world.lock().await;
    assert!(world.auto_restart_dispatched.is_empty());
    assert!(world.stored.auto_restart_intents.is_empty());
    assert!(original
        .vault
        .load()
        .unwrap()
        .auto_restart_intents
        .is_empty());
    assert_eq!(
        world.manager.snapshot("a").unwrap().auto_restart_generation,
        0
    );
}

#[tokio::test]
async fn restored_trade_holds_account_intent_until_released() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(call(&state, Method::PUT, "/api/servers/MOCK", ident,
        Some(json!({"host":"127.0.0.1","port":port})), ORIGIN).await.0, StatusCode::OK);
    let mut anchor = account("anchor");
    anchor["server"] = json!("MOCK");
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            ident,
            Some(anchor),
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
            "/api/commands",
            ident,
            Some(json!({"ids":["anchor"],"action":"start","kind":AutoKind::AutoMuaNhieu})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut stored = state.vault.load().unwrap();
    let config = TradeQueueConfig {
        receiver_id: Some("anchor".into()),
        sender_ids: vec!["peer".into()],
        ..TradeQueueConfig::default()
    };
    stored.trade_checkpoint = Some(
        serde_json::from_value(json!({
            "config": config,
            "active_peer_id":"peer", "plan":[], "turns_done":0,
            "total_trades_done":0, "total_items_traded":0, "traded_by_item":{},
            "pending_accept":true, "recovery":{}, "relocated_zone":null, "deadline_utc_ms":null
        }))
        .unwrap(),
    );
    state.vault.save(&stored).unwrap();
    drop(state);
    let vault = Vault::open(&dir, &dir.join("key")).unwrap();
    let stored = vault.load().unwrap();
    let restarted = AppState::new(
        vault,
        stored,
        WebConfig::new("http://127.0.0.1:8080", ORIGIN).unwrap(),
    );
    let (token, csrf) = identity(&restarted).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    {
        let mut world = restarted.world.lock().await;
        assert!(world.trade.reserves_account("anchor"));
        assert!(world.reconcile_auto_intents().is_empty());
        assert!(world.auto_restart_dispatched.is_empty());
    }
    assert_eq!(
        call(
            &restarted,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["anchor"],"action":"stop"})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert!(restarted
        .vault
        .load()
        .unwrap()
        .auto_restart_intents
        .contains_key("anchor"));
    assert_eq!(
        call(
            &restarted,
            Method::POST,
            "/api/trade/stop",
            ident,
            None,
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let world = restarted.world.lock().await;
            let snapshot = world.manager.snapshot("anchor").unwrap();
            if snapshot.auto_restart_record == Some(AutoKind::AutoMuaNhieu) {
                break;
            }
            drop(world);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

#[test]
fn legacy_review_intent_loads_as_a_regular_restart() {
    let intent: crate::store::AutoRestartIntent = serde_json::from_value(json!({
        "kind": "AutoMuaNhieu", "policy": "Review"
    })).unwrap();
    assert_eq!(intent.kind, AutoKind::AutoMuaNhieu);
    assert_eq!(serde_json::to_value(intent).unwrap(), json!({"kind": "AutoMuaNhieu"}));
}
