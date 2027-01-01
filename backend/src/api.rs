use crate::{
    auth::{self, Auth},
    store::{AutoRestartIntent, Stored, Vault},
};
use axum::{
    extract::{
        ws::{Message as WsMessage, WebSocketUpgrade},
        DefaultBodyLimit, Path, Query, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use nro_autos::{AutoKind, ToolSettings};
use nro_core::{
    AccBootstrapConfig, AccBootstrapCoordinator, AccountCommand, AccountConfig, AccountManager,
    PresetConfig, ServerEndpoint, TradeCoordinator, TradeQueueConfig,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::{Mutex, Semaphore};

#[derive(Clone)]
pub struct WebConfig {
    pub origins: Vec<String>,
    pub secure: bool,
}

impl WebConfig {
    pub fn new(public_url: &str, extra: &str) -> std::result::Result<Self, String> {
        let mut origins = Vec::new();
        for raw in
            std::iter::once(public_url).chain(extra.split(',').filter(|v| !v.trim().is_empty()))
        {
            let url = url::Url::parse(raw.trim()).map_err(|_| "URL dashboard không hợp lệ")?;
            let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
            if url.scheme() != "https" && !(url.scheme() == "http" && local) {
                return Err("URL công khai cần HTTPS; HTTP chỉ dùng cho localhost".into());
            }
            if url.path() != "/"
                || url.query().is_some()
                || url.fragment().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err("URL chỉ gồm giao thức, tên miền và cổng, không thêm đường dẫn".into());
            }
            let origin = url.origin().ascii_serialization();
            if !origins.contains(&origin) {
                origins.push(origin);
            }
        }
        Ok(Self {
            secure: public_url.starts_with("https://"),
            origins,
        })
    }
    fn permits(&self, headers: &HeaderMap) -> bool {
        headers
            .get("origin")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|origin| self.origins.iter().any(|v| v == origin))
    }
}

pub struct World {
    pub stored: Stored,
    pub manager: AccountManager,
    pub trade: TradeCoordinator,
    pub bootstrap: AccBootstrapCoordinator,
    auto_restart_dispatched: BTreeMap<String, u64>,
    auto_restart_generation: u64,
}

impl World {
    fn coordinator_reserves(&self, id: &str) -> bool {
        self.trade.reserves_account(id) || self.bootstrap.reserves_account(id)
    }

    fn dispatch_tracked_auto(&mut self, id: &str, kind: AutoKind, restoring: bool) {
        self.auto_restart_generation += 1;
        let generation = self.auto_restart_generation;
        self.auto_restart_dispatched
            .insert(id.to_owned(), generation);
        let command = if restoring {
            AccountCommand::RestoreAutoTracked { kind, generation }
        } else {
            AccountCommand::StartAutoTracked { kind, generation }
        };
        self.manager.send(id, command);
    }

    /// Dispatch each saved intent once per process, then retire it only after
    /// the worker acknowledges that exact request and verifies a terminal state.
    fn reconcile_auto_intents(&mut self) -> Vec<String> {
        let mut restore = Vec::new();
        let mut finished = Vec::new();
        for (id, intent) in &self.stored.auto_restart_intents {
            if self.coordinator_reserves(id) {
                continue;
            }
            let Some((snapshot_generation, no_restart_record)) =
                self.manager.with_snapshot(id, |snapshot| {
                    (
                        snapshot.auto_restart_generation,
                        snapshot.auto_restart_record.is_none(),
                    )
                })
            else {
                // Do not orphan a valid intent if a worker is temporarily absent.
                if !self
                    .stored
                    .accounts
                    .accounts
                    .iter()
                    .any(|account| account.id == *id)
                {
                    finished.push(id.clone());
                }
                continue;
            };
            if let Some(generation) = self.auto_restart_dispatched.get(id) {
                if snapshot_generation == *generation && no_restart_record {
                    finished.push(id.clone());
                }
            } else {
                restore.push((id.clone(), intent.kind));
            }
        }
        for (id, kind) in restore {
            self.dispatch_tracked_auto(&id, kind, true);
        }
        finished
    }
}

#[derive(Clone)]
pub struct AppState {
    pub world: Arc<Mutex<World>>,
    pub auth: Arc<Mutex<Auth>>,
    pub vault: Arc<Vault>,
    pub config: WebConfig,
    login_gate: Arc<Semaphore>,
}

fn parse_env_duration_ms(raw: Option<&str>, default_ms: u64, min_ms: u64, max_ms: u64) -> Duration {
    let ms = raw
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| v.clamp(min_ms, max_ms))
        .unwrap_or(default_ms);
    Duration::from_millis(ms)
}

fn env_duration_ms(name: &str, default_ms: u64, min_ms: u64, max_ms: u64) -> Duration {
    let raw = std::env::var(name).ok();
    parse_env_duration_ms(raw.as_deref(), default_ms, min_ms, max_ms)
}

fn trade_now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

impl AppState {
    pub fn new(vault: Vault, stored: Stored, config: WebConfig) -> Self {
        let manager = AccountManager::from_store_with_data_dir(&stored.core(), vault.data_dir());
        let mut trade = stored
            .trade_config
            .clone()
            .map(TradeCoordinator::new)
            .unwrap_or_default();
        if let Some(checkpoint) = stored.trade_checkpoint.clone() {
            trade.restore_checkpoint(checkpoint);
        }
        let bootstrap = stored
            .bootstrap_config
            .clone()
            .map(AccBootstrapCoordinator::new)
            .unwrap_or_default();
        let world = Arc::new(Mutex::new(World {
            stored,
            manager,
            trade,
            bootstrap,
            auto_restart_dispatched: BTreeMap::new(),
            auto_restart_generation: 0,
        }));
        let vault = Arc::new(vault);
        let tick_world = Arc::downgrade(&world);
        let tick_vault = Arc::downgrade(&vault);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut ticker = tokio::time::interval(env_duration_ms(
                    "NRO_COORDINATOR_TICK_MS",
                    50,
                    50,
                    1000,
                ));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut trade_retry_at = 0;
                let mut auto_restart_retry_at = 0;
                loop {
                    ticker.tick().await;
                    let (Some(world), Some(vault)) = (tick_world.upgrade(), tick_vault.upgrade())
                    else {
                        break;
                    };
                    let mut w = world.lock().await;
                    let now = trade_now_ms();
                    let World {
                        ref mut trade,
                        ref mut bootstrap,
                        ref manager,
                        ref stored,
                        ..
                    } = *w;
                    if trade.is_running() {
                        trade.step_persisted(now, manager, stored.trade_checkpoint.as_ref());
                    }
                    if bootstrap.is_running() {
                        bootstrap.step(now, manager, trade.config());
                    }
                    let finished = w.reconcile_auto_intents();
                    if now >= auto_restart_retry_at && !finished.is_empty() {
                        let mut next = w.stored.clone();
                        for id in &finished {
                            next.auto_restart_intents.remove(id);
                        }
                        match vault.save_async(&next).await {
                            Ok(()) => {
                                w.stored = next;
                                for id in finished {
                                    w.auto_restart_dispatched.remove(&id);
                                }
                            }
                            Err(err) => {
                                auto_restart_retry_at = trade_now_ms().saturating_add(2_000);
                                eprintln!("Khong the xoa y dinh khoi phuc Auto: {err}");
                            }
                        }
                    }
                    if now >= trade_retry_at {
                        let checkpoint = w.trade.checkpoint();
                        if checkpoint != w.stored.trade_checkpoint {
                            let mut next = w.stored.clone();
                            next.trade_checkpoint = checkpoint;
                            // Keep the last acknowledged checkpoint until the vault write succeeds.
                            // The coordinator must not send final confirmations in the meantime.
                            match vault.save_async(&next).await {
                                Ok(()) => w.stored = next,
                                Err(err) => {
                                    trade_retry_at = trade_now_ms().saturating_add(2_000);
                                    eprintln!("Khong the luu tien do Auto Giao Dich: {err}");
                                }
                            }
                        }
                    }
                }
            });
        }
        Self {
            world,
            auth: Arc::new(Mutex::new(Auth::new())),
            vault,
            config,
            login_gate: Arc::new(Semaphore::new(1)),
        }
    }
}

