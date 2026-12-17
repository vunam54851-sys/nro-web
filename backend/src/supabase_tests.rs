use super::*;
use crate::{
    api::{self, AppState, WebConfig},
    auth,
    bootstrap::owner_from_env,
    store::{Owner, Vault},
};
use axum::{
    body::Body,
    extract::{Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    routing::get,
    Json, Router,
};
use http_body_util::BodyExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tower::ServiceExt;

const TEST_KEY: &str = "synthetic-service-role-key-0123456789";
const TEST_PASSWORD: &str = "synthetic-supabase-test-password";

#[derive(Default)]
struct MockDb {
    rows: HashMap<String, String>,
    fail_reads: bool,
    fail_writes: bool,
    conflict_inserts: bool,
    touch_count: usize,
}

#[derive(Deserialize)]
struct IncomingRow {
    id: String,
    payload: String,
    updated_at: String,
}

fn check_auth(headers: &HeaderMap) -> bool {
    headers
        .get("apikey")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == TEST_KEY)
        && headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v == format!("Bearer {TEST_KEY}"))
}

async fn mock_get(
    State(db): State<Arc<Mutex<MockDb>>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    if !check_auth(&headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let mut guard = db.lock().unwrap();
    if guard.fail_reads {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    if params.get("select").is_some_and(|v| v == "id") {
        guard.touch_count += 1;
    }
    let target_id = params
        .get("id")
        .and_then(|v| v.strip_prefix("eq."))
        .unwrap_or_default();
    if let Some(payload) = guard.rows.get(target_id) {
        if params.get("select").is_some_and(|v| v == "id") {
            Ok(Json(json!([{"id": target_id}])))
        } else {
            Ok(Json(json!([{"payload": payload}])))
        }
    } else {
        Ok(Json(json!([])))
    }
}

async fn mock_post(
    State(db): State<Arc<Mutex<MockDb>>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
    Json(row): Json<IncomingRow>,
) -> StatusCode {
    if !check_auth(&headers) {
        return StatusCode::UNAUTHORIZED;
    }
    if row.updated_at.trim().is_empty() {
        return StatusCode::BAD_REQUEST;
    }
    let mut guard = db.lock().unwrap();
    if guard.fail_writes {
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    let is_upsert = params.get("on_conflict").is_some_and(|v| v == "id")
        && headers
            .get("prefer")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("resolution=merge-duplicates"));
    if !is_upsert && (guard.conflict_inserts || guard.rows.contains_key(&row.id)) {
        return StatusCode::CONFLICT;
    }
    guard.rows.insert(row.id, row.payload);
    StatusCode::CREATED
}

async fn spawn_mock_supabase() -> (String, Arc<Mutex<MockDb>>) {
    let db = Arc::new(Mutex::new(MockDb::default()));
    let app = Router::new()
        .route("/rest/v1/nro_vault", get(mock_get).post(mock_post))
        .with_state(Arc::clone(&db));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), db)
}

fn owner() -> Result<Owner, String> {
    owner_from_env(|name| {
        Ok((name == "NRO_ADMIN_PASSWORD").then(|| TEST_PASSWORD.to_string()))
    })
}

fn temp_data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(format!("supabase-test-{}", auth::token()))
}

