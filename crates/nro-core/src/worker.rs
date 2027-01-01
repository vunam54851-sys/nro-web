//! Worker bất đồng bộ (`tokio`) cho từng tài khoản: TCP, XOR `-27`, đăng nhập,
//! đồng bộ `AccountSnapshot` (sống/chết, hành trang `1581`/`459`), reconnect và chạy Auto.

use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant as StdInstant};

use nro_autos::san_boss::{
    extract_spawned_boss_name, is_hao_tai_boss_name, server_info_mentions_hao_tai_spawn,
};
use nro_autos::{AutoContext, AutoEvent, AutoKind, AutoRunStatus, AutoRunner, ToolSettings};
#[cfg(test)]
use nro_protocol::encode_frame;
use nro_protocol::{
    build_buy_item, build_capsule_select, build_char_move, build_chat, build_client_ok,
    build_finish_load_map, build_finish_update, build_get_key, build_get_map_offline,
    build_giaodich, build_login, build_open_ui_zone, build_request_change_map, build_request_change_zone,
    build_request_update_skill, build_return_town_from_dead, build_set_client_type,
    build_update_caption, build_use_item, build_wake_up_from_dead, encode_frame_into, parse_bag_update,
    parse_char_died, parse_char_stats, parse_dragon_effect, parse_item_dropped_slot,
    parse_item_map_add,
    parse_item_map_drop_from_char, parse_item_map_id, parse_item_text_time, parse_key_packet,
    parse_map_info, parse_mob_die, parse_mob_hp, parse_mob_live, parse_player_add, parse_player_attack_damage,
    parse_player_move, parse_player_remove,
    parse_skill_catalog, parse_sub_command_char_info, parse_sub_command_me_load_skill,
    parse_sub_command_me_vitals, parse_sub_command_mp, parse_sub_command_other_char_hp,
    parse_sub_command_type_pk, parse_top_list, parse_trade_event, parse_utf_message, read_frame_async,
    BagUpdate, Message,
    SessionCipher, SkillInfo, ITEM_ID_BOSS_DETECTOR_NORMAL, ITEM_ID_BOSS_DETECTOR_VIP,
};
use tokio::io::{AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, timeout, Instant};

use crate::config_store::{AccountConfig, ServerEndpoint};
use crate::death_recovery::RecoveryAction;
use crate::manager::AccountCommand;
use crate::rong_than_store::RongThanStore;
use crate::state::{AccountSnapshot, ConnectionStatus, LogLevel};

fn now_millis() -> u64 {
    static START: OnceLock<StdInstant> = OnceLock::new();
    START.get_or_init(StdInstant::now).elapsed().as_millis() as u64
}

fn shared_skill_catalog() -> &'static RwLock<Vec<SkillInfo>> {
    static CATALOG: OnceLock<RwLock<Vec<SkillInfo>>> = OnceLock::new();
    CATALOG.get_or_init(|| RwLock::new(Vec::new()))
}

fn store_skill_catalog(skills: Vec<SkillInfo>) {
    if let Ok(mut guard) = shared_skill_catalog().write() {
        *guard = skills;
    }
}

fn resolve_skills_for_snapshot(snap: &mut AccountSnapshot) {
    let Ok(guard) = shared_skill_catalog().read() else {
        return;
    };
    if guard.is_empty() || snap.owned_skill_ids.is_empty() {
        return;
    }
    let resolved: Vec<SkillInfo> = snap
        .owned_skill_ids
        .iter()
        .filter_map(|&sid| guard.iter().find(|s| s.skill_id == sid).cloned())
        .collect();
    if !resolved.is_empty() {
        snap.skills = resolved;
    }
}

fn death_recovery_enabled(snap: &AccountSnapshot, active: AutoKind) -> bool {
    snap.settings.auto_recover_stuck_dead
        || (active.is_boss_hunt() && {
            let sb = snap.settings.san_boss_config_for(active);
            sb.return_home_on_dead || sb.revive_in_place_on_dead
        })
        || (active == AutoKind::AutoFarmQuai && snap.settings.auto_farm_quai.revive_in_place_on_dead)
}

fn record_menu_spy(snap: &mut AccountSnapshot, menu: &nro_protocol::NpcMenuPacket) {
    if !snap.settings.npc_menu_helper.is_spy_enabled {
        return;
    }
    let text = format!("NPC {}: {} | {:?}", menu.npc_id, menu.say, menu.options);
    snap.push_log(LogLevel::Server, text.clone());
    if snap.settings.npc_menu_helper.is_log_to_file {
        use std::io::Write;
        let id: String = snap
            .account_id
            .chars()
            .take(100)
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all("logs")?;
            let mut log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::path::Path::new("logs").join(format!("menu-spy-{id}.log")))?;
            writeln!(log, "{text}")
        })();
        if let Err(e) = result {
            snap.push_log(LogLevel::Warn, format!("Không ghi được menu spy: {e}"));
        }
    }
}

const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const AUTO_TICK_PERIOD: Duration = Duration::from_millis(5);
const AUTO_TELEMETRY_PERIOD: Duration = Duration::from_millis(250);
const NORMAL_RECONNECT_DELAY: Duration = Duration::from_secs(3);
const AUTO_RECOVERY_RECONNECT_DELAY: Duration = Duration::from_secs(5);
const AUTO_RECOVERY_RECONNECT_MAX_RETRIES: u32 = 5;

fn parse_duration_ms(raw: Option<&str>, default_ms: u64, min_ms: u64, max_ms: u64) -> Duration {
    let ms = raw
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| v.clamp(min_ms, max_ms))
        .unwrap_or(default_ms);
    Duration::from_millis(ms)
}

fn configured_auto_tick_period() -> Duration {
    let raw = std::env::var("NRO_AUTO_TICK_MS").ok();
    parse_duration_ms(raw.as_deref(), AUTO_TICK_PERIOD.as_millis() as u64, 5, 200)
}

fn configured_snapshot_tick_period() -> Duration {
    let raw = std::env::var("NRO_SNAPSHOT_TICK_MS").ok();
    parse_duration_ms(raw.as_deref(), 100, 100, 2000)
}

fn auto_tick_timer_with_period(period: Duration) -> tokio::time::Interval {
    let mut timer = interval(period);
    // A delayed worker sends one action at most; never replay a backlog of ticks.
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer
}

#[cfg(test)]
fn auto_tick_timer() -> tokio::time::Interval {
    auto_tick_timer_with_period(AUTO_TICK_PERIOD)
}