#[derive(Clone)]
struct Identity {
    session: String,
    csrf: String,
}

#[derive(Debug)]
struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
type Result<T> = std::result::Result<T, ApiError>;
fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}
fn missing() -> ApiError {
    ApiError(
        StatusCode::NOT_FOUND,
        "Không tìm thấy tài khoản hoặc mục đã chọn".into(),
    )
}
async fn save(state: &AppState, stored: &Stored) -> Result<()> {
    state
        .vault
        .save_async(stored)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn protect(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let origin = req.headers().get("origin").cloned();
    let allowed = state.config.permits(req.headers());
    let mut response = if req.method() == Method::OPTIONS {
        if allowed {
            StatusCode::NO_CONTENT.into_response()
        } else {
            ApiError(
                StatusCode::FORBIDDEN,
                "Nguồn truy cập không được phép".into(),
            )
            .into_response()
        }
    } else if path.starts_with("/api/") {
        if origin.is_some() && !allowed {
            ApiError(
                StatusCode::FORBIDDEN,
                "Nguồn truy cập không được phép".into(),
            )
            .into_response()
        } else if path == "/api/login" || path == "/api/ws" {
            next.run(req).await
        } else {
            let bearer = req
                .headers()
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "));
            let id = bearer
                .or_else(|| auth::cookie_token(req.headers()))
                .unwrap_or("")
                .to_string();
            let identity = state.auth.lock().await.get(&id).map(|s| Identity {
                session: id.clone(),
                csrf: s.csrf.clone(),
            });
            match identity {
                None => ApiError(
                    StatusCode::UNAUTHORIZED,
                    "Phiên đăng nhập đã hết hạn".into(),
                )
                .into_response(),
                Some(identity) => {
                    let changes = !matches!(*req.method(), Method::GET | Method::HEAD);
                    if changes
                        && (!allowed
                            || req
                                .headers()
                                .get("x-csrf-token")
                                .and_then(|v| v.to_str().ok())
                                != Some(&identity.csrf))
                    {
                        ApiError(
                            StatusCode::FORBIDDEN,
                            "Yêu cầu không hợp lệ; hãy tải lại dashboard".into(),
                        )
                        .into_response()
                    } else {
                        req.extensions_mut().insert(identity);
                        next.run(req).await
                    }
                }
            }
        }
    } else {
        next.run(req).await
    };
    let h = response.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    if path.starts_with("/api/") || path == "/config.js" || !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self' https: wss: ws://127.0.0.1:*; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"));
    h.append(header::VARY, HeaderValue::from_static("Origin"));
    if allowed {
        if let Some(origin) = origin {
            h.insert("access-control-allow-origin", origin);
        }
        h.insert(
            "access-control-allow-credentials",
            HeaderValue::from_static("true"),
        );
        h.insert(
            "access-control-allow-methods",
            HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
        );
        h.insert(
            "access-control-allow-headers",
            HeaderValue::from_static("content-type, authorization, x-csrf-token"),
        );
    }
    response
}

struct StaticAsset {
    content_type: &'static str,
    body: &'static str,
    etag: OnceLock<HeaderValue>,
}

impl StaticAsset {
    const fn new(content_type: &'static str, body: &'static str) -> Self {
        Self {
            content_type,
            body,
            etag: OnceLock::new(),
        }
    }

    fn response(&self, request_headers: HeaderMap) -> Response {
        let etag = self.etag.get_or_init(|| {
            // FNV-1a is a content version, not a security digest. The weak tag
            // can be shared between identity and compressed copies at the proxy.
            let version = self
                .body
                .as_bytes()
                .iter()
                .fold(0xcbf29ce484222325_u64, |hash, byte| {
                    (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
                });
            HeaderValue::from_str(&format!("W/\"{version:016x}\""))
                .expect("quoted hexadecimal ETag")
        });
        let mut response = if etag_matches(&request_headers, etag) {
            StatusCode::NOT_MODIFIED.into_response()
        } else {
            ([(header::CONTENT_TYPE, self.content_type)], self.body).into_response()
        };
        response.headers_mut().insert(header::ETAG, etag.clone());
        // The TLS proxy negotiates encoding even though Axum serves identity.
        response
            .headers_mut()
            .append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        response
    }
}

fn etag_matches(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let tag = etag
        .as_bytes()
        .strip_prefix(b"W/")
        .unwrap_or(etag.as_bytes());
    headers.get_all(header::IF_NONE_MATCH).iter().any(|value| {
        let value = value.as_bytes().trim_ascii();
        if value == b"*" {
            return true;
        }
        // The comma separator may also occur inside a quoted opaque tag.
        let mut quoted = false;
        value
            .split(|byte| {
                if *byte == b'"' {
                    quoted = !quoted;
                }
                *byte == b',' && !quoted
            })
            .any(|condition| {
                let condition = condition.trim_ascii();
                condition.strip_prefix(b"W/").unwrap_or(condition) == tag
            })
    })
}

pub fn router(state: AppState) -> Router {
    static INDEX: StaticAsset = StaticAsset::new(
        "text/html; charset=utf-8",
        include_str!("../../frontend/index.html"),
    );
    static APP: StaticAsset = StaticAsset::new(
        "text/javascript; charset=utf-8",
        include_str!("../../frontend/app.mjs"),
    );
    static MODEL: StaticAsset = StaticAsset::new(
        "text/javascript; charset=utf-8",
        include_str!("../../frontend/model.mjs"),
    );
    static STYLES: StaticAsset = StaticAsset::new(
        "text/css; charset=utf-8",
        include_str!("../../frontend/styles.css"),
    );
    static SCHEMA: StaticAsset = StaticAsset::new(
        "application/json",
        include_str!("../../frontend/schema.json"),
    );
    Router::new()
        .route("/", get(|headers| async { INDEX.response(headers) }))
        .route("/app.mjs", get(|headers| async { APP.response(headers) }))
        .route(
            "/model.mjs",
            get(|headers| async { MODEL.response(headers) }),
        )
        .route(
            "/config.js",
            get(|| async {
                (
                    [("content-type", "text/javascript; charset=utf-8")],
                    include_str!("../../frontend/config.js"),
                )
            }),
        )
        .route(
            "/styles.css",
            get(|headers| async { STYLES.response(headers) }),
        )
        .route(
            "/schema.json",
            get(|headers| async { SCHEMA.response(headers) }),
        )
        .route("/healthz", get(|| async { Json(json!({"ok": true})) }))
        .route("/api/login", post(login))
        .route("/api/session", get(session))
        .route("/api/logout", post(logout))
        .route("/api/ws-ticket", post(ticket))
        .route("/api/ws", get(websocket))
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/world", get(world))
        .route("/api/accounts", post(add_account))
        .route("/api/accounts/delete", post(delete_accounts))
        .route("/api/accounts/export", post(transfer_api::export_accounts))
        .route(
            "/api/accounts/import",
            post(transfer_api::import_accounts).layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route("/api/accounts/{id}", put(edit_account))
        .route("/api/commands", post(command))
        .route("/api/settings", put(settings))
        .route("/api/presets/{name}", put(preset).delete(delete_preset))
        .route("/api/apply-preset", post(apply_preset))
        .route("/api/servers/{name}", put(server).delete(delete_server))
        .route("/api/trade/config", put(trade_config))
        .route("/api/trade/start", post(trade_start))
        .route("/api/trade/stop", post(trade_stop))
        .route("/api/bootstrap/config", put(bootstrap_config))
        .route("/api/bootstrap/start", post(bootstrap_start))
        .route("/api/bootstrap/stop", post(bootstrap_stop))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), protect))
        .with_state(state)
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
    #[serde(default)]
    bearer: bool,
}
async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<Login>,
) -> Result<Response> {
    if !state.config.permits(&headers) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Nguồn đăng nhập không được phép".into(),
        ));
    }
    if input.username.len() > 64 || input.password.len() > 256 {
        return Err(bad("Thông tin đăng nhập không hợp lệ"));
    }
    if !state.auth.lock().await.allow_login() {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Thử đăng nhập quá nhiều; đợi một phút rồi thử lại".into(),
        ));
    }
    let _permit = state.login_gate.clone().try_acquire_owned().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Đang xử lý đăng nhập, hãy thử lại".into(),
        )
    })?;
    let owner = state.world.lock().await.stored.owner.clone();
    let matches_name = input.username == owner.username;
    let success =
        tokio::task::spawn_blocking(move || auth::verify(&input.password, &owner.password_hash))
            .await
            .unwrap_or(false);
    if !(success && matches_name) {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Tên đăng nhập hoặc mật khẩu không đúng".into(),
        ));
    }
    let (id, csrf) = state.auth.lock().await.create();
    let username = state.world.lock().await.stored.owner.username.clone();
    let mut response = Json(json!({"username":username,"csrf":csrf,"token":if input.bearer {Some(id.clone())}else{None}})).into_response();
    if !input.bearer {
        let cookie = format!(
            "{}={id}; Path=/; HttpOnly; SameSite=Strict; Max-Age=43200{}",
            auth::COOKIE,
            if state.config.secure { "; Secure" } else { "" }
        );
        response
            .headers_mut()
            .insert("set-cookie", HeaderValue::from_str(&cookie).unwrap());
    }
    Ok(response)
}
async fn session(
    State(state): State<AppState>,
    axum::Extension(id): axum::Extension<Identity>,
) -> Json<Value> {
    Json(json!({"username":state.world.lock().await.stored.owner.username,"csrf":id.csrf}))
}
async fn logout(
    State(state): State<AppState>,
    axum::Extension(id): axum::Extension<Identity>,
) -> Response {
    state.auth.lock().await.sessions.remove(&id.session);
    let mut response = Json(json!({"ok":true})).into_response();
    let cookie = format!(
        "{}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",
        auth::COOKIE,
        if state.config.secure { "; Secure" } else { "" }
    );
    response
        .headers_mut()
        .insert("set-cookie", HeaderValue::from_str(&cookie).unwrap());
    response
}
async fn ticket(
    State(state): State<AppState>,
    axum::Extension(id): axum::Extension<Identity>,
) -> Result<Json<Value>> {
    let ticket = state.auth.lock().await.ticket(&id.session).ok_or(ApiError(
        StatusCode::UNAUTHORIZED,
        "Phiên đăng nhập đã hết hạn".into(),
    ))?;
    Ok(Json(json!({"ticket":ticket})))
}

