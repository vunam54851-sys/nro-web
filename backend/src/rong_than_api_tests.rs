use super::*;

#[tokio::test]
async fn rong_than_bootstrap_settings_world_and_commands() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";

    let (status, _, boot) = call(&state, Method::GET, "/api/bootstrap", ident, None, origin).await;
    assert_eq!(status, StatusCode::OK);
    let supported = boot["supported_autos"].as_array().unwrap();
    assert!(supported.iter().any(|v| v == "AutoRongThan"));
    assert_eq!(boot["defaults"]["auto_rong_than"]["target_map_id"], 7);
    assert_eq!(boot["defaults"]["auto_rong_than"]["wish"], "KhiVan20");
    assert_eq!(boot["defaults"]["auto_rong_than"]["pre_login_secs"], 12);
    assert_eq!(boot["defaults"]["auto_rong_than"]["spam_delay_ms"], 100);

    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            ident,
            Some(account("rt1")),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );

    let mut cfg = ToolSettings::default();
    cfg.auto_rong_than.target_map_id = 0;
    cfg.auto_rong_than.target_map_name = "Làng Aru".into();
    cfg.auto_rong_than.switch_to_empty_zone = true;
    cfg.auto_rong_than.wish = nro_autos::DragonWishKind::GiauCo2TyVang;
    cfg.auto_rong_than.pre_login_secs = 15;
    cfg.auto_rong_than.spam_delay_ms = 120;
    cfg.auto_rong_than.target_wishes = 5;

    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["rt1"],"settings":cfg})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );

    let mut world_json = Value::Null;
    for _ in 0..50 {
        let (st, _, body) = call(
            &state,
            Method::GET,
            "/api/world?account=rt1",
            ident,
            None,
            origin,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        world_json = body;
        if world_json["detail"]["settings"]["auto_rong_than"]["target_map_id"] == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(world_json["accounts"][0]["rong_than_done"], 0);
    assert!(world_json["detail"]["rong_than_stats"].is_object());
    assert_eq!(
        world_json["detail"]["settings"]["auto_rong_than"]["wish"],
        "GiauCo2TyVang"
    );

    // Invalid pre_login_secs rejected
    let mut bad_cfg = ToolSettings::default();
    bad_cfg.auto_rong_than.pre_login_secs = 1;
    assert!(validate_settings(&bad_cfg).is_err());

    for payload in [
        json!({"ids":["rt1"],"action":"start","kind":"AutoRongThan"}),
        json!({"ids":["rt1"],"action":"reset_rong_than_stats"}),
        json!({"ids":["rt1"],"action":"stop"}),
    ] {
        assert_eq!(
            call(&state, Method::POST, "/api/commands", ident, Some(payload), origin)
                .await
                .0,
            StatusCode::OK
        );
    }
}
