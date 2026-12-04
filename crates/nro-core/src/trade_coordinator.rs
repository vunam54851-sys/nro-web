//! Điều phối Auto Giao Dịch đa tài khoản (hàng đợi Sender -> 1 Receiver).
//! Dùng chung 100% giữa bản Web (`NroWeb`) và bản Desktop (`NroRustClient`).

use std::collections::VecDeque;

use nro_autos::AutoKind;
use nro_protocol::{CapsuleDestination, TradeEvent, ITEM_ID_RUONG_HONG_NGOC};
use serde::{Deserialize, Serialize};

use crate::manager::{AccountCommand, AccountManager};
use crate::state::{AccountSnapshot, LogEntry, LogLevel};

const MAX_TRADE_LOGS: usize = 200;
const TRAVEL_TIMEOUT_MS: u64 = 10_000;
const ZONE_TIMEOUT_MS: u64 = 4_000;
const TRADE_STEP_TIMEOUT_MS: u64 = 15_000;
const RECEIVER_RECONNECT_GRACE_MS: u64 = 90_000;
const SENDER_RECONNECT_GRACE_MS: u64 = 60_000;
const MAX_SENDER_RETRIES: u8 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeQueueConfig {
    pub sender_ids: Vec<String>,
    pub receiver_id: Option<String>,
    pub item_id: i16,
    pub keep_qty: i64,
    pub qty_per_trade: i32,
    pub delay_between_trades_ms: u64,
    pub delay_lock_accept_ms: u64,
    pub map_name: String,
    pub zone_id: i8,
    pub resume_auto: bool,
    pub auto_disconnect_hours_enabled: bool,
    pub auto_disconnect_minutes: u32,
}

impl Default for TradeQueueConfig {
    fn default() -> Self {
        Self {
            sender_ids: Vec::new(),
            receiver_id: None,
            item_id: ITEM_ID_RUONG_HONG_NGOC,
            keep_qty: 400_000,
            qty_per_trade: 200_000,
            delay_between_trades_ms: 5_500,
            delay_lock_accept_ms: 300,
            map_name: "Làng Moori".to_string(),
            zone_id: 5,
            resume_auto: true,
            auto_disconnect_hours_enabled: false,
            auto_disconnect_minutes: 300,
        }
    }
}

