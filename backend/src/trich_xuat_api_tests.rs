use super::*;
use nro_autos::TrichXuatItemEntry;

#[tokio::test]
async fn trich_xuat_bootstrap_settings_location_and_validation() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    let (status, _, boot) = call(&state, Method::GET, "/api/bootstrap", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    let supported = boot["supported_autos"].as_array().unwrap();
    assert!(supported.iter().any(|v| v == "AutoTrichXuat"));
    assert_eq!(boot["defaults"]["auto_trich_xuat"]["extract_delay_seconds"], 60);

    assert_eq!(
        call(&state, Method::POST, "/api/accounts", ident, Some(account("tx1")), origin)
            .await
            .0,
        StatusCode::OK
    );

    let mut cfg = ToolSettings::default();
    cfg.auto_trich_xuat.extract_enabled = true;
    cfg.auto_trich_xuat.extract_delay_seconds = 90;
    cfg.auto_trich_xuat.menu_retry_delay_ms = 350;
    cfg.auto_trich_xuat.hide_ui = true;
    cfg.auto_trich_xuat.item_auto_enabled = true;
    cfg.auto_trich_xuat.use_saved_location = true;
    cfg.auto_trich_xuat.saved_map_id = 5;
    cfg.auto_trich_xuat.saved_map_name = "Đảo Kamê".into();
    cfg.auto_trich_xuat.saved_zone_id = 7;
    cfg.auto_trich_xuat.saved_x = 180;
    cfg.auto_trich_xuat.saved_y = 336;
    cfg.auto_trich_xuat.items = vec![TrichXuatItemEntry {
        item_id: 2001,
        item_name: "Đan Dược".into(),
        delay_seconds: 1800,
        delay_ms: None,
        enabled: true,
    }];

    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["tx1"],"settings":cfg})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );

    let stored = state.vault.load().unwrap();
    let saved = stored.core().effective_settings(&stored.accounts.accounts[0]);
    assert_eq!(saved.auto_trich_xuat.saved_zone_id, 7);
    assert_eq!(saved.auto_trich_xuat.saved_x, 180);
    assert_eq!(saved.auto_trich_xuat.items.len(), 1);

    let mut world_json = Value::Null;
    for _ in 0..50 {
        let (status, _, body) = call(
            &state,
            Method::GET,
            "/api/world?account=tx1",
            ident,
            None,
            origin,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        world_json = body;
        if world_json["detail"]["settings"]["auto_trich_xuat"]["saved_zone_id"] == json!(7) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(world_json["accounts"][0]["trich_xuat_done"], 0);
    assert_eq!(world_json["accounts"][0]["trich_xuat_items"], 0);
    assert_eq!(
        world_json["detail"]["settings"]["auto_trich_xuat"]["saved_map_name"],
        json!("Đảo Kamê")
    );
    assert!(world_json["detail"]["trich_xuat_stats"].is_object());

    // Reject out-of-range fields
    let mut bad_delay = ToolSettings::default();
    bad_delay.auto_trich_xuat.extract_delay_seconds = 0;
    assert!(validate_settings(&bad_delay).is_err());

    let mut bad_retry = ToolSettings::default();
    bad_retry.auto_trich_xuat.menu_retry_delay_ms = 50;
    assert!(validate_settings(&bad_retry).is_err());

    let mut bad_item_id = ToolSettings::default();
    bad_item_id.auto_trich_xuat.items.push(TrichXuatItemEntry {
        item_id: -1,
        item_name: "Sai".into(),
        delay_seconds: 60,
        delay_ms: None,
        enabled: true,
    });
    assert!(validate_settings(&bad_item_id).is_err());

    let mut bad_item_delay = ToolSettings::default();
    bad_item_delay.auto_trich_xuat.items.push(TrichXuatItemEntry {
        item_id: 1581,
        item_name: "Quá nhanh".into(),
        delay_seconds: 1,
        delay_ms: None,
        enabled: true,
    });
    assert!(validate_settings(&bad_item_delay).is_err());
}

#[tokio::test]
async fn trich_xuat_commands_are_accepted() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    call(&state, Method::POST, "/api/accounts", ident, Some(account("tx2")), origin).await;

    for payload in [
        json!({"ids":["tx2"],"action":"reset_trich_xuat_stats"}),
        json!({"ids":["tx2"],"action":"start","kind":"AutoTrichXuat"}),
    ] {
        assert_eq!(
            call(&state, Method::POST, "/api/commands", ident, Some(payload), origin)
                .await
                .0,
            StatusCode::OK
        );
    }
}

#[test]
fn farm_quai_item_delay_allows_one_to_four_seconds_and_rejects_zero() {
    for valid_delay in [1, 4] {
        let mut settings = ToolSettings::default();
        settings.auto_farm_quai.items.push(TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: valid_delay,
            delay_ms: None,
            enabled: true,
        });
        assert!(validate_settings(&settings).is_ok());
    }

    for invalid_delay in [0, 86_401] {
        let mut settings = ToolSettings::default();
        settings.auto_farm_quai.items.push(TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: invalid_delay,
            delay_ms: None,
            enabled: true,
        });
        assert!(validate_settings(&settings).is_err());
    }

    for (valid_ms, fallback_sec) in [(5, 1), (500, 0), (1_500, 2), (86_400_000, 86_400)] {
        let mut settings = ToolSettings::default();
        settings.auto_farm_quai.items.push(TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: fallback_sec,
            delay_ms: Some(valid_ms),
            enabled: true,
        });
        assert!(validate_settings(&settings).is_ok());
    }

    for invalid_ms in [4, 0, -1, 86_400_001] {
        let mut settings = ToolSettings::default();
        settings.auto_farm_quai.items.push(TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: 1,
            delay_ms: Some(invalid_ms),
            enabled: true,
        });
        assert!(validate_settings(&settings).is_err());
    }

    let mut tx_ms_too_fast = ToolSettings::default();
    tx_ms_too_fast.auto_trich_xuat.items.push(TrichXuatItemEntry {
        item_id: 1581,
        item_name: "Quá nhanh".into(),
        delay_seconds: 1,
        delay_ms: Some(500),
        enabled: true,
    });
    assert!(validate_settings(&tx_ms_too_fast).is_err());
}
