use super::*;

#[tokio::test]
async fn san_boss_bootstrap_settings_and_validation() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    let (status, _, boot) = call(&state, Method::GET, "/api/bootstrap", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    let supported = boot["supported_autos"].as_array().unwrap();
    assert!(supported.iter().any(|v| v == "AutoSanBoss"));
    assert_eq!(boot["defaults"]["auto_san_boss"]["use_detector_normal"], true);
    assert_eq!(boot["defaults"]["auto_san_boss"]["boss_damage_timeout_sec"], 5);
    assert_eq!(boot["defaults"]["auto_san_boss"]["fight_until_boss_dead"], false);
    assert_eq!(boot["defaults"]["auto_san_boss"]["pick_while_fighting"], false);
    assert_eq!(boot["defaults"]["auto_san_boss"]["auto_attack_ak"], false);
    assert_eq!(boot["defaults"]["auto_san_boss"]["attack_after_pk_delay_ms"], 0);
    assert_eq!(boot["defaults"]["auto_san_boss"]["pause_on_early_attack_penalty"], true);
    assert_eq!(boot["defaults"]["auto_san_boss"]["early_attack_penalty_wait_ms"], 5100);
    assert_eq!(boot["defaults"]["auto_san_boss"]["fast_hunt_mode"], true);
    assert_eq!(boot["defaults"]["auto_san_boss"]["auto_linh_hoi_phap_tac"], false);
    assert_eq!(boot["defaults"]["auto_san_boss"]["linh_hoi_discard_types_count"], 3);
    assert_eq!(boot["defaults"]["auto_san_boss"]["linh_hoi_min_keep_per_item"], 2);
    assert_eq!(boot["defaults"]["auto_san_boss"]["linh_hoi_ruby_box_use_qty"], 25_000);

    assert_eq!(
        call(&state, Method::POST, "/api/accounts", ident, Some(account("boss1")), origin)
            .await
            .0,
        StatusCode::OK
    );

    let mut cfg = ToolSettings::default();
    cfg.auto_san_boss.use_detector_normal = true;
    cfg.auto_san_boss.use_detector_vip = true;
    cfg.auto_san_boss.delay_switch_boss_ms = 800;
    cfg.auto_san_boss.boss_damage_timeout_sec = 99_999;
    cfg.auto_san_boss.fight_until_boss_dead = true;
    cfg.auto_san_boss.pick_while_fighting = true;
    cfg.auto_san_boss.home_rescan_delay_ms = 1200;
    cfg.auto_san_boss.eat_pean_percent = 65;
    cfg.auto_san_boss.tan_sat_nguoi = true;
    cfg.auto_san_boss.attack_after_pk_delay_ms = 250;
    cfg.auto_san_boss.pause_on_early_attack_penalty = true;
    cfg.auto_san_boss.early_attack_penalty_wait_ms = 5300;
    cfg.auto_san_boss.fast_hunt_mode = false;
    cfg.auto_san_boss.selected_bosses_normal = vec!["Fide Đại Đế".into()];
    cfg.auto_san_boss.selected_bosses_vip = vec!["Xen Bọ Hung".into()];
    cfg.auto_san_boss.selected_skill_ids = vec![0, 4];

    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["boss1"],"settings":cfg})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );

    let stored = state.vault.load().unwrap();
    let saved = stored.core().effective_settings(&stored.accounts.accounts[0]);
    assert_eq!(saved.auto_san_boss.selected_bosses_normal, vec!["Fide Đại Đế"]);
    assert_eq!(saved.auto_san_boss.selected_bosses_vip, vec!["Xen Bọ Hung"]);
    assert_eq!(saved.auto_san_boss.selected_skill_ids, vec![0, 4]);
    assert_eq!(saved.auto_san_boss.boss_damage_timeout_sec, 99_999);
    assert!(saved.auto_san_boss.fight_until_boss_dead);
    assert!(saved.auto_san_boss.pick_while_fighting);
    assert!(!saved.auto_san_boss.fast_hunt_mode);

    let mut world_json = Value::Null;
    for _ in 0..50 {
        let (status, _, body) = call(
            &state,
            Method::GET,
            "/api/world?account=boss1",
            ident,
            None,
            origin,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        world_json = body;
        if world_json["detail"]["settings"]["auto_san_boss"]["selected_bosses_normal"]
            == json!(["Fide Đại Đế"])
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(world_json["accounts"][0]["san_boss_killed"], 0);
    assert_eq!(world_json["accounts"][0]["san_boss_ks"], 0);
    assert_eq!(world_json["accounts"][0]["san_boss_skipped"], 0);
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["boss_damage_timeout_sec"],
        99_999
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["fight_until_boss_dead"],
        true
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["pick_while_fighting"],
        true
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["attack_after_pk_delay_ms"],
        250
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["early_attack_penalty_wait_ms"],
        5300
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["selected_bosses_normal"],
        json!(["Fide Đại Đế"])
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["selected_bosses_vip"],
        json!(["Xen Bọ Hung"])
    );
    assert_eq!(
        world_json["detail"]["settings"]["auto_san_boss"]["selected_skill_ids"],
        json!([0, 4])
    );
    assert!(world_json["detail"]["san_boss_stats"].is_object());
    assert!(world_json["detail"]["boss_list_normal"].is_array());
    assert!(world_json["detail"]["boss_list_vip"].is_array());
    assert!(world_json["detail"]["skills"].is_array());

    // Reject out-of-range auto_san_boss fields
    let mut bad_cfg = ToolSettings::default();
    bad_cfg.auto_san_boss.delay_switch_boss_ms = 10;
    assert!(validate_settings(&bad_cfg).is_err());

    let mut bad_timeout = ToolSettings::default();
    bad_timeout.auto_san_boss.boss_damage_timeout_sec = 0;
    assert!(validate_settings(&bad_timeout).is_err());

    let mut bad_timeout_high = ToolSettings::default();
    bad_timeout_high.auto_san_boss.boss_damage_timeout_sec = 1_000_000;
    assert!(validate_settings(&bad_timeout_high).is_err());

    let mut bad_lead = ToolSettings::default();
    bad_lead.auto_san_boss.boss_teleport_lead_ms = 20_000;
    assert!(validate_settings(&bad_lead).is_err());

    let mut bad_pk_delay = ToolSettings::default();
    bad_pk_delay.auto_san_boss.attack_after_pk_delay_ms = 6_000;
    assert!(validate_settings(&bad_pk_delay).is_err());

    let mut bad_penalty_low = ToolSettings::default();
    bad_penalty_low.auto_san_boss.early_attack_penalty_wait_ms = 100;
    assert!(validate_settings(&bad_penalty_low).is_err());

    let mut bad_penalty_high = ToolSettings::default();
    bad_penalty_high.auto_san_boss.early_attack_penalty_wait_ms = 40_000;
    assert!(validate_settings(&bad_penalty_high).is_err());

    let mut bad_rescan = ToolSettings::default();
    bad_rescan.auto_san_boss.home_rescan_delay_ms = 50;
    assert!(validate_settings(&bad_rescan).is_err());

    let mut bad_pean = ToolSettings::default();
    bad_pean.auto_san_boss.eat_pean_percent = 99;
    assert!(validate_settings(&bad_pean).is_err());

    let mut bad_skill = ToolSettings::default();
    bad_skill.auto_san_boss.selected_skill_ids = vec![-1];
    assert!(validate_settings(&bad_skill).is_err());

    let mut bad_boss_count = ToolSettings::default();
    bad_boss_count.auto_san_boss.selected_bosses_normal = (0..257).map(|i| format!("Boss {i}")).collect();
    assert!(validate_settings(&bad_boss_count).is_err());

    let mut bad_disc_mins = ToolSettings::default();
    bad_disc_mins.auto_disconnect_minutes = 0;
    assert!(validate_settings(&bad_disc_mins).is_err());

    let mut bad_disc_max = ToolSettings::default();
    bad_disc_max.auto_disconnect_minutes = 20_000;
    assert!(validate_settings(&bad_disc_max).is_err());

    let mut conflict_hao_tai = ToolSettings::default();
    conflict_hao_tai.disconnect_on_hao_tai = true;
    conflict_hao_tai.auto_san_boss.skip_hao_tai = true;
    assert!(validate_settings(&conflict_hao_tai).is_err());

    for bad_types in [0, 19] {
        let mut c = ToolSettings::default();
        c.auto_san_boss.linh_hoi_discard_types_count = bad_types;
        assert!(validate_settings(&c).is_err());
    }
    for bad_keep in [0, 100] {
        let mut c = ToolSettings::default();
        c.auto_san_boss.linh_hoi_min_keep_per_item = bad_keep;
        assert!(validate_settings(&c).is_err());
    }
    for bad_ruby in [0, 10_000_001] {
        let mut c = ToolSettings::default();
        c.auto_san_boss.linh_hoi_ruby_box_use_qty = bad_ruby;
        assert!(validate_settings(&c).is_err());
    }

    let mut trade_cfg = nro_core::TradeQueueConfig::default();
    trade_cfg.auto_disconnect_hours_enabled = true;
    trade_cfg.auto_disconnect_minutes = 180;
    let (st, _, trade_res) = call(
        &state,
        Method::PUT,
        "/api/trade/config",
        ident,
        Some(serde_json::to_value(trade_cfg).unwrap()),
        origin,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(trade_res["trade"]["config"]["auto_disconnect_hours_enabled"], true);
    assert_eq!(trade_res["trade"]["config"]["auto_disconnect_minutes"], 180);
}

#[tokio::test]
async fn san_boss_commands_are_accepted() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    call(&state, Method::POST, "/api/accounts", ident, Some(account("boss2")), origin).await;

    for payload in [
        json!({"ids":["boss2"],"action":"scan_boss_list","vip":false}),
        json!({"ids":["boss2"],"action":"scan_boss_list","vip":true}),
        json!({"ids":["boss2"],"action":"refresh_skills"}),
        json!({"ids":["boss2"],"action":"reset_san_boss_stats"}),
        json!({"ids":["boss2"],"action":"start","kind":"AutoSanBoss"}),
    ] {
        assert_eq!(
            call(&state, Method::POST, "/api/commands", ident, Some(payload), origin)
                .await
                .0,
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn noel_and_van_khi_bootstrap_settings_validation_and_commands() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    let (status, _, boot) = call(&state, Method::GET, "/api/bootstrap", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    let supported = boot["supported_autos"].as_array().unwrap();
    assert!(supported.iter().any(|v| v == "AutoSanQuaNoel"));
    assert!(supported.iter().any(|v| v == "AutoSanVanKhi"));
    assert_eq!(boot["defaults"]["auto_san_qua_noel"]["fight_until_boss_dead"], true);
    assert_eq!(boot["defaults"]["auto_san_qua_noel"]["auto_pick"], true);
    assert_eq!(boot["defaults"]["auto_san_qua_noel"]["pick_while_fighting"], true);
    assert_eq!(boot["defaults"]["auto_san_qua_noel"]["noel_auto_pick_all"], true);
    assert_eq!(boot["defaults"]["auto_san_van_khi"]["follow_only_no_attack"], true);

    assert_eq!(
        call(&state, Method::POST, "/api/accounts", ident, Some(account("noel1")), origin)
            .await
            .0,
        StatusCode::OK
    );

    let mut cfg = ToolSettings::default();
    cfg.auto_san_boss.selected_bosses_normal = vec!["Boss Thường".into()];
    cfg.auto_san_qua_noel.selected_bosses_normal = vec!["Boss Noel".into()];
    cfg.auto_san_qua_noel.noel_auto_pick_all = false;
    cfg.auto_san_qua_noel.noel_item_ids = vec![1900, 1901];
    cfg.auto_san_van_khi.selected_bosses_normal = vec!["Boss Vận Khí".into()];
    cfg.auto_san_van_khi.follow_only_no_attack = false;

    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["noel1"],"settings":cfg})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );

    let stored = state.vault.load().unwrap();
    let saved = stored.core().effective_settings(&stored.accounts.accounts[0]);
    assert_eq!(saved.auto_san_boss.selected_bosses_normal, vec!["Boss Thường"]);
    assert_eq!(saved.auto_san_qua_noel.selected_bosses_normal, vec!["Boss Noel"]);
    assert!(!saved.auto_san_qua_noel.noel_auto_pick_all);
    assert_eq!(saved.auto_san_qua_noel.noel_item_ids, vec![1900, 1901]);
    assert_eq!(saved.auto_san_van_khi.selected_bosses_normal, vec!["Boss Vận Khí"]);
    assert!(!saved.auto_san_van_khi.follow_only_no_attack);

    let mut bad_noel_neg = ToolSettings::default();
    bad_noel_neg.auto_san_qua_noel.noel_item_ids = vec![-1];
    assert!(validate_settings(&bad_noel_neg).is_err());

    let mut bad_noel_len = ToolSettings::default();
    bad_noel_len.auto_san_qua_noel.noel_item_ids = (0..257).map(|i| i as i16).collect();
    assert!(validate_settings(&bad_noel_len).is_err());

    let mut conflict_noel = ToolSettings::default();
    conflict_noel.disconnect_on_hao_tai = true;
    conflict_noel.auto_san_qua_noel.skip_hao_tai = true;
    assert!(validate_settings(&conflict_noel).is_err());

    let mut conflict_vk = ToolSettings::default();
    conflict_vk.disconnect_on_hao_tai = true;
    conflict_vk.auto_san_van_khi.skip_hao_tai = true;
    assert!(validate_settings(&conflict_vk).is_err());

    // Reroll & multi-acc validation & roundtrip
    let mut ok_reroll = ToolSettings::default();
    ok_reroll.auto_san_boss.detector_reroll = true;
    ok_reroll.auto_san_boss.reroll_check_delay_ms = 50;
    ok_reroll.auto_san_boss.max_reroll_attempts = 100;
    ok_reroll.auto_san_boss.multi_acc_role = 1;
    ok_reroll.auto_san_boss.multi_acc_group = 9;
    assert!(validate_settings(&ok_reroll).is_ok());

    for bad_delay in [49, 3_001] {
        let mut c = ToolSettings::default();
        c.auto_san_boss.reroll_check_delay_ms = bad_delay;
        assert!(validate_settings(&c).is_err());
    }
    for bad_attempts in [0, 101] {
        let mut c = ToolSettings::default();
        c.auto_san_qua_noel.max_reroll_attempts = bad_attempts;
        assert!(validate_settings(&c).is_err());
    }
    for bad_role in [-1, 4] {
        let mut c = ToolSettings::default();
        c.auto_san_van_khi.multi_acc_role = bad_role;
        assert!(validate_settings(&c).is_err());
    }
    for bad_group in [0, 10] {
        let mut c = ToolSettings::default();
        c.auto_san_boss.multi_acc_group = bad_group;
        assert!(validate_settings(&c).is_err());
    }

    for kind in ["AutoSanQuaNoel", "AutoSanVanKhi"] {
        assert_eq!(
            call(
                &state,
                Method::POST,
                "/api/commands",
                ident,
                Some(json!({"ids":["noel1"],"action":"start","kind":kind})),
                origin
            )
            .await
            .0,
            StatusCode::OK
        );
    }
}