fn account_meta(account: &AccountConfig) -> Value {
    json!({"id":account.id,"username":account.username,"server":account.server,"preset":account.preset,"auto_connect":account.auto_connect,"has_password":!account.password.is_empty(),"has_overrides":account.overrides.is_some()})
}
fn clean(value: &mut Value, passwords: &[&str]) {
    match value {
        Value::String(text) => {
            for password in passwords.iter().filter(|v| !v.is_empty()) {
                *text = text.replace(password, "[ẩn]");
            }
        }
        Value::Array(items) => {
            for item in items {
                clean(item, passwords);
            }
        }
        Value::Object(items) => {
            for value in items.values_mut() {
                clean(value, passwords);
            }
        }
        _ => {}
    }
}
fn public_world(world: &World, selected: Option<&str>) -> Value {
    let store = world.stored.core();
    let passwords: Vec<&str> = world
        .stored
        .accounts
        .accounts
        .iter()
        .map(|a| a.password.as_str())
        .collect();
    let rows: Vec<Value> = world.manager.snapshots().iter().map(|snap| {
        let mut value = json!({"id":snap.account_id,"server":snap.server,"username":snap.username,"name":snap.display_name(),"connection":snap.connection,"connection_label":snap.connection.label(),"online":snap.connection.is_online(),"auto_status":snap.auto_status,"hp":snap.hp,"hp_full":snap.hp_full,"mp":snap.mp,"mp_full":snap.mp_full,"is_dead":snap.is_dead,"map":snap.map_zone_label(),"bag_used":snap.bag.used_slots(),"bag_total":snap.bag.total_slots(),"ruby":snap.bag.ruong_hong_ngoc_count(),"coupon":snap.bag.phieu_giam_gia_count(),"san_boss_killed":snap.san_boss_stats.killed_count,"san_boss_ks":snap.san_boss_stats.ks_count,"san_boss_skipped":snap.san_boss_stats.skipped_count,"san_boss_target":snap.san_boss_stats.active_boss_name,"trich_xuat_done":snap.trich_xuat_stats.extracts_done,"trich_xuat_items":snap.trich_xuat_stats.items_used,"farm_quai_killed":snap.farm_quai_stats.killed_count,"farm_quai_kpm":snap.farm_quai_stats.kills_per_min_x10,"rong_than_done":snap.rong_than_stats.success_count,"rong_than_cooldown":snap.rong_than_stats.cooldown_remaining_secs,"rong_than_login_in":snap.rong_than_stats.login_in_secs});
        clean(&mut value, &passwords);
        value
    }).collect();
    let detail = selected
        .and_then(|id| world.manager.snapshot(id))
        .map(|mut snap| {
            // Overlay persisted settings & preset name so immediate refreshes after saving
            // never read stale worker snapshots still queued behind an mpsc channel.
            if let Some(acc) = world
                .stored
                .accounts
                .accounts
                .iter()
                .find(|a| a.id == snap.account_id)
            {
                snap.settings = store.effective_settings(acc);
                snap.preset_name = acc.preset.clone();
            }
            let mut value = serde_json::to_value(&snap).unwrap_or(Value::Null);
            clean(&mut value, &passwords);
            value
        });
    let trade = serde_json::to_value(world.trade.snapshot(&world.manager)).unwrap_or(Value::Null);
    let bootstrap = serde_json::to_value(
        world
            .bootstrap
            .snapshot(&world.manager, world.trade.config()),
    )
    .unwrap_or(Value::Null);
    json!({"accounts":rows,"detail":detail,"trade":trade,"bootstrap":bootstrap})
}