/// Công thức tính số lượt giao dịch: `floor(max(0, túi - giữ_lại) / sl_mỗi_lần)`.
pub fn compute_trade_turns(bag_qty: i64, keep_qty: i64, qty_per_trade: i32) -> u64 {
    if qty_per_trade <= 0 {
        return 0;
    }
    let excess = bag_qty.saturating_sub(keep_qty.max(0));
    if excess <= 0 {
        0
    } else {
        (excess / i64::from(qty_per_trade)) as u64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeQueueRow {
    pub account_id: String,
    pub char_name: String,
    pub online: bool,
    pub item_qty: i64,
    pub turns: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeReceiverRow {
    pub account_id: String,
    pub char_name: String,
    pub online: bool,
    pub map_zone: String,
    pub item_qty: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeCoordinatorSnapshot {
    pub config: TradeQueueConfig,
    pub running: bool,
    pub status: String,
    pub active_sender_id: Option<String>,
    pub active_sender_turn: u64,
    pub active_sender_target: u64,
    pub total_trades_done: u64,
    pub total_items_traded: u64,
    pub queue_items: Vec<TradeQueueRow>,
    pub receiver_info: Option<TradeReceiverRow>,
    pub disconnect_remaining_secs: Option<u64>,
    pub disconnect_at_label: String,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TravelPhase {
    Idle,
    WaitCapsuleList { since: u64, last_seq: u64 },
    WaitMapArrival { since: u64 },
    WaitZoneChange { since: u64 },
}

#[derive(Debug, Clone)]
struct TravelDriver {
    phase: TravelPhase,
    attempts: u8,
}

impl Default for TravelDriver {
    fn default() -> Self {
        Self {
            phase: TravelPhase::Idle,
            attempts: 0,
        }
    }
}

enum TravelStep {
    InProgress(Option<String>),
    Ready,
    Failed(String),
}

impl TravelDriver {
    fn reset(&mut self) {
        self.phase = TravelPhase::Idle;
        self.attempts = 0;
    }

    fn step(
        &mut self,
        now: u64,
        account_id: &str,
        snap: &AccountSnapshot,
        target_map: &str,
        target_zone: i8,
        mgr: &AccountManager,
    ) -> TravelStep {
        if !snap.connection.is_online() || snap.char_id == 0 {
            return TravelStep::Failed(format!("{account_id} đang Offline"));
        }
        let on_map = map_matches(&snap.map_name, target_map);
        if on_map && snap.zone_id == target_zone {
            self.reset();
            return TravelStep::Ready;
        }

        if !on_map {
            match self.phase {
                TravelPhase::WaitCapsuleList { since, last_seq } => {
                    if snap.capsule_seq != last_seq {
                        if let Some((idx, matched_name)) =
                            find_capsule_index(&snap.last_capsule_maps, target_map)
                        {
                            mgr.send(account_id, AccountCommand::SelectCapsule(idx));
                            self.phase = TravelPhase::WaitMapArrival { since: now };
                            return TravelStep::InProgress(Some(format!(
                                "Đã chọn '{matched_name}' (index {idx}) trong Capsule, chờ vào map..."
                            )));
                        }
                        let avail: Vec<&str> = snap
                            .last_capsule_maps
                            .iter()
                            .take(10)
                            .map(|m| m.map_name.as_str())
                            .collect();
                        return TravelStep::Failed(format!(
                            "Capsule của {account_id} không có map '{target_map}' (có: {:?})",
                            avail
                        ));
                    }
                    if now.saturating_sub(since) < TRAVEL_TIMEOUT_MS {
                        return TravelStep::InProgress(None);
                    }
                }
                TravelPhase::WaitMapArrival { since } => {
                    if now.saturating_sub(since) < TRAVEL_TIMEOUT_MS {
                        return TravelStep::InProgress(None);
                    }
                }
                TravelPhase::Idle | TravelPhase::WaitZoneChange { .. } => {}
            }

            if self.attempts >= 3 {
                return TravelStep::Failed(format!(
                    "{account_id} không bay được tới '{target_map}' sau 3 lần thử Capsule VIP 194"
                ));
            }
            if snap.bag.find_first_slot(194).is_none() {
                return TravelStep::Failed(format!(
                    "{account_id} không có Capsule VIP (ID 194) trong hành trang"
                ));
            }
            self.attempts += 1;
            self.phase = TravelPhase::WaitCapsuleList {
                since: now,
                last_seq: snap.capsule_seq,
            };
            mgr.send(account_id, AccountCommand::UseItemById(194));
            return TravelStep::InProgress(Some(format!(
                "Đang mở Capsule VIP 194 bay tới '{target_map}' (lần {}/3)...",
                self.attempts
            )));
        }

        // Đã đúng map -> đổi khu
        match self.phase {
            TravelPhase::WaitZoneChange { since } => {
                if now.saturating_sub(since) < ZONE_TIMEOUT_MS {
                    return TravelStep::InProgress(None);
                }
            }
            _ => {
                self.attempts = 0;
            }
        }
        if self.attempts >= 3 {
            return TravelStep::Failed(format!(
                "{account_id} không đổi được sang khu {target_zone} sau 3 lần thử"
            ));
        }
        self.attempts += 1;
        self.phase = TravelPhase::WaitZoneChange { since: now };
        mgr.send(account_id, AccountCommand::ChangeZone(target_zone));
        TravelStep::InProgress(Some(format!(
            "Đang đổi từ K{} sang K{target_zone} (lần {}/3)...",
            snap.zone_id, self.attempts
        )))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CoordPhase {
    Idle,
    PrepReceiver,
    PickNextSender,
    PrepSender,
    ApproachDelay { until: u64 },
    SendInvite { since: u64 },
    WaitOpen { since: u64 },
    WaitLockDelay { until: u64 },
    WaitBothLocked { since: u64 },
    WaitAcceptDelay { until: u64 },
    WaitClose { since: u64, bag_seq_before: u64 },
    CooldownNextTrade { until: u64 },
}

pub struct TradeCoordinator {
    config: TradeQueueConfig,
    running: bool,
    status: String,
    phase: CoordPhase,
    receiver_prev_auto: AutoKind,
    receiver_travel: TravelDriver,
    receiver_last_trade_seq: u64,
    receiver_last_info_seq: u64,
    receiver_offline_since: Option<u64>,
    active_sender_id: Option<String>,
    sender_prev_auto: AutoKind,
    sender_travel: TravelDriver,
    sender_last_trade_seq: u64,
    sender_last_info_seq: u64,
    sender_offline_since: Option<u64>,
    sender_turns_target: u64,
    sender_turns_done: u64,
    sender_retries: u8,
    sender_locked: bool,
    receiver_locked: bool,
    sender_saw_partner_lock: bool,
    receiver_saw_partner_lock: bool,
    sender_saw_open: bool,
    receiver_saw_open: bool,
    sender_closed: bool,
    receiver_closed: bool,
    next_invite_allowed_ms: u64,
    total_trades_done: u64,
    total_items_traded: u64,
    disconnect_deadline_ms: Option<u64>,
    disconnect_deadline_instant: Option<std::time::Instant>,
    disconnect_at_label: String,
    logs: VecDeque<LogEntry>,
}

impl Default for TradeCoordinator {
    fn default() -> Self {
        Self::new(TradeQueueConfig::default())
    }
}

impl TradeCoordinator {
    pub fn new(config: TradeQueueConfig) -> Self {
        Self {
            config,
            running: false,
            status: "Chưa chạy".to_string(),
            phase: CoordPhase::Idle,
            receiver_prev_auto: AutoKind::None,
            receiver_travel: TravelDriver::default(),
            receiver_last_trade_seq: 0,
            receiver_last_info_seq: 0,
            receiver_offline_since: None,
            active_sender_id: None,
            sender_prev_auto: AutoKind::None,
            sender_travel: TravelDriver::default(),
            sender_last_trade_seq: 0,
            sender_last_info_seq: 0,
            sender_offline_since: None,
            sender_turns_target: 0,
            sender_turns_done: 0,
            sender_retries: 0,
            sender_locked: false,
            receiver_locked: false,
            sender_saw_partner_lock: false,
            receiver_saw_partner_lock: false,
            sender_saw_open: false,
            receiver_saw_open: false,
            sender_closed: false,
            receiver_closed: false,
            next_invite_allowed_ms: 0,
            total_trades_done: 0,
            total_items_traded: 0,
            disconnect_deadline_ms: None,
            disconnect_deadline_instant: None,
            disconnect_at_label: String::new(),
            logs: VecDeque::with_capacity(MAX_TRADE_LOGS),
        }
    }

    pub fn config(&self) -> &TradeQueueConfig {
        &self.config
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn update_config(&mut self, mut cfg: TradeQueueConfig) -> Result<(), String> {
        if self.running {
            return Err("Hãy Dừng Auto Giao Dịch trước khi sửa cấu hình".into());
        }
        cfg.qty_per_trade = cfg.qty_per_trade.max(1);
        cfg.keep_qty = cfg.keep_qty.max(0);
        cfg.delay_between_trades_ms = cfg.delay_between_trades_ms.clamp(200, 60_000);
        cfg.delay_lock_accept_ms = cfg.delay_lock_accept_ms.clamp(50, 10_000);
        cfg.zone_id = cfg.zone_id.clamp(0, 99);
        cfg.auto_disconnect_minutes = cfg.auto_disconnect_minutes.clamp(1, 10_080);
        cfg.map_name = cfg.map_name.trim().to_string();
        if cfg.map_name.is_empty() {
            cfg.map_name = "Làng Moori".to_string();
        }
        // Loại bỏ trùng lặp và không cho Acc nhận nằm trong danh sách Acc gửi
        let mut seen = Vec::new();
        for id in cfg.sender_ids {
            if cfg.receiver_id.as_deref() != Some(id.as_str()) && !seen.contains(&id) {
                seen.push(id);
            }
        }
        cfg.sender_ids = seen;
        self.config = cfg;
        Ok(())
    }

    fn push_log(&mut self, level: LogLevel, msg: impl Into<String>) {
        if self.logs.len() >= MAX_TRADE_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry::now(level, msg));
    }

    pub fn start(&mut self, now_ms: u64, mgr: &AccountManager) -> Result<(), String> {
        if self.running {
            return Ok(());
        }
        let fail = |this: &mut Self, msg: String| -> Result<(), String> {
            this.status = format!("Không thể chạy: {msg}");
            this.push_log(LogLevel::Error, format!("Không thể chạy Auto GD: {msg}"));
            Err(msg)
        };
        let Some(receiver_id) = self.config.receiver_id.clone().filter(|s| !s.is_empty()) else {
            return fail(self, "Chưa chọn Acc nhận giao dịch".into());
        };
        if self.config.sender_ids.is_empty() {
            return fail(self, "Hàng chờ Acc giao dịch đang trống".into());
        }
        if self.config.qty_per_trade <= 0 {
            return fail(self, "Số lượng mỗi lần phải > 0".into());
        }
        if self.config.map_name.trim().is_empty() {
            return fail(self, "Chưa nhập tên Map giao dịch".into());
        }
        let Some(recv) = mgr.snapshot(&receiver_id) else {
            return fail(self, format!("Không tìm thấy Acc nhận '{receiver_id}'"));
        };
        if !recv.connection.is_online() || recv.char_id == 0 {
            return fail(self, format!("Acc nhận '{receiver_id}' chưa Online"));
        }

        self.running = true;
        self.total_trades_done = 0;
        self.total_items_traded = 0;
        self.active_sender_id = None;
        self.sender_prev_auto = AutoKind::None;
        self.sender_turns_done = 0;
        self.sender_turns_target = 0;
        self.next_invite_allowed_ms = now_ms;
        if self.config.auto_disconnect_hours_enabled {
            let mins = u64::from(self.config.auto_disconnect_minutes.clamp(1, 10_080));
            self.disconnect_deadline_ms = Some(now_ms.saturating_add(mins * 60_000));
            self.disconnect_deadline_instant =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(mins * 60));
            self.disconnect_at_label =
                (chrono::Local::now() + chrono::Duration::minutes(mins as i64))
                    .format("%H:%M")
                    .to_string();
        } else {
            self.disconnect_deadline_ms = None;
            self.disconnect_deadline_instant = None;
            self.disconnect_at_label.clear();
        }
        self.receiver_travel.reset();
        self.receiver_offline_since = None;
        self.sender_offline_since = None;
        self.receiver_last_trade_seq = recv.trade_event_seq;
        self.receiver_last_info_seq = recv.info_seq;
        self.receiver_prev_auto = recv.active_auto_kind();
        if self.receiver_prev_auto != AutoKind::None {
            mgr.send(
                &receiver_id,
                AccountCommand::StopAuto("Tạm dừng để nhận Auto Giao Dịch".into()),
            );
        }
        self.phase = CoordPhase::PrepReceiver;
        self.status = format!(
            "Đang đưa Acc nhận {receiver_id} tới {} K{}",
            self.config.map_name, self.config.zone_id
        );
        self.push_log(
            LogLevel::Info,
            format!(
                "Bắt đầu hàng đợi GD ({} acc gửi -> {}), item {}, giữ lại {}, SL/lần {}, điểm hẹn {} K{}.",
                self.config.sender_ids.len(),
                receiver_id,
                self.config.item_id,
                self.config.keep_qty,
                self.config.qty_per_trade,
                self.config.map_name,
                self.config.zone_id
            ),
        );
        self.step(now_ms, mgr);
        Ok(())
    }

    pub fn stop(&mut self, mgr: &AccountManager, reason: &str) {
        if !self.running {
            return;
        }
        self.cancel_open_trade(mgr);
        self.restore_active_sender(mgr, false);
        self.restore_receiver(mgr);
        self.running = false;
        self.phase = CoordPhase::Idle;
        self.disconnect_deadline_ms = None;
        self.disconnect_deadline_instant = None;
        self.disconnect_at_label.clear();
        self.status = format!("Đã dừng: {reason}");
        self.push_log(LogLevel::Warn, format!("Dừng Auto Giao Dịch: {reason}"));
    }

    fn cancel_open_trade(&self, mgr: &AccountManager) {
        if let Some(ref sid) = self.active_sender_id {
            mgr.send(
                sid,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
        if let Some(ref rid) = self.config.receiver_id {
            mgr.send(
                rid,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
    }

    fn restore_active_sender(&mut self, mgr: &AccountManager, remove_from_queue: bool) {
        if let Some(sid) = self.active_sender_id.take() {
            if remove_from_queue {
                self.config.sender_ids.retain(|x| x != &sid);
            }
            let prev = self.sender_prev_auto;
            self.sender_prev_auto = AutoKind::None;
            if self.config.resume_auto && prev != AutoKind::None {
                mgr.send(&sid, AccountCommand::StartAuto(prev));
                self.push_log(
                    LogLevel::Info,
                    format!("Khôi phục Auto {:?} cho acc gửi {sid}.", prev),
                );
            }
        }
        self.sender_turns_done = 0;
        self.sender_turns_target = 0;
        self.sender_retries = 0;
        self.sender_offline_since = None;
        self.sender_travel.reset();
    }

    fn restore_receiver(&mut self, mgr: &AccountManager) {
        let prev = self.receiver_prev_auto;
        self.receiver_prev_auto = AutoKind::None;
        if self.config.resume_auto && prev != AutoKind::None {
            if let Some(ref rid) = self.config.receiver_id {
                mgr.send(rid, AccountCommand::StartAuto(prev));
                self.push_log(
                    LogLevel::Info,
                    format!("Khôi phục Auto {:?} cho acc nhận {rid}.", prev),
                );
            }
        }
    }

    fn reset_single_trade_flags(&mut self) {
        self.sender_locked = false;
        self.receiver_locked = false;
        self.sender_saw_partner_lock = false;
        self.receiver_saw_partner_lock = false;
        self.sender_saw_open = false;
        self.receiver_saw_open = false;
        self.sender_closed = false;
        self.receiver_closed = false;
    }

    pub fn step(&mut self, now_ms: u64, mgr: &AccountManager) {
        if !self.running {
            return;
        }
        if self.disconnect_deadline_ms.is_some_and(|d| now_ms >= d) {
            let recv_id = self.config.receiver_id.clone();
            self.receiver_prev_auto = AutoKind::None;
            self.stop(mgr, "Hết giờ hẹn online Auto Giao Dịch");
            if let Some(id) = recv_id {
                mgr.send(&id, AccountCommand::Disconnect);
                self.push_log(
                    LogLevel::Warn,
                    format!(
                        "Hết giờ hẹn online -> Đã ngắt kết nối Acc nhận {id} (giữ các acc gửi)."
                    ),
                );
            }
            return;
        }
        let Some(rid) = self.config.receiver_id.clone() else {
            self.stop(mgr, "Mất cấu hình Acc nhận");
            return;
        };
        let Some(recv) = mgr.snapshot(&rid) else {
            self.stop(mgr, "Acc nhận không còn tồn tại");
            return;
        };
        if !recv.connection.is_online() || recv.char_id == 0 {
            if is_reconnecting(&recv) {
                let since = match self.receiver_offline_since {
                    Some(t) => t,
                    None => {
                        self.cancel_open_trade(mgr);
                        self.reset_single_trade_flags();
                        self.receiver_offline_since = Some(now_ms);
                        self.status = format!(
                            "Acc nhận {rid} đang kết nối lại ({})...",
                            recv.connection.label()
                        );
                        self.push_log(
                            LogLevel::Warn,
                            format!(
                                "[Acc nhận: {rid}] Tạm mất kết nối ({}); chờ tối đa {}s để tự tiếp tục GD...",
                                recv.connection.label(),
                                RECEIVER_RECONNECT_GRACE_MS / 1000
                            ),
                        );
                        now_ms
                    }
                };
                if now_ms.saturating_sub(since) >= RECEIVER_RECONNECT_GRACE_MS {
                    self.stop(
                        mgr,
                        &format!(
                            "Acc nhận {rid} không kết nối lại được sau {}s",
                            RECEIVER_RECONNECT_GRACE_MS / 1000
                        ),
                    );
                }
                return;
            }
            self.stop(
                mgr,
                &format!("Acc nhận {rid} bị mất kết nối / {}", recv.connection.label()),
            );
            return;
        }
        if self.receiver_offline_since.take().is_some() {
            self.receiver_last_trade_seq = recv.trade_event_seq;
            self.receiver_last_info_seq = recv.info_seq;
            self.receiver_travel.reset();
            self.reset_single_trade_flags();
            self.phase = CoordPhase::PrepReceiver;
            self.push_log(
                LogLevel::Info,
                format!("[Acc nhận: {rid}] Đã kết nối lại Online; kiểm tra map/khu để tiếp tục GD."),
            );
        }

        // Nếu đang có Acc gửi và Acc gửi tạm reconnect -> chờ tối đa 60s rồi tự tiếp tục lượt đang dở
        if let Some(sid) = self.active_sender_id.clone() {
            if let Some(sender) = mgr.snapshot(&sid) {
                if !sender.connection.is_online() || sender.char_id == 0 {
                    if is_reconnecting(&sender) {
                        let since = match self.sender_offline_since {
                            Some(t) => t,
                            None => {
                                self.cancel_open_trade(mgr);
                                self.reset_single_trade_flags();
                                self.sender_offline_since = Some(now_ms);
                                self.status = format!(
                                    "Acc gửi {sid} đang kết nối lại ({})...",
                                    sender.connection.label()
                                );
                                self.push_log(
                                    LogLevel::Warn,
                                    format!(
                                        "[Acc gửi: {sid}] Tạm mất kết nối ({}); chờ tối đa {}s để tiếp tục...",
                                        sender.connection.label(),
                                        SENDER_RECONNECT_GRACE_MS / 1000
                                    ),
                                );
                                now_ms
                            }
                        };
                        if now_ms.saturating_sub(since) >= SENDER_RECONNECT_GRACE_MS {
                            self.skip_active_sender(
                                mgr,
                                &format!(
                                    "Không kết nối lại được sau {}s",
                                    SENDER_RECONNECT_GRACE_MS / 1000
                                ),
                            );
                        }
                        return;
                    }
                } else if self.sender_offline_since.take().is_some() {
                    self.sender_last_trade_seq = sender.trade_event_seq;
                    self.sender_last_info_seq = sender.info_seq;
                    self.sender_travel.reset();
                    self.reset_single_trade_flags();
                    if self.phase != CoordPhase::PrepReceiver {
                        self.phase = CoordPhase::PrepSender;
                    }
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "[Acc gửi: {sid}] Đã kết nối lại Online; quay lại điểm hẹn để tiếp tục lượt {}/{}.",
                            self.sender_turns_done + 1,
                            self.sender_turns_target
                        ),
                    );
                }
            }
        }

        // Kiểm tra thông báo lỗi nghiêm trọng từ server trên Acc nhận (đầy túi, không thể GD...)
        if recv.info_seq != self.receiver_last_info_seq {
            self.receiver_last_info_seq = recv.info_seq;
            if is_fatal_trade_info(&recv.last_server_info) {
                self.stop(
                    mgr,
                    &format!("Acc nhận {rid} báo lỗi: {}", recv.last_server_info),
                );
                return;
            }
        }

        // Xử lý sự kiện -86 mới trên Acc nhận (nếu có)
        let mut recv_event: Option<TradeEvent> = None;
        if recv.trade_event_seq != self.receiver_last_trade_seq {
            self.receiver_last_trade_seq = recv.trade_event_seq;
            recv_event = recv.last_trade_event.clone();
        }

        match self.phase.clone() {
            CoordPhase::Idle => {}
            CoordPhase::PrepReceiver => {
                match self.receiver_travel.step(
                    now_ms,
                    &rid,
                    &recv,
                    &self.config.map_name,
                    self.config.zone_id,
                    mgr,
                ) {
                    TravelStep::InProgress(note) => {
                        if let Some(msg) = note {
                            self.push_log(LogLevel::Info, format!("[Acc nhận: {rid}] {msg}"));
                            self.status = format!("[Acc nhận: {rid}] {msg}");
                        }
                    }
                    TravelStep::Ready => {
                        self.push_log(
                            LogLevel::Info,
                            format!(
                                "Acc nhận {rid} đã tới {} K{} ({}, {}).",
                                recv.map_name, recv.zone_id, recv.x, recv.y
                            ),
                        );
                        self.phase = if self.active_sender_id.is_some() {
                            self.sender_travel.reset();
                            CoordPhase::PrepSender
                        } else {
                            CoordPhase::PickNextSender
                        };
                    }
                    TravelStep::Failed(err) => {
                        self.stop(mgr, &err);
                    }
                }
            }
            CoordPhase::PickNextSender => {
                while let Some(next_id) = self.config.sender_ids.first().cloned() {
                    let Some(snap) = mgr.snapshot(&next_id) else {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {next_id}: không tồn tại."));
                        self.config.sender_ids.remove(0);
                        continue;
                    };
                    if !snap.connection.is_online() || snap.char_id == 0 {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {next_id}: đang Offline."));
                        self.config.sender_ids.remove(0);
                        continue;
                    }
                    let bag_qty = snap.bag.count_item(self.config.item_id);
                    let turns = compute_trade_turns(
                        bag_qty,
                        self.config.keep_qty,
                        self.config.qty_per_trade,
                    );
                    if turns == 0 {
                        self.push_log(
                            LogLevel::Info,
                            format!(
                                "Bỏ qua {next_id}: túi có {bag_qty} (<= mức giữ lại {} + SL/lần {}), 0 lượt GD.",
                                self.config.keep_qty, self.config.qty_per_trade
                            ),
                        );
                        self.config.sender_ids.remove(0);
                        continue;
                    }

                    // Chọn acc gửi này làm acc đang chạy; các acc sau trong hàng chờ vẫn farm bình thường
                    self.active_sender_id = Some(next_id.clone());
                    self.sender_prev_auto = snap.active_auto_kind();
                    if self.sender_prev_auto != AutoKind::None {
                        mgr.send(
                            &next_id,
                            AccountCommand::StopAuto("Tạm dừng để thực hiện Auto Giao Dịch".into()),
                        );
                    }
                    self.sender_turns_target = turns;
                    self.sender_turns_done = 0;
                    self.sender_retries = 0;
                    self.sender_travel.reset();
                    self.sender_last_trade_seq = snap.trade_event_seq;
                    self.sender_last_info_seq = snap.info_seq;
                    self.phase = CoordPhase::PrepSender;
                    self.status = format!(
                        "Đưa {next_id} tới {} K{} ({turns} lượt)",
                        self.config.map_name, self.config.zone_id
                    );
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "Tới lượt acc gửi {next_id}: túi {bag_qty} -> dự kiến {turns} lượt GD."
                        ),
                    );
                    return;
                }

                // Hết hàng đợi -> hoàn tất!
                self.restore_receiver(mgr);
                self.running = false;
                self.phase = CoordPhase::Idle;
                self.status = format!(
                    "Hoàn tất! Đã GD {} lượt ({} item {})",
                    self.total_trades_done, self.total_items_traded, self.config.item_id
                );
                self.push_log(LogLevel::Info, self.status.clone());
            }
            CoordPhase::PrepSender => {
                let Some(sid) = self.active_sender_id.clone() else {
                    self.phase = CoordPhase::PickNextSender;
                    return;
                };
                let Some(sender) = mgr.snapshot(&sid) else {
                    self.restore_active_sender(mgr, true);
                    self.phase = CoordPhase::PickNextSender;
                    return;
                };
                match self.sender_travel.step(
                    now_ms,
                    &sid,
                    &sender,
                    &self.config.map_name,
                    self.config.zone_id,
                    mgr,
                ) {
                    TravelStep::InProgress(note) => {
                        if let Some(msg) = note {
                            self.push_log(LogLevel::Info, format!("[Acc gửi: {sid}] {msg}"));
                            self.status = format!("[Acc gửi: {sid}] {msg}");
                        }
                    }
                    TravelStep::Ready => {
                        // Áp sát đúng tọa độ nhân vật Acc nhận
                        mgr.send(
                            &sid,
                            AccountCommand::MoveTo {
                                x: recv.x,
                                y: recv.y,
                            },
                        );
                        self.phase = CoordPhase::ApproachDelay {
                            until: now_ms.saturating_add(300),
                        };
                        self.status = format!("Acc {sid} áp sát Acc nhận {rid}...");
                    }
                    TravelStep::Failed(err) => {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {sid}: {err}"));
                        self.restore_active_sender(mgr, true);
                        self.phase = if self.active_sender_id.is_some() {
                            self.sender_travel.reset();
                            CoordPhase::PrepSender
                        } else {
                            CoordPhase::PickNextSender
                        };
                    }
                }
            }
            CoordPhase::ApproachDelay { until } => {
                if now_ms >= until {
                    self.reset_single_trade_flags();
                    self.phase = CoordPhase::SendInvite { since: now_ms };
                }
            }
            CoordPhase::SendInvite { since: _ } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if now_ms < self.next_invite_allowed_ms {
                    return;
                }
                let bag_qty = sender.bag.count_item(self.config.item_id);
                if bag_qty < self.config.keep_qty + i64::from(self.config.qty_per_trade)
                    || self.sender_turns_done >= self.sender_turns_target
                {
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "Acc {sid} hoàn tất ({}/{} lượt, túi còn {bag_qty}).",
                            self.sender_turns_done, self.sender_turns_target
                        ),
                    );
                    self.restore_active_sender(mgr, true);
                    self.phase = CoordPhase::PickNextSender;
                    return;
                }
                self.reset_single_trade_flags();
                self.sender_last_trade_seq = sender.trade_event_seq;
                self.sender_last_info_seq = sender.info_seq;
                // Acc gửi CHỈ mời đúng char_id của Acc nhận
                mgr.send(
                    &sid,
                    AccountCommand::SendTrade {
                        action: 0,
                        player_id: recv.char_id,
                        index: -1,
                        num: -1,
                    },
                );
                self.phase = CoordPhase::WaitOpen { since: now_ms };
                self.status = format!(
                    "Đang GD: {sid} -> {rid} (lượt {}/{})",
                    self.sender_turns_done + 1,
                    self.sender_turns_target
                );
                self.push_log(
                    LogLevel::Info,
                    format!(
                        "[GD: {sid} -> {rid}] Gửi lời mời GD (lượt {}/{})...",
                        self.sender_turns_done + 1,
                        self.sender_turns_target
                    ),
                );
            }
            CoordPhase::WaitOpen { since } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                    return;
                }
                let sender_ev = self.take_sender_trade_event(&sender);

                // Acc nhận CHỈ đồng ý lời mời khi player_id == sender.char_id
                if let Some(TradeEvent::Invite { player_id }) = recv_event.clone() {
                    if player_id == sender.char_id {
                        mgr.send(
                            &rid,
                            AccountCommand::SendTrade {
                                action: 1,
                                player_id: sender.char_id,
                                index: -1,
                                num: -1,
                            },
                        );
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = recv_event {
                    if player_id == sender.char_id {
                        self.receiver_saw_open = true;
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = sender_ev {
                    if player_id == recv.char_id {
                        self.sender_saw_open = true;
                    }
                }

                if self.sender_saw_open && self.receiver_saw_open {
                    // Acc gửi bỏ đúng item & số lượng vào khung GD
                    let slot = sender
                        .bag
                        .slots
                        .iter()
                        .enumerate()
                        .find_map(|(i, s)| {
                            s.as_ref()
                                .filter(|it| {
                                    it.template_id == self.config.item_id
                                        && it.quantity >= self.config.qty_per_trade
                                })
                                .map(|_| i)
                        })
                        .or_else(|| sender.bag.find_first_slot(self.config.item_id));
                    let Some(slot) = slot else {
                        self.cancel_open_trade(mgr);
                        self.skip_active_sender(mgr, "Không tìm thấy vật phẩm trong túi");
                        return;
                    };
                    mgr.send(
                        &sid,
                        AccountCommand::SendTrade {
                            action: 2,
                            player_id: -1,
                            index: slot as i8,
                            num: self.config.qty_per_trade,
                        },
                    );
                    self.phase = CoordPhase::WaitLockDelay {
                        until: now_ms.saturating_add(self.config.delay_lock_accept_ms),
                    };
                    return;
                }

                if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    self.handle_sender_retry(now_ms, mgr, "Hết thời gian chờ mở khung GD");
                }
            }
            CoordPhase::WaitLockDelay { until } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                    return;
                }
                if now_ms >= until {
                    if !self.sender_locked {
                        self.sender_locked = true;
                        mgr.send(
                            &sid,
                            AccountCommand::SendTrade {
                                action: 5,
                                player_id: -1,
                                index: -1,
                                num: -1,
                            },
                        );
                    }
                    if !self.receiver_locked {
                        self.receiver_locked = true;
                        mgr.send(
                            &rid,
                            AccountCommand::SendTrade {
                                action: 5,
                                player_id: -1,
                                index: -1,
                                num: -1,
                            },
                        );
                    }
                    self.phase = CoordPhase::WaitBothLocked { since: now_ms };
                }
            }
            CoordPhase::WaitBothLocked { since } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                    return;
                }
                let sender_ev = self.take_sender_trade_event(&sender);
                if matches!(sender_ev, Some(TradeEvent::PartnerLocked)) {
                    self.sender_saw_partner_lock = true;
                }
                if matches!(recv_event, Some(TradeEvent::PartnerLocked)) {
                    self.receiver_saw_partner_lock = true;
                }
                if matches!(sender_ev, Some(TradeEvent::Closed))
                    || matches!(recv_event, Some(TradeEvent::Closed))
                {
                    self.handle_sender_retry(now_ms, mgr, "Phiên GD bị đóng trước khi khóa xong");
                    return;
                }
                if self.sender_saw_partner_lock && self.receiver_saw_partner_lock {
                    self.phase = CoordPhase::WaitAcceptDelay {
                        until: now_ms.saturating_add(self.config.delay_lock_accept_ms),
                    };
                    return;
                }
                if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    self.handle_sender_retry(now_ms, mgr, "Hết thời gian chờ cả 2 khóa GD");
                }
            }
            CoordPhase::WaitAcceptDelay { until } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                    return;
                }
                if now_ms >= until {
                    let bag_seq_before = sender.bag_seq;
                    mgr.send(
                        &sid,
                        AccountCommand::SendTrade {
                            action: 7,
                            player_id: -1,
                            index: -1,
                            num: -1,
                        },
                    );
                    mgr.send(
                        &rid,
                        AccountCommand::SendTrade {
                            action: 7,
                            player_id: -1,
                            index: -1,
                            num: -1,
                        },
                    );
                    self.phase = CoordPhase::WaitClose {
                        since: now_ms,
                        bag_seq_before,
                    };
                }
            }
            CoordPhase::WaitClose {
                since,
                bag_seq_before: _,
            } => {
                let Some((sid, sender)) = self.active_sender_snap(mgr) else {
                    self.skip_active_sender(mgr, "Acc gửi mất kết nối");
                    return;
                };
                if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                    return;
                }
                let sender_ev = self.take_sender_trade_event(&sender);
                if matches!(sender_ev, Some(TradeEvent::Closed)) {
                    self.sender_closed = true;
                }
                if matches!(recv_event, Some(TradeEvent::Closed)) {
                    self.receiver_closed = true;
                }
                if self.sender_closed && self.receiver_closed {
                    self.sender_turns_done += 1;
                    self.sender_retries = 0;
                    self.total_trades_done += 1;
                    self.total_items_traded += self.config.qty_per_trade as u64;
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "GD xong lượt {}/{} ({sid} -> {rid}: +{} item {}). Tổng đã GD: {}.",
                            self.sender_turns_done,
                            self.sender_turns_target,
                            self.config.qty_per_trade,
                            self.config.item_id,
                            self.total_trades_done
                        ),
                    );
                    if self.sender_turns_done >= self.sender_turns_target {
                        self.push_log(
                            LogLevel::Info,
                            format!("Hoàn tất acc gửi {sid}; chuyển sang acc kế tiếp."),
                        );
                        self.restore_active_sender(mgr, true);
                        self.phase = if self.active_sender_id.is_some() {
                            self.sender_travel.reset();
                            CoordPhase::PrepSender
                        } else {
                            CoordPhase::PickNextSender
                        };
                    } else {
                        self.phase = CoordPhase::CooldownNextTrade {
                            until: now_ms.saturating_add(self.config.delay_between_trades_ms),
                        };
                    }
                    return;
                }
                if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    self.handle_sender_retry(now_ms, mgr, "Hết thời gian chờ đóng phiên GD");
                }
            }
            CoordPhase::CooldownNextTrade { until } => {
                if let Some((sid, sender)) = self.active_sender_snap(mgr) {
                    if self.check_sender_server_info(now_ms, &sid, &sender, mgr) {
                        return;
                    }
                }
                if now_ms >= until && now_ms >= self.next_invite_allowed_ms {
                    self.phase = CoordPhase::SendInvite { since: now_ms };
                }
            }
        }
    }

    fn active_sender_snap(&self, mgr: &AccountManager) -> Option<(String, AccountSnapshot)> {
        let sid = self.active_sender_id.clone()?;
        let snap = mgr.snapshot(&sid)?;
        if !snap.connection.is_online() || snap.char_id == 0 {
            return None;
        }
        Some((sid, snap))
    }

    fn take_sender_trade_event(&mut self, sender: &AccountSnapshot) -> Option<TradeEvent> {
        if sender.trade_event_seq != self.sender_last_trade_seq {
            self.sender_last_trade_seq = sender.trade_event_seq;
            sender.last_trade_event.clone()
        } else {
            None
        }
    }

    fn check_sender_server_info(
        &mut self,
        now_ms: u64,
        sid: &str,
        sender: &AccountSnapshot,
        mgr: &AccountManager,
    ) -> bool {
        if sender.info_seq == self.sender_last_info_seq {
            return false;
        }
        self.sender_last_info_seq = sender.info_seq;
        let text = sender.last_server_info.clone();
        if is_fatal_trade_info(&text) {
            self.cancel_open_trade(mgr);
            self.skip_active_sender(mgr, &format!("Server: {text}"));
            return true;
        }
        let low = text.to_lowercase();
        if low.contains("vui lòng chờ") || (low.contains("chờ ") && low.contains("giây")) {
            let secs = extract_first_positive_u64(&text, 5).clamp(1, 60);
            self.next_invite_allowed_ms = self
                .next_invite_allowed_ms
                .max(now_ms.saturating_add(secs * 1000 + 250));
            self.push_log(
                LogLevel::Warn,
                format!("Acc {sid} chờ cooldown {secs}s: {text}"),
            );
            self.phase = CoordPhase::CooldownNextTrade {
                until: self.next_invite_allowed_ms,
            };
            return true;
        }
        false
    }

    fn handle_sender_retry(&mut self, now_ms: u64, mgr: &AccountManager, reason: &str) {
        self.cancel_open_trade(mgr);
        self.sender_retries += 1;
        let sid = self.active_sender_id.clone().unwrap_or_default();
        if self.sender_retries > MAX_SENDER_RETRIES {
            self.skip_active_sender(mgr, &format!("{reason} (quá {MAX_SENDER_RETRIES} lần thử)"));
        } else {
            self.push_log(
                LogLevel::Warn,
                format!(
                    "Acc {sid}: {reason} — thử lại lần {}/{MAX_SENDER_RETRIES}.",
                    self.sender_retries
                ),
            );
            self.phase = CoordPhase::CooldownNextTrade {
                until: now_ms.saturating_add(1_500),
            };
        }
    }

    fn skip_active_sender(&mut self, mgr: &AccountManager, reason: &str) {
        let sid = self.active_sender_id.clone().unwrap_or_default();
        self.push_log(LogLevel::Warn, format!("Bỏ qua acc gửi {sid}: {reason}"));
        self.restore_active_sender(mgr, true);
        self.phase = CoordPhase::PickNextSender;
    }

    pub fn snapshot(&self, mgr: &AccountManager) -> TradeCoordinatorSnapshot {
        let queue_items = self
            .config
            .sender_ids
            .iter()
            .map(|id| {
                let snap = mgr.snapshot(id);
                let item_qty = snap
                    .as_ref()
                    .map_or(0, |s| s.bag.count_item(self.config.item_id));
                let turns = compute_trade_turns(
                    item_qty,
                    self.config.keep_qty,
                    self.config.qty_per_trade,
                );
                TradeQueueRow {
                    account_id: id.clone(),
                    char_name: snap
                        .as_ref()
                        .map(|s| s.display_name().to_string())
                        .unwrap_or_else(|| id.clone()),
                    online: snap.as_ref().is_some_and(|s| s.connection.is_online()),
                    item_qty,
                    turns,
                    active: self.active_sender_id.as_deref() == Some(id.as_str()),
                }
            })
            .collect();

        let receiver_info = self.config.receiver_id.as_ref().map(|id| {
            let snap = mgr.snapshot(id);
            TradeReceiverRow {
                account_id: id.clone(),
                char_name: snap
                    .as_ref()
                    .map(|s| s.display_name().to_string())
                    .unwrap_or_else(|| id.clone()),
                online: snap.as_ref().is_some_and(|s| s.connection.is_online()),
                map_zone: snap
                    .as_ref()
                    .map(|s| s.map_zone_label())
                    .unwrap_or_else(|| "--".to_string()),
                item_qty: snap
                    .as_ref()
                    .map_or(0, |s| s.bag.count_item(self.config.item_id)),
            }
        });

        let disconnect_remaining_secs = if self.running {
            self.disconnect_deadline_instant
                .map(|t| t.saturating_duration_since(std::time::Instant::now()).as_secs())
        } else {
            None
        };

        TradeCoordinatorSnapshot {
            config: self.config.clone(),
            running: self.running,
            status: self.status.clone(),
            active_sender_id: self.active_sender_id.clone(),
            active_sender_turn: self.sender_turns_done,
            active_sender_target: self.sender_turns_target,
            total_trades_done: self.total_trades_done,
            total_items_traded: self.total_items_traded,
            queue_items,
            receiver_info,
            disconnect_remaining_secs,
            disconnect_at_label: if self.running {
                self.disconnect_at_label.clone()
            } else {
                String::new()
            },
            logs: self.logs.iter().cloned().collect(),
        }
    }
}