// Unknown rejections remain terminal. Retry only recognized temporary server
// failures, and always give account/password/lock messages precedence.
fn retryable_login_dialog(text: &str) -> bool {
    let lower = text.to_lowercase();
    if [
        "mật khẩu",
        "mat khau",
        "password",
        "bị khóa",
        "bi khoa",
        "bị khoá",
        "không chính xác",
        "khong chinh xac",
        "banned",
        "account locked",
    ]
    .iter()
    .any(|part| lower.contains(part))
    {
        return false;
    }
    [
        "bảo trì",
        "bao tri",
        "maintenance",
        "quá tải",
        "qua tai",
        "server busy",
        "server đầy",
        "máy chủ đầy",
        "may chu day",
        "server full",
        "mất kết nối",
        "mat ket noi",
        "vui lòng chờ",
        "vui long cho",
        "thử lại sau",
        "thu lai sau",
        "đang đăng nhập",
        "dang dang nhap",
        "vui lòng thử lại",
        "vui long thu lai",
        "đã ngắt phiên cũ",
        "da ngat phien cu",
        "vui lòng đăng nhập lại",
        "vui long dang nhap lai",
        "đăng nhập lại",
        "dang nhap lai",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

// This future must run uninterrupted: read_exact and the XOR cursor are not
// cancellation safe. Only recv() belongs in the worker's select! loop.
async fn receive_frames<R: AsyncRead + Unpin>(
    mut reader: R,
    tx: mpsc::Sender<Result<Message, nro_protocol::ProtocolError>>,
) {
    let mut cipher = SessionCipher::new();
    loop {
        let frame = async {
            let msg = read_frame_async(&mut reader, &mut cipher).await?;
            if msg.cmd == -27 {
                if cipher.is_key_complete() {
                    return Err(nro_protocol::ProtocolError::InvalidPacket(
                        "Nhận khóa XOR lặp trong cùng phiên".into(),
                    ));
                }
                cipher.init_from_raw_key(&parse_key_packet(&msg)?.raw_key);
            }
            Ok(msg)
        }
        .await;
        let failed = frame.is_err();
        if tx.send(frame).await.is_err() || failed {
            break;
        }
    }
}

pub fn spawn_account_worker(
    config: AccountConfig,
    endpoint: ServerEndpoint,
    initial_settings: ToolSettings,
    cmd_rx: mpsc::UnboundedReceiver<AccountCommand>,
    state_tx: watch::Sender<AccountSnapshot>,
) -> tokio::task::JoinHandle<()> {
    spawn_account_worker_with_data_dir(
        config,
        endpoint,
        initial_settings,
        cmd_rx,
        state_tx,
        None,
    )
}

pub fn spawn_account_worker_with_data_dir(
    config: AccountConfig,
    endpoint: ServerEndpoint,
    initial_settings: ToolSettings,
    cmd_rx: mpsc::UnboundedReceiver<AccountCommand>,
    state_tx: watch::Sender<AccountSnapshot>,
    data_dir: Option<PathBuf>,
) -> tokio::task::JoinHandle<()> {
    spawn_account_worker_with_data_dir_and_bus(
        config,
        endpoint,
        initial_settings,
        cmd_rx,
        state_tx,
        data_dir,
        std::sync::Arc::new(nro_autos::BossSyncBus::new()),
    )
}

pub fn spawn_account_worker_with_data_dir_and_bus(
    config: AccountConfig,
    endpoint: ServerEndpoint,
    initial_settings: ToolSettings,
    mut cmd_rx: mpsc::UnboundedReceiver<AccountCommand>,
    state_tx: watch::Sender<AccountSnapshot>,
    data_dir: Option<PathBuf>,
    boss_sync_bus: std::sync::Arc<nro_autos::BossSyncBus>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let rong_than_store = RongThanStore::new(data_dir);
        let mut snap = AccountSnapshot::new(
            config.id.clone(),
            config.server.clone(),
            config.username.clone(),
            config.preset.clone(),
            initial_settings,
        );
        snap.rong_than_stats = rong_than_store.load(&config.id);
        let mut endpoint = endpoint;
        let mut config = config;
        let mut active_auto = AutoKind::None;
        let mut auto_runner: Option<AutoRunner> = None;
        let mut should_stay_connected = config.auto_connect;
        let mut reconnect_attempts: u32 = 0;
        let mut auto_reconnect_cycle = false;
        let mut disconnect_deadline: Option<Instant> = None;
        let mut dragon_live_ready_at: Option<Instant> = None;
        let mut dragon_sleep_ready_at: Option<Instant> = None;

        let _ = state_tx.send(snap.clone());

        loop {
            if !should_stay_connected {
                auto_reconnect_cycle = false;
                disconnect_deadline = None;
                dragon_live_ready_at = None;
                dragon_sleep_ready_at = None;
                snap.auto_disconnect_remaining_secs = None;
                snap.auto_disconnect_at_label.clear();
                match cmd_rx.recv().await {
                    Some(AccountCommand::Shutdown) => break,
                    Some(cmd) => {
                        handle_offline_command_with_store(
                            cmd,
                            &mut snap,
                            &mut config,
                            &mut endpoint,
                            &mut active_auto,
                            &mut auto_runner,
                            &mut should_stay_connected,
                            &mut reconnect_attempts,
                            &rong_than_store,
                        );
                        if let Some(runner) = auto_runner.as_mut() {
                            runner.set_boss_sync_bus(boss_sync_bus.clone());
                        }
                        let _ = state_tx.send(snap.clone());
                    }
                    None => break,
                }
                continue;
            }

            // Kết nối TCP với timeout 7s (khớp Session_ME.cs)
            let active_max_retries = if auto_reconnect_cycle {
                AUTO_RECOVERY_RECONNECT_MAX_RETRIES
            } else {
                snap.settings.max_reconnect_retries.max(1)
            };
            snap.connection = if reconnect_attempts == 0 {
                ConnectionStatus::Connecting
            } else {
                ConnectionStatus::Reconnecting {
                    attempt: reconnect_attempts,
                    max: active_max_retries,
                }
            };
            snap.push_log(
                LogLevel::Info,
                format!("Đang kết nối tới {}:{}...", endpoint.host, endpoint.port),
            );
            let _ = state_tx.send(snap.clone());

            let addr = format!("{}:{}", endpoint.host, endpoint.port);
            let stream = match timeout(Duration::from_secs(7), TcpStream::connect(&addr)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    snap.push_log(LogLevel::Error, format!("Không thể kết nối: {e}"));
                    if !schedule_reconnect_with_store(
                        &mut snap,
                        &mut should_stay_connected,
                        &mut reconnect_attempts,
                        &mut auto_reconnect_cycle,
                        &state_tx,
                        &mut cmd_rx,
                        &mut config,
                        &mut endpoint,
                        &mut active_auto,
                        &mut auto_runner,
                        &rong_than_store,
                    )
                    .await
                    {
                        break;
                    }
                    continue;
                }
                Err(_) => {
                    snap.push_log(LogLevel::Error, "Hết thời gian kết nối (timeout 7s).");
                    if !schedule_reconnect_with_store(
                        &mut snap,
                        &mut should_stay_connected,
                        &mut reconnect_attempts,
                        &mut auto_reconnect_cycle,
                        &state_tx,
                        &mut cmd_rx,
                        &mut config,
                        &mut endpoint,
                        &mut active_auto,
                        &mut auto_runner,
                        &rong_than_store,
                    )
                    .await
                    {
                        break;
                    }
                    continue;
                }
            };

            let _ = stream.set_nodelay(true);
            let (reader, mut writer) = stream.into_split();
            let mut cipher = SessionCipher::new();
            let (frame_tx, mut frame_rx) = mpsc::channel(32);
            // JoinSet aborts the reader on disconnect, retry, removal or shutdown.
            let mut reader_tasks = tokio::task::JoinSet::new();
            reader_tasks.spawn(receive_frames(BufReader::with_capacity(8 * 1024, reader), frame_tx));

            // Bước 1: gửi gói bắt tay -27
            let mut write_buf = Vec::with_capacity(256);
            encode_frame_into(&build_get_key(), &mut cipher, &mut write_buf);
            if let Err(e) = writer.write_all(&write_buf).await {
                snap.push_log(LogLevel::Error, format!("Gửi gói -27 thất bại: {e}"));
                drop(reader_tasks);
                drop(writer);
                if !schedule_reconnect_with_store(
                    &mut snap,
                    &mut should_stay_connected,
                    &mut reconnect_attempts,
                    &mut auto_reconnect_cycle,
                    &state_tx,
                    &mut cmd_rx,
                    &mut config,
                    &mut endpoint,
                    &mut active_auto,
                    &mut auto_runner,
                    &rong_than_store,
                )
                .await
                {
                    break;
                }
                continue;
            }

            snap.connection = ConnectionStatus::LoggingIn;
            snap.death_recovery.new_session(snap.is_dead);
            snap.npc_menu = None;
            snap.client_input = None;
            snap.shop = None;
            snap.npcs.clear();
            snap.map_name.clear();
            snap.last_zone_list = None;
            snap.char_id = 0;
            snap.bulk_buy_enabled = false;
            snap.focused_npc = None;
            snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            // Keep the existing runner and progress. It rebuilds its interaction
            // only after the new login has supplied character and map data.
            let _ = state_tx.send(snap.clone());

            let mut tick_timer = interval(configured_snapshot_tick_period());
            tick_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut auto_timer = auto_tick_timer_with_period(configured_auto_tick_period());
            let mut next_auto_telemetry = Instant::now();
            let mut session_alive = true;
            let mut force_death_reconnect = false;
            let login_deadline = Instant::now() + LOGIN_TIMEOUT;

            while session_alive {
                tokio::select! {
                    frame = frame_rx.recv() => {
                        match frame {
                            Some(Ok(msg)) => {
                                let was_ready = session_ready(&snap);
                                let out_packets = handle_server_message(
                                    &msg,
                                    &mut cipher,
                                    &config,
                                    &mut snap,
                                    &mut active_auto,
                                    &mut auto_runner,
                                    &mut reconnect_attempts,
                                );
                                if let Err(e) = write_packets(
                                    &mut writer,
                                    &mut cipher,
                                    &out_packets,
                                    &mut snap,
                                    &mut write_buf,
                                )
                                .await
                                {
                                    snap.push_log(LogLevel::Error, format!("Lỗi gửi gói: {e}"));
                                    session_alive = false;
                                }
                                process_dragon_signals(
                                    &mut snap,
                                    &config,
                                    &rong_than_store,
                                    &mut dragon_live_ready_at,
                                    &mut dragon_sleep_ready_at,
                                    &mut session_alive,
                                );
                                if session_ready(&snap) && session_alive {
                                    auto_reconnect_cycle = false;
                                    sync_disconnect_deadline(&mut snap, &mut disconnect_deadline, false);
                                }
                                if let Some(boss_name) = detect_hao_tai_trigger(&msg, &snap) {
                                    disconnect_deadline = None;
                                    disconnect_account_permanently(
                                        &mut snap,
                                        &mut active_auto,
                                        &mut auto_runner,
                                        &mut should_stay_connected,
                                        &mut session_alive,
                                        &format!(
                                            "Phát hiện boss {boss_name} xuất hiện -> Tự ngắt kết nối (không reconnect)"
                                        ),
                                    );
                                    let _ = state_tx.send(snap.clone());
                                    break;
                                }
                                if let ConnectionStatus::Error(reason) = &snap.connection {
                                    if retryable_login_dialog(reason) {
                                        snap.connection = ConnectionStatus::LoggingIn;
                                    } else {
                                        clear_auto_recovery(&mut snap);
                                        if active_auto != AutoKind::None {
                                            cancel_auto(&mut snap, &mut active_auto, &mut auto_runner, "Server từ chối đăng nhập");
                                        }
                                        should_stay_connected = false;
                                    }
                                    session_alive = false;
                                }
                                if !was_ready
                                    || !session_ready(&snap)
                                    || !session_alive
                                    || matches!(
                                        msg.cmd,
                                        32 | 33 | -44 | -125 | -17 | -16 | -24 | -25 | -26 | -83 | -86 | -91 | -96
                                    )
                                {
                                    let _ = state_tx.send(snap.clone());
                                }
                            }
                            Some(Err(e)) => {
                                snap.push_log(LogLevel::Warn, format!("Ngắt kết nối: {e}"));
                                session_alive = false;
                            }
                            None => session_alive = false,
                        }
                    }

                    maybe_cmd = cmd_rx.recv() => {
                        match maybe_cmd {
                            Some(AccountCommand::Disconnect) => {
                                disconnect_deadline = None;
                                dragon_live_ready_at = None;
                                dragon_sleep_ready_at = None;
                                snap.rong_than_stats.cooldown_remaining_secs = None;
                                snap.rong_than_stats.login_in_secs = None;
                                disconnect_account_permanently(
                                    &mut snap,
                                    &mut active_auto,
                                    &mut auto_runner,
                                    &mut should_stay_connected,
                                    &mut session_alive,
                                    "Người dùng ngắt kết nối",
                                );
                                snap.push_log(LogLevel::Info, "Đã ngắt kết nối theo yêu cầu.");
                                session_alive = false;
                            }
                            Some(AccountCommand::Shutdown) | None => {
                                return;
                            }
                            Some(cmd) => {
                                if matches!(cmd, AccountCommand::StopAuto(_) | AccountCommand::StartAuto(_) | AccountCommand::StartAutoTracked { .. } | AccountCommand::RestoreAutoTracked { .. }) {
                                    dragon_live_ready_at = None;
                                    dragon_sleep_ready_at = None;
                                    snap.rong_than_stats.cooldown_remaining_secs = None;
                                    snap.rong_than_stats.login_in_secs = None;
                                }
                                let prev_timer_cfg = (
                                    snap.settings.auto_disconnect_hours_enabled,
                                    snap.settings.auto_disconnect_minutes,
                                );
                                let out = handle_online_command_with_store(
                                    cmd,
                                    &mut snap,
                                    &mut config,
                                    &mut endpoint,
                                    &mut active_auto,
                                    &mut auto_runner,
                                    &rong_than_store,
                                );
                                if let Some(runner) = auto_runner.as_mut() {
                                    runner.set_boss_sync_bus(boss_sync_bus.clone());
                                }
                                let new_timer_cfg = (
                                    snap.settings.auto_disconnect_hours_enabled,
                                    snap.settings.auto_disconnect_minutes,
                                );
                                if prev_timer_cfg != new_timer_cfg && session_ready(&snap) {
                                    sync_disconnect_deadline(
                                        &mut snap,
                                        &mut disconnect_deadline,
                                        true,
                                    );
                                }
                                if let Err(e) =
                                    write_packets(&mut writer, &mut cipher, &out, &mut snap, &mut write_buf).await
                                {
                                    snap.push_log(LogLevel::Error, format!("Lỗi gửi lệnh: {e}"));
                                    session_alive = false;
                                }
                                let _ = state_tx.send(snap.clone());
                            }
                        }
                    }

                    _ = auto_timer.tick(), if session_ready(&snap) && auto_runner.is_some() && !snap.death_recovery.is_blocking() => {
                        let out = run_auto_tick(
                            now_millis(),
                            &mut snap,
                            &mut active_auto,
                            &mut auto_runner,
                        );
                        if let Err(e) =
                            write_packets(&mut writer, &mut cipher, &out, &mut snap, &mut write_buf).await
                        {
                            snap.push_log(LogLevel::Error, format!("Lỗi gửi gói auto: {e}"));
                            session_alive = false;
                        }
                        process_dragon_signals(
                            &mut snap,
                            &config,
                            &rong_than_store,
                            &mut dragon_live_ready_at,
                            &mut dragon_sleep_ready_at,
                            &mut session_alive,
                        );
                        if !session_alive {
                            let _ = state_tx.send(snap.clone());
                        }
                    }

                    _ = tick_timer.tick() => {
                        if (!session_ready(&snap) || snap.death_recovery.waiting_login()) && Instant::now() >= login_deadline {
                            snap.push_log(LogLevel::Error, "Hết thời gian đăng nhập (30s), sẽ xử lý reconnect theo cấu hình.");
                            session_alive = false;
                        }
                        if session_alive {
                            let (packets, reconnect) = death_recovery_tick(
                                Instant::now(), &mut snap, &mut active_auto, &mut auto_runner,
                            );
                            if let Err(e) =
                                write_packets(&mut writer, &mut cipher, &packets, &mut snap, &mut write_buf).await
                            {
                                snap.push_log(
                                    LogLevel::Error,
                                    format!("Lỗi gửi khôi phục chết: {e}"),
                                );
                                session_alive = false;
                            }
                            if reconnect {
                                force_death_reconnect = true;
                                session_alive = false;
                            }
                        }
                        if session_alive && auto_recovery_tick(Instant::now(), &mut snap, &mut active_auto, &mut auto_runner) {
                            force_death_reconnect = true;
                            session_alive = false;
                        }
                        if let Some(runner) = auto_runner.as_mut() {
                            runner.set_boss_sync_bus(boss_sync_bus.clone());
                        }
                        if session_alive && disconnect_timer_expired(Instant::now(), &mut snap, &mut disconnect_deadline) {
                            disconnect_account_permanently(
                                &mut snap,
                                &mut active_auto,
                                &mut auto_runner,
                                &mut should_stay_connected,
                                &mut session_alive,
                                "Hết giờ hẹn online -> Tự ngắt kết nối (không reconnect)",
                            );
                            let _ = state_tx.send(snap.clone());
                        }
                        if session_ready(&snap) {
                            if let Some(ready_at) = dragon_live_ready_at {
                                let rem = ready_at.saturating_duration_since(Instant::now()).as_secs();
                                snap.rong_than_stats.cooldown_remaining_secs = Some(rem);
                                snap.rong_than_stats.login_in_secs = Some(0);
                            }
                            // Reuse the snapshot timer instead of waking an additional task.
                            let now = Instant::now();
                            if now >= next_auto_telemetry {
                                refresh_auto_telemetry(&mut snap, auto_runner.as_ref());
                                next_auto_telemetry = now + AUTO_TELEMETRY_PERIOD;
                            }
                            // Publish snapshots independently of the faster action timer.
                            let _ = state_tx.send(snap.clone());
                        }
                    }
                }
            }

            drop(reader_tasks);
            drop(writer);

            if let Some(ready_at) = dragon_sleep_ready_at.take() {
                match wait_dragon_cooldown(
                    ready_at,
                    &mut snap,
                    &mut should_stay_connected,
                    &mut reconnect_attempts,
                    &state_tx,
                    &mut cmd_rx,
                    &mut config,
                    &mut endpoint,
                    &mut active_auto,
                    &mut auto_runner,
                    &rong_than_store,
                )
                .await
                {
                    DragonSleepOutcome::WakeUp => {
                        dragon_live_ready_at = Some(ready_at);
                        continue;
                    }
                    DragonSleepOutcome::Cancelled => {
                        dragon_live_ready_at = None;
                        continue;
                    }
                    DragonSleepOutcome::Shutdown => break,
                }
            }

            if !should_stay_connected {
                if !matches!(snap.connection, ConnectionStatus::Error(_)) {
                    snap.connection = ConnectionStatus::Offline;
                }
                let _ = state_tx.send(snap.clone());
                continue;
            }

            if force_death_reconnect {
                // Recovery explicitly starts a dedicated 5s x 5-attempt reconnect
                // cycle (even if ordinary network auto-reconnect is off) so the
                // server has time to release the old session before re-login.
                auto_reconnect_cycle = true;
                reconnect_attempts = 0;
            }

            if !schedule_reconnect_with_store(
                &mut snap,
                &mut should_stay_connected,
                &mut reconnect_attempts,
                &mut auto_reconnect_cycle,
                &state_tx,
                &mut cmd_rx,
                &mut config,
                &mut endpoint,
                &mut active_auto,
                &mut auto_runner,
                &rong_than_store,
            )
            .await
            {
                break;
            }
        }
    })
}