async fn trade_config(
    State(state): State<AppState>,
    Json(cfg): Json<TradeQueueConfig>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    if world.bootstrap.is_running() {
        return Err(bad(
            "Hãy Dừng Tạo Acc Treo trước khi sửa cấu hình Auto Giao Dịch",
        ));
    }
    // A completed run may still be waiting for its final checkpoint to clear.
    if world.stored.trade_checkpoint.is_some() {
        return Err(bad("Hãy Dừng Auto Giao Dịch trước khi sửa cấu hình"));
    }
    let prev_cfg = world.trade.config().clone();
    world.trade.update_config(cfg).map_err(|e| bad(&e))?;
    let mut next = world.stored.clone();
    next.trade_config = Some(world.trade.config().clone());
    if let Err(err) = save(&state, &next).await {
        let _ = world.trade.update_config(prev_cfg);
        return Err(err);
    }
    world.stored = next;
    let snap = world.trade.snapshot(&world.manager);
    Ok(Json(json!({"trade": snap})))
}

async fn trade_start(State(state): State<AppState>) -> Result<Json<Value>> {
    // The save and its in-memory commit must finish even if the HTTP client disconnects.
    tokio::spawn(async move {
        let mut world = state.world.lock().await;
        if world.bootstrap.is_running() {
            return Err(bad(
                "Tạo Acc Treo đang chạy; hãy dừng trước khi chạy Auto Giao Dịch",
            ));
        }
        if !world.trade.is_running() {
            let World {
                ref mut trade,
                ref manager,
                ..
            } = *world;
            trade.start(trade_now_ms(), manager).map_err(|e| bad(&e))?;
            let mut next = world.stored.clone();
            next.trade_checkpoint = world.trade.checkpoint();
            let saved = if next.trade_checkpoint.is_some() {
                save(&state, &next).await
            } else {
                Err(ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Không thể tạo tiến độ Auto Giao Dịch".into(),
                ))
            };
            if let Err(err) = saved {
                let World {
                    ref mut trade,
                    ref manager,
                    ..
                } = *world;
                trade.stop(manager, "Không thể lưu tiến độ Auto Giao Dịch");
                return Err(err);
            }
            world.stored = next;
        }
        let snap = world.trade.snapshot(&world.manager);
        Ok(Json(json!({"trade": snap})))
    })
    .await
    .map_err(|_| trade_task_failed())?
}

async fn trade_stop(State(state): State<AppState>) -> Result<Json<Value>> {
    tokio::spawn(async move {
        let mut world = state.world.lock().await;
        if world.stored.trade_checkpoint.is_some() {
            let mut next = world.stored.clone();
            next.trade_checkpoint = None;
            save(&state, &next).await?;
            world.stored = next;
        }
        let World {
            ref mut trade,
            ref manager,
            ..
        } = *world;
        trade.stop(manager, "Người dùng bấm Dừng");
        let snap = trade.snapshot(manager);
        Ok(Json(json!({"trade": snap})))
    })
    .await
    .map_err(|_| trade_task_failed())?
}

fn trade_task_failed() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Không thể hoàn tất thao tác Auto Giao Dịch".into(),
    )
}

async fn bootstrap_config(
    State(state): State<AppState>,
    Json(cfg): Json<AccBootstrapConfig>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    let prev_cfg = world.bootstrap.config().clone();
    world.bootstrap.update_config(cfg).map_err(|e| bad(&e))?;
    let mut next = world.stored.clone();
    next.bootstrap_config = Some(world.bootstrap.config().clone());
    if let Err(err) = save(&state, &next).await {
        let _ = world.bootstrap.update_config(prev_cfg);
        return Err(err);
    }
    world.stored = next;
    let snap = world
        .bootstrap
        .snapshot(&world.manager, world.trade.config());
    Ok(Json(json!({"bootstrap": snap})))
}

async fn bootstrap_start(State(state): State<AppState>) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    if world.trade.is_running() {
        return Err(bad(
            "Auto Giao Dịch đang chạy; hãy dừng trước khi chạy Tạo Acc Treo",
        ));
    }
    let World {
        ref mut bootstrap,
        ref trade,
        ref manager,
        ..
    } = *world;
    bootstrap
        .start(trade_now_ms(), manager, trade.config())
        .map_err(|e| bad(&e))?;
    let snap = bootstrap.snapshot(manager, trade.config());
    Ok(Json(json!({"bootstrap": snap})))
}