fn normalize_map_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.trim().to_lowercase().chars() {
        if ('\u{0300}'..='\u{036f}').contains(&c) {
            continue;
        }
        let mapped = match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ'
            | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ'
            | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            _ => c,
        };
        out.push(mapped);
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.replace("moori", "mori")
}

fn map_matches(current: &str, target: &str) -> bool {
    let cur = normalize_map_name(current);
    let tgt = normalize_map_name(target);
    !cur.is_empty() && !tgt.is_empty() && (cur == tgt || cur.contains(&tgt) || tgt.contains(&cur))
}

fn find_capsule_index(maps: &[CapsuleDestination], target: &str) -> Option<(u8, String)> {
    let tgt = normalize_map_name(target);
    if tgt.is_empty() {
        return None;
    }
    maps.iter()
        .enumerate()
        .find(|(_, d)| normalize_map_name(&d.map_name) == tgt)
        .or_else(|| {
            maps.iter()
                .enumerate()
                .find(|(_, d)| normalize_map_name(&d.map_name).contains(&tgt))
        })
        .and_then(|(i, d)| u8::try_from(i).ok().map(|idx| (idx, d.map_name.clone())))
}

fn is_reconnecting(snap: &AccountSnapshot) -> bool {
    matches!(
        snap.connection,
        crate::state::ConnectionStatus::Connecting
            | crate::state::ConnectionStatus::LoggingIn
            | crate::state::ConnectionStatus::Reconnecting { .. }
            | crate::state::ConnectionStatus::ReconnectWaiting { .. }
    )
}