#[allow(clippy::too_many_arguments, dead_code)]
async fn schedule_reconnect(
    snap: &mut AccountSnapshot,
    should_stay_connected: &mut bool,
    reconnect_attempts: &mut u32,
    auto_reconnect_cycle: &mut bool,
    state_tx: &watch::Sender<AccountSnapshot>,
    cmd_rx: &mut mpsc::UnboundedReceiver<AccountCommand>,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
) -> bool {
    schedule_reconnect_with_store(
        snap,
        should_stay_connected,
        reconnect_attempts,
        auto_reconnect_cycle,
        state_tx,
        cmd_rx,
        config,
        endpoint,
        active_auto,
        auto_runner,
        &RongThanStore::default(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn schedule_reconnect_with_store(
    snap: &mut AccountSnapshot,
    should_stay_connected: &mut bool,
    reconnect_attempts: &mut u32,
    auto_reconnect_cycle: &mut bool,
    state_tx: &watch::Sender<AccountSnapshot>,
    cmd_rx: &mut mpsc::UnboundedReceiver<AccountCommand>,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    rong_than_store: &RongThanStore,
) -> bool {
    let max = if *auto_reconnect_cycle {
        AUTO_RECOVERY_RECONNECT_MAX_RETRIES
    } else {
        snap.settings.max_reconnect_retries.max(1)
    };
    let cooldown = *reconnect_attempts >= max;

    // Normal disconnects obey `auto_reconnect` immediately.
    // Forced auto/death-recovery cycles always get their 5 attempts first;
    // only after exhausting all 5 attempts does `auto_reconnect == false` stop.
    if !snap.settings.auto_reconnect && (!*auto_reconnect_cycle || cooldown) {
        *auto_reconnect_cycle = false;
        clear_auto_recovery(snap);
        if *active_auto != AutoKind::None {
            cancel_auto(
                snap,
                active_auto,
                auto_runner,
                "Mất kết nối; tự reconnect đang tắt",
            );
        }
        *should_stay_connected = false;
        snap.connection = ConnectionStatus::Offline;
        let _ = state_tx.send(snap.clone());
        return true;
    }

    if !cooldown {
        *reconnect_attempts += 1;
    }

    if let Some(runner) = auto_runner.as_mut() {
        if snap.is_dead || snap.death_recovery.is_blocking() {
            runner.prepare_death_recovery(&auto_context(snap));
        } else {
            runner.prepare_reconnect(&auto_context(snap));
        }
        snap.auto_status = AutoRunStatus::Paused {
            kind: *active_auto,
            reason: "Mất kết nối; sẽ tự tiếp tục Auto sau khi đăng nhập và tải map xong".into(),
        };
    }
    snap.npc_menu = None;
    snap.client_input = None;
    snap.shop = None;
    snap.focused_npc = None;
    snap.map_chars.clear();
    snap.mobs.clear();
    snap.waypoints.clear();
    snap.item_maps.clear();
    snap.active_item_times.clear();
    snap.interaction_revision = snap.interaction_revision.wrapping_add(1);

    let started = Instant::now();
    if cooldown {
        snap.push_log(
            LogLevel::Warn,
            format!(
                "Đã thử reconnect {max} lần không thành công; đợi {} phút rồi thử lại.",
                snap.settings.reconnect_wait_minutes.clamp(1, 1440)
            ),
        );
    } else if *auto_reconnect_cycle {
        snap.push_log(
            LogLevel::Info,
            format!(
                "Chờ {}s trước khi kết nối lại (lần {}/{max})...",
                AUTO_RECOVERY_RECONNECT_DELAY.as_secs(),
                *reconnect_attempts
            ),
        );
    }
    let mut countdown = interval(Duration::from_secs(1));
    loop {
        // Settings can change during the wait. Disabling reconnect cancels it
        // (for normal mode or during cooldown); changing minutes recalculates
        // the deadline from the original start.
        if !snap.settings.auto_reconnect && (!*auto_reconnect_cycle || cooldown) {
            *auto_reconnect_cycle = false;
            clear_auto_recovery(snap);
            *should_stay_connected = false;
            if *active_auto != AutoKind::None {
                cancel_auto(snap, active_auto, auto_runner, "Tự reconnect đã tắt");
            }
            snap.connection = ConnectionStatus::Offline;
            let _ = state_tx.send(snap.clone());
            return true;
        }
        let delay = if cooldown {
            Duration::from_secs(u64::from(snap.settings.reconnect_wait_minutes.clamp(1, 1440)) * 60)
        } else if *auto_reconnect_cycle {
            AUTO_RECOVERY_RECONNECT_DELAY
        } else {
            NORMAL_RECONNECT_DELAY
        };
        let deadline = started + delay;
        if Instant::now() >= deadline {
            if cooldown {
                *reconnect_attempts = 1;
                snap.push_log(
                    LogLevel::Info,
                    "Hết thời gian đợi; bắt đầu vòng reconnect mới.",
                );
            }
            let effective_max = if *auto_reconnect_cycle {
                AUTO_RECOVERY_RECONNECT_MAX_RETRIES
            } else {
                snap.settings.max_reconnect_retries.max(1)
            };
            snap.connection = ConnectionStatus::Reconnecting {
                attempt: *reconnect_attempts,
                max: effective_max,
            };
            let _ = state_tx.send(snap.clone());
            return true;
        }
        snap.connection = if cooldown {
            ConnectionStatus::ReconnectWaiting {
                remaining_secs: deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil() as u64,
            }
        } else {
            ConnectionStatus::Reconnecting {
                attempt: *reconnect_attempts,
                max,
            }
        };
        let _ = state_tx.send(snap.clone());
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {},
            _ = countdown.tick(), if cooldown => {},
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(AccountCommand::Shutdown) | None => return false,
                    Some(cmd @ (AccountCommand::Disconnect | AccountCommand::Connect)) => {
                        *auto_reconnect_cycle = false;
                        handle_offline_command_with_store(cmd, snap, config, endpoint, active_auto,
                            auto_runner, should_stay_connected, reconnect_attempts, rong_than_store);
                        if *should_stay_connected {
                            snap.connection = ConnectionStatus::Connecting;
                            snap.push_log(LogLevel::Info, "Kết nối ngay theo yêu cầu; đặt lại bộ đếm thử.");
                        }
                        let _ = state_tx.send(snap.clone());
                        return true;
                    }
                    Some(cmd) => {
                        handle_offline_command_with_store(
                            cmd,
                            snap,
                            config,
                            endpoint,
                            active_auto,
                            auto_runner,
                            should_stay_connected,
                            reconnect_attempts,
                            rong_than_store,
                        );
                        let _ = state_tx.send(snap.clone());
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments, dead_code)]
fn handle_offline_command(
    cmd: AccountCommand,
    snap: &mut AccountSnapshot,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    should_stay_connected: &mut bool,
    reconnect_attempts: &mut u32,
) {
    handle_offline_command_with_store(
        cmd,
        snap,
        config,
        endpoint,
        active_auto,
        auto_runner,
        should_stay_connected,
        reconnect_attempts,
        &RongThanStore::default(),
    );
}

#[allow(clippy::too_many_arguments)]
fn handle_offline_command_with_store(
    cmd: AccountCommand,
    snap: &mut AccountSnapshot,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    should_stay_connected: &mut bool,
    reconnect_attempts: &mut u32,
    rong_than_store: &RongThanStore,
) {
    match cmd {
        tracked @ (AccountCommand::StartAutoTracked { .. } | AccountCommand::RestoreAutoTracked { .. }) => {
            let (kind, generation, restoring) = match tracked {
                AccountCommand::StartAutoTracked { kind, generation } => (kind, generation, false),
                AccountCommand::RestoreAutoTracked { kind, generation } => (kind, generation, true),
                _ => unreachable!(),
            };
            snap.auto_restart_generation = generation;
            snap.auto_restart_record = Some(kind);
            if restoring {
                *should_stay_connected = true;
                *reconnect_attempts = 0;
                snap.push_log(LogLevel::Info, "Tự bật lại Auto theo cấu hình đã lưu sau khi NroWeb khởi động lại.");
            }
            return handle_offline_command_with_store(AccountCommand::StartAuto(kind), snap, config, endpoint, active_auto, auto_runner, should_stay_connected, reconnect_attempts, rong_than_store);
        }
        AccountCommand::Connect => {
            *reconnect_attempts = 0;
            *should_stay_connected = true;
        }
        AccountCommand::Disconnect => {
            snap.death_recovery = Default::default();
            clear_auto_recovery(snap);
            *should_stay_connected = false;
            cancel_auto(snap, active_auto, auto_runner, "Người dùng ngắt kết nối");
            snap.rong_than_stats.cooldown_remaining_secs = None;
            snap.rong_than_stats.login_in_secs = None;
            snap.map_chars.clear();
            snap.mobs.clear();
            snap.waypoints.clear();
            snap.item_maps.clear();
            snap.active_item_times.clear();
            snap.connection = ConnectionStatus::Offline;
        }
        AccountCommand::UpdateSettings {
            settings,
            preset_name,
        } => {
            snap.settings = settings;
            if let Some(p) = preset_name {
                snap.preset_name = p;
            }
            if let Some(runner) = auto_runner.as_mut() {
                runner.sync_config(&snap.settings);
            }
            snap.push_log(LogLevel::Info, "Đã cập nhật cấu hình tool.");
        }
        AccountCommand::UpdateAccountInfo {
            new_config,
            new_endpoint,
        } => {
            *config = new_config;
            *endpoint = new_endpoint;
            snap.server = config.server.clone();
            snap.username = config.username.clone();
            snap.preset_name = config.preset.clone();
        }
        AccountCommand::StartAuto(kind) => {
            clear_auto_recovery(snap);
            snap.auto_recovery.start(kind);
            snap.travel_retry_available = false;
            snap.rong_than_stats.cooldown_remaining_secs = None;
            snap.rong_than_stats.login_in_secs = None;
            snap.rong_than_stats.spam_count = 0;
            *active_auto = kind;
            *auto_runner = AutoRunner::new(kind, &snap.settings);
            if let Some(runner) = auto_runner.as_mut() {
                runner.seed_rong_than_count(snap.rong_than_stats.success_count);
            }
            if kind == AutoKind::AutoRongThan {
                *reconnect_attempts = 0;
                *should_stay_connected = true;
                snap.push_log(
                    LogLevel::Info,
                    "Auto Gọi Rồng Thần: tự động đăng nhập để kiểm tra NR 1 sao.",
                );
            }
            snap.auto_status = AutoRunStatus::Paused {
                kind,
                reason: "Chờ kết nối Online".to_string(),
            };
            if snap.death_recovery.is_blocking() {
                pause_auto_for_death_recovery(
                    snap,
                    active_auto,
                    auto_runner,
                    "Chờ khôi phục sống/map trước khi chạy Auto",
                );
            }
        }
        AccountCommand::RetryTravel => {
            if auto_runner
                .as_mut()
                .is_some_and(|runner| runner.retry_travel())
            {
                snap.travel_retry_available = false;
                snap.push_log(LogLevel::Info, "Thử lại Capsule, giữ nguyên tiến độ Auto.");
            }
        }
        AccountCommand::StopAuto(reason) => {
            clear_auto_recovery(snap);
            snap.travel_retry_available = false;
            snap.rong_than_stats.cooldown_remaining_secs = None;
            snap.rong_than_stats.login_in_secs = None;
            snap.rong_than_stats.spam_count = 0;
            let prev = *active_auto;
            *active_auto = AutoKind::None;
            *auto_runner = None;
            snap.auto_status = AutoRunStatus::Stopped { kind: prev, reason };
        }
        AccountCommand::ResetTrichXuatStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_trich_xuat_stats();
            }
            snap.trich_xuat_stats = Default::default();
            snap.push_log(LogLevel::Info, "Đã đặt lại thống kê Trích Xuất TT.");
        }
        AccountCommand::ResetFarmQuaiStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_farm_quai_stats();
            }
            snap.farm_quai_stats = Default::default();
            snap.push_log(LogLevel::Info, "Đã đặt lại thống kê Auto Farm Quái.");
        }
        AccountCommand::ResetRongThanStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_rong_than_stats();
            }
            snap.rong_than_stats = rong_than_store.reset(&config.id);
            snap.push_log(LogLevel::Info, "Đã đặt lại bộ đếm & lịch sử Rồng Thần.");
        }
        _ => {
            snap.push_log(
                LogLevel::Warn,
                "Tài khoản đang Offline — hãy kết nối trước khi gửi lệnh.",
            );
        }
    }
}