#[test]
fn env_validation_handles_partial_invalid_and_key_formats() {
    assert!(config_from_env(|_| Ok(None)).unwrap().is_none());
    assert!(config_from_env(|k| Ok((k == "SUPABASE_URL").then(|| "https://a.supabase.co".into())))
        .is_err());
    assert!(config_from_env(
        |k| Ok((k == "SUPABASE_SERVICE_ROLE_KEY").then(|| TEST_KEY.into()))
    )
    .is_err());
    assert!(config_from_env(|k| Ok(match k {
        "SUPABASE_URL" => Some("http://public.supabase.co".into()),
        "SUPABASE_SERVICE_ROLE_KEY" => Some(TEST_KEY.into()),
        _ => None,
    }))
    .is_err());
    assert!(config_from_env(|k| Ok(match k {
        "SUPABASE_URL" => Some("https://abc.supabase.co/rest/v1".into()),
        "SUPABASE_SERVICE_ROLE_KEY" => Some(TEST_KEY.into()),
        _ => None,
    }))
    .is_err());
    assert!(config_from_env(|k| Ok(match k {
        "SUPABASE_URL" => Some("https://abc.supabase.co/".into()),
        "SUPABASE_SERVICE_ROLE_KEY" => Some(TEST_KEY.into()),
        "SUPABASE_VAULT_TABLE" => Some("bad-table".into()),
        _ => None,
    }))
    .is_err());

    let valid = config_from_env(|k| {
        Ok(match k {
            "SUPABASE_URL" => Some("https://abc.supabase.co/".into()),
            "SUPABASE_SERVICE_ROLE_KEY" => Some(TEST_KEY.into()),
            "SUPABASE_VAULT_ID" => Some("worker.main-1".into()),
            _ => None,
        })
    })
    .unwrap()
    .unwrap();
    assert_eq!(valid.url, "https://abc.supabase.co");
    assert_eq!(valid.table, "nro_vault");
    assert_eq!(valid.vault_id, "worker.main-1");

    assert!(key_from_env(|_| Ok(None)).unwrap().is_none());
    let sample = [7u8; 32];
    let hex = encode_hex_key(&sample);
    assert_eq!(
        key_from_env(|k| Ok((k == "NRO_KEY_HEX").then(|| hex.clone())))
            .unwrap()
            .unwrap(),
        sample
    );
    let b64 = BASE64.encode(sample);
    assert_eq!(
        key_from_env(|k| Ok((k == "NRO_KEY_BASE64").then(|| b64.clone())))
            .unwrap()
            .unwrap(),
        sample
    );
    assert!(key_from_env(|k| Ok(match k {
        "NRO_KEY_HEX" => Some(hex.clone()),
        "NRO_KEY_BASE64" => Some(b64.clone()),
        _ => None,
    }))
    .is_err());
    assert!(decode_hex_key("deadbeef").is_err());
    assert!(decode_base64_key("c2hvcnQ=").is_err());
}

#[tokio::test]
async fn supabase_vault_bootstraps_restarts_fails_closed_and_touches() {
    let (url, db) = spawn_mock_supabase().await;
    let config = SupabaseConfig {
        url,
        service_role_key: TEST_KEY.into(),
        table: "nro_vault".into(),
        vault_id: "default".into(),
    };
    let key = [42u8; 32];
    let data_dir = temp_data_dir();

    // Conflict during initial insert fails closed.
    db.lock().unwrap().conflict_inserts = true;
    assert!(
        Vault::bootstrap_supabase(data_dir.clone(), config.clone(), key, owner)
            .await
            .is_err()
    );
    db.lock().unwrap().conflict_inserts = false;

    // First bootstrap inserts encrypted vault.
    let (vault, mut stored, report) =
        Vault::bootstrap_supabase(data_dir.clone(), config.clone(), key, owner)
            .await
            .unwrap();
    assert!(report.admin_created && !report.key_created);
    assert_eq!(vault.supabase_description().as_deref(), Some("nro_vault/default"));
    assert!(auth::verify(TEST_PASSWORD, &stored.owner.password_hash));
    {
        let guard = db.lock().unwrap();
        let raw_b64 = guard.rows.get("default").unwrap();
        let raw_bytes = BASE64.decode(raw_b64).unwrap();
        assert!(raw_bytes.starts_with(b"NROVAULT1"));
        assert!(!String::from_utf8_lossy(&raw_bytes).contains(TEST_PASSWORD));
    }

    // Save updated preset and verify restart loads without reading admin env.
    stored
        .presets
        .presets
        .get_mut("default_farm")
        .unwrap()
        .settings
        .reconnect_wait_minutes = 17;
    vault.save_async(&stored).await.unwrap();

    let (restarted, loaded, report2) =
        Vault::bootstrap_supabase(data_dir.clone(), config.clone(), key, || {
            panic!("Existing Supabase vault must ignore admin env")
        })
        .await
        .unwrap();
    assert!(!report2.admin_created && !report2.key_created);
    assert_eq!(
        loaded.presets.presets["default_farm"]
            .settings
            .reconnect_wait_minutes,
        17
    );

    // Touch keep-alive executes light select query.
    restarted.touch_supabase().await.unwrap();
    assert_eq!(db.lock().unwrap().touch_count, 1);

    // Wrong key fails closed without overwriting remote row.
    let snapshot_before = db.lock().unwrap().rows.get("default").unwrap().clone();
    assert!(
        Vault::bootstrap_supabase(data_dir.clone(), config.clone(), [99u8; 32], || {
            panic!("Wrong key must not re-bootstrap")
        })
        .await
        .is_err()
    );
    assert_eq!(
        db.lock().unwrap().rows.get("default").unwrap(),
        &snapshot_before
    );

    // Corrupted ciphertext fails closed without overwriting remote row.
    {
        let mut guard = db.lock().unwrap();
        let mut bytes = BASE64.decode(&snapshot_before).unwrap();
        bytes[24] ^= 0xff;
        guard.rows.insert("default".into(), BASE64.encode(&bytes));
    }
    assert!(
        Vault::bootstrap_supabase(data_dir, config, key, || {
            panic!("Corrupted Supabase vault must not re-bootstrap")
        })
        .await
        .is_err()
    );
}