fn is_fatal_trade_info(text: &str) -> bool {
    let low = text.to_lowercase();
    low.contains("không thể giao dịch")
        || low.contains("khong the giao dich")
        || low.contains("hành trang đầy")
        || low.contains("hanh trang day")
        || low.contains("hành trang đã đầy")
        || low.contains("rương đồ đã đầy")
        || low.contains("túi đã đầy")
        || low.contains("tui da day")
        || low.contains("không đủ chỗ")
        || low.contains("khong du cho")
        || low.contains("đạt giới hạn")
        || low.contains("vượt quá giới hạn")
}

fn extract_first_positive_u64(text: &str, fallback: u64) -> u64 {
    let mut val: u64 = 0;
    let mut found = false;
    for ch in text.chars() {
        if let Some(d) = ch.to_digit(10) {
            val = val.saturating_mul(10).saturating_add(u64::from(d));
            found = true;
        } else if found {
            break;
        }
    }
    if found && val > 0 {
        val
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_trade_turns_matches_floor_formula_and_edge_cases() {
        // VD user: (1.3M - 400K) / 200K = 4.5 -> trần dưới = 4
        assert_eq!(compute_trade_turns(1_300_000, 400_000, 200_000), 4);
        assert_eq!(compute_trade_turns(1_200_000, 400_000, 200_000), 4);
        assert_eq!(compute_trade_turns(600_000, 400_000, 200_000), 1);
        assert_eq!(compute_trade_turns(599_999, 400_000, 200_000), 0);
        assert_eq!(compute_trade_turns(400_000, 400_000, 200_000), 0);
        assert_eq!(compute_trade_turns(100_000, 400_000, 200_000), 0);
        assert_eq!(compute_trade_turns(1_000_000, 400_000, 0), 0);
        assert_eq!(compute_trade_turns(1_000_000, 400_000, -10), 0);
    }

    #[test]
    fn extract_cooldown_seconds_and_fatal_info() {
        assert_eq!(
            extract_first_positive_u64("Vui lòng chờ 5 giây để giao dịch tiếp", 2),
            5
        );
        assert_eq!(extract_first_positive_u64("Vui lòng chờ chút", 5), 5);
        assert!(is_fatal_trade_info("Hành trang đã đầy, không thể nhận thêm"));
        assert!(is_fatal_trade_info("Không thể giao dịch vật phẩm này"));
        assert!(!is_fatal_trade_info("Giao dịch thành công"));
    }

    #[test]
    fn update_config_deduplicates_and_excludes_receiver_from_senders() {
        let mut c = TradeCoordinator::default();
        let cfg = TradeQueueConfig {
            sender_ids: vec![
                "acc_01".into(),
                "acc_02".into(),
                "acc_01".into(),
                "acc_recv".into(),
            ],
            receiver_id: Some("acc_recv".into()),
            qty_per_trade: 200_000,
            keep_qty: 400_000,
            ..Default::default()
        };
        c.update_config(cfg).unwrap();
        assert_eq!(c.config().sender_ids, vec!["acc_01", "acc_02"]);
    }

    #[tokio::test]
    async fn online_timer_expiry_stops_trade_and_disconnects_only_receiver() {
        let mut c = TradeCoordinator::new(TradeQueueConfig {
            sender_ids: vec!["s1".into()],
            receiver_id: Some("r1".into()),
            auto_disconnect_hours_enabled: true,
            auto_disconnect_minutes: 2,
            ..Default::default()
        });
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mgr = AccountManager::from_store(&store);
        c.running = true;
        c.phase = CoordPhase::PrepReceiver;
        c.disconnect_deadline_ms = Some(120_000);
        c.step(119_999, &mgr);
        // Không tồn tại snapshot trong store rỗng -> dừng ngay ở 119_999 nếu không skip check;
        // test chính xác nhánh deadline >= 120_000:
        c.running = true;
        c.phase = CoordPhase::PrepReceiver;
        c.disconnect_deadline_ms = Some(120_000);
        c.step(120_000, &mgr);
        assert!(!c.is_running());
        assert!(c
            .logs
            .back()
            .is_some_and(|l| l.message.contains("Acc nhận r1")));
    }
}