async fn bootstrap_stop(State(state): State<AppState>) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    let World {
        ref mut bootstrap,
        ref trade,
        ref manager,
        ..
    } = *world;
    bootstrap.stop(manager, "Người dùng bấm Dừng");
    let snap = bootstrap.snapshot(manager, trade.config());
    Ok(Json(json!({"bootstrap": snap})))
}
#[derive(Deserialize, Default)]
struct Selection {
    account: Option<String>,
}
async fn world(State(state): State<AppState>, Query(query): Query<Selection>) -> Json<Value> {
    Json(public_world(
        &*state.world.lock().await,
        query.account.as_deref(),
    ))
}
async fn bootstrap(State(state): State<AppState>) -> Json<Value> {
    let world = state.world.lock().await;
    let mut fast = ToolSettings::default();
    fast.apply_fast_auto_delays();
    Json(
        json!({"accounts":world.stored.accounts.accounts.iter().map(account_meta).collect::<Vec<_>>(),"presets":world.stored.presets,"servers":world.stored.accounts.servers,"defaults":ToolSettings::default(),"fast":fast,"supported_autos":["AutoDungNhanh","AutoMuaNhieu","AutoGop","NpcMenuHelper","AutoSanBoss","AutoSanQuaNoel","AutoSanVanKhi","AutoTrichXuat","AutoFarmQuai","AutoRongThan"]}),
    )
}
#[derive(Deserialize)]
struct WsQuery {
    ticket: String,
}
async fn websocket(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    upgrade: WebSocketUpgrade,
) -> Result<Response> {
    if !state.config.permits(&headers) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Nguồn WebSocket không được phép".into(),
        ));
    }
    let session = state
        .auth
        .lock()
        .await
        .consume_ticket(&query.ticket)
        .ok_or(ApiError(
            StatusCode::UNAUTHORIZED,
            "Vé kết nối đã hết hạn; thử lại".into(),
        ))?;
    Ok(upgrade.max_message_size(4096).on_upgrade(move |mut socket| async move {
        let mut selected: Option<String> = None;
        let mut timer =
            tokio::time::interval(env_duration_ms("NRO_WS_PUSH_MS", 200, 200, 2000));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut previous = String::new();
        loop {
            tokio::select! {
                _ = timer.tick() => {
                    if state.auth.lock().await.get(&session).is_none() { let _ = socket.send(WsMessage::Close(None)).await; break; }
                    let text = public_world(&*state.world.lock().await, selected.as_deref()).to_string();
                    if text != previous {
                        if !matches!(tokio::time::timeout(Duration::from_secs(5),socket.send(WsMessage::Text(text.clone().into()))).await, Ok(Ok(()))) { break; }
                        previous = text;
                    }
                }
                message = socket.recv() => match message {
                    Some(Ok(WsMessage::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<Selection>(&text) {
                            selected = value.account.filter(|id| id.len() <= 64);
                            previous.clear();
                        }
                    }
                    Some(Ok(WsMessage::Ping(value))) => { if socket.send(WsMessage::Pong(value)).await.is_err() { break; } }
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
        // Dropping a browser socket never drops the manager or its workers.
    }))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}
fn validate_san_boss_config(
    prefix: &str,
    sb: &nro_autos::AutoSanBossConfig,
    disconnect_on_hao_tai: bool,
) -> Result<()> {
    if disconnect_on_hao_tai && sb.skip_hao_tai {
        return Err(bad(
            "Không thể bật đồng thời Ngắt kết nối khi có Hao Tài và Bỏ qua boss Hao Tài",
        ));
    }
    if !(50..=30_000).contains(&sb.delay_switch_boss_ms) {
        return Err(bad(&format!("Invalid setting: {prefix}.delay_switch_boss_ms")));
    }
    if !(1..=999_999).contains(&sb.boss_damage_timeout_sec) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.boss_damage_timeout_sec"
        )));
    }
    if !(0..=15_000).contains(&sb.boss_teleport_lead_ms) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.boss_teleport_lead_ms"
        )));
    }
    if !(0..=5_000).contains(&sb.attack_after_pk_delay_ms) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.attack_after_pk_delay_ms"
        )));
    }
    if !(500..=30_000).contains(&sb.early_attack_penalty_wait_ms) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.early_attack_penalty_wait_ms"
        )));
    }
    if !(200..=60_000).contains(&sb.home_rescan_delay_ms) {
        return Err(bad(&format!("Invalid setting: {prefix}.home_rescan_delay_ms")));
    }
    if !(5..=95).contains(&sb.eat_pean_percent) {
        return Err(bad(&format!("Invalid setting: {prefix}.eat_pean_percent")));
    }
    if sb.selected_bosses_normal.len() > 256
        || sb.selected_bosses_normal.iter().any(|s| s.len() > 128)
    {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.selected_bosses_normal"
        )));
    }
    if sb.selected_bosses_vip.len() > 256 || sb.selected_bosses_vip.iter().any(|s| s.len() > 128) {
        return Err(bad(&format!("Invalid setting: {prefix}.selected_bosses_vip")));
    }
    if sb.selected_skill_ids.len() > 256 || sb.selected_skill_ids.iter().any(|&id| id < 0) {
        return Err(bad(&format!("Invalid setting: {prefix}.selected_skill_ids")));
    }
    if sb.noel_item_ids.len() > 256 || sb.noel_item_ids.iter().any(|&id| id < 0) {
        return Err(bad(&format!("Invalid setting: {prefix}.noel_item_ids")));
    }
    if !(1..=18).contains(&sb.linh_hoi_discard_types_count) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.linh_hoi_discard_types_count"
        )));
    }
    if !(1..=99).contains(&sb.linh_hoi_min_keep_per_item) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.linh_hoi_min_keep_per_item"
        )));
    }
    if !(1..=10_000_000).contains(&sb.linh_hoi_ruby_box_use_qty) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.linh_hoi_ruby_box_use_qty"
        )));
    }
    if !(50..=3_000).contains(&sb.reroll_check_delay_ms) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.reroll_check_delay_ms"
        )));
    }
    if !(1..=100).contains(&sb.max_reroll_attempts) {
        return Err(bad(&format!(
            "Invalid setting: {prefix}.max_reroll_attempts"
        )));
    }
    if !(0..=3).contains(&sb.multi_acc_role) {
        return Err(bad(&format!("Invalid setting: {prefix}.multi_acc_role")));
    }
    if !(1..=9).contains(&sb.multi_acc_group) {
        return Err(bad(&format!("Invalid setting: {prefix}.multi_acc_group")));
    }
    Ok(())
}