#[tokio::test]
async fn supabase_api_persists_accounts_and_preserves_state_on_save_failure() {
    let (url, db) = spawn_mock_supabase().await;
    let config = SupabaseConfig {
        url,
        service_role_key: TEST_KEY.into(),
        table: "nro_vault".into(),
        vault_id: "api-test".into(),
    };
    let key = [13u8; 32];
    let (vault, stored, _) =
        Vault::bootstrap_supabase(temp_data_dir(), config.clone(), key, owner)
            .await
            .unwrap();
    let state = AppState::new(
        vault,
        stored,
        WebConfig::new("http://127.0.0.1:8080", "https://frontend.example").unwrap(),
    );
    let app = api::router(state.clone());

    let login_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/login")
                .header("origin", "https://frontend.example")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"username":"admin","password":TEST_PASSWORD,"bearer":true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let login_bytes = login_res.into_body().collect().await.unwrap().to_bytes();
    let login_json: Value = serde_json::from_slice(&login_bytes).unwrap();
    let token = login_json["token"].as_str().unwrap();
    let csrf = login_json["csrf"].as_str().unwrap();

    let add_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/accounts")
                .header("origin", "https://frontend.example")
                .header("authorization", format!("Bearer {token}"))
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "id": "acc1",
                        "username": "player1@example.com",
                        "password": "game-secret-password",
                        "server": "PROJ1",
                        "preset": "default_farm",
                        "auto_connect": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add_res.status(), StatusCode::OK);

    let persisted = state.vault.load_async().await.unwrap();
    assert_eq!(persisted.accounts.accounts.len(), 1);
    assert_eq!(persisted.accounts.accounts[0].password, "game-secret-password");

    // Failed remote write returns 500 and keeps previous world & remote state intact.
    db.lock().unwrap().fail_writes = true;
    let fail_res = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/accounts")
                .header("origin", "https://frontend.example")
                .header("authorization", format!("Bearer {token}"))
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "id": "acc2",
                        "username": "player2@example.com",
                        "password": "game-secret-password-2",
                        "server": "PROJ1",
                        "preset": "default_farm",
                        "auto_connect": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fail_res.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(state.world.lock().await.stored.accounts.accounts.len(), 1);
    db.lock().unwrap().fail_writes = false;
    assert_eq!(
        state.vault.load_async().await.unwrap().accounts.accounts.len(),
        1
    );
}
