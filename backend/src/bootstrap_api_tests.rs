use super::*;
use nro_core::{
    AccBootstrapConfig, DistributeTradeConfig, TradeDirection, TradeItemRule, TradeQueueConfig,
};

#[tokio::test]
async fn trade_two_way_and_bootstrap_configs_persist_in_vault_and_enforce_mutual_exclusion() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    // Lưu cấu hình 2 chiều + đa vật phẩm vào Vault
    let trade_cfg = TradeQueueConfig {
        mode: TradeDirection::OneToMany,
        sender_ids: vec!["s1".into()],
        receiver_id: Some("r1".into()),
        items: vec![TradeItemRule {
            item_id: 1581,
            keep_qty: 400_000,
            qty_per_trade: 200_000,
            trade_count: 0,
        }],
        distribute: DistributeTradeConfig {
            sender_id: Some("acc_A".into()),
            receiver_ids: vec!["acc_B".into(), "acc_C".into()],
            items: vec![
                TradeItemRule {
                    item_id: 1,
                    keep_qty: 0,
                    qty_per_trade: 100,
                    trade_count: 1,
                },
                TradeItemRule {
                    item_id: 2,
                    keep_qty: 5,
                    qty_per_trade: 10,
                    trade_count: 2,
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    let (st, _, res) = call(
        &state,
        Method::PUT,
        "/api/trade/config",
        ident,
        Some(serde_json::to_value(&trade_cfg).unwrap()),
        origin,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res["trade"]["mode"], "OneToMany");
    assert_eq!(res["trade"]["config"]["distribute"]["items"].as_array().unwrap().len(), 2);

    // Lưu cấu hình Tạo Acc Treo vào Vault
    let boot_cfg = AccBootstrapConfig {
        account_ids: vec!["new_01".into(), "new_02".into(), "new_01".into()],
        post_auto: AutoKind::AutoFarmQuai,
        action_delay_ms: 250,
        zeno_ticket_id: 1583,
    };
    let (st, _, res) = call(
        &state,
        Method::PUT,
        "/api/bootstrap/config",
        ident,
        Some(serde_json::to_value(&boot_cfg).unwrap()),
        origin,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        res["bootstrap"]["config"]["account_ids"],
        json!(["new_01", "new_02"])
    );
    assert_eq!(res["bootstrap"]["config"]["post_auto"], "AutoFarmQuai");

    // Kiểm tra dữ liệu đã lưu thật sự trong Vault và khôi phục lại qua AppState mới
    let vault2 = Vault::open(&dir, &dir.join("key")).unwrap();
    let stored2 = vault2.load().unwrap();
    assert_eq!(
        stored2.trade_config.as_ref().unwrap().mode,
        TradeDirection::OneToMany
    );
    assert_eq!(
        stored2.bootstrap_config.as_ref().unwrap().account_ids,
        vec!["new_01".to_string(), "new_02".to_string()]
    );

    // Kiểm tra start validation (acc_A chưa online -> 400) & stop trả 200
    let (st_start, _, err_body) = call(
        &state,
        Method::POST,
        "/api/bootstrap/start",
        ident,
        None,
        origin,
    )
    .await;
    assert_eq!(st_start, StatusCode::BAD_REQUEST);
    assert!(err_body["error"].as_str().unwrap().contains("acc_A"));

    let (st_stop, _, stop_body) = call(
        &state,
        Method::POST,
        "/api/bootstrap/stop",
        ident,
        None,
        origin,
    )
    .await;
    assert_eq!(st_stop, StatusCode::OK);
    assert_eq!(stop_body["bootstrap"]["running"], false);

    // World response có cả trade và bootstrap
    let (st_world, _, world_body) = call(&state, Method::GET, "/api/world", ident, None, origin).await;
    assert_eq!(st_world, StatusCode::OK);
    assert_eq!(world_body["trade"]["mode"], "OneToMany");
    assert_eq!(world_body["bootstrap"]["config"]["post_auto"], "AutoFarmQuai");
}

#[tokio::test]
async fn trade_restores_pending_checkpoint_and_requires_durable_stop() {
    let (state, dir) = setup().await;
    let (setup_token, setup_csrf) = identity(&state).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(call(&state, Method::PUT, "/api/servers/MOCK", Some((&setup_token, &setup_csrf)),
        Some(json!({"host":"127.0.0.1","port":port})), "https://frontend.example").await.0, StatusCode::OK);
    let mut anchor = account("anchor");
    anchor["server"] = json!("MOCK");
    assert_eq!(call(&state, Method::POST, "/api/accounts", Some((&setup_token, &setup_csrf)), Some(anchor), "https://frontend.example").await.0, StatusCode::OK);
    let mut stored = state.vault.load().unwrap();
    // Simulate a crash after recording intent but before confirming the second turn.
    let checkpoint = json!({
        "config": TradeQueueConfig { receiver_id: Some("anchor".into()), sender_ids: vec!["peer".into()], ..Default::default() },
        "active_peer_id": "peer",
        "plan": [[[1581, 100]], [[1581, 100]]],
        "turns_done": 1,
        "total_trades_done": 1,
        "total_items_traded": 100,
        "traded_by_item": {"1581": 100},
        "pending_accept": true,
        "recovery": {},
        "relocated_zone": null,
        "deadline_utc_ms": null
    });
    stored.trade_checkpoint = Some(serde_json::from_value(checkpoint).unwrap());
    state.vault.save(&stored).unwrap();
    drop(state);

    let vault = Vault::open(&dir, &dir.join("key")).unwrap();
    let stored = vault.load().unwrap();

    let state = AppState::new(
        vault,
        stored,
        WebConfig::new("http://127.0.0.1:8080", "https://frontend.example").unwrap(),
    );
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";
    let (status, _, body) = call(&state, Method::GET, "/api/world", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["trade"]["running"], true);
    assert_eq!(body["trade"]["total_trades_done"], 1);
    let expected_checkpoint = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let world = state.world.lock().await;
            if world.trade.config().sender_ids.is_empty() && world.stored.trade_checkpoint == world.trade.checkpoint() {
                break world.stored.trade_checkpoint.clone().unwrap();
            }
            drop(world);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await.unwrap();

    // Replace the synthetic vault's path with a directory so an atomic write cannot succeed.
    let vault_path = dir.join("dashboard.vault");
    let backup = dir.join("test-vault-backup");
    std::fs::rename(&vault_path, &backup).unwrap();
    std::fs::create_dir(&vault_path).unwrap();
    let (status, _, _) = call(&state, Method::POST, "/api/trade/stop", ident, None, origin).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    {
        let world = state.world.lock().await;
        assert!(world.trade.is_running());
        assert_eq!(
            world.stored.trade_checkpoint.as_ref(),
            Some(&expected_checkpoint)
        );
    }
    std::fs::rename(&vault_path, dir.join("test-vault-write-blocker")).unwrap();
    std::fs::rename(&backup, &vault_path).unwrap();

    let (status, _, body) =
        call(&state, Method::POST, "/api/trade/stop", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["trade"]["running"], false);
    assert!(state.vault.load().unwrap().trade_checkpoint.is_none());
}

#[tokio::test]
async fn stored_dashboard_without_trade_checkpoint_is_backward_compatible() {
    let (state, _) = setup().await;
    let stored = state.vault.load().unwrap();
    let mut json = serde_json::to_value(stored).unwrap();
    assert!(json
        .as_object_mut()
        .unwrap()
        .remove("trade_checkpoint")
        .is_some());
    let legacy: Stored = serde_json::from_value(json).unwrap();
    assert!(legacy.trade_checkpoint.is_none());
}