fn validate_settings(settings: &ToolSettings) -> Result<()> {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let schema = SCHEMA.get_or_init(|| {
        serde_json::from_str(include_str!("../../frontend/schema.json"))
            .expect("embedded settings schema")
    });
    let values = serde_json::to_value(settings).map_err(|_| bad("Invalid settings"))?;
    for section in schema.as_array().unwrap() {
        let key = section["key"].as_str().unwrap();
        let group = if key == "general" {
            &values
        } else {
            &values[key]
        };
        for fields in section["groups"].as_array().unwrap() {
            for field in fields["fields"].as_array().unwrap() {
                let value = field["key"]
                    .as_str()
                    .unwrap()
                    .split('.')
                    .fold(group, |value, key| &value[key]);
                let invalid = match field["type"].as_str().unwrap() {
                    "number" | "nullable_number" => {
                        !(field["type"] == "nullable_number" && value.is_null())
                            && value.as_i64().is_none_or(|n| {
                                field["min"].as_i64().is_some_and(|m| n < m)
                                    || field["max"].as_i64().is_some_and(|m| n > m)
                            })
                    }
                    "string" => value.as_str().is_none_or(|s| s.len() > 1000),
                    "array" => value.as_array().is_none_or(|a| {
                        a.len() > 256
                            || a.iter()
                                .any(|v| v.as_i64().is_none_or(|n| !(0..=32767).contains(&n)))
                    }),
                    "boolean" => !value.is_boolean(),
                    _ => true,
                };
                let invalid_option = field["options"]
                    .as_array()
                    .is_some_and(|options| !options.iter().any(|option| option[0] == *value));
                if invalid || invalid_option {
                    return Err(bad(&format!(
                        "Invalid setting: {}",
                        field["key"].as_str().unwrap()
                    )));
                }
            }
        }
    }
    if !(1..=10_080).contains(&settings.auto_disconnect_minutes) {
        return Err(bad("Invalid setting: auto_disconnect_minutes"));
    }
    validate_san_boss_config(
        "auto_san_boss",
        &settings.auto_san_boss,
        settings.disconnect_on_hao_tai,
    )?;
    validate_san_boss_config(
        "auto_san_qua_noel",
        &settings.auto_san_qua_noel,
        settings.disconnect_on_hao_tai,
    )?;
    validate_san_boss_config(
        "auto_san_van_khi",
        &settings.auto_san_van_khi,
        settings.disconnect_on_hao_tai,
    )?;
    let tx = &settings.auto_trich_xuat;
    if !(1..=86_400).contains(&tx.extract_delay_seconds) {
        return Err(bad(
            "Invalid setting: auto_trich_xuat.extract_delay_seconds",
        ));
    }
    if !(100..=5_000).contains(&tx.menu_retry_delay_ms) {
        return Err(bad("Invalid setting: auto_trich_xuat.menu_retry_delay_ms"));
    }
    if tx.saved_map_name.len() > 128 {
        return Err(bad("Invalid setting: auto_trich_xuat.saved_map_name"));
    }
    if !(-1..=127).contains(&tx.saved_zone_id) {
        return Err(bad("Invalid setting: auto_trich_xuat.saved_zone_id"));
    }
    if !(-1..=30_000).contains(&tx.saved_x) {
        return Err(bad("Invalid setting: auto_trich_xuat.saved_x"));
    }
    if !(-1..=30_000).contains(&tx.saved_y) {
        return Err(bad("Invalid setting: auto_trich_xuat.saved_y"));
    }
    if tx.items.len() > 128
        || tx.items.iter().any(|item| {
            let delay_ok = match item.delay_ms {
                Some(ms) => {
                    (5_000..=86_400_000).contains(&ms) && (0..=86_400).contains(&item.delay_seconds)
                }
                None => (5..=86_400).contains(&item.delay_seconds),
            };
            item.item_id < 0 || item.item_name.len() > 128 || !delay_ok
        })
    {
        return Err(bad("Invalid setting: auto_trich_xuat.items"));
    }
    let fq = &settings.auto_farm_quai;
    if !(20..=5_000).contains(&fq.attack_delay_ms) {
        return Err(bad("Invalid setting: auto_farm_quai.attack_delay_ms"));
    }
    if !(5..=95).contains(&fq.eat_pean_percent) {
        return Err(bad("Invalid setting: auto_farm_quai.eat_pean_percent"));
    }
    if fq.saved_map_name.len() > 128 {
        return Err(bad("Invalid setting: auto_farm_quai.saved_map_name"));
    }
    if !(-1..=127).contains(&fq.saved_zone_id) {
        return Err(bad("Invalid setting: auto_farm_quai.saved_zone_id"));
    }
    if !(-1..=30_000).contains(&fq.saved_x) {
        return Err(bad("Invalid setting: auto_farm_quai.saved_x"));
    }
    if !(-1..=30_000).contains(&fq.saved_y) {
        return Err(bad("Invalid setting: auto_farm_quai.saved_y"));
    }
    if fq.selected_skill_ids.len() > 256 || fq.selected_skill_ids.iter().any(|&id| id < 0) {
        return Err(bad("Invalid setting: auto_farm_quai.selected_skill_ids"));
    }
    if fq.mob_template_filter.len() > 256 {
        return Err(bad("Invalid setting: auto_farm_quai.mob_template_filter"));
    }
    if fq.items.len() > 128
        || fq.items.iter().any(|item| {
            let delay_ok = match item.delay_ms {
                Some(ms) => {
                    (5..=86_400_000).contains(&ms) && (0..=86_400).contains(&item.delay_seconds)
                }
                None => (1..=86_400).contains(&item.delay_seconds),
            };
            item.item_id < 0 || item.item_name.len() > 128 || !delay_ok
        })
    {
        return Err(bad("Invalid setting: auto_farm_quai.items"));
    }
    Ok(())
}

fn validate_account(account: &AccountConfig, stored: &Stored) -> Result<()> {
    if let Some(settings) = &account.overrides {
        validate_settings(settings)?;
    }
    if !valid_id(&account.id) {
        return Err(bad("ID acc cần 1–64 ký tự chữ, số, dấu chấm/gạch"));
    }
    if account.username.trim().is_empty()
        || account.username.len() > 200
        || account.password.is_empty()
        || account.password.len() > 256
    {
        return Err(bad("Tài khoản/mật khẩu game không hợp lệ"));
    }
    if !stored.accounts.servers.contains_key(&account.server)
        || !stored.presets.presets.contains_key(&account.preset)
    {
        return Err(bad("Server hoặc preset không tồn tại"));
    }
    Ok(())
}
fn ids_exist(stored: &Stored, ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.len() > 1000 {
        return Err(bad("Hãy chọn từ 1 đến 1000 tài khoản"));
    }
    if ids
        .iter()
        .any(|id| !stored.accounts.accounts.iter().any(|a| &a.id == id))
    {
        return Err(missing());
    }
    Ok(())
}
async fn add_account(
    State(state): State<AppState>,
    Json(account): Json<AccountConfig>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    validate_account(&account, &world.stored)?;
    if world
        .stored
        .accounts
        .accounts
        .iter()
        .any(|a| a.id == account.id)
    {
        return Err(bad("ID tài khoản đã tồn tại"));
    }
    let mut next = world.stored.clone();
    next.accounts.accounts.push(account.clone());
    save(&state, &next).await?;
    let store = next.core();
    world.manager.add_account(account, &store);
    world.stored = next;
    Ok(Json(json!({"ok":true})))
}
async fn edit_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut account): Json<AccountConfig>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    let old = world
        .stored
        .accounts
        .accounts
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(missing)?
        .clone();
    if account.id != id {
        return Err(bad("Không đổi ID của acc hiện có"));
    }
    if account.password.is_empty() {
        account.password = old.password.clone();
    }
    account.overrides = if account.preset != old.preset {
        None
    } else {
        old.overrides
    };
    validate_account(&account, &world.stored)?;
    let identity_changed = account.server != old.server
        || account.username != old.username
        || account.password != old.password;
    if identity_changed {
        ensure_not_reserved(&world, std::slice::from_ref(&id))?;
    }
    let mut next = world.stored.clone();
    *next
        .accounts
        .accounts
        .iter_mut()
        .find(|a| a.id == id)
        .unwrap() = account.clone();
    let stopped = identity_changed && next.auto_restart_intents.remove(&id).is_some();
    save(&state, &next).await?;
    if stopped {
        world.auto_restart_dispatched.remove(&id);
        world.manager.send(&id, AccountCommand::Disconnect);
    }
    let store = next.core();
    world.manager.send(
        &id,
        AccountCommand::UpdateAccountInfo {
            new_endpoint: store.resolve_server(&account.server).unwrap(),
            new_config: account.clone(),
        },
    );
    world.manager.send(
        &id,
        AccountCommand::UpdateSettings {
            settings: store.effective_settings(&account),
            preset_name: Some(account.preset),
        },
    );
    world.stored = next;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}
