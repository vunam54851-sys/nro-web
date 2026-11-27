use super::*;
const ORIGIN: &str = "https://frontend.example";

#[tokio::test]
async fn transfer_preview_export_update_by_id_and_preset_survive_restart() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let auth = Some((token.as_str(), csrf.as_str()));
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            auth,
            Some(account("a")),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status, headers, mut bundle) = call(
        &state,
        Method::POST,
        "/api/accounts/export",
        auth,
        Some(json!({"ids":["a"]})),
        ORIGIN,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers["cache-control"]
        .to_str()
        .unwrap()
        .contains("no-store"));
    assert_eq!(bundle["accounts"][0]["password"], "unique-game-secret-test");
    assert!(bundle.get("owner").is_none());
    bundle["accounts"][0]["username"] = json!("updated-fixture");
    bundle["accounts"][0]["auto_connect"] = json!(true);
    let mut second = bundle["accounts"][0].clone();
    second["id"] = json!("b");
    bundle["accounts"].as_array_mut().unwrap().push(second);
    bundle["presets"]["default_farm"]["settings"]["reconnect_wait_minutes"] = json!(9);
    let vault_before = std::fs::read(dir.join("dashboard.vault")).unwrap();
    let (status, _, preview) = call(
        &state,
        Method::POST,
        "/api/accounts/import",
        auth,
        Some(json!({"json":bundle.to_string(),"preview":true})),
        ORIGIN,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["report"]["updated"], 1);
    assert_eq!(preview["report"]["added"], 1);
    assert!(!preview.to_string().contains("unique-game-secret-test"));
    assert_eq!(
        std::fs::read(dir.join("dashboard.vault")).unwrap(),
        vault_before
    );
    assert_eq!(state.world.lock().await.stored.accounts.accounts.len(), 1);
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts/import",
            auth,
            Some(json!({"json":bundle.to_string()})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    {
        let world = state.world.lock().await;
        assert_eq!(world.stored.accounts.accounts.len(), 2);
        assert!(world
            .manager
            .snapshots()
            .iter()
            .all(|s| matches!(s.connection, nro_core::ConnectionStatus::Offline)));
        assert_eq!(
            world
                .manager
                .snapshot("a")
                .unwrap()
                .settings
                .reconnect_wait_minutes,
            9
        );
    }
    // Explicit overwrite uses the existing preset API and updates persistent data.
    let mut preset = bundle["presets"]["default_farm"].clone();
    preset["settings"]["reconnect_wait_minutes"] = json!(11);
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/presets/default_farm",
            auth,
            Some(preset),
            ORIGIN
        )
        .await
        .0,
        StatusCode::OK
    );
    let restored = Vault::open(&dir, &dir.join("key")).unwrap().load().unwrap();
    assert_eq!(
        restored.presets.presets["default_farm"]
            .settings
            .reconnect_wait_minutes,
        11
    );
    assert_eq!(restored.accounts.accounts.len(), 2);
    assert_eq!(restored.accounts.accounts[0].username, "updated-fixture");
    // Runtime intent/counters never leak into backups or override the owner.
    assert_eq!(restored.owner.username, "admin");
    let (_, _, meta) = call(&state, Method::GET, "/api/bootstrap", auth, None, ORIGIN).await;
    assert!(!meta.to_string().contains("unique-game-secret-test"));
}

#[tokio::test]
async fn transfer_requires_auth_csrf_and_rejects_invalid_or_failed_import_without_mutation() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    for path in ["/api/accounts/export", "/api/accounts/import"] {
        assert_eq!(
            call(&state, Method::POST, path, None, Some(json!({})), ORIGIN)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(
                &state,
                Method::POST,
                path,
                Some((&token, "wrong")),
                Some(json!({})),
                ORIGIN
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    let auth = Some((token.as_str(), csrf.as_str()));
    let mut accounts = nro_core::AccountsFile::default();
    accounts
        .accounts
        .push(serde_json::from_value(account("a")).unwrap());
    let mut bundle = serde_json::to_value(
        nro_core::account_transfer::export(&accounts, &Default::default(), &[]).unwrap(),
    )
    .unwrap();
    let before = std::fs::read(dir.join("dashboard.vault")).unwrap();
    bundle["presets"]["default_farm"]["settings"]["auto_mua_nhieu"]["delay_ms"] = json!(0);
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts/import",
            auth,
            Some(json!({"json":bundle.to_string()})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(std::fs::read(dir.join("dashboard.vault")).unwrap(), before);
    bundle["presets"]["default_farm"]["settings"]["auto_mua_nhieu"]["delay_ms"] = json!(600);
    std::fs::rename(dir.join("dashboard.vault"), dir.join("saved.vault")).unwrap();
    std::fs::create_dir(dir.join("dashboard.vault")).unwrap();
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts/import",
            auth,
            Some(json!({"json":bundle.to_string()})),
            ORIGIN
        )
        .await
        .0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let world = state.world.lock().await;
    assert!(world.stored.accounts.accounts.is_empty());
    assert!(world.manager.snapshots().is_empty());
    assert_eq!(std::fs::read(dir.join("saved.vault")).unwrap(), before);
}
