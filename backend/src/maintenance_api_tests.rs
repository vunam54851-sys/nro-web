use super::*;

#[tokio::test]
async fn discard_and_coupon_settings_validate_persist_in_presets_and_export_import() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let auth = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";
    let mut settings = ToolSettings::default();
    settings.auto_discard.enabled = true;
    settings.auto_discard.item_ids = vec![1436, 100];
    settings.auto_gop.coupon_refill_enabled = true;
    settings.auto_gop.coupon_target = 123000;
    validate_settings(&settings).unwrap();
    for case in 0..6 {
        let mut bad = settings.clone();
        match case {
            0 => bad.auto_gop.coupon_target = 0,
            1 => bad.auto_gop.coupon_batch = 1001,
            2 => bad.auto_gop.coupon_delay_ms = 49,
            3 => bad.auto_gop.coupon_retry_seconds = 9,
            4 => bad.auto_discard.delay_ms = 99,
            _ => bad.auto_discard.item_ids = vec![-1],
        }
        assert!(validate_settings(&bad).is_err());
    }
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            auth,
            Some(account("maintenance")),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/presets/maintenance",
            auth,
            Some(json!({"label":"Maintenance fixture","settings":settings})),
            origin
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
            auth,
            Some(json!({"ids":["maintenance"],"name":"maintenance"})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    let restored = Vault::open(&dir, &dir.join("key")).unwrap().load().unwrap();
    assert_eq!(restored.presets.presets["maintenance"].settings, settings);
    let (_, _, bundle) = call(
        &state,
        Method::POST,
        "/api/accounts/export",
        auth,
        Some(json!({"ids":["maintenance"]})),
        origin,
    )
    .await;
    assert_eq!(
        bundle["presets"]["maintenance"]["settings"]["auto_discard"]["item_ids"],
        json!([1436, 100])
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts/import",
            auth,
            Some(json!({"json":bundle.to_string(),"preview":true})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
}