async fn delete_accounts(
    State(state): State<AppState>,
    Json(input): Json<Ids>,
) -> Result<Json<Value>> {
    tokio::spawn(async move {
        let mut world = state.world.lock().await;
        ids_exist(&world.stored, &input.ids)?;
        ensure_not_reserved(&world, &input.ids)?;
        let mut next = world.stored.clone();
        next.accounts
            .accounts
            .retain(|a| !input.ids.contains(&a.id));
        for id in &input.ids {
            next.auto_restart_intents.remove(id);
        }
        save(&state, &next).await?;
        world.stored = next;
        for id in &input.ids {
            world.auto_restart_dispatched.remove(id);
            world.manager.remove_account(id);
        }
        Ok(Json(json!({"ok":true})))
    })
    .await
    .map_err(|_| account_task_failed())?
}
#[derive(Deserialize)]
struct SettingsInput {
    ids: Vec<String>,
    settings: ToolSettings,
}
async fn settings(
    State(state): State<AppState>,
    Json(input): Json<SettingsInput>,
) -> Result<Json<Value>> {
    validate_settings(&input.settings)?;
    let mut world = state.world.lock().await;
    ids_exist(&world.stored, &input.ids)?;
    let mut next = world.stored.clone();
    for account in &mut next.accounts.accounts {
        if input.ids.contains(&account.id) {
            account.overrides = Some(input.settings.clone());
        }
    }
    save(&state, &next).await?;
    world.manager.broadcast(
        &input.ids,
        AccountCommand::UpdateSettings {
            settings: input.settings.clone(),
            preset_name: None,
        },
    );
    world.stored = next;
    Ok(Json(json!({"ok":true,"settings":input.settings})))
}
#[derive(Deserialize)]
struct PresetInput {
    label: String,
    #[serde(default)]
    settings: ToolSettings,
    #[serde(default)]
    bind_ids: Vec<String>,
    #[serde(default)]
    sync_existing_overrides: bool,
}
async fn preset(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(input): Json<PresetInput>,
) -> Result<Json<Value>> {
    validate_settings(&input.settings)?;
    if !valid_id(&name) || input.label.trim().is_empty() || input.label.len() > 200 {
        return Err(bad("Tên preset không hợp lệ"));
    }
    let mut world = state.world.lock().await;
    if !input.bind_ids.is_empty() {
        ids_exist(&world.stored, &input.bind_ids)?;
    }
    let mut next = world.stored.clone();
    next.presets.presets.insert(
        name.clone(),
        PresetConfig {
            label: input.label,
            settings: input.settings.clone(),
        },
    );
    let mut updated_ids = Vec::new();
    for account in &mut next.accounts.accounts {
        if input.bind_ids.contains(&account.id) {
            account.preset = name.clone();
            account.overrides = None;
            updated_ids.push(account.id.clone());
        } else if account.preset == name && input.sync_existing_overrides {
            account.overrides = None;
            updated_ids.push(account.id.clone());
        } else if account.preset == name && account.overrides.is_none() {
            updated_ids.push(account.id.clone());
        }
    }
    save(&state, &next).await?;
    let store = next.core();
    for account in &next.accounts.accounts {
        if updated_ids.contains(&account.id) {
            world.manager.send(
                &account.id,
                AccountCommand::UpdateSettings {
                    settings: store.effective_settings(account),
                    preset_name: Some(name.clone()),
                },
            );
        }
    }
    world.stored = next;
    Ok(Json(json!({"ok":true,"settings":input.settings})))
}
async fn delete_preset(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    if world
        .stored
        .accounts
        .accounts
        .iter()
        .any(|a| a.preset == name)
    {
        return Err(bad("Preset đang được tài khoản sử dụng"));
    }
    if world.stored.presets.presets.len() <= 1 {
        return Err(bad("Cần giữ ít nhất một preset"));
    }
    let mut next = world.stored.clone();
    if next.presets.presets.remove(&name).is_none() {
        return Err(missing());
    }
    save(&state, &next).await?;
    world.stored = next;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
struct ApplyPreset {
    ids: Vec<String>,
    name: String,
}
async fn apply_preset(
    State(state): State<AppState>,
    Json(input): Json<ApplyPreset>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    ids_exist(&world.stored, &input.ids)?;
    let preset = world
        .stored
        .presets
        .presets
        .get(&input.name)
        .ok_or_else(missing)?
        .clone();
    let mut next = world.stored.clone();
    for account in &mut next.accounts.accounts {
        if input.ids.contains(&account.id) {
            account.preset = input.name.clone();
            account.overrides = None;
        }
    }
    save(&state, &next).await?;
    world.manager.broadcast(
        &input.ids,
        AccountCommand::UpdateSettings {
            settings: preset.settings.clone(),
            preset_name: Some(input.name),
        },
    );
    world.stored = next;
    Ok(Json(json!({"ok":true,"settings":preset.settings})))
}
async fn server(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(endpoint): Json<ServerEndpoint>,
) -> Result<Json<Value>> {
    if !valid_id(&name)
        || endpoint.port == 0
        || endpoint.host.is_empty()
        || endpoint.host.len() > 253
        || !endpoint
            .host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
    {
        return Err(bad("Tên server, địa chỉ hoặc cổng không hợp lệ"));
    }
    let mut world = state.world.lock().await;
    let mut next = world.stored.clone();
    next.accounts.servers.insert(name.clone(), endpoint.clone());
    save(&state, &next).await?;
    for account in &next.accounts.accounts {
        if account.server == name {
            world.manager.send(
                &account.id,
                AccountCommand::UpdateAccountInfo {
                    new_config: account.clone(),
                    new_endpoint: endpoint.clone(),
                },
            );
        }
    }
    world.stored = next;
    Ok(Json(json!({"ok":true})))
}
async fn delete_server(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    if world
        .stored
        .accounts
        .accounts
        .iter()
        .any(|a| a.server == name)
    {
        return Err(bad("Server đang được tài khoản sử dụng"));
    }
    let mut next = world.stored.clone();
    if next.accounts.servers.remove(&name).is_none() {
        return Err(missing());
    }
    save(&state, &next).await?;
    world.stored = next;
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
struct CommandInput {
    ids: Vec<String>,
    #[serde(flatten)]
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Connect,
    Disconnect,
    Start {
        kind: AutoKind,
    },
    Stop,
    RetryTravel,
    Revive,
    ReturnHome,
    ChangeZone {
        zone: i8,
    },
    Chat {
        text: String,
    },
    UseItem {
        item: i16,
    },
    UseSlot {
        slot: usize,
    },
    OpenNpc {
        npc: i16,
    },
    ConfirmMenu {
        npc: i16,
        option: usize,
        revision: u64,
    },
    Input {
        values: Vec<String>,
        revision: u64,
    },
    ScanBossList {
        vip: bool,
    },
    ResetSanBossStats,
    ResetTrichXuatStats,
    ResetFarmQuaiStats,
    ResetRongThanStats,
    RefreshSkills,
}
async fn command(
    State(state): State<AppState>,
    Json(input): Json<CommandInput>,
) -> Result<Json<Value>> {
    let cmd = match input.action {
        Action::Connect => AccountCommand::Connect,
        Action::Disconnect => AccountCommand::Disconnect,
        Action::Start { kind } => {
            if !matches!(
                kind,
                AutoKind::AutoDungNhanh
                    | AutoKind::AutoMuaNhieu
                    | AutoKind::AutoGop
                    | AutoKind::NpcMenuHelper
                    | AutoKind::AutoSanBoss
                    | AutoKind::AutoSanQuaNoel
                    | AutoKind::AutoSanVanKhi
                    | AutoKind::AutoTrichXuat
                    | AutoKind::AutoFarmQuai
                    | AutoKind::AutoRongThan
            ) {
                return Err(bad("Auto này chưa được triển khai"));
            }
            AccountCommand::StartAuto(kind)
        }
        Action::Stop => AccountCommand::StopAuto("Dừng từ dashboard web".into()),
        Action::RetryTravel => AccountCommand::RetryTravel,
        Action::Revive => AccountCommand::ReviveOnSpot,
        Action::ReturnHome => AccountCommand::ReturnTown,
        Action::ChangeZone { zone } if zone >= 0 => AccountCommand::ChangeZone(zone),
        Action::Chat { text } if text.len() <= 1000 => AccountCommand::SendChat(text),
        Action::UseItem { item } if item >= 0 => AccountCommand::UseItemById(item),
        Action::UseSlot { slot } if slot <= 255 => AccountCommand::UseBagSlot(slot),
        Action::OpenNpc { npc } if npc >= 0 => AccountCommand::OpenNpcMenu(npc),
        Action::ConfirmMenu {
            npc,
            option,
            revision,
        } if option <= 255 => AccountCommand::ConfirmNpcMenu {
            npc_id: npc,
            option,
            revision,
        },
        Action::Input { values, revision }
            if values.len() <= 10 && values.iter().all(|v| v.len() <= 256) =>
        {
            AccountCommand::SubmitClientInput { values, revision }
        }
        Action::ScanBossList { vip } => AccountCommand::ScanBossList { vip },
        Action::ResetSanBossStats => AccountCommand::ResetSanBossStats,
        Action::ResetTrichXuatStats => AccountCommand::ResetTrichXuatStats,
        Action::ResetFarmQuaiStats => AccountCommand::ResetFarmQuaiStats,
        Action::ResetRongThanStats => AccountCommand::ResetRongThanStats,
        Action::RefreshSkills => AccountCommand::RefreshSkills,
        _ => return Err(bad("Thông số lệnh không hợp lệ")),
    };
    if matches!(
        cmd,
        AccountCommand::StartAuto(_) | AccountCommand::StopAuto(_) | AccountCommand::Disconnect
    ) {
        // Persist and dispatch under one lock, even if the HTTP request is dropped.
        return tokio::spawn(async move { durable_auto_command(&state, input.ids, cmd).await })
            .await
            .map_err(|_| account_task_failed())?;
    }
    let world = state.world.lock().await;
    ids_exist(&world.stored, &input.ids)?;
    if matches!(cmd, AccountCommand::RetryTravel)
        && input.ids.iter().any(|id| {
            world
                .manager
                .snapshot(id)
                .is_none_or(|snap| !snap.connection.is_online() || !snap.travel_retry_available)
        })
    {
        return Err(bad(
            "Capsule chỉ thử lại khi tài khoản Online và Auto đang chờ bạn xử lý lỗi di chuyển",
        ));
    }
    if input.ids.len() != 1
        && matches!(
            cmd,
            AccountCommand::OpenNpcMenu(_)
                | AccountCommand::ConfirmNpcMenu { .. }
                | AccountCommand::SubmitClientInput { .. }
                | AccountCommand::UseBagSlot(_)
        )
    {
        return Err(bad("Thao tác này cần chọn đúng một tài khoản"));
    }
    world.manager.broadcast(&input.ids, cmd);
    Ok(Json(json!({"ok":true})))
}

fn account_task_failed() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Không thể hoàn tất thao tác tài khoản".into(),
    )
}