#[allow(dead_code)]
fn handle_online_command(
    cmd: AccountCommand,
    snap: &mut AccountSnapshot,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
) -> Vec<Message> {
    handle_online_command_with_store(
        cmd,
        snap,
        config,
        endpoint,
        active_auto,
        auto_runner,
        &RongThanStore::default(),
    )
}

fn handle_online_command_with_store(
    cmd: AccountCommand,
    snap: &mut AccountSnapshot,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    rong_than_store: &RongThanStore,
) -> Vec<Message> {
    let mut out = Vec::new();
    match cmd {
        tracked @ (AccountCommand::StartAutoTracked { .. } | AccountCommand::RestoreAutoTracked { .. }) => {
            let (kind, generation, restoring) = match tracked {
                AccountCommand::StartAutoTracked { kind, generation } => (kind, generation, false),
                AccountCommand::RestoreAutoTracked { kind, generation } => (kind, generation, true),
                _ => unreachable!(),
            };
            snap.auto_restart_generation = generation;
            snap.auto_restart_record = Some(kind);
            if restoring {
                snap.push_log(LogLevel::Info, "Tự bật lại Auto theo cấu hình đã lưu sau khi NroWeb khởi động lại.");
            }
            return handle_online_command_with_store(AccountCommand::StartAuto(kind), snap, config, endpoint, active_auto, auto_runner, rong_than_store);
        }
        AccountCommand::UpdateSettings {
            settings,
            preset_name,
        } => {
            snap.settings = settings;
            if let Some(p) = preset_name {
                snap.preset_name = p;
            }
            if let Some(runner) = auto_runner.as_mut() {
                runner.sync_config(&snap.settings);
            }
            snap.push_log(
                LogLevel::Info,
                "Đã cập nhật cấu hình. Auto Mua/Gộp/NPC nhận cấu hình mới ở lần Bắt đầu tiếp theo.",
            );
        }
        AccountCommand::UpdateAccountInfo {
            new_config,
            new_endpoint,
        } => {
            *config = new_config;
            *endpoint = new_endpoint;
            snap.server = config.server.clone();
            snap.username = config.username.clone();
            snap.preset_name = config.preset.clone();
        }
        AccountCommand::StartAuto(kind) => {
            clear_auto_recovery(snap);
            snap.auto_recovery.start(kind);
            *active_auto = kind;
            snap.travel_retry_available = false;
            snap.rong_than_stats.cooldown_remaining_secs = None;
            snap.rong_than_stats.login_in_secs = None;
            snap.rong_than_stats.spam_count = 0;
            *auto_runner = AutoRunner::new(kind, &snap.settings);
            if let Some(runner) = auto_runner.as_mut() {
                runner.seed_rong_than_count(snap.rong_than_stats.success_count);
            }
            if kind == AutoKind::None {
                snap.auto_status = AutoRunStatus::Idle;
            } else if auto_runner.is_some() {
                snap.auto_status = AutoRunStatus::Running {
                    kind,
                    step: "Khởi động".into(),
                    progress: String::new(),
                };
                snap.push_log(
                    LogLevel::Info,
                    format!(
                        "Bắt đầu {}. Cấu hình lần chạy này được giữ tới khi dừng.",
                        kind.display_name()
                    ),
                );
                if kind.is_boss_hunt() && snap.skills.is_empty() {
                    out.push(build_request_update_skill());
                }
                if snap.death_recovery.is_blocking() {
                    pause_auto_for_death_recovery(
                        snap,
                        active_auto,
                        auto_runner,
                        "Chờ khôi phục sống/map trước khi chạy Auto",
                    );
                }
            } else {
                snap.auto_status = AutoRunStatus::Paused {
                    kind,
                    reason: "Chưa triển khai state machine cho tool này".into(),
                };
            }
        }
        AccountCommand::StopAuto(reason) => {
            refresh_auto_telemetry(snap, auto_runner.as_ref());
            clear_auto_recovery(snap);
            let prev = *active_auto;
            snap.travel_retry_available = false;
            *active_auto = AutoKind::None;
            *auto_runner = None;
            snap.auto_status = AutoRunStatus::Stopped {
                kind: prev,
                reason: reason.clone(),
            };
            snap.push_log(LogLevel::Info, format!("Dừng auto: {reason}"));
        }
        AccountCommand::ScanBossList { vip } => {
            let item_id = if vip {
                ITEM_ID_BOSS_DETECTOR_VIP
            } else {
                ITEM_ID_BOSS_DETECTOR_NORMAL
            };
            if let Some(slot) = snap.bag.find_first_slot(item_id) {
                out.push(build_use_item(0, 1, slot as i8, -1));
                snap.push_log(
                    LogLevel::Info,
                    format!(
                        "Đang dùng máy dò {} (ID {item_id}) để tải danh sách Boss...",
                        if vip { "VIP" } else { "thường" }
                    ),
                );
            } else {
                snap.push_log(
                    LogLevel::Warn,
                    format!("Không tìm thấy máy dò ID {item_id} trong hành trang."),
                );
            }
        }
        AccountCommand::ResetSanBossStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_san_boss_stats();
            }
            snap.san_boss_stats = Default::default();
            snap.push_log(LogLevel::Info, "Đã xóa skip & đặt lại thống kê Săn Boss.");
        }
        AccountCommand::ResetTrichXuatStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_trich_xuat_stats();
            }
            snap.trich_xuat_stats = Default::default();
            snap.push_log(LogLevel::Info, "Đã đặt lại thống kê Trích Xuất TT.");
        }
        AccountCommand::ResetFarmQuaiStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_farm_quai_stats();
            }
            snap.farm_quai_stats = Default::default();
            snap.push_log(LogLevel::Info, "Đã đặt lại thống kê Auto Farm Quái.");
        }
        AccountCommand::ResetRongThanStats => {
            if let Some(runner) = auto_runner.as_mut() {
                runner.reset_rong_than_stats();
            }
            snap.rong_than_stats = rong_than_store.reset(&config.id);
            snap.push_log(LogLevel::Info, "Đã đặt lại bộ đếm & lịch sử Rồng Thần.");
        }
        AccountCommand::RefreshSkills => {
            out.push(build_request_update_skill());
            snap.push_log(LogLevel::Info, "Đang gửi yêu cầu tải bảng Skill từ server...");
        }
        AccountCommand::ReviveOnSpot => {
            if snap.is_dead && death_recovery_enabled(snap, *active_auto) {
                pause_auto_for_death_recovery(
                    snap,
                    active_auto,
                    auto_runner,
                    "Đang thử hồi sinh tại chỗ",
                );
            }
            out.push(build_wake_up_from_dead());
            snap.push_log(LogLevel::Info, "Gửi lệnh hồi sinh tại chỗ (-16).");
        }
        AccountCommand::ReturnTown => {
            if (snap.is_dead || snap.death_recovery.is_blocking())
                && death_recovery_enabled(snap, *active_auto)
            {
                pause_auto_for_death_recovery(
                    snap,
                    active_auto,
                    auto_runner,
                    "Chờ về nhà thành công",
                );
            }
            out.push(build_return_town_from_dead());
            snap.push_log(LogLevel::Info, "Gửi lệnh về nhà (-15).");
        }
        AccountCommand::RequestZoneList => {
            if session_ready(snap) && !snap.is_dead {
                out.push(build_open_ui_zone());
            }
        }
        AccountCommand::ChangeZone(zone_id) => {
            out.push(build_request_change_zone(zone_id, -1));
            snap.push_log(LogLevel::Info, format!("Gửi lệnh đổi sang khu {zone_id}."));
        }
        AccountCommand::SendChat(text) => {
            out.push(build_chat(&text));
            snap.push_log(LogLevel::Info, format!("Chat: {text}"));
        }
        AccountCommand::UseItemById(item_id) => {
            if let Some(slot) = snap.bag.find_first_slot(item_id) {
                out.push(build_use_item(0, 1, slot as i8, -1));
                snap.push_log(
                    LogLevel::Info,
                    format!("Dùng vật phẩm ID {item_id} tại ô {slot}."),
                );
            } else {
                snap.push_log(
                    LogLevel::Warn,
                    format!("Không tìm thấy vật phẩm ID {item_id} trong hành trang."),
                );
            }
        }
        AccountCommand::UseBagSlot(slot) => {
            out.push(build_use_item(0, 1, slot as i8, -1));
            snap.push_log(LogLevel::Info, format!("Dùng vật phẩm tại ô {slot}."));
        }
        AccountCommand::OpenNpcMenu(npc_id) => {
            if *active_auto != AutoKind::None || !snap.connection.is_online() {
                snap.push_log(
                    LogLevel::Warn,
                    "Hãy dừng Auto và kết nối Online trước khi thao tác NPC thủ công.",
                );
            } else {
                match auto_context(snap).open_npc(npc_id) {
                    Ok(packets) => {
                        snap.focused_npc = Some(npc_id);
                        snap.npc_menu = None;
                        snap.client_input = None;
                        snap.shop = None;
                        snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
                        out.extend(packets);
                    }
                    Err(e) => snap.push_log(LogLevel::Warn, e),
                }
            }
        }
        AccountCommand::ConfirmNpcMenu {
            npc_id,
            option,
            revision,
        } => {
            let valid = snap.connection.is_online()
                && *active_auto == AutoKind::None
                && revision == snap.interaction_revision
                && snap.npc_menu.as_ref().is_some_and(|m| {
                    m.npc_id == npc_id && option < m.options.len() && option <= u8::MAX as usize
                });
            if valid {
                out.push(nro_protocol::build_confirm_menu(npc_id, option as u8 as i8));
                snap.npc_menu = None;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            } else {
                snap.push_log(
                    LogLevel::Warn,
                    "Menu đã thay đổi hoặc Auto đang chạy; không gửi lựa chọn cũ.",
                );
            }
        }
        AccountCommand::SubmitClientInput { values, revision } => {
            let valid = snap.connection.is_online()
                && *active_auto == AutoKind::None
                && revision == snap.interaction_revision
                && snap.client_input.as_ref().is_some_and(|i| {
                    i.field_names.len() == values.len() && values.len() <= u8::MAX as usize
                })
                && values.iter().all(|v| v.len() <= i16::MAX as usize);
            if valid {
                out.push(nro_protocol::build_client_input(
                    &values.iter().map(String::as_str).collect::<Vec<_>>(),
                ));
                snap.client_input = None;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            } else {
                snap.push_log(
                    LogLevel::Warn,
                    "Ô nhập đã thay đổi hoặc dữ liệu không hợp lệ; không gửi biểu mẫu cũ.",
                );
            }
        }
        AccountCommand::SendTrade {
            action,
            player_id,
            index,
            num,
        } => {
            out.push(build_giaodich(action, player_id, index, num));
        }
        AccountCommand::MoveTo { x, y } => {
            out.push(build_char_move(x, y, false));
            snap.x = x;
            snap.y = y;
        }
        AccountCommand::SelectCapsule(index) => {
            out.push(build_capsule_select(index));
        }
        AccountCommand::ChangeMap { is_offline } => {
            if is_offline {
                out.push(build_get_map_offline());
            } else {
                out.push(build_request_change_map());
            }
        }
        AccountCommand::BuyShopItem {
            buy_type,
            item_id,
            quantity,
        } => {
            out.push(build_buy_item(buy_type, item_id, quantity));
        }
        AccountCommand::Connect | AccountCommand::Disconnect | AccountCommand::Shutdown => {}
        AccountCommand::RetryTravel => {
            if auto_runner
                .as_mut()
                .is_some_and(|runner| runner.retry_travel())
            {
                snap.travel_retry_available = false;
                snap.push_log(LogLevel::Info, "Thử lại Capsule, giữ nguyên tiến độ Auto.");
            }
        }
    }
    out
}

