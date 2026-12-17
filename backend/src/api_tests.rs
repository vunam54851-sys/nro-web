use super::*;
use crate::store::Owner;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use std::path::PathBuf;
use tower::ServiceExt;

const PASSWORD: &str = "synthetic-test-only-password";

#[path = "capsule_api_tests.rs"]
mod capsule;

async fn setup() -> (AppState, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(format!("web-test-{}", auth::token()));
    let key = dir.join("key");
    Vault::initialize(
        &dir,
        &key,
        Owner {
            username: "admin".into(),
            password_hash: auth::password_hash(PASSWORD).unwrap(),
        },
    )
    .unwrap();
    let vault = Vault::open(&dir, &key).unwrap();
    let stored = vault.load().unwrap();
    (
        AppState::new(
            vault,
            stored,
            WebConfig::new("http://127.0.0.1:8080", "https://frontend.example").unwrap(),
        ),
        dir,
    )
}
async fn call(
    state: &AppState,
    method: Method,
    path: &str,
    identity: Option<(&str, &str)>,
    body: Option<Value>,
    origin: &str,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("origin", origin);
    if let Some((token, csrf)) = identity {
        req = req
            .header("authorization", format!("Bearer {token}"))
            .header("x-csrf-token", csrf);
    }
    let request = if let Some(body) = body {
        req.header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        req.body(Body::empty()).unwrap()
    };
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, body)
}
async fn identity(state: &AppState) -> (String, String) {
    let (status, _, body) = call(
        state,
        Method::POST,
        "/api/login",
        None,
        Some(json!({"username":"admin","password":PASSWORD,"bearer":true})),
        "https://frontend.example",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    (
        body["token"].as_str().unwrap().into(),
        body["csrf"].as_str().unwrap().into(),
    )
}
fn account(id: &str) -> Value {
    json!({"id":id,"server":"PROJ1","username":"fake-game-user","password":"unique-game-secret-test","preset":"default_farm","auto_connect":false})
}

#[tokio::test]
async fn api_requires_auth_csrf_allowed_origin_and_logout_revokes_session() {
    let (state, _) = setup().await;
    assert_eq!(
        call(
            &state,
            Method::GET,
            "/api/bootstrap",
            None,
            None,
            "http://127.0.0.1:8080"
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (token, csrf) = identity(&state).await;
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            Some((&token, "wrong")),
            Some(account("a")),
            "https://frontend.example"
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            Some((&token, &csrf)),
            Some(account("a")),
            "https://evil.example"
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, headers, _) = call(
        &state,
        Method::OPTIONS,
        "/api/accounts",
        None,
        None,
        "https://frontend.example",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        headers["access-control-allow-origin"],
        "https://frontend.example"
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/logout",
            Some((&token, &csrf)),
            None,
            "https://frontend.example"
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &state,
            Method::GET,
            "/api/bootstrap",
            Some((&token, &csrf)),
            None,
            "https://frontend.example"
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn account_settings_preset_delete_persist_encrypted_and_never_return_password() {
    let (state, dir) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts",
            ident,
            Some(account("a")),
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
            "/api/accounts",
            ident,
            Some(account("a")),
            origin
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let mut cfg = ToolSettings::default();
    cfg.auto_mua_nhieu.target_item_id = 1581;
    cfg.auto_mua_nhieu.delay_ms = 600;
    cfg.reconnect_wait_minutes = 7;
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/settings",
            ident,
            Some(json!({"ids":["a"],"settings":cfg})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut edit = account("a");
    edit["password"] = json!("");
    edit["username"] = json!("edited-user");
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/accounts/a",
            ident,
            Some(edit),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    let stored = state.vault.load().unwrap();
    let item = &stored.accounts.accounts[0];
    assert_eq!(item.password, "unique-game-secret-test");
    assert_eq!(
        item.overrides.as_ref().unwrap().auto_mua_nhieu.delay_ms,
        600
    );
    let (_, _, body) = call(&state, Method::GET, "/api/bootstrap", ident, None, origin).await;
    assert!(!body.to_string().contains("unique-game-secret-test"));
    assert!(body["accounts"][0].get("password").is_none());
    let bytes = std::fs::read(dir.join("dashboard.vault")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("unique-game-secret-test"));
    assert_eq!(
        call(
            &state,
            Method::PUT,
            "/api/presets/shared",
            ident,
            Some(json!({"label":"Dùng chung","settings":cfg})),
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
            ident,
            Some(json!({"ids":["a"],"name":"shared"})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    let stored = state.vault.load().unwrap();
    assert!(stored.accounts.accounts[0].overrides.is_none());
    assert_eq!(
        stored
            .core()
            .effective_settings(&stored.accounts.accounts[0])
            .reconnect_wait_minutes,
        7
    );
    assert_eq!(
        call(
            &state,
            Method::DELETE,
            "/api/presets/shared",
            ident,
            None,
            origin
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/accounts/delete",
            ident,
            Some(json!({"ids":["a"]})),
            origin
        )
        .await
        .0,
        StatusCode::OK
    );
    assert!(state.vault.load().unwrap().accounts.accounts.is_empty());
    assert!(state.world.lock().await.manager.snapshots().is_empty());
}

#[tokio::test]
async fn command_validation_is_atomic_for_unknown_ids_and_rejects_unimplemented_auto() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";
    call(
        &state,
        Method::POST,
        "/api/accounts",
        ident,
        Some(account("a")),
        origin,
    )
    .await;
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["a","missing"],"action":"connect"})),
            origin
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &state,
            Method::POST,
            "/api/commands",
            ident,
            Some(json!({"ids":["a"],"action":"start","kind":"AutoPhaLe"})),
            origin
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (_, _, body) = call(
        &state,
        Method::GET,
        "/api/world?account=a",
        ident,
        None,
        origin,
    )
    .await;
    assert_eq!(body["accounts"][0]["online"], false);
}

#[tokio::test]
async fn session_ticket_is_single_use_and_logout_does_not_stop_account_worker() {
    use tokio::io::AsyncReadExt;
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let origin = "https://frontend.example";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    call(
        &state,
        Method::PUT,
        "/api/servers/MOCK",
        ident,
        Some(json!({"host":"127.0.0.1","port":port})),
        origin,
    )
    .await;
    let mut item = account("a");
    item["server"] = json!("MOCK");
    call(
        &state,
        Method::POST,
        "/api/accounts",
        ident,
        Some(item),
        origin,
    )
    .await;
    call(
        &state,
        Method::POST,
        "/api/commands",
        ident,
        Some(json!({"ids":["a"],"action":"connect"})),
        origin,
    )
    .await;
    let (mut game, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut header = [0; 3];
    game.read_exact(&mut header).await.unwrap();
    assert_eq!(header, [229, 0, 0]);
    let (_, _, body) = call(&state, Method::POST, "/api/ws-ticket", ident, None, origin).await;
    let ticket = body["ticket"].as_str().unwrap();
    assert_eq!(
        state.auth.lock().await.consume_ticket(ticket).as_deref(),
        Some(token.as_str())
    );
    assert!(state.auth.lock().await.consume_ticket(ticket).is_none());
    call(&state, Method::POST, "/api/logout", ident, None, origin).await;
    let mut byte = [0];
    assert!(
        tokio::time::timeout(Duration::from_millis(100), game.read(&mut byte))
            .await
            .is_err()
    );
    assert!(state.world.lock().await.manager.snapshot("a").is_some());
}

#[tokio::test]
async fn vault_rejects_wrong_key_or_corruption_without_overwriting_and_redacts_logs() {
    let (state, dir) = setup().await;
    let mut bytes = std::fs::read(dir.join("dashboard.vault")).unwrap();
    let original = bytes.clone();
    bytes[25] ^= 1;
    std::fs::write(dir.join("dashboard.vault"), &bytes).unwrap();
    assert!(state.vault.load().is_err());
    assert_eq!(std::fs::read(dir.join("dashboard.vault")).unwrap(), bytes);
    std::fs::write(dir.join("dashboard.vault"), original).unwrap();
    let mut value = json!({"logs":[{"message":"prefix unique-game-secret-test suffix"}],"nested":{"name":"safe"}});
    clean(&mut value, &["unique-game-secret-test"]);
    assert!(!value.to_string().contains("unique-game-secret-test"));
}

#[test]
fn public_origins_and_password_policy_are_explicit() {
    assert!(WebConfig::new("http://public.example", "").is_err());
    assert!(WebConfig::new("https://user:pass@example.com", "").is_err());
    assert!(WebConfig::new("https://example.com/path", "").is_err());
    assert!(WebConfig::new("https://example.com", "https://frontend.example").is_ok());
    assert!(auth::password_hash("short").is_err());
}

#[tokio::test]
async fn real_websocket_requires_origin_single_use_ticket_and_closes_on_logout() {
    use futures_util::StreamExt;
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{client::IntoClientRequest, Message},
    };
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let ident = Some((token.as_str(), csrf.as_str()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(state.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let (_, _, body) = call(
        &state,
        Method::POST,
        "/api/ws-ticket",
        ident,
        None,
        "https://frontend.example",
    )
    .await;
    let ticket = body["ticket"].as_str().unwrap();
    let url = format!("ws://{address}/api/ws?ticket={ticket}");
    let mut rejected = url.clone().into_client_request().unwrap();
    rejected
        .headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    assert!(connect_async(rejected).await.is_err());
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", "https://frontend.example".parse().unwrap());
    let (mut socket, _) = connect_async(request.clone()).await.unwrap();
    assert!(connect_async(request).await.is_err());
    let message = tokio::time::timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Text(text) = message else {
        panic!("Expected live JSON snapshot")
    };
    assert!(serde_json::from_str::<Value>(&text).unwrap()["accounts"].is_array());
    call(
        &state,
        Method::POST,
        "/api/logout",
        ident,
        None,
        "https://frontend.example",
    )
    .await;
    let message = tokio::time::timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(matches!(message, Message::Close(_)));
    server.abort();
}

#[tokio::test]
async fn cookie_session_and_failed_save_preserve_existing_state() {
    let (state, dir) = setup().await;
    let (status, headers, body) = call(
        &state,
        Method::POST,
        "/api/login",
        None,
        Some(json!({"username":"admin","password":PASSWORD})),
        "http://127.0.0.1:8080",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["token"].is_null());
    let cookie = headers["set-cookie"].to_str().unwrap();
    assert!(cookie.contains("HttpOnly; SameSite=Strict"));
    let req = Request::builder()
        .uri("/api/session")
        .header("cookie", cookie.split(';').next().unwrap())
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router(state.clone()).oneshot(req).await.unwrap().status(),
        StatusCode::OK
    );
    let (token, csrf) = identity(&state).await;
    let previous = std::fs::read(dir.join("dashboard.vault")).unwrap();
    // Move only this test's vault out of the way, then make the destination a directory.
    std::fs::rename(dir.join("dashboard.vault"), dir.join("saved.vault")).unwrap();
    std::fs::create_dir(dir.join("dashboard.vault")).unwrap();
    let (status, _, _) = call(
        &state,
        Method::POST,
        "/api/accounts",
        Some((&token, &csrf)),
        Some(account("failed")),
        "https://frontend.example",
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(state.world.lock().await.stored.accounts.accounts.is_empty());
    assert!(state.world.lock().await.manager.snapshots().is_empty());
    assert_eq!(std::fs::read(dir.join("saved.vault")).unwrap(), previous);
}

#[test]
fn settings_schema_covers_every_field_of_the_four_implemented_autos() {
    validate_settings(&ToolSettings::default()).unwrap();
    let mut fast = ToolSettings::default();
    fast.apply_fast_auto_delays();
    validate_settings(&fast).unwrap();
    let schema: Value = serde_json::from_str(include_str!("../../frontend/schema.json")).unwrap();
    let defaults = serde_json::to_value(ToolSettings::default()).unwrap();
    for key in [
        "auto_mua_nhieu",
        "auto_dung_nhanh",
        "auto_gop",
        "npc_menu_helper",
    ] {
        let section = schema
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["key"] == key)
            .unwrap();
        let fields: std::collections::BTreeSet<_> = section["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["fields"].as_array().unwrap())
            .map(|f| f["key"].as_str().unwrap())
            .collect();
        fn leaves(value: &Value, prefix: &str, result: &mut std::collections::BTreeSet<String>) {
            if let Some(object) = value.as_object() {
                for (key, value) in object {
                    leaves(
                        value,
                        &if prefix.is_empty() {
                            key.clone()
                        } else {
                            format!("{prefix}.{key}")
                        },
                        result,
                    );
                }
            } else {
                result.insert(prefix.to_string());
            }
        }
        let mut expected = std::collections::BTreeSet::new();
        leaves(&defaults[key], "", &mut expected);
        let fields: std::collections::BTreeSet<_> =
            fields.into_iter().map(str::to_string).collect();
        assert_eq!(fields, expected, "Missing web setting in {key}");
    }
}

#[tokio::test]
async fn invalid_settings_are_rejected_before_persistence_or_worker_updates() {
    let (state, _) = setup().await;
    let (token, csrf) = identity(&state).await;
    let mut invalid = ToolSettings::default();
    invalid.reconnect_wait_minutes = 0;
    assert!(validate_settings(&invalid).is_err());
    let (status, _, _) = call(
        &state,
        Method::PUT,
        "/api/presets/invalid",
        Some((&token, &csrf)),
        Some(json!({"label":"Invalid","settings":invalid})),
        "https://frontend.example",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!state
        .vault
        .load()
        .unwrap()
        .presets
        .presets
        .contains_key("invalid"));
}

#[path = "transfer_api_tests.rs"]
mod transfer;

#[path = "maintenance_api_tests.rs"]
mod maintenance;

#[path = "san_boss_api_tests.rs"]
mod san_boss;

#[path = "trich_xuat_api_tests.rs"]
mod trich_xuat;

#[path = "rong_than_api_tests.rs"]
mod rong_than;

#[path = "bootstrap_api_tests.rs"]
mod bootstrap_api;
