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