fn handle_server_message(
    msg: &Message,
    cipher: &mut SessionCipher,
    config: &AccountConfig,
    snap: &mut AccountSnapshot,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    reconnect_attempts: &mut u32,
) -> Vec<Message> {
    let mut out = Vec::new();
    match msg.cmd {
        -43 => {
            if session_ready(snap) && !snap.death_recovery.is_blocking() {
                if let (Some(runner), Ok(request)) =
                    (auto_runner.as_mut(), nro_protocol::parse_item_action(msg))
                {
                    let result = runner.on_event(
                        now_millis(),
                        &auto_context(snap),
                        AutoEvent::ItemAction(&request),
                        &snap.settings,
                    );
                    out.extend(apply_auto_output(result, snap, active_auto, auto_runner));
                }
            }
        }
        -86 => {
            if let Ok(ev) = parse_trade_event(msg) {
                snap.last_trade_event = Some(ev);
                snap.trade_event_seq = snap.trade_event_seq.wrapping_add(1);
            }
        }
        -91 => match nro_protocol::parse_capsule_destinations(msg) {
            Ok(maps) => {
                snap.last_capsule_maps = maps.clone();
                snap.capsule_seq = snap.capsule_seq.wrapping_add(1);
                if session_ready(snap) && !snap.death_recovery.is_blocking() {
                    if let Some(runner) = auto_runner.as_mut() {
                        let result = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::CapsuleMaps(&maps),
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(result, snap, active_auto, auto_runner));
                    }
                }
            }
            Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi danh sách Capsule: {e}")),
        },
        29 => match nro_protocol::parse_open_ui_zone(msg) {
            Ok(zones) => {
                snap.zone_list_seq = snap.zone_list_seq.wrapping_add(1);
                snap.last_zone_list = Some(zones.clone());
                if session_ready(snap) && !snap.death_recovery.is_blocking() {
                    if let Some(runner) = auto_runner.as_mut() {
                        let result = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::ZoneList(&zones),
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(result, snap, active_auto, auto_runner));
                    }
                }
            }
            Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi danh sách khu (cmd 29): {e}")),
        },
        32 => match nro_protocol::parse_npc_menu(msg) {
            Ok(menu) => {
                record_menu_spy(snap, &menu);
                snap.npc_menu = Some(menu);
                snap.client_input = None;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            }
            Err(e) => {
                snap.npc_menu = None;
                snap.push_log(LogLevel::Warn, format!("Lỗi menu NPC: {e}"));
            }
        },
        33 => {
            snap.npc_menu = None;
            if let Some(id) = snap.focused_npc {
                match nro_protocol::parse_ui_menu(msg, id) {
                    Ok(menu) => {
                        record_menu_spy(snap, &menu);
                        snap.npc_menu = Some(menu);
                        snap.client_input = None;
                        snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
                    }
                    Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi UI menu NPC: {e}")),
                }
            }
        }
        38 => match nro_protocol::parse_npc_say(msg) {
            Ok(say) => {
                if *active_auto == AutoKind::AutoTrichXuat
                    || *active_auto == AutoKind::AutoRongThan
                    || snap.settings.npc_menu_helper.is_spy_enabled
                {
                    snap.push_log(
                        LogLevel::Server,
                        format!("NPC {} nói: {}", say.npc_id, say.text),
                    );
                }
            }
            Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi lời thoại NPC (38): {e}")),
        },
        -44 => match nro_protocol::parse_shop(msg) {
            Ok(shop) => {
                snap.shop = Some(shop);
                snap.npc_menu = None;
                snap.client_input = None;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            }
            Err(e) => {
                snap.shop = None;
                snap.push_log(LogLevel::Warn, format!("Lỗi shop: {e}"));
            }
        },
        -125 => match nro_protocol::parse_client_input(msg) {
            Ok(input) => {
                snap.client_input = Some(input);
                snap.npc_menu = None;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
            }
            Err(e) => {
                snap.client_input = None;
                snap.push_log(LogLevel::Warn, format!("Lỗi ô nhập: {e}"));
            }
        },
        // Bắt tay nhận khóa XOR (-27) -> gửi setClientType + login
        -27 => match parse_key_packet(msg) {
            Ok(k) => {
                cipher.init_from_raw_key(&k.raw_key);
                let ver = if snap.settings.client_version.trim().is_empty() {
                    nro_protocol::DEFAULT_CLIENT_VERSION.to_string()
                } else {
                    snap.settings.client_version.trim().to_string()
                };
                snap.push_log(
                    LogLevel::Info,
                    format!(
                        "Nhận khóa XOR ({} byte), gửi đăng nhập ({}, v{})...",
                        k.raw_key.len(),
                        config.username,
                        ver
                    ),
                );
                out.push(build_set_client_type(&ver));
                out.push(build_login(&config.username, &config.password, &ver, 0));
            }
            Err(e) => snap.push_log(LogLevel::Error, format!("Lỗi gói -27: {e}")),
        },

        // messageNotMap (-28): sub = 4 là đăng nhập thành công -> gửi clientOk (-28/13) + finishUpdate (-38)
        // sub = 7 là bảng skill template từ server
        -28 => {
            if let Ok(sub) = msg.reader().read_i8() {
                if sub == 4 {
                    snap.push_log(
                        LogLevel::Info,
                        "Đăng nhập thành công (-28/4) -> gửi clientOk (-28/13) & finishUpdate (-38)...",
                    );
                    out.push(build_client_ok());
                    out.push(build_finish_update());
                } else if sub == 7 {
                    match parse_skill_catalog(msg) {
                        Ok(Some(skills)) => {
                            let count = skills.len();
                            store_skill_catalog(skills);
                            resolve_skills_for_snapshot(snap);
                            snap.push_log(
                                LogLevel::Info,
                                format!("Đã nạp bảng Skill ({count} cấp độ; acc sở hữu {} skill).", snap.skills.len()),
                            );
                        }
                        Ok(None) => {}
                        Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi đọc bảng Skill (-28/7): {e}")),
                    }
                } else if !snap.connection.is_online() {
                    snap.push_log(
                        LogLevel::Info,
                        format!("[Login] Nhận -28 sub={sub} ({} byte)", msg.data.len()),
                    );
                }
            }
        }

        // messageSubCommand (-30): sub = 0 nạp thông tin nhân vật + hành trang ban đầu (1581 & 459)
        -30 => match parse_sub_command_char_info(msg) {
            Ok(Some(info)) => {
                snap.char_id = info.char_id;
                snap.gender = info.gender;
                snap.char_name = info.name.clone();
                snap.xu = info.xu;
                snap.luong = info.luong;
                snap.luong_khoa = info.luong_khoa;
                snap.owned_skill_ids = info.skill_ids;
                resolve_skills_for_snapshot(snap);
                snap.bag.set_full_bag(info.bag);
                snap.bag.set_full_box(info.box_items);
                snap.bag_view_seq = snap.bag_view_seq.wrapping_add(1);
                snap.connection = if snap.map_name.is_empty() {
                    ConnectionStatus::LoggingIn
                } else {
                    ConnectionStatus::Online
                };
                out.push(build_update_caption(info.gender));
                snap.push_log(
                    LogLevel::Info,
                    format!(
                        "Vào game: {} | Rương HN(1581): {} | Phiếu GG(459): {}",
                        snap.char_name,
                        snap.bag.ruong_hong_ngoc_count(),
                        snap.bag.phieu_giam_gia_count()
                    ),
                );
            }
            Ok(None) => {
                if let Ok(Some(ids)) = parse_sub_command_me_load_skill(msg) {
                    snap.owned_skill_ids = ids;
                    resolve_skills_for_snapshot(snap);
                } else if let Ok(Some((xu, luong, hp, mp, luong_khoa))) =
                    parse_sub_command_me_vitals(msg)
                {
                    snap.xu = xu;
                    snap.luong = luong;
                    snap.hp = hp;
                    snap.mp = mp;
                    snap.luong_khoa = luong_khoa;
                    snap.set_dead(hp <= 0);
                    snap.death_recovery.note_life(hp > 0);
                } else if let Ok(Some(mp)) = parse_sub_command_mp(msg) {
                    snap.mp = mp;
                } else if let Ok(Some(sync)) = parse_sub_command_other_char_hp(msg) {
                    if let Some(ch) = snap.map_chars.iter_mut().find(|c| c.char_id == sync.char_id) {
                        ch.hp = sync.hp;
                        ch.is_dead = sync.hp <= 0;
                        if let Some(full) = sync.hp_full {
                            ch.hp_full = full;
                        }
                        if let (Some(x), Some(y)) = (sync.x, sync.y) {
                            ch.x = x;
                            ch.y = y;
                        }
                    }
                } else if let Ok(Some((char_id, type_pk))) = parse_sub_command_type_pk(msg) {
                    if let Some(ch) = snap.map_chars.iter_mut().find(|c| c.char_id == char_id) {
                        ch.type_pk = type_pk;
                    }
                    if char_id < 0 && type_pk == 5 {
                        dispatch_san_boss_event(
                            AutoEvent::CharTypePkChanged { char_id, type_pk },
                            snap,
                            active_auto,
                            auto_runner,
                            &mut out,
                        );
                    }
                } else {
                    match nro_protocol::parse_sub_command_hp(msg) {
                        Ok(Some(hp)) => {
                            snap.hp = hp;
                            snap.set_dead(hp <= 0);
                            snap.death_recovery.note_life(hp > 0);
                        }
                        Ok(None) => {}
                        Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi cập nhật HP -30/5: {e}")),
                    }
                }
            }
            Err(e) => {
                snap.push_log(
                    LogLevel::Error,
                    format!(
                        "Lỗi giải mã gói nhân vật -30/0 ({} byte): {e}",
                        msg.data.len()
                    ),
                );
            }
        },

        // Cập nhật bản đồ (-24) -> gửi finishLoadMap (-39)
        -24 => match parse_map_info(msg) {
            Ok(map) => {
                if snap.map_id != map.map_id
                    || (active_auto.is_boss_hunt()
                        && snap.settings.san_boss_config_for(*active_auto).fast_hunt_mode)
                {
                    if let Some(runner) = auto_runner.as_mut() {
                        runner.prepare_map_change(&auto_context(snap));
                    }
                }
                snap.npc_menu = None;
                snap.client_input = None;
                snap.shop = None;
                snap.map_chars.clear();
                snap.mobs = map.mobs;
                snap.waypoints = map.waypoints;
                snap.item_maps = map.items;
                snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
                snap.map_id = map.map_id;
                snap.map_name = map.map_name;
                snap.zone_id = map.zone_id;
                snap.trade_map_seq = snap.trade_map_seq.wrapping_add(1);
                snap.last_zone_list = None;
                if let (Some(x), Some(y)) = (map.x, map.y) {
                    snap.x = x;
                    snap.y = y;
                }
                snap.npcs = map.npcs;
                if let Some(runner) = auto_runner.as_mut() {
                    runner.notify_farm_map_changed_named(map.map_id, &snap.map_name);
                }
                snap.death_recovery.note_map(map.map_id);
                snap.connection = if snap.char_id == 0 {
                    ConnectionStatus::LoggingIn
                } else {
                    ConnectionStatus::Online
                };
                out.push(build_finish_load_map());
                snap.push_log(
                    LogLevel::Info,
                    format!("Vào map: {}", snap.map_zone_label()),
                );
            }
            Err(e) => {
                snap.push_log(
                    LogLevel::Error,
                    format!("Lỗi giải mã gói map -24 ({} byte): {e}", msg.data.len()),
                );
            }
        },

        // Quái trúng đòn & cập nhật HP (-9)
        -9 => {
            if let Ok(upd) = parse_mob_hp(msg) {
                let mut died_now = false;
                if let Some(m) = snap.mobs.get_mut(upd.mob_id as usize) {
                    let was_alive = m.is_alive();
                    m.hp = upd.hp.max(0);
                    if m.hp == 0 && was_alive {
                        m.status = 0;
                        died_now = true;
                    }
                }
                if died_now {
                    if let Some(runner) = auto_runner.as_mut() {
                        let res = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::MobDied { mob_id: upd.mob_id },
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(res, snap, active_auto, auto_runner));
                    }
                }
            }
        }

        // Quái chết & rơi vật phẩm (-12)
        -12 => {
            if let Ok(upd) = parse_mob_die(msg) {
                let mut died_now = false;
                if let Some(m) = snap.mobs.get_mut(upd.mob_id as usize) {
                    let was_alive = m.is_alive();
                    m.hp = 0;
                    m.status = 0;
                    died_now = was_alive;
                }
                for drop_item in upd.drops {
                    snap.item_maps
                        .retain(|i| i.item_map_id != drop_item.item_map_id);
                    snap.item_maps.push(drop_item);
                }
                if died_now {
                    if let Some(runner) = auto_runner.as_mut() {
                        let res = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::MobDied { mob_id: upd.mob_id },
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(res, snap, active_auto, auto_runner));
                    }
                }
            }
        }

        // Quái hồi sinh (-13)
        -13 => {
            if let Ok(upd) = parse_mob_live(msg) {
                if let Some(m) = snap.mobs.get_mut(upd.mob_id as usize) {
                    m.sys = upd.sys;
                    m.level_boss = upd.level_boss;
                    m.hp = upd.hp;
                    m.max_hp = upd.hp;
                    m.x = m.x_first;
                    m.y = m.y_first;
                    m.status = 5;
                }
            }
        }

        // Thời gian hiệu lực item/buff dạng text từ server (cmd 65)
        65 => {
            if let Ok(pkt) = parse_item_text_time(msg) {
                let now = now_millis();
                snap.active_item_times.retain(|e| e.id != pkt.id);
                if pkt.seconds != 0 {
                    let expires_at_ms = if pkt.seconds < 0 {
                        0
                    } else {
                        now.saturating_add((pkt.seconds as u64) * 1_000)
                    };
                    snap.active_item_times.push(nro_protocol::ActiveItemTime {
                        id: pkt.id,
                        text: pkt.text,
                        expires_at_ms,
                    });
                }
            }
        }

        // Danh sách TOP / Boss (-96)
        -96 => match parse_top_list(msg) {
            Ok(top) => {
                let name_trimmed = top.top_name.trim();
                let alive_count = top.entries.iter().filter(|e| e.is_alive()).count();
                if name_trimmed.eq_ignore_ascii_case("Boss VIP") {
                    snap.boss_list_vip = top.entries.clone();
                } else if name_trimmed.eq_ignore_ascii_case("Boss") {
                    snap.boss_list_normal = top.entries.clone();
                }
                if *active_auto == AutoKind::None {
                    snap.push_log(
                        LogLevel::Info,
                        format!(
                            "Đã tải DS {}: {} boss ({} đang sống).",
                            top.top_name,
                            top.entries.len(),
                            alive_count
                        ),
                    );
                }
                if session_ready(snap) && !snap.death_recovery.is_blocking() {
                    if let Some(runner) = auto_runner.as_mut() {
                        let res = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::TopList(&top),
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(res, snap, active_auto, auto_runner));
                    }
                }
            }
            Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi giải mã DS Boss (-96): {e}")),
        },

        // Nhân vật / Boss xuất hiện trên map (-5)
        -5 => {
            if let Ok(ch) = parse_player_add(msg) {
                let cid = ch.char_id;
                if let Some(existing) = snap.map_chars.iter_mut().find(|c| c.char_id == cid) {
                    *existing = ch;
                } else {
                    snap.map_chars.push(ch);
                }
                if cid < 0 {
                    dispatch_san_boss_event(
                        AutoEvent::MapCharAdded { char_id: cid },
                        snap,
                        active_auto,
                        auto_runner,
                        &mut out,
                    );
                }
            }
        }

        // Nhân vật / Boss rời map (-6)
        -6 => {
            if let Ok(cid) = parse_player_remove(msg) {
                snap.map_chars.retain(|c| c.char_id != cid);
                if cid < 0 {
                    dispatch_san_boss_event(
                        AutoEvent::MapCharGone { char_id: cid },
                        snap,
                        active_auto,
                        auto_runner,
                        &mut out,
                    );
                }
            }
        }

        // Nhân vật / Boss di chuyển (-7)
        -7 => {
            if let Ok(mv) = parse_player_move(msg) {
                if let Some(ch) = snap.map_chars.iter_mut().find(|c| c.char_id == mv.char_id) {
                    ch.x = mv.x;
                    ch.y = mv.y;
                }
            }
        }

        // Đòn đánh giữa nhân vật / Boss (-60)
        -60 => {
            if let Ok(Some(dmg)) = parse_player_attack_damage(msg, snap.char_id) {
                if dmg.target_char_id == snap.char_id {
                    snap.hp = (snap.hp - dmg.damage as i32).max(0);
                    if dmg.is_die {
                        snap.hp = 0;
                        snap.set_dead(true);
                        snap.death_recovery.note_life(false);
                    }
                } else {
                    let mut died_now = false;
                    if let Some(ch) = snap
                        .map_chars
                        .iter_mut()
                        .find(|c| c.char_id == dmg.target_char_id)
                    {
                        ch.hp = (ch.hp - dmg.damage).max(0);
                        if dmg.is_die || ch.hp == 0 {
                            ch.hp = 0;
                            ch.is_dead = true;
                            died_now = true;
                        }
                    }
                    if dmg.target_char_id < 0 {
                        dispatch_san_boss_event(
                            AutoEvent::CharDamaged {
                                attacker_id: dmg.attacker_id,
                                target_char_id: dmg.target_char_id,
                                damage: dmg.damage,
                                is_die: dmg.is_die || died_now,
                            },
                            snap,
                            active_auto,
                            auto_runner,
                            &mut out,
                        );
                        if died_now {
                            dispatch_san_boss_event(
                                AutoEvent::MapCharGone {
                                    char_id: dmg.target_char_id,
                                },
                                snap,
                                active_auto,
                                auto_runner,
                                &mut out,
                            );
                        }
                    }
                }
            }
        }

        // Vật phẩm mới rơi trên map (68 & -14)
        68 => {
            if let Ok(item) = parse_item_map_add(msg) {
                let item_map_id = item.item_map_id;
                if !snap.item_maps.iter().any(|i| i.item_map_id == item_map_id) {
                    snap.item_maps.push(item);
                }
                dispatch_san_boss_event(
                    AutoEvent::MapItemAdded { item_map_id },
                    snap,
                    active_auto,
                    auto_runner,
                    &mut out,
                );
            }
        }
        -14 => {
            if let Ok(item) = parse_item_map_drop_from_char(msg) {
                let item_map_id = item.item_map_id;
                if !snap.item_maps.iter().any(|i| i.item_map_id == item_map_id) {
                    snap.item_maps.push(item);
                }
                dispatch_san_boss_event(
                    AutoEvent::MapItemAdded { item_map_id },
                    snap,
                    active_auto,
                    auto_runner,
                    &mut out,
                );
            }
        }

        // Vật phẩm trên map biến mất / được nhặt (-21, -20, -19)
        -21 | -20 | -19 => {
            if let Ok(item_map_id) = parse_item_map_id(msg) {
                snap.item_maps.retain(|i| i.item_map_id != item_map_id);
                if session_ready(snap) && !snap.death_recovery.is_blocking() {
                    if let Some(runner) = auto_runner.as_mut() {
                        let res = runner.on_event(
                            now_millis(),
                            &auto_context(snap),
                            AutoEvent::ItemRemoved {
                                item_map_id,
                                by_me: msg.cmd == -20,
                            },
                            &snap.settings,
                        );
                        out.extend(apply_auto_output(res, snap, active_auto, auto_runner));
                    }
                }
            }
        }

        // Cập nhật hành trang (-36): tự động cập nhật số 1581 & 459
        -36 => match parse_bag_update(msg) {
            Ok(BagUpdate::Full(slots)) => {
                snap.bag.set_full_bag(slots);
                snap.bag_seq = snap.bag_seq.wrapping_add(1);
                snap.bag_view_seq = snap.bag_view_seq.wrapping_add(1);
            }
            Ok(BagUpdate::UpdateQuantity { slot, quantity }) => {
                snap.bag.update_quantity(slot, quantity);
                snap.bag_seq = snap.bag_seq.wrapping_add(1);
                snap.bag_view_seq = snap.bag_view_seq.wrapping_add(1);
            }
            Ok(BagUpdate::Ignored(_)) => {}
            Err(e) => snap.push_log(LogLevel::Warn, format!("Lỗi đọc gói hành trang -36: {e}")),
        },

        // Rơi đồ khỏi hành trang (-18)
        -18 => {
            if let Ok(slot) = parse_item_dropped_slot(msg) {
                snap.bag.clear_slot(slot);
                snap.bag_view_seq = snap.bag_view_seq.wrapping_add(1);
            }
        }

        // Chỉ số nhân vật (-42)
        -42 => {
            if let Ok(st) = parse_char_stats(msg) {
                snap.hp = st.hp;
                snap.hp_full = st.hp_full;
                snap.mp = st.mp;
                snap.mp_full = st.mp_full;
                snap.set_dead(st.hp <= 0);
                snap.death_recovery.note_life(st.hp > 0);
            }
        }

        // Nhân vật chết (-17)
        -17 => {
            if let Ok(died) = parse_char_died(msg) {
                snap.set_dead(true);
                snap.hp = 0;
                snap.death_recovery.note_life(false);
                snap.x = died.x;
                snap.y = died.y;
                snap.push_log(
                    LogLevel::Error,
                    format!(
                        "Nhân vật đã CHẾT tại {} ({}, {})!",
                        snap.map_zone_label(),
                        died.x,
                        died.y
                    ),
                );
                if death_recovery_enabled(snap, *active_auto) {
                    // The timed recovery loop sends exactly one command per
                    // stage, including when repeated -17 packets arrive.
                } else if snap.settings.auto_revive_on_dead {
                    out.push(build_wake_up_from_dead());
                    snap.push_log(LogLevel::Info, "Tự động gửi hồi sinh tại chỗ.");
                } else if snap.settings.auto_return_town_on_dead {
                    out.push(build_return_town_from_dead());
                    snap.push_log(LogLevel::Info, "Tự động gửi về nhà khi chết.");
                }
            }
        }

        // Hồi sinh (-16)
        -16 => {
            snap.set_dead(false);
            snap.death_recovery.note_life(true);
            snap.push_log(LogLevel::Info, "Nhân vật đã hồi sinh.");
        }

        // Thông báo server (-25: InfoMe)
        -25 => {
            if let Ok(text) = parse_utf_message(msg) {
                let lower = text.to_lowercase();
                if lower.contains("bật auto mua số lượng lớn") {
                    snap.bulk_buy_enabled = true;
                }
                if lower.contains("tắt auto mua") || lower.contains("đã tắt auto mua") {
                    snap.bulk_buy_enabled = false;
                }
                snap.last_server_info = text.clone();
                snap.info_seq = snap.info_seq.wrapping_add(1);
                snap.push_log(LogLevel::Server, text.clone());
            }
        }

        // Hộp thoại cảnh báo từ server (-26: sai mật khẩu, bảo trì, v.v.)
        -26 => {
            if let Ok(text) = parse_utf_message(msg) {
                snap.last_server_info = text.clone();
                snap.push_log(LogLevel::Warn, format!("[Server Dialog] {text}"));
                if !snap.connection.is_online() {
                    snap.connection = ConnectionStatus::Error(text);
                }
            }
        }

        // Bong bóng chat map trên đầu nhân vật / boss (cmd 44)
        44 => {
            if let Ok(chat) = nro_protocol::parse_chat_map(msg) {
                if chat.char_id == snap.char_id || chat.char_id < 0 {
                    dispatch_san_boss_event(
                        AutoEvent::ChatMap {
                            char_id: chat.char_id,
                            text: &chat.text,
                        },
                        snap,
                        active_auto,
                        auto_runner,
                        &mut out,
                    );
                }
            }
        }

        // Hiệu ứng Rồng Thần (-83)
        -83 => {}

        other => {
            if !snap.connection.is_online() || snap.settings.npc_menu_helper.is_spy_enabled {
                snap.push_log(
                    LogLevel::Info,
                    format!(
                        "[{}] Gói server cmd={other} ({} byte)",
                        if snap.connection.is_online() {
                            "Packet"
                        } else {
                            "Login"
                        },
                        msg.data.len()
                    ),
                );
            }
        }
    }
    if session_ready(snap) {
        *reconnect_attempts = 0;
        let menu_ev = matches!(msg.cmd, 32 | 33)
            .then(|| snap.npc_menu.clone())
            .flatten();
        let shop_ev = (msg.cmd == -44)
            .then(|| nro_protocol::parse_shop(msg).ok())
            .flatten();
        let input_ev = (msg.cmd == -125)
            .then(|| nro_protocol::parse_client_input(msg).ok())
            .flatten();
        let say_ev = (msg.cmd == 38)
            .then(|| nro_protocol::parse_npc_say(msg).ok())
            .flatten();
        let info_ev = matches!(msg.cmd, -25 | -26)
            .then(|| parse_utf_message(msg).ok())
            .flatten();
        let dragon_ev = (msg.cmd == -83)
            .then(|| parse_dragon_effect(msg).ok())
            .flatten();
        if let Some(runner) = auto_runner
            .as_mut()
            .filter(|_| !snap.death_recovery.is_blocking())
        {
            let event = if let Some(ref m) = menu_ev {
                Some(AutoEvent::Menu(m))
            } else if let Some(ref s) = shop_ev {
                Some(AutoEvent::Shop(s))
            } else if let Some(ref i) = input_ev {
                Some(AutoEvent::Input(i))
            } else if let Some(ref say) = say_ev {
                Some(AutoEvent::NpcSay(say))
            } else if let Some(ref d) = dragon_ev {
                Some(AutoEvent::DragonEffect(d))
            } else {
                info_ev.as_deref().map(AutoEvent::Info)
            };
            if let Some(event) = event {
                let result =
                    runner.on_event(now_millis(), &auto_context(snap), event, &snap.settings);
                out.extend(apply_auto_output(result, snap, active_auto, auto_runner));
            }
        }
    }
    out
}