fn ensure_not_reserved(world: &World, ids: &[String]) -> Result<()> {
    if ids.iter().any(|id| world.coordinator_reserves(id)) {
        return Err(ApiError(StatusCode::CONFLICT, "Hãy dừng Auto Giao Dịch hoặc Tạo Acc Treo trước khi thay đổi các tài khoản đang tham gia".into()));
    }
    Ok(())
}

async fn durable_auto_command(
    state: &AppState,
    mut ids: Vec<String>,
    cmd: AccountCommand,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    ids_exist(&world.stored, &ids)?;
    ensure_not_reserved(&world, &ids)?;
    ids.sort();
    ids.dedup();
    let mut next = world.stored.clone();
    if let AccountCommand::StartAuto(kind) = cmd {
        for id in &ids {
            next.auto_restart_intents
                .insert(id.clone(), AutoRestartIntent { kind });
        }
        save(state, &next).await?;
        world.stored = next;
        for id in &ids {
            world.dispatch_tracked_auto(id, kind, false);
        }
    } else {
        for id in &ids {
            next.auto_restart_intents.remove(id);
        }
        if next.auto_restart_intents != world.stored.auto_restart_intents {
            save(state, &next).await?;
            world.stored = next;
        }
        for id in &ids {
            world.auto_restart_dispatched.remove(id);
        }
        world.manager.broadcast(&ids, cmd);
    }
    Ok(Json(json!({"ok":true})))
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;

#[path = "transfer_api.rs"]
mod transfer_api;