fn auto_context(snap: &AccountSnapshot) -> AutoContext<'_> {
    AutoContext {
        bag: &snap.bag.slots,
        npcs: &snap.npcs,
        mobs: &snap.mobs,
        waypoints: &snap.waypoints,
        x: snap.x,
        y: snap.y,
        map_id: snap.map_id,
        map_name: &snap.map_name,
        is_dead: snap.is_dead,
        bulk_buy_enabled: snap.bulk_buy_enabled,
        focused_npc: snap.focused_npc,
        char_id: snap.char_id,
        gender: snap.gender,
        zone_id: snap.zone_id,
        hp: snap.hp,
        hp_full: snap.hp_full,
        mp: snap.mp,
        mp_full: snap.mp_full,
        map_chars: &snap.map_chars,
        item_maps: &snap.item_maps,
        active_item_times: &snap.active_item_times,
        skills: &snap.skills,
    }
}

fn session_ready(snap: &AccountSnapshot) -> bool {
    snap.connection.is_online() && snap.char_id != 0 && !snap.map_name.is_empty()
}

fn cancel_auto(
    snap: &mut AccountSnapshot,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
    reason: &str,
) {
    refresh_auto_telemetry(snap, runner.as_ref());
    clear_auto_recovery(snap);
    snap.auto_restart_record = None;
    let kind = *active;
    *active = AutoKind::None;
    *runner = None;
    snap.travel_retry_available = false;
    snap.auto_status = AutoRunStatus::Stopped {
        kind,
        reason: reason.into(),
    };
}

fn disconnect_account_permanently(
    snap: &mut AccountSnapshot,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
    should_stay_connected: &mut bool,
    session_alive: &mut bool,
    reason: &str,
) {
    snap.death_recovery = Default::default();
    cancel_auto(snap, active, runner, reason);
    *should_stay_connected = false;
    *session_alive = false;
    snap.auto_disconnect_remaining_secs = None;
    snap.auto_disconnect_at_label.clear();
    snap.map_chars.clear();
    snap.mobs.clear();
    snap.waypoints.clear();
    snap.item_maps.clear();
    snap.active_item_times.clear();
    snap.connection = ConnectionStatus::Offline;
    snap.push_log(LogLevel::Warn, reason.to_string());
}

fn sync_disconnect_deadline(
    snap: &mut AccountSnapshot,
    deadline: &mut Option<Instant>,
    force_rearm: bool,
) {
    if !snap.settings.auto_disconnect_hours_enabled {
        *deadline = None;
        snap.auto_disconnect_remaining_secs = None;
        snap.auto_disconnect_at_label.clear();
        return;
    }
    if force_rearm || deadline.is_none() {
        let mins = snap.settings.auto_disconnect_minutes.clamp(1, 10_080);
        let secs = u64::from(mins) * 60;
        *deadline = Some(Instant::now() + Duration::from_secs(secs));
        snap.auto_disconnect_remaining_secs = Some(secs);
        snap.auto_disconnect_at_label =
            (chrono::Local::now() + chrono::Duration::minutes(i64::from(mins)))
                .format("%H:%M")
                .to_string();
        snap.push_log(
            LogLevel::Info,
            format!(
                "Hẹn tự ngắt kết nối sau {mins} phút (lúc {}).",
                snap.auto_disconnect_at_label
            ),
        );
    }
}

fn disconnect_timer_expired(
    now: Instant,
    snap: &mut AccountSnapshot,
    deadline: &mut Option<Instant>,
) -> bool {
    if !snap.settings.auto_disconnect_hours_enabled {
        *deadline = None;
        snap.auto_disconnect_remaining_secs = None;
        snap.auto_disconnect_at_label.clear();
        return false;
    }
    let Some(target) = *deadline else {
        snap.auto_disconnect_remaining_secs = None;
        return false;
    };
    if now >= target {
        *deadline = None;
        snap.auto_disconnect_remaining_secs = None;
        snap.auto_disconnect_at_label.clear();
        return true;
    }
    snap.auto_disconnect_remaining_secs = Some(target.saturating_duration_since(now).as_secs());
    false
}

fn detect_hao_tai_trigger(msg: &Message, snap: &AccountSnapshot) -> Option<String> {
    if !snap.settings.disconnect_on_hao_tai || !session_ready(snap) {
        return None;
    }
    match msg.cmd {
        -25 => parse_utf_message(msg).ok().and_then(|text| {
            server_info_mentions_hao_tai_spawn(&text).then(|| {
                extract_spawned_boss_name(&text).unwrap_or_else(|| "Hao Tài".to_string())
            })
        }),
        -96 => parse_top_list(msg).ok().and_then(|top| {
            top.entries
                .into_iter()
                .find(|entry| entry.is_alive() && is_hao_tai_boss_name(&entry.name))
                .map(|entry| entry.name)
        }),
        -5 => parse_player_add(msg).ok().and_then(|ch| {
            (ch.char_id < 0 && !ch.is_dead && ch.hp > 0 && is_hao_tai_boss_name(&ch.name))
                .then_some(ch.name)
        }),
        _ => None,
    }
}

fn pause_auto_for_death_recovery(
    snap: &mut AccountSnapshot,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
    reason: &str,
) {
    if let Some(auto) = runner.as_mut() {
        auto.prepare_death_recovery(&auto_context(snap));
        snap.auto_status = AutoRunStatus::Paused {
            kind: *active,
            reason: reason.into(),
        };
    }
    snap.npc_menu = None;
    snap.client_input = None;
    snap.shop = None;
    snap.focused_npc = None;
    snap.map_chars.clear();
    snap.mobs.clear();
    snap.waypoints.clear();
    snap.item_maps.clear();
    snap.active_item_times.clear();
    snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
}

fn death_recovery_tick(
    now: Instant,
    snap: &mut AccountSnapshot,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
) -> (Vec<Message>, bool) {
    let enabled = death_recovery_enabled(snap, *active);
    let action = snap
        .death_recovery
        .action(now, snap.is_dead, session_ready(snap), enabled);
    match action {
        RecoveryAction::Revive => {
            if active.is_boss_hunt()
                && snap.settings.san_boss_config_for(*active).return_home_on_dead
                && !snap.settings.san_boss_config_for(*active).revive_in_place_on_dead
            {
                pause_auto_for_death_recovery(
                    snap,
                    active,
                    runner,
                    "Nhân vật chết -> Đang về nhà...",
                );
                snap.push_log(
                    LogLevel::Info,
                    "Auto Săn Boss: gửi về nhà khi chết (quá 5s sẽ tự kết nối lại).",
                );
                (vec![build_return_town_from_dead()], false)
            } else {
                pause_auto_for_death_recovery(
                    snap,
                    active,
                    runner,
                    "Đang thử hồi sinh tại chỗ; chờ xác nhận server",
                );
                snap.push_log(
                    LogLevel::Info,
                    "Cứu kẹt chết: gửi hồi sinh. Mốc 2s/5s tính từ khi gửi thành công lệnh đầu.",
                );
                (vec![build_wake_up_from_dead()], false)
            }
        }
        RecoveryAction::ReturnHome => {
            pause_auto_for_death_recovery(
                snap,
                active,
                runner,
                "Đã chờ 2s; tạm dừng Auto để về nhà",
            );
            snap.push_log(
                LogLevel::Warn,
                "Chưa hồi sinh sau 2s; gửi về nhà, giữ tiến độ Auto và chờ sống/map nhà.",
            );
            (vec![build_return_town_from_dead()], false)
        }
        RecoveryAction::Reconnect => {
            pause_auto_for_death_recovery(
                snap,
                active,
                runner,
                "Kẹt chết/về nhà quá 5s; đang kết nối lại",
            );
            snap.death_recovery.reconnecting();
            snap.push_log(LogLevel::Warn, "Quá 5s từ lệnh khôi phục đầu mà chưa thành công; đóng riêng socket acc này và chờ 5s kết nối lại (tối đa 5 lần), giữ Auto.");
            (vec![], true)
        }
        RecoveryAction::Recovered => {
            snap.death_recovery.finish();
            snap.push_log(LogLevel::Info, "Server đã xác nhận khôi phục sống/map; Auto sẽ tiếp tục sau ổn định, giữ tiến độ. Nếu thiếu NPC sẽ chờ đúng map.");
            (vec![], false)
        }
        RecoveryAction::Cancel => {
            snap.death_recovery.finish();
            snap.push_log(
                LogLevel::Info,
                "Đã tắt tự cứu kẹt chết; hủy bộ đếm khôi phục.",
            );
            (vec![], false)
        }
        RecoveryAction::None => (vec![], false),
    }
}

fn clear_auto_recovery(snap: &mut AccountSnapshot) {
    snap.coupon_refill_retry_at = 0;
    snap.auto_recovery = Default::default();
    snap.auto_restart_remaining_secs = None;
    snap.auto_restart_attempts = 0;
}

fn auto_recovery_tick(
    now: Instant,
    snap: &mut AccountSnapshot,
    active: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
) -> bool {
    let eligible = session_ready(snap) && !snap.is_dead && !snap.death_recovery.is_blocking();
    let action = snap.auto_recovery.tick(now, eligible, &snap.auto_status);
    let pending = snap.auto_recovery.pending(now);
    snap.auto_restart_remaining_secs = pending.map(|p| p.0);
    snap.auto_restart_attempts = pending.map_or(0, |p| p.1);
    let Some((kind, reconnect)) = action else {
        return false;
    };
    *active = kind;
    *runner = AutoRunner::new(kind, &snap.settings);
    if let Some(auto) = runner.as_mut() {
        auto.defer_coupon_until(snap.coupon_refill_retry_at);
    }
    snap.travel_retry_available = false;
    snap.npc_menu = None;
    snap.client_input = None;
    snap.shop = None;
    snap.focused_npc = None;
    snap.map_chars.clear();
    snap.mobs.clear();
    snap.waypoints.clear();
    snap.item_maps.clear();
    snap.active_item_times.clear();
    snap.interaction_revision = snap.interaction_revision.wrapping_add(1);
    snap.auto_status = AutoRunStatus::Paused {
        kind,
        reason: if reconnect {
            "Đang reconnect sau 2 lần bật lại Auto không thành công".into()
        } else {
            "Bắt đầu lượt Auto mới sau 20s tự dừng".into()
        },
    };
    if reconnect {
        if let Some(auto) = runner.as_mut() {
            auto.prepare_reconnect(&auto_context(snap));
        }
    }
    snap.push_log(
        LogLevel::Warn,
        if reconnect {
            "Hai lần bật lại Auto chưa thành công; reconnect riêng acc này và bật lại Auto."
        } else {
            "Auto tự dừng 20s: bật lại lượt mới, đặt lại bộ đếm đợt/vòng."
        },
    );
    reconnect
}

async fn write_packets(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    cipher: &mut SessionCipher,
    packets: &[Message],
    snap: &mut AccountSnapshot,
    write_buf: &mut Vec<u8>,
) -> Result<(), std::io::Error> {
    if packets.is_empty() {
        return Ok(());
    }
    write_buf.clear();
    for pkt in packets {
        encode_frame_into(pkt, cipher, write_buf);
    }
    writer.write_all(write_buf).await?;
    for pkt in packets {
        record_sent_packet(pkt, snap);
    }
    Ok(())
}

fn record_sent_packet(packet: &Message, snap: &mut AccountSnapshot) {
    if death_recovery_enabled(snap, snap.active_auto_kind()) {
        match packet.cmd {
            -16 if snap.is_dead => snap.death_recovery.sent_revive(Instant::now()),
            -15 if snap.is_dead || snap.death_recovery.is_blocking() => {
                snap.death_recovery.sent_return(Instant::now())
            }
            _ => {}
        }
    }
    if packet.cmd == -7 {
        let mut r = packet.reader();
        if let (Ok(_), Ok(x), Ok(y)) = (r.read_i8(), r.read_i16(), r.read_i16()) {
            snap.x = x;
            snap.y = y;
        }
    }
}

/// Gửi sự kiện tức thời cho `SanBossRunner` ngay khi nhận gói server để giảm độ trễ phản xạ.
fn dispatch_san_boss_event(
    event: AutoEvent<'_>,
    snap: &mut AccountSnapshot,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    out: &mut Vec<Message>,
) {
    if !active_auto.is_boss_hunt() || !session_ready(snap) || snap.death_recovery.is_blocking() {
        return;
    }
    let sb = snap.settings.san_boss_config_for(*active_auto);
    let priority_loot = sb.auto_pick
        && (*active_auto == AutoKind::AutoSanQuaNoel
            || (*active_auto == AutoKind::AutoSanVanKhi && sb.follow_only_no_attack));
    let always_dispatch = matches!(
        event,
        AutoEvent::CharDamaged { .. } | AutoEvent::ChatMap { .. }
    ) || (matches!(event, AutoEvent::MapItemAdded { .. })
        && (sb.pick_while_fighting || priority_loot));
    if !always_dispatch && !sb.fast_hunt_mode {
        return;
    }
    if let Some(runner) = auto_runner.as_mut() {
        let res = runner.on_event(now_millis(), &auto_context(snap), event, &snap.settings);
        out.extend(apply_auto_output(res, snap, active_auto, auto_runner));
    }
}

fn refresh_auto_telemetry(snap: &mut AccountSnapshot, runner: Option<&AutoRunner>) {
    use nro_autos::automation::AutoDisplayTelemetry;

    if !session_ready(snap)
        || snap.death_recovery.is_blocking()
        || !matches!(snap.auto_status, AutoRunStatus::Running { .. })
    {
        return;
    }
    match runner.and_then(|r| r.display_telemetry(now_millis(), &auto_context(snap))) {
        Some(AutoDisplayTelemetry::SanBoss(stats)) => snap.san_boss_stats = stats,
        Some(AutoDisplayTelemetry::FarmQuai(stats)) => snap.farm_quai_stats = stats,
        Some(AutoDisplayTelemetry::RongThan(stats)) => apply_rong_than_telemetry(snap, stats),
        None => {}
    }
}

fn apply_rong_than_telemetry(snap: &mut AccountSnapshot, stats: nro_autos::RongThanTelemetry) {
    // Cooldown and persisted history are worker-owned.
    snap.rong_than_stats.success_count = stats.success_count;
    snap.rong_than_stats.spam_count = stats.spam_count;
    snap.rong_than_stats.state_label = stats.state_label;
}

fn apply_auto_output(
    out: nro_autos::AutoTickOutput,
    snap: &mut AccountSnapshot,
    active_auto: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
) -> Vec<Message> {
    snap.auto_status = out.status;
    if let Some(log) = out.log {
        snap.push_log(LogLevel::Info, log);
    }
    for log in out.logs {
        snap.push_log(LogLevel::Info, log);
    }
    if let Some(stats) = out.san_boss_stats {
        snap.san_boss_stats = stats;
    }
    if let Some(stats) = out.trich_xuat_stats {
        snap.trich_xuat_stats = stats;
    }
    if let Some(stats) = out.farm_quai_stats {
        snap.farm_quai_stats = stats;
    }
    if let Some(stats) = out.rong_than_stats {
        apply_rong_than_telemetry(snap, stats);
    }
    if let Some(secs) = out.dragon_cooldown_secs {
        snap.pending_dragon_cooldown_secs = Some(secs);
    }
    if let Some(secs) = out.dragon_sleep_secs {
        snap.pending_dragon_sleep_secs = Some(secs);
    }
    if let Some(wish) = out.dragon_wish_completed {
        snap.pending_dragon_wish = Some(wish);
    }
    if out.stopped {
        let stopped_kind = *active_auto;
        if snap.auto_restart_record == Some(stopped_kind) {
            // A tracked run that terminated must not silently get a fresh quota.
            // Reconnect of a live runner does not go through the stopped output.
            snap.auto_restart_record = None;
            clear_auto_recovery(snap);
        }
        if let Some(auto) = runner.as_ref() {
            snap.coupon_refill_retry_at =
                snap.coupon_refill_retry_at.max(auto.coupon_retry_after());
        }
        *active_auto = AutoKind::None;
        *runner = None;
        if stopped_kind == AutoKind::AutoRongThan {
            clear_auto_recovery(snap);
            snap.rong_than_stats.cooldown_remaining_secs = None;
            snap.rong_than_stats.login_in_secs = None;
            snap.rong_than_stats.spam_count = 0;
        }
    }
    snap.travel_retry_available = runner.as_ref().is_some_and(|r| r.travel_retry_available());
    for packet in &out.packets {
        match packet.cmd {
            33 => {
                snap.focused_npc = packet.reader().read_i16().ok();
                snap.npc_menu = None;
            }
            32 => snap.npc_menu = None,
            -125 => snap.client_input = None,
            44 if nro_protocol::parse_utf_message(packet).ok().as_deref() == Some("muanhieu") => {
                snap.bulk_buy_enabled = true
            }
            _ => {}
        }
    }
    out.packets
}

fn run_auto_tick(
    now_ms: u64,
    snap: &mut AccountSnapshot,
    active_auto: &mut AutoKind,
    runner: &mut Option<AutoRunner>,
) -> Vec<Message> {
    if !session_ready(snap) || snap.death_recovery.is_blocking() {
        return vec![];
    }
    if let Some(r) = runner.as_mut() {
        let out = r.tick(now_ms, &auto_context(snap), &snap.settings);
        return apply_auto_output(out, snap, active_auto, runner);
    }
    Vec::new()
}

fn process_dragon_signals(
    snap: &mut AccountSnapshot,
    config: &AccountConfig,
    rong_than_store: &RongThanStore,
    dragon_live_ready_at: &mut Option<Instant>,
    dragon_sleep_ready_at: &mut Option<Instant>,
    session_alive: &mut bool,
) {
    if let Some(wish) = snap.pending_dragon_wish.take() {
        let updated = rong_than_store.record_success(
            &config.id,
            &snap.char_name,
            &config.server,
            &wish,
            &snap.rong_than_stats,
        );
        snap.rong_than_stats = updated;
        snap.push_log(
            LogLevel::Info,
            format!(
                "[Rồng Thần] Ghi nhận lần #{} thành công: '{}' tại {} (K{}).",
                wish.success_count, wish.wish_label, wish.map_name, wish.zone_id
            ),
        );
    }
    if let Some(secs) = snap.pending_dragon_cooldown_secs.take() {
        let ready = Instant::now() + Duration::from_secs(secs);
        *dragon_live_ready_at = Some(ready);
        snap.rong_than_stats.cooldown_remaining_secs = Some(secs);
    }
    if let Some(secs) = snap.pending_dragon_sleep_secs.take() {
        let ready = Instant::now() + Duration::from_secs(secs);
        *dragon_live_ready_at = Some(ready);
        *dragon_sleep_ready_at = Some(ready);
        *session_alive = false;
    }
}

enum DragonSleepOutcome {
    WakeUp,
    Cancelled,
    Shutdown,
}

#[allow(clippy::too_many_arguments)]
async fn wait_dragon_cooldown(
    ready_at: Instant,
    snap: &mut AccountSnapshot,
    should_stay_connected: &mut bool,
    reconnect_attempts: &mut u32,
    state_tx: &watch::Sender<AccountSnapshot>,
    cmd_rx: &mut mpsc::UnboundedReceiver<AccountCommand>,
    config: &mut AccountConfig,
    endpoint: &mut ServerEndpoint,
    active_auto: &mut AutoKind,
    auto_runner: &mut Option<AutoRunner>,
    rong_than_store: &RongThanStore,
) -> DragonSleepOutcome {
    if let Some(runner) = auto_runner.as_mut() {
        runner.prepare_dragon_sleep();
    }
    snap.rong_than_stats.spam_count = 0;
    snap.npc_menu = None;
    snap.client_input = None;
    snap.shop = None;
    snap.focused_npc = None;
    snap.map_chars.clear();
    snap.mobs.clear();
    snap.waypoints.clear();
    snap.item_maps.clear();
    snap.active_item_times.clear();
    snap.interaction_revision = snap.interaction_revision.wrapping_add(1);

    let mut countdown = interval(Duration::from_secs(1));
    countdown.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let pre_login = u64::from(snap.settings.auto_rong_than.pre_login_secs.clamp(3, 120));
        let wake_at = ready_at
            .checked_sub(Duration::from_secs(pre_login))
            .unwrap_or_else(Instant::now);
        let now = Instant::now();
        let remaining_secs = ready_at.saturating_duration_since(now).as_secs();
        let login_in_secs = wake_at.saturating_duration_since(now).as_secs();

        if now >= wake_at {
            *reconnect_attempts = 0;
            snap.rong_than_stats.cooldown_remaining_secs = Some(remaining_secs);
            snap.rong_than_stats.login_in_secs = Some(0);
            snap.rong_than_stats.state_label =
                format!("Còn {remaining_secs}s -> đang tự đăng nhập để spam NR 1s...");
            snap.connection = ConnectionStatus::Connecting;
            snap.auto_status = AutoRunStatus::Running {
                kind: AutoKind::AutoRongThan,
                step: snap.rong_than_stats.state_label.clone(),
                progress: format!("Thành công: {}", snap.rong_than_stats.success_count),
            };
            snap.push_log(
                LogLevel::Info,
                format!(
                    "[Rồng Thần] Còn {remaining_secs}s (<={pre_login}s) -> tự động đăng nhập lại để spam NR 1s."
                ),
            );
            let _ = state_tx.send(snap.clone());
            return DragonSleepOutcome::WakeUp;
        }

        let label = format!("Ngủ chờ Rồng: còn {remaining_secs}s (login sau {login_in_secs}s)");
        snap.connection = ConnectionStatus::DragonWaiting {
            remaining_secs,
            login_in_secs,
        };
        snap.rong_than_stats.cooldown_remaining_secs = Some(remaining_secs);
        snap.rong_than_stats.login_in_secs = Some(login_in_secs);
        snap.rong_than_stats.state_label = label.clone();
        snap.auto_status = AutoRunStatus::Running {
            kind: AutoKind::AutoRongThan,
            step: label,
            progress: format!("Thành công: {}", snap.rong_than_stats.success_count),
        };
        let _ = state_tx.send(snap.clone());

        tokio::select! {
            _ = tokio::time::sleep_until(wake_at) => {},
            _ = countdown.tick() => {},
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(AccountCommand::Shutdown) | None => return DragonSleepOutcome::Shutdown,
                    Some(AccountCommand::Disconnect) => {
                        snap.rong_than_stats.cooldown_remaining_secs = None;
                        snap.rong_than_stats.login_in_secs = None;
                        snap.rong_than_stats.state_label.clear();
                        let mut dummy_alive = false;
                        disconnect_account_permanently(
                            snap,
                            active_auto,
                            auto_runner,
                            should_stay_connected,
                            &mut dummy_alive,
                            "Người dùng ngắt kết nối khi đang chờ Rồng Thần",
                        );
                        let _ = state_tx.send(snap.clone());
                        return DragonSleepOutcome::Cancelled;
                    }
                    Some(AccountCommand::StopAuto(reason)) => {
                        clear_auto_recovery(snap);
                        *should_stay_connected = false;
                        snap.rong_than_stats.cooldown_remaining_secs = None;
                        snap.rong_than_stats.login_in_secs = None;
                        snap.rong_than_stats.state_label.clear();
                        cancel_auto(snap, active_auto, auto_runner, &reason);
                        snap.connection = ConnectionStatus::Offline;
                        snap.push_log(LogLevel::Info, format!("Dừng Auto Rồng Thần: {reason}"));
                        let _ = state_tx.send(snap.clone());
                        return DragonSleepOutcome::Cancelled;
                    }
                    Some(AccountCommand::Connect) => {
                        *reconnect_attempts = 0;
                        *should_stay_connected = true;
                        snap.connection = ConnectionStatus::Connecting;
                        snap.push_log(LogLevel::Info, "Kết nối ngay trong lúc chờ Rồng Thần.");
                        let _ = state_tx.send(snap.clone());
                        return DragonSleepOutcome::WakeUp;
                    }
                    Some(cmd) => {
                        handle_offline_command_with_store(
                            cmd,
                            snap,
                            config,
                            endpoint,
                            active_auto,
                            auto_runner,
                            should_stay_connected,
                            reconnect_attempts,
                            rong_than_store,
                        );
                        if !*should_stay_connected {
                            return DragonSleepOutcome::Cancelled;
                        }
                        let _ = state_tx.send(snap.clone());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rong_than_worker_tests.rs"]
mod rong_than_worker_tests;

#[cfg(test)]
#[path = "interaction_worker_tests.rs"]
mod interaction_tests;

#[cfg(test)]
#[path = "reconnect_wait_tests.rs"]
mod reconnect_wait_tests;

#[cfg(test)]
#[path = "death_recovery_tests.rs"]
mod death_recovery_tests;

#[cfg(test)]
#[path = "auto_recovery_worker_tests.rs"]
mod auto_recovery_tests;
