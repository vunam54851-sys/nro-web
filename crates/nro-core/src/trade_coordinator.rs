//! Điều phối Auto Giao Dịch đa tài khoản (2 chiều: Nhiều -> 1 và 1 -> Nhiều, hỗ trợ đa vật phẩm).
//! Dùng chung giữa bản Web (`NroWeb`) và lõi điều phối `AccBootstrapCoordinator`.

use std::collections::{BTreeMap, VecDeque};

use nro_autos::AutoKind;
use nro_protocol::{CapsuleDestination, TradeEvent, ITEM_ID_RUONG_HONG_NGOC};
use serde::{Deserialize, Serialize};

use crate::trade_recovery::{TradeRecovery, TradeRecoveryDecision};
use crate::manager::{AccountCommand, AccountManager};
use crate::state::{AccountSnapshot, BagState, LogEntry, LogLevel};

const MAX_TRADE_LOGS: usize = 200;
const TRAVEL_TIMEOUT_MS: u64 = 10_000;
const ZONE_TIMEOUT_MS: u64 = 4_000;
const TRADE_STEP_TIMEOUT_MS: u64 = 15_000;
const TRADE_SETTLEMENT_TIMEOUT_MS: u64 = 60_000;
const MAX_PEER_RETRIES: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TradeDirection {
    #[default]
    ManyToOne,
    OneToMany,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeItemRule {
    pub item_id: i16,
    pub keep_qty: i64,
    pub qty_per_trade: i32,
    /// `OneToMany`: số lần giao dịch mỗi acc nhận (>= 1).
    /// `ManyToOne`: `0` = gom hết phần dư trên acc gửi, `> 0` = giới hạn tối đa N lượt mỗi acc gửi.
    pub trade_count: u32,
}

impl Default for TradeItemRule {
    fn default() -> Self {
        Self {
            item_id: ITEM_ID_RUONG_HONG_NGOC,
            keep_qty: 0,
            qty_per_trade: 100,
            trade_count: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DistributeTradeConfig {
    pub sender_id: Option<String>,
    pub receiver_ids: Vec<String>,
    pub items: Vec<TradeItemRule>,
    pub delay_between_trades_ms: u64,
    pub delay_lock_accept_ms: u64,
    pub map_name: String,
    pub zone_id: i8,
    pub resume_auto: bool,
    pub auto_disconnect_hours_enabled: bool,
    pub auto_disconnect_minutes: u32,
}

impl Default for DistributeTradeConfig {
    fn default() -> Self {
        Self {
            sender_id: None,
            receiver_ids: Vec::new(),
            items: vec![TradeItemRule {
                item_id: ITEM_ID_RUONG_HONG_NGOC,
                keep_qty: 0,
                qty_per_trade: 100,
                trade_count: 1,
            }],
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeQueueConfig {
    pub mode: TradeDirection,
    pub sender_ids: Vec<String>,
    pub receiver_id: Option<String>,
    pub item_id: i16,
    pub keep_qty: i64,
    pub qty_per_trade: i32,
    pub items: Vec<TradeItemRule>,
    pub delay_between_trades_ms: u64,
    pub delay_lock_accept_ms: u64,
    pub map_name: String,
    pub zone_id: i8,
    pub resume_auto: bool,
    pub auto_disconnect_hours_enabled: bool,
    pub auto_disconnect_minutes: u32,
    pub distribute: DistributeTradeConfig,
}

impl Default for TradeQueueConfig {
    fn default() -> Self {
        Self {
            mode: TradeDirection::ManyToOne,
            sender_ids: Vec::new(),
            receiver_id: None,
            item_id: ITEM_ID_RUONG_HONG_NGOC,
            keep_qty: 400_000,
            qty_per_trade: 200_000,
            items: vec![TradeItemRule {
                item_id: ITEM_ID_RUONG_HONG_NGOC,
                keep_qty: 400_000,
                qty_per_trade: 200_000,
                trade_count: 0,
            }],
            delay_between_trades_ms: 5_500,
            delay_lock_accept_ms: 300,
            map_name: "Làng Moori".to_string(),
            zone_id: 5,
            resume_auto: true,
            auto_disconnect_hours_enabled: false,
            auto_disconnect_minutes: 300,
            distribute: DistributeTradeConfig::default(),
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

/// Tính kế hoạch từng lượt giao dịch (gộp nhiều vật phẩm vào cùng 1 khung GD).
///
/// - Với `is_one_to_many = true`: kiểm tra túi Acc gửi phải đủ cho TOÀN BỘ item (tính cả `keep_qty`).
///   Nếu thiếu bất kỳ item nào, trả `Err` nêu rõ ID item thiếu để dừng ngay.
/// - Với `is_one_to_many = false`: tính số lượt khả dụng cho từng item trên Acc gửi (cắt theo
///   `trade_count` nếu `> 0`) và gộp vào `max_turns` khung GD.
pub fn build_bundled_trade_turns(
    rules: &[TradeItemRule],
    sender_bag: &BagState,
    is_one_to_many: bool,
) -> Result<Vec<Vec<(i16, i32)>>, String> {
    if rules.is_empty() {
        return Err("Danh sách vật phẩm giao dịch đang trống".into());
    }
    if is_one_to_many {
        let mut max_turns = 0usize;
        for r in rules {
            if r.qty_per_trade <= 0 {
                return Err(format!("SL mỗi lần của item {} phải > 0", r.item_id));
            }
            let count = r.trade_count.max(1);
            let needed = i64::from(r.qty_per_trade).saturating_mul(i64::from(count));
            let bag_qty = sender_bag.count_item(r.item_id);
            let keep = r.keep_qty.max(0);
            let usable = bag_qty.saturating_sub(keep);
            if usable < needed {
                return Err(format!(
                    "Acc gửi thiếu item {} (túi {}, giữ lại {}, cần {} cho {} lượt)",
                    r.item_id, bag_qty, keep, needed, count
                ));
            }
            max_turns = max_turns.max(count as usize);
        }
        let mut turns = Vec::with_capacity(max_turns);
        for turn_idx in 0..max_turns {
            let bundle: Vec<(i16, i32)> = rules
                .iter()
                .filter(|r| (turn_idx as u32) < r.trade_count.max(1))
                .map(|r| (r.item_id, r.qty_per_trade))
                .collect();
            if !bundle.is_empty() {
                turns.push(bundle);
            }
        }
        return Ok(turns);
    }

    let mut per_rule_turns: Vec<(i16, i32, u64)> = Vec::with_capacity(rules.len());
    let mut max_turns: u64 = 0;
    for r in rules {
        let bag_qty = sender_bag.count_item(r.item_id);
        let avail = compute_trade_turns(bag_qty, r.keep_qty, r.qty_per_trade);
        let t = if r.trade_count > 0 {
            avail.min(u64::from(r.trade_count))
        } else {
            avail
        };
        max_turns = max_turns.max(t);
        per_rule_turns.push((r.item_id, r.qty_per_trade, t));
    }
    let mut turns = Vec::with_capacity(max_turns as usize);
    for turn_idx in 0..max_turns {
        let bundle: Vec<(i16, i32)> = per_rule_turns
            .iter()
            .filter(|&&(_, qty, t)| qty > 0 && turn_idx < t)
            .map(|&(id, qty, _)| (id, qty))
            .collect();
        if !bundle.is_empty() {
            turns.push(bundle);
        }
    }
    Ok(turns)
}

/// Chọn danh sách `(slot_index, qty)` từ hành trang để bỏ toàn bộ `bundle` vào 1 khung GD.
/// Hỗ trợ nhiều item khác nhau và tự tách nhiều slot nếu 1 item bị chia stack.
pub(crate) fn select_trade_slots(
    bag: &BagState,
    bundle: &[(i16, i32)],
) -> Result<Vec<(usize, i32)>, i16> {
    let mut remaining: Vec<i32> = bag
        .slots
        .iter()
        .map(|s| s.as_ref().map_or(0, |it| it.quantity.max(0)))
        .collect();
    let mut picks = Vec::with_capacity(bundle.len());

    for &(item_id, need_qty) in bundle {
        if need_qty <= 0 {
            continue;
        }
        // Ưu tiên chọn 1 ô đơn đủ toàn bộ số lượng
        if let Some(slot_idx) = bag.slots.iter().enumerate().find_map(|(i, s)| {
            s.as_ref()
                .filter(|it| it.template_id == item_id && remaining[i] >= need_qty)
                .map(|_| i)
        }) {
            remaining[slot_idx] -= need_qty;
            picks.push((slot_idx, need_qty));
            continue;
        }
        // Fallback: gom từ nhiều ô
        let mut left = need_qty;
        for (i, slot) in bag.slots.iter().enumerate() {
            if left <= 0 {
                break;
            }
            if let Some(it) = slot.as_ref() {
                if it.template_id == item_id && remaining[i] > 0 {
                    let take = left.min(remaining[i]);
                    remaining[i] -= take;
                    left -= take;
                    picks.push((i, take));
                }
            }
        }
        if left > 0 {
            return Err(item_id);
        }
    }
    Ok(picks)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeItemQty {
    pub item_id: i16,
    pub qty: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeQueueRow {
    pub account_id: String,
    pub char_name: String,
    pub online: bool,
    pub item_qty: i64,
    pub item_counts: Vec<TradeItemQty>,
    pub turns: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeReceiverRow {
    pub account_id: String,
    pub char_name: String,
    pub online: bool,
    pub map_zone: String,
    pub map_name: String,
    pub zone_id: i8,
    pub item_qty: i64,
    pub item_counts: Vec<TradeItemQty>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeCoordinatorSnapshot {
    pub mode: TradeDirection,
    pub config: TradeQueueConfig,
    pub running: bool,
    pub status: String,
    pub active_sender_id: Option<String>,
    pub active_peer_id: Option<String>,
    pub active_sender_turn: u64,
    pub active_sender_target: u64,
    pub total_trades_done: u64,
    pub total_items_traded: u64,
    pub traded_by_item: Vec<TradeItemQty>,
    pub queue_items: Vec<TradeQueueRow>,
    pub receiver_info: Option<TradeReceiverRow>,
    pub disconnect_remaining_secs: Option<u64>,
    pub disconnect_at_label: String,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TravelPhase {
    Idle,
    WaitCapsuleList { since: u64, last_seq: u64 },
    WaitMapArrival { since: u64 },
    WaitZoneChange { since: u64 },
}

#[derive(Debug, Clone)]
pub(crate) struct TravelDriver {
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

pub(crate) enum TravelStep {
    InProgress(Option<String>),
    Ready,
    Failed(String),
}

impl TravelDriver {
    pub(crate) fn reset(&mut self) {
        self.phase = TravelPhase::Idle;
        self.attempts = 0;
    }

    pub(crate) fn step(
        &mut self,
        now: u64,
        account_id: &str,
        snap: &AccountSnapshot,
        target_map: &str,
        target_zone: Option<i8>,
        mgr: &AccountManager,
    ) -> TravelStep {
        if !snap.connection.is_online() || snap.char_id == 0 {
            return TravelStep::Failed(format!("{account_id} đang Offline"));
        }
        let on_map = map_matches(&snap.map_name, target_map);
        let on_zone = target_zone.is_none_or(|z| snap.zone_id == z);
        if on_map && on_zone {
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

        let Some(zone) = target_zone else {
            self.reset();
            return TravelStep::Ready;
        };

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
                "{account_id} không đổi được sang khu {zone} sau 3 lần thử"
            ));
        }
        self.attempts += 1;
        self.phase = TravelPhase::WaitZoneChange { since: now };
        mgr.send(account_id, AccountCommand::ChangeZone(zone));
        TravelStep::InProgress(Some(format!(
            "Đang đổi từ K{} sang K{zone} (lần {}/3)...",
            snap.zone_id, self.attempts
        )))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CoordPhase {
    Idle,
    PrepAnchor,
    PickNextPeer,
    PrepPeer,
    ApproachDelay { until: u64 },
    SendInvite { since: u64 },
    WaitOpen { since: u64 },
    WaitLockDelay { until: u64 },
    WaitBothLocked { since: u64 },
    WaitAcceptDelay { until: u64 },
    WaitClose { since: u64 },
    SkipInterrupted,
    CooldownNextTrade { until: u64 },
}

/// Durable write-ahead marker and confirmed progress for one finite trade run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeCheckpoint {
    config: TradeQueueConfig,
    active_peer_id: Option<String>,
    plan: Vec<Vec<(i16, i32)>>,
    turns_done: u64,
    total_trades_done: u64,
    total_items_traded: u64,
    traded_by_item: BTreeMap<i16, u64>,
    pending_accept: bool,
    recovery: TradeRecovery,
    relocated_zone: Option<i8>,
    deadline_utc_ms: Option<i64>,
}

#[derive(Debug)]
struct BagEvidence {
    sender_seq: u64,
    receiver_seq: u64,
    items: Vec<(i16, i64, i64, i64)>,
}

pub struct TradeCoordinator {
    config: TradeQueueConfig,
    running: bool,
    status: String,
    phase: CoordPhase,
    anchor_prev_auto: AutoKind,
    anchor_travel: TravelDriver,
    anchor_last_trade_seq: u64,
    anchor_last_info_seq: u64,
    active_peer_id: Option<String>,
    peer_prev_auto: AutoKind,
    peer_travel: TravelDriver,
    peer_last_trade_seq: u64,
    peer_last_info_seq: u64,
    active_turn_plan: Vec<Vec<(i16, i32)>>,
    peer_turns_target: u64,
    peer_turns_done: u64,
    peer_retries: u8,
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
    traded_by_item: BTreeMap<i16, u64>,
    disconnect_deadline_ms: Option<u64>,
    disconnect_deadline_instant: Option<std::time::Instant>,
    disconnect_at_label: String,
    logs: VecDeque<LogEntry>,
    recovery: TradeRecovery,
    relocated_zone: Option<i8>,
    route_interrupted: bool,
    retry_route_at: u64,
    reconnect_anchor_at: u64,
    reconnect_peer_at: u64,
    restored_run: bool,
    pending_accept: bool,
    bag_evidence: Option<BagEvidence>,
    deadline_utc_ms: Option<i64>,
}

impl Default for TradeCoordinator {
    fn default() -> Self {
        Self::new(TradeQueueConfig::default())
    }
}

impl TradeCoordinator {
    pub fn new(mut config: TradeQueueConfig) -> Self {
        normalize_trade_config(&mut config);
        Self {
            config,
            running: false,
            status: "Chưa chạy".to_string(),
            phase: CoordPhase::Idle,
            anchor_prev_auto: AutoKind::None,
            anchor_travel: TravelDriver::default(),
            anchor_last_trade_seq: 0,
            anchor_last_info_seq: 0,
            active_peer_id: None,
            peer_prev_auto: AutoKind::None,
            peer_travel: TravelDriver::default(),
            peer_last_trade_seq: 0,
            peer_last_info_seq: 0,
            active_turn_plan: Vec::new(),
            peer_turns_target: 0,
            peer_turns_done: 0,
            peer_retries: 0,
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
            traded_by_item: BTreeMap::new(),
            disconnect_deadline_ms: None,
            disconnect_deadline_instant: None,
            disconnect_at_label: String::new(),
            logs: VecDeque::with_capacity(MAX_TRADE_LOGS),
            recovery: TradeRecovery::default(),
            relocated_zone: None,
            route_interrupted: false,
            retry_route_at: 0,
            reconnect_anchor_at: 0,
            reconnect_peer_at: 0,
            restored_run: false,
            pending_accept: false,
            bag_evidence: None,
            deadline_utc_ms: None,
        }
    }

    pub fn checkpoint(&self) -> Option<TradeCheckpoint> {
        self.running.then(|| TradeCheckpoint {
            config: self.config.clone(),
            active_peer_id: self.active_peer_id.clone(),
            plan: self.active_turn_plan.clone(),
            turns_done: self.peer_turns_done,
            total_trades_done: self.total_trades_done,
            total_items_traded: self.total_items_traded,
            traded_by_item: self.traded_by_item.clone(),
            pending_accept: self.pending_accept,
            recovery: self.recovery.persistent(),
            relocated_zone: self.relocated_zone,
            deadline_utc_ms: self.deadline_utc_ms,
        })
    }

    pub fn restore_checkpoint(&mut self, saved: TradeCheckpoint) {
        *self = Self::new(saved.config);
        self.running = true;
        self.active_peer_id = saved.active_peer_id;
        self.peer_turns_target = saved.plan.len() as u64;
        self.active_turn_plan = saved.plan;
        self.peer_turns_done = saved.turns_done;
        self.total_trades_done = saved.total_trades_done;
        self.total_items_traded = saved.total_items_traded;
        self.traded_by_item = saved.traded_by_item;
        self.pending_accept = saved.pending_accept;
        self.recovery = saved.recovery;
        self.relocated_zone = saved.relocated_zone;
        self.deadline_utc_ms = saved.deadline_utc_ms;
        self.route_interrupted = true;
        self.restored_run = true;
        self.phase = CoordPhase::PrepAnchor;
        self.status = "Đang khôi phục đợt giao dịch đã lưu".into();
        if self.pending_accept {
            self.phase = CoordPhase::SkipInterrupted;
        }
    }

    fn skip_unconfirmed(&mut self, mgr: &AccountManager, reason: &str) {
        let peer = self.active_peer_id.as_deref().unwrap_or("--");
        let note = format!("Bỏ qua {peer}, lượt {} chưa xác nhận ({reason}). Không gửi lại và không tính lượt này vào tổng thành công.", self.peer_turns_done + 1);
        self.push_log(LogLevel::Warn, note.clone());
        self.status = note;
        self.cancel_open_trade(mgr);
        self.skip_active_peer(mgr, "Tiếp tục với acc kế tiếp");
        self.interrupt_route(mgr);
    }

    pub fn config(&self) -> &TradeQueueConfig {
        &self.config
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn reserves_account(&self, id: &str) -> bool {
        self.running && (self.active_anchor_id() == Some(id) || self.active_queue().iter().any(|peer| peer == id))
    }

    pub fn update_config(&mut self, mut cfg: TradeQueueConfig) -> Result<(), String> {
        if self.running {
            return Err("Hãy Dừng Auto Giao Dịch trước khi sửa cấu hình".into());
        }
        normalize_trade_config(&mut cfg);
        self.config = cfg;
        Ok(())
    }

    fn is_one_to_many(&self) -> bool {
        self.config.mode == TradeDirection::OneToMany
    }

    fn active_anchor_id(&self) -> Option<&str> {
        if self.is_one_to_many() {
            self.config.distribute.sender_id.as_deref()
        } else {
            self.config.receiver_id.as_deref()
        }
    }

    fn active_queue(&self) -> &[String] {
        if self.is_one_to_many() {
            &self.config.distribute.receiver_ids
        } else {
            &self.config.sender_ids
        }
    }

    fn active_queue_mut(&mut self) -> &mut Vec<String> {
        if self.config.mode == TradeDirection::OneToMany {
            &mut self.config.distribute.receiver_ids
        } else {
            &mut self.config.sender_ids
        }
    }

    fn active_rules(&self) -> &[TradeItemRule] {
        if self.is_one_to_many() {
            &self.config.distribute.items
        } else {
            &self.config.items
        }
    }

    fn active_map_zone(&self) -> (&str, i8) {
        if self.is_one_to_many() {
            (
                self.config.distribute.map_name.as_str(),
                self.config.distribute.zone_id,
            )
        } else {
            (self.config.map_name.as_str(), self.config.zone_id)
        }
    }

    fn active_delays(&self) -> (u64, u64) {
        if self.is_one_to_many() {
            (
                self.config.distribute.delay_between_trades_ms,
                self.config.distribute.delay_lock_accept_ms,
            )
        } else {
            (
                self.config.delay_between_trades_ms,
                self.config.delay_lock_accept_ms,
            )
        }
    }

    fn active_resume_auto(&self) -> bool {
        if self.is_one_to_many() {
            self.config.distribute.resume_auto
        } else {
            self.config.resume_auto
        }
    }

    fn active_disconnect_timer(&self) -> Option<u32> {
        if self.is_one_to_many() {
            self.config
                .distribute
                .auto_disconnect_hours_enabled
                .then_some(self.config.distribute.auto_disconnect_minutes)
        } else {
            self.config
                .auto_disconnect_hours_enabled
                .then_some(self.config.auto_disconnect_minutes)
        }
    }

    fn anchor_label(&self) -> &'static str {
        if self.is_one_to_many() {
            "Acc gửi"
        } else {
            "Acc nhận"
        }
    }

    fn peer_label(&self) -> &'static str {
        if self.is_one_to_many() {
            "Acc nhận"
        } else {
            "Acc gửi"
        }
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
        let anchor_role = self.anchor_label();
        let peer_role = self.peer_label();
        let Some(anchor_id) = self
            .active_anchor_id()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
        else {
            return fail(self, format!("Chưa chọn {anchor_role} giao dịch"));
        };
        if self.active_queue().is_empty() {
            return fail(self, format!("Hàng chờ {peer_role} đang trống"));
        }
        if self.active_rules().is_empty() {
            return fail(self, "Chưa cấu hình vật phẩm giao dịch".into());
        }
        if let Some(bad_rule) = self.active_rules().iter().find(|r| r.qty_per_trade <= 0) {
            return fail(
                self,
                format!("Số lượng mỗi lần của item {} phải > 0", bad_rule.item_id),
            );
        }
        let (map_name, zone_id) = {
            let (m, z) = self.active_map_zone();
            (m.to_string(), z)
        };
        if map_name.trim().is_empty() {
            return fail(self, "Chưa nhập tên Map giao dịch".into());
        }
        let Some(anchor_snap) = mgr.snapshot(&anchor_id) else {
            return fail(self, format!("Không tìm thấy {anchor_role} '{anchor_id}'"));
        };
        if !anchor_snap.connection.is_online() || anchor_snap.char_id == 0 {
            return fail(self, format!("{anchor_role} '{anchor_id}' chưa Online"));
        }
        if !map_matches(&anchor_snap.map_name, &map_name)
            && anchor_snap.bag.find_first_slot(194).is_none()
        {
            return fail(self, format!(
                "{anchor_role} {anchor_id} đang ở {}, không có Capsule VIP (ID 194) để tới {map_name} K{zone_id}. Hãy lấy Map/Khu hiện tại hoặc bổ sung Capsule.",
                anchor_snap.map_zone_label()
            ));
        }
        if self.is_one_to_many() {
            if let Err(err) = build_bundled_trade_turns(self.active_rules(), &anchor_snap.bag, true)
            {
                return fail(self, err);
            }
        }

        self.recovery = TradeRecovery::default();
        self.recovery.seed_anchor(&anchor_snap);
        self.relocated_zone = None;
        self.route_interrupted = false;
        self.retry_route_at = 0;
        self.reconnect_anchor_at = 0;
        self.reconnect_peer_at = 0;
        self.restored_run = false;
        self.pending_accept = false;
        self.bag_evidence = None;
        self.deadline_utc_ms = self.active_disconnect_timer().map(|m| {
            chrono::Utc::now().timestamp_millis() + i64::from(m.clamp(1, 10_080)) * 60_000
        });
        self.running = true;
        self.total_trades_done = 0;
        self.total_items_traded = 0;
        self.traded_by_item.clear();
        self.active_peer_id = None;
        self.peer_prev_auto = AutoKind::None;
        self.active_turn_plan.clear();
        self.peer_turns_done = 0;
        self.peer_turns_target = 0;
        self.next_invite_allowed_ms = now_ms;
        if let Some(mins_raw) = self.active_disconnect_timer() {
            let mins = u64::from(mins_raw.clamp(1, 10_080));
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
        self.anchor_travel.reset();
        self.anchor_last_trade_seq = anchor_snap.trade_event_seq;
        self.anchor_last_info_seq = anchor_snap.info_seq;
        self.anchor_prev_auto = anchor_snap.active_auto_kind();
        if self.anchor_prev_auto != AutoKind::None {
            mgr.send(
                &anchor_id,
                AccountCommand::StopAuto("Tạm dừng để chạy Auto Giao Dịch".into()),
            );
        }
        self.phase = CoordPhase::PrepAnchor;
        self.status = format!("Đang đưa {anchor_role} {anchor_id} tới {map_name} K{zone_id}");
        let items_summary = self
            .active_rules()
            .iter()
            .map(|r| {
                if self.is_one_to_many() {
                    format!(
                        "{}:{}x{}l (giữ {})",
                        r.item_id,
                        r.qty_per_trade,
                        r.trade_count.max(1),
                        r.keep_qty
                    )
                } else {
                    format!("{}:{} (giữ {})", r.item_id, r.qty_per_trade, r.keep_qty)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let dir_label = if self.is_one_to_many() {
            format!(
                "1 gửi ({anchor_id}) -> {} acc nhận",
                self.active_queue().len()
            )
        } else {
            format!(
                "{} acc gửi -> 1 nhận ({anchor_id})",
                self.active_queue().len()
            )
        };
        self.push_log(
            LogLevel::Info,
            format!(
                "Bắt đầu Auto GD ({dir_label}), vật phẩm [{items_summary}], điểm hẹn {map_name} K{zone_id}."
            ),
        );
        self.step(now_ms, mgr);
        if self.running { Ok(()) } else { Err(self.status.clone()) }
    }

    pub fn stop(&mut self, mgr: &AccountManager, reason: &str) {
        if !self.running {
            return;
        }
        self.cancel_open_trade(mgr);
        self.restore_active_peer(mgr, false);
        self.restore_anchor(mgr);
        self.running = false;
        self.phase = CoordPhase::Idle;
        self.disconnect_deadline_ms = None;
        self.disconnect_deadline_instant = None;
        self.disconnect_at_label.clear();
        self.status = format!("Đã dừng: {reason}");
        self.push_log(LogLevel::Warn, format!("Dừng Auto Giao Dịch: {reason}"));
    }

    fn cancel_open_trade(&self, mgr: &AccountManager) {
        if let Some(ref pid) = self.active_peer_id {
            mgr.send(
                pid,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
        if let Some(aid) = self.active_anchor_id() {
            mgr.send(
                aid,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
    }

    fn restore_active_peer(&mut self, mgr: &AccountManager, remove_from_queue: bool) {
        if let Some(pid) = self.active_peer_id.take() {
            if remove_from_queue {
                self.active_queue_mut().retain(|x| x != &pid);
            }
            let prev = self.peer_prev_auto;
            self.peer_prev_auto = AutoKind::None;
            if self.active_resume_auto() && prev != AutoKind::None {
                mgr.send(&pid, AccountCommand::StartAuto(prev));
                self.push_log(
                    LogLevel::Info,
                    format!("Khôi phục Auto {:?} cho {} {pid}.", prev, self.peer_label()),
                );
            }
        }
        self.active_turn_plan.clear();
        self.peer_turns_done = 0;
        self.peer_turns_target = 0;
        self.peer_retries = 0;
        self.peer_travel.reset();
    }

    fn restore_anchor(&mut self, mgr: &AccountManager) {
        let prev = self.anchor_prev_auto;
        self.anchor_prev_auto = AutoKind::None;
        if self.active_resume_auto() && prev != AutoKind::None {
            if let Some(aid) = self.active_anchor_id().map(ToOwned::to_owned) {
                mgr.send(&aid, AccountCommand::StartAuto(prev));
                self.push_log(
                    LogLevel::Info,
                    format!(
                        "Khôi phục Auto {:?} cho {} {aid}.",
                        prev,
                        self.anchor_label()
                    ),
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
        self.step_internal(now_ms, mgr, None);
    }

    pub fn step_persisted(&mut self, now_ms: u64, mgr: &AccountManager, saved: Option<&TradeCheckpoint>) {
        self.step_internal(now_ms, mgr, Some(saved));
    }

    fn step_internal(&mut self, now_ms: u64, mgr: &AccountManager, durable: Option<Option<&TradeCheckpoint>>) {
        if !self.running {
            return;
        }
        if self.disconnect_deadline_ms.is_none() {
            if let Some(deadline) = self.deadline_utc_ms {
                let left = deadline.saturating_sub(chrono::Utc::now().timestamp_millis()).max(0) as u64;
                self.disconnect_deadline_ms = Some(now_ms.saturating_add(left));
                self.disconnect_deadline_instant = Some(std::time::Instant::now() + std::time::Duration::from_millis(left));
            }
        }
        let anchor_role = self.anchor_label();
        let peer_role = self.peer_label();
        if self.disconnect_deadline_ms.is_some_and(|d| now_ms >= d) {
            if self.pending_accept {
                self.skip_unconfirmed(mgr, "đã hết giờ online");
            }
            let aid = self.active_anchor_id().map(ToOwned::to_owned);
            self.anchor_prev_auto = AutoKind::None;
            self.stop(mgr, "Hết giờ hẹn online Auto Giao Dịch");
            if let Some(id) = aid {
                mgr.send(&id, AccountCommand::Disconnect);
                self.push_log(LogLevel::Warn, format!("Hết giờ hẹn online -> Đã ngắt kết nối {anchor_role} {id}."));
            }
            return;
        }
        if self.phase == CoordPhase::SkipInterrupted {
            self.skip_unconfirmed(mgr, "backend khởi động lại giữa lượt xác nhận");
            return;
        }
        let Some(aid) = self.active_anchor_id().map(ToOwned::to_owned) else {
            self.stop(mgr, "Mất cấu hình tài khoản điểm hẹn");
            return;
        };
        let peer = self.active_peer_id.as_deref().and_then(|id| mgr.snapshot(id));
        let Some(anchor) = mgr.snapshot(&aid) else {
            if self.pending_accept { self.skip_unconfirmed(mgr, "không còn tài khoản điểm hẹn"); }
            self.stop(mgr, "Không còn tài khoản điểm hẹn");
            return;
        };
        if self.active_peer_id.is_some() && peer.is_none() {
            if self.pending_accept { self.skip_unconfirmed(mgr, "không còn tài khoản giao dịch"); }
            else { self.cancel_open_trade(mgr); self.skip_active_peer(mgr, "Đã xóa tài khoản khỏi NroWeb"); }
            return;
        }
        let anchor_ready = anchor.connection.is_online() && anchor.char_id != 0 && !anchor.map_name.is_empty();
        let peer_offline = peer.as_ref().filter(|p| !p.connection.is_online() || p.char_id == 0 || p.map_name.is_empty());
        if !anchor_ready || peer_offline.is_some() {
            if matches!(self.phase, CoordPhase::WaitClose { .. }) {
                self.skip_unconfirmed(mgr, "mất kết nối sau khi đã gửi xác nhận");
                return;
            }
            self.interrupt_route(mgr);
            if !anchor_ready && now_ms >= self.reconnect_anchor_at && !is_reconnecting(&anchor) && !anchor.connection.is_online() {
                mgr.send(&aid, AccountCommand::Connect);
                self.reconnect_anchor_at = now_ms.saturating_add(30_000);
            }
            if let Some(p) = peer_offline {
                if now_ms >= self.reconnect_peer_at && !is_reconnecting(p) && !p.connection.is_online() {
                    mgr.send(&p.account_id, AccountCommand::Connect);
                    self.reconnect_peer_at = now_ms.saturating_add(30_000);
                }
            }
            self.status = format!("Đang chờ {} kết nối lại", if !anchor_ready { aid.as_str() } else { peer_offline.unwrap().account_id.as_str() });
            return;
        }
        let (map, configured_zone) = self.active_map_zone();
        let map = map.to_owned();
        let zone = self.relocated_zone.unwrap_or(configured_zone);
        let prior_proposal = self.recovery.pending_zone();
        match self.recovery.tick(now_ms, mgr, &anchor, peer.as_ref(), &map, zone) {
            TradeRecoveryDecision::Ready => {},
            TradeRecoveryDecision::Waiting(reason) | TradeRecoveryDecision::Interrupted(reason) => {
                if matches!(self.phase, CoordPhase::WaitClose { .. }) {
                    self.skip_unconfirmed(mgr, &reason);
                } else {
                    self.interrupt_route(mgr);
                    self.status = reason;
                }
                return;
            },
            TradeRecoveryDecision::Relocate(next) => {
                if matches!(self.phase, CoordPhase::WaitClose { .. }) {
                    self.skip_unconfirmed(mgr, "đổi khu sau xác nhận giao dịch");
                    return;
                }
                if prior_proposal != Some(next) || self.phase != CoordPhase::PrepAnchor {
                    self.interrupt_route(mgr);
                    self.anchor_travel.reset();
                    self.peer_travel.reset();
                    self.phase = CoordPhase::PrepAnchor;
                    self.push_log(LogLevel::Warn, format!("Đổi điểm hẹn sang {map} K{next} sau 4 lần chết"));
                }
            },
        }
        if now_ms < self.retry_route_at {
            return;
        }
        // Server info after confirmation cannot authorize replay.
        if !matches!(self.phase, CoordPhase::WaitClose { .. }) && anchor.info_seq != self.anchor_last_info_seq {
            self.anchor_last_info_seq = anchor.info_seq;
            if is_fatal_trade_info(&anchor.last_server_info) {
                self.stop(
                    mgr,
                    &format!("{anchor_role} {aid} báo lỗi: {}", anchor.last_server_info),
                );
                return;
            }
            if self.handle_cooldown_info(now_ms, &aid, &anchor.last_server_info) {
                return;
            }
        }

        let mut anchor_event: Option<TradeEvent> = None;
        if anchor.trade_event_seq != self.anchor_last_trade_seq {
            self.anchor_last_trade_seq = anchor.trade_event_seq;
            anchor_event = anchor.last_trade_event.clone();
        }

        let (map_name, zone_id) = {
            let (m, z) = self.active_map_zone();
            (m.to_string(), self.recovery.pending_zone().or(self.relocated_zone).unwrap_or(z))
        };
        let at_rendezvous = |s: &AccountSnapshot| map_matches(&s.map_name, &map_name) && s.zone_id == zone_id;
        if !matches!(self.phase, CoordPhase::PrepAnchor | CoordPhase::PrepPeer | CoordPhase::PickNextPeer)
            && (!at_rendezvous(&anchor) || peer.as_ref().is_some_and(|p| !at_rendezvous(p) || p.server != anchor.server))
        {
            if matches!(self.phase, CoordPhase::WaitClose { .. }) {
                self.skip_unconfirmed(mgr, "tài khoản rời điểm hẹn sau xác nhận");
            } else {
                self.interrupt_route(mgr);
            }
            return;
        }
        let (delay_between, delay_lock_accept) = self.active_delays();
        let one_to_many = self.is_one_to_many();

        match self.phase.clone() {
            CoordPhase::Idle | CoordPhase::SkipInterrupted => {}
            CoordPhase::PrepAnchor => {
                match self.anchor_travel.step(
                    now_ms,
                    &aid,
                    &anchor,
                    &map_name,
                    Some(zone_id),
                    mgr,
                ) {
                    TravelStep::InProgress(note) => {
                        if let Some(msg) = note {
                            self.push_log(LogLevel::Info, format!("[{anchor_role}: {aid}] {msg}"));
                            self.status = format!("[{anchor_role}: {aid}] {msg}");
                        }
                    }
                    TravelStep::Ready => {
                        if self.recovery.confirm_zone(zone_id) {
                            self.relocated_zone = Some(zone_id);
                        }
                        self.push_log(
                            LogLevel::Info,
                            format!(
                                "{anchor_role} {aid} đã tới {} K{} ({}, {}).",
                                anchor.map_name, anchor.zone_id, anchor.x, anchor.y
                            ),
                        );
                        self.phase = if self.active_peer_id.is_some() {
                            self.peer_travel.reset();
                            CoordPhase::PrepPeer
                        } else {
                            CoordPhase::PickNextPeer
                        };
                    }
                    TravelStep::Failed(err) => {
                        self.anchor_travel.reset();
                        if map_matches(&anchor.map_name, &map_name) && self.recovery.reject_zone(zone_id) {
                            self.status = format!("Khu {zone_id} không vào được; đang tìm khu khác");
                            self.push_log(LogLevel::Warn, self.status.clone());
                        } else {
                            self.retry_route_at = now_ms.saturating_add(15_000);
                            self.status = format!("Chờ quay lại điểm hẹn: {err}");
                        }
                    }
                }
            }
            CoordPhase::PickNextPeer => {
                while let Some(next_id) = self.active_queue().first().cloned() {
                    let Some(snap) = mgr.snapshot(&next_id) else {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {next_id}: không tồn tại."));
                        self.active_queue_mut().remove(0);
                        continue;
                    };
                    if snap.server != anchor.server {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {next_id}: khác máy chủ với {aid}."));
                        self.active_queue_mut().remove(0);
                        continue;
                    }
                    if is_reconnecting(&snap) || (snap.connection.is_online() && (snap.char_id == 0 || snap.map_name.is_empty())) {
                        self.status = format!("Đang chờ {next_id} tải nhân vật để giao dịch");
                        return;
                    }
                    if !snap.connection.is_online() {
                        if self.restored_run {
                            if now_ms >= self.reconnect_peer_at {
                                mgr.send(&next_id, AccountCommand::Connect);
                                self.reconnect_peer_at = now_ms.saturating_add(30_000);
                            }
                            self.status = format!("Đang khôi phục hàng chờ: chờ {next_id} kết nối lại");
                            return;
                        }
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {next_id}: đang Offline."));
                        self.active_queue_mut().remove(0);
                        continue;
                    }
                    if one_to_many {
                        match build_bundled_trade_turns(self.active_rules(), &anchor.bag, true) {
                            Ok(plan) => self.assign_next_peer(&next_id, &snap, plan, &map_name, zone_id, mgr),
                            Err(err) => self.stop(mgr, &err),
                        }
                        return;
                    }
                    let plan = build_bundled_trade_turns(self.active_rules(), &snap.bag, false)
                        .unwrap_or_default();
                    if plan.is_empty() {
                        self.push_log(
                            LogLevel::Info,
                            format!("Bỏ qua {next_id}: không đủ số lượng dư ở bất kỳ item nào."),
                        );
                        self.active_queue_mut().remove(0);
                        continue;
                    }
                    self.assign_next_peer(&next_id, &snap, plan, &map_name, zone_id, mgr);
                    return;
                }

                // Hết hàng đợi -> hoàn tất!
                self.restore_anchor(mgr);
                self.running = false;
                self.phase = CoordPhase::Idle;
                self.status = format!(
                    "Hoàn tất! Đã GD {} lượt (tổng {} vật phẩm)",
                    self.total_trades_done, self.total_items_traded
                );
                self.push_log(LogLevel::Info, self.status.clone());
            }
            CoordPhase::PrepPeer => {
                let Some(pid) = self.active_peer_id.clone() else {
                    self.phase = CoordPhase::PickNextPeer;
                    return;
                };
                let Some(peer) = mgr.snapshot(&pid) else {
                    self.restore_active_peer(mgr, true);
                    self.phase = CoordPhase::PickNextPeer;
                    return;
                };
                if peer.server != anchor.server {
                    self.skip_active_peer(mgr, "Khác máy chủ với tài khoản điểm hẹn");
                    return;
                }
                match self.peer_travel.step(
                    now_ms,
                    &pid,
                    &peer,
                    &map_name,
                    Some(zone_id),
                    mgr,
                ) {
                    TravelStep::InProgress(note) => {
                        if let Some(msg) = note {
                            self.push_log(LogLevel::Info, format!("[{peer_role}: {pid}] {msg}"));
                            self.status = format!("[{peer_role}: {pid}] {msg}");
                        }
                    }
                    TravelStep::Ready => {
                        self.route_interrupted = false;
                        mgr.send(
                            &pid,
                            AccountCommand::MoveTo {
                                x: anchor.x,
                                y: anchor.y,
                            },
                        );
                        self.phase = CoordPhase::ApproachDelay {
                            until: now_ms.saturating_add(300),
                        };
                        self.status = format!("{pid} áp sát {anchor_role} {aid}...");
                    }
                    TravelStep::Failed(err) if self.route_interrupted => {
                        self.peer_travel.reset();
                        self.retry_route_at = now_ms.saturating_add(15_000);
                        self.status = format!("Chờ {pid} quay lại điểm hẹn: {err}");
                    }
                    TravelStep::Failed(err) => {
                        self.push_log(LogLevel::Warn, format!("Bỏ qua {pid}: {err}"));
                        self.restore_active_peer(mgr, true);
                        self.phase = CoordPhase::PickNextPeer;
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
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_active_peer(mgr, &format!("{peer_role} mất kết nối"));
                    return;
                };
                if now_ms < self.next_invite_allowed_ms {
                    return;
                }
                let Some(bundle) = self
                    .active_turn_plan
                    .get(self.peer_turns_done as usize)
                    .cloned()
                else {
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "Acc {pid} hoàn tất ({}/{} lượt).",
                            self.peer_turns_done, self.peer_turns_target
                        ),
                    );
                    self.restore_active_peer(mgr, true);
                    self.phase = CoordPhase::PickNextPeer;
                    return;
                };

                let (sender_id, sender_snap, receiver_id, receiver_snap) = if one_to_many {
                    (&aid, &anchor, &pid, &peer)
                } else {
                    (&pid, &peer, &aid, &anchor)
                };

                if one_to_many {
                    // Kiểm tra còn đủ phần dư (trừ keep_qty) cho toàn bộ các lượt còn lại của acc này
                    let mut needed_remaining: BTreeMap<i16, i64> = BTreeMap::new();
                    for rem_bundle in &self.active_turn_plan[self.peer_turns_done as usize..] {
                        for &(item_id, qty) in rem_bundle {
                            *needed_remaining.entry(item_id).or_default() += i64::from(qty);
                        }
                    }
                    for (item_id, need_qty) in needed_remaining {
                        let keep = self
                            .active_rules()
                            .iter()
                            .find(|r| r.item_id == item_id)
                            .map_or(0, |r| r.keep_qty.max(0));
                        let bag_qty = sender_snap.bag.count_item(item_id);
                        if bag_qty.saturating_sub(keep) < need_qty {
                            self.stop(
                                mgr,
                                &format!(
                                    "Acc gửi thiếu item {item_id} (túi {bag_qty}, giữ lại {keep}, cần {need_qty})"
                                ),
                            );
                            return;
                        }
                    }
                } else if let Err(missing_id) = select_trade_slots(&sender_snap.bag, &bundle) {
                    self.push_log(
                        LogLevel::Warn,
                        format!(
                            "Acc {pid} thiếu item {missing_id} ở lượt {}/{}; hoàn tất acc này.",
                            self.peer_turns_done + 1,
                            self.peer_turns_target
                        ),
                    );
                    self.restore_active_peer(mgr, true);
                    self.phase = CoordPhase::PickNextPeer;
                    return;
                }

                self.reset_single_trade_flags();
                self.anchor_last_trade_seq = anchor.trade_event_seq;
                self.peer_last_trade_seq = peer.trade_event_seq;
                self.peer_last_info_seq = peer.info_seq;
                mgr.send(
                    sender_id,
                    AccountCommand::SendTrade {
                        action: 0,
                        player_id: receiver_snap.char_id,
                        index: -1,
                        num: -1,
                    },
                );
                self.phase = CoordPhase::WaitOpen { since: now_ms };
                self.status = format!(
                    "Đang GD: {sender_id} -> {receiver_id} (lượt {}/{})",
                    self.peer_turns_done + 1,
                    self.peer_turns_target
                );
                self.push_log(
                    LogLevel::Info,
                    format!(
                        "[GD: {sender_id} -> {receiver_id}] Gửi lời mời GD (lượt {}/{})...",
                        self.peer_turns_done + 1,
                        self.peer_turns_target
                    ),
                );
            }
            CoordPhase::WaitOpen { since } => {
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_active_peer(mgr, &format!("{peer_role} mất kết nối"));
                    return;
                };
                if self.check_peer_server_info(now_ms, &pid, &peer, mgr) {
                    return;
                }
                let peer_ev = self.take_peer_trade_event(&peer);
                let (sender_id, sender_snap, sender_ev, receiver_id, receiver_snap, receiver_ev) =
                    if one_to_many {
                        (&aid, &anchor, anchor_event, &pid, &peer, peer_ev)
                    } else {
                        (&pid, &peer, peer_ev, &aid, &anchor, anchor_event)
                    };

                if let Some(TradeEvent::Invite { player_id }) = receiver_ev.clone() {
                    if player_id == sender_snap.char_id {
                        mgr.send(
                            receiver_id,
                            AccountCommand::SendTrade {
                                action: 1,
                                player_id: sender_snap.char_id,
                                index: -1,
                                num: -1,
                            },
                        );
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = receiver_ev {
                    if player_id == sender_snap.char_id {
                        self.receiver_saw_open = true;
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = sender_ev {
                    if player_id == receiver_snap.char_id {
                        self.sender_saw_open = true;
                    }
                }

                if self.sender_saw_open && self.receiver_saw_open {
                    let Some(bundle) = self
                        .active_turn_plan
                        .get(self.peer_turns_done as usize)
                        .cloned()
                    else {
                        self.cancel_open_trade(mgr);
                        self.restore_active_peer(mgr, true);
                        self.phase = CoordPhase::PickNextPeer;
                        return;
                    };
                    let slots = match select_trade_slots(&sender_snap.bag, &bundle) {
                        Ok(s) => s,
                        Err(missing_id) => {
                            self.cancel_open_trade(mgr);
                            if one_to_many {
                                self.stop(
                                    mgr,
                                    &format!("Acc gửi thiếu item {missing_id} trong hành trang"),
                                );
                            } else {
                                self.skip_active_peer(
                                    mgr,
                                    &format!("Không đủ vật phẩm {missing_id} trong túi"),
                                );
                            }
                            return;
                        }
                    };
                    for (slot, qty) in slots {
                        mgr.send(
                            sender_id,
                            AccountCommand::SendTrade {
                                action: 2,
                                player_id: -1,
                                index: slot as i8,
                                num: qty,
                            },
                        );
                    }
                    self.phase = CoordPhase::WaitLockDelay {
                        until: now_ms.saturating_add(delay_lock_accept),
                    };
                    return;
                }

                if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    self.handle_peer_retry(now_ms, mgr, "Hết thời gian chờ mở khung GD");
                }
            }
            CoordPhase::WaitLockDelay { until } => {
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_active_peer(mgr, &format!("{peer_role} mất kết nối"));
                    return;
                };
                if self.check_peer_server_info(now_ms, &pid, &peer, mgr) {
                    return;
                }
                if now_ms >= until {
                    let (sender_id, receiver_id) = if one_to_many {
                        (aid.as_str(), pid.as_str())
                    } else {
                        (pid.as_str(), aid.as_str())
                    };
                    if !self.sender_locked {
                        self.sender_locked = true;
                        mgr.send(
                            sender_id,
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
                            receiver_id,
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
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_active_peer(mgr, &format!("{peer_role} mất kết nối"));
                    return;
                };
                if self.check_peer_server_info(now_ms, &pid, &peer, mgr) {
                    return;
                }
                let peer_ev = self.take_peer_trade_event(&peer);
                let (sender_ev, receiver_ev) = if one_to_many {
                    (anchor_event, peer_ev)
                } else {
                    (peer_ev, anchor_event)
                };
                if matches!(sender_ev, Some(TradeEvent::PartnerLocked)) {
                    self.sender_saw_partner_lock = true;
                }
                if matches!(receiver_ev, Some(TradeEvent::PartnerLocked)) {
                    self.receiver_saw_partner_lock = true;
                }
                if matches!(sender_ev, Some(TradeEvent::Closed))
                    || matches!(receiver_ev, Some(TradeEvent::Closed))
                {
                    self.handle_peer_retry(now_ms, mgr, "Phiên GD bị đóng trước khi khóa xong");
                    return;
                }
                if self.sender_saw_partner_lock && self.receiver_saw_partner_lock {
                    self.phase = CoordPhase::WaitAcceptDelay {
                        until: now_ms.saturating_add(delay_lock_accept),
                    };
                    return;
                }
                if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    self.handle_peer_retry(now_ms, mgr, "Hết thời gian chờ cả 2 khóa GD");
                }
            }
            CoordPhase::WaitAcceptDelay { until } => {
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_active_peer(mgr, &format!("{peer_role} mất kết nối"));
                    return;
                };
                if self.check_peer_server_info(now_ms, &pid, &peer, mgr) {
                    return;
                }
                if matches!(anchor_event, Some(TradeEvent::Closed))
                    || matches!(self.take_peer_trade_event(&peer), Some(TradeEvent::Closed))
                {
                    self.handle_peer_retry(now_ms, mgr, "Khung giao dịch đã đóng trước khi xác nhận");
                    return;
                }
                if now_ms >= until {
                    if !self.pending_accept {
                        self.pending_accept = true;
                    }
                    if let Some(saved) = durable {
                        if saved.is_none() || self.checkpoint().as_ref() != saved {
                            self.status = "Đang lưu tiến độ trước khi xác nhận giao dịch".into();
                            return;
                        }
                    }
                    let (sender, receiver) = if one_to_many { (&anchor, &peer) } else { (&peer, &anchor) };
                    let sender_id = sender.account_id.as_str();
                    let receiver_id = receiver.account_id.as_str();
                    let Some(bundle) = self.active_turn_plan.get(self.peer_turns_done as usize) else {
                        self.skip_unconfirmed(mgr, "không tìm thấy vật phẩm của lượt hiện tại");
                        return;
                    };
                    self.bag_evidence = Some(BagEvidence {
                        sender_seq: sender.bag_seq,
                        receiver_seq: receiver.bag_seq,
                        items: bundle.iter().map(|&(id, qty)| (id, i64::from(qty), sender.bag.count_item(id), receiver.bag.count_item(id))).collect(),
                    });
                    mgr.send(
                        sender_id,
                        AccountCommand::SendTrade {
                            action: 7,
                            player_id: -1,
                            index: -1,
                            num: -1,
                        },
                    );
                    mgr.send(
                        receiver_id,
                        AccountCommand::SendTrade {
                            action: 7,
                            player_id: -1,
                            index: -1,
                            num: -1,
                        },
                    );
                    self.phase = CoordPhase::WaitClose { since: now_ms };
                    self.status = format!("Đã gửi xác nhận {sender_id} → {receiver_id}; chờ kiểm tra hành trang");
                }
            }
            CoordPhase::WaitClose { since } => {
                let Some((pid, peer)) = self.active_peer_snap(mgr) else {
                    self.skip_unconfirmed(mgr, "mất kết nối trước khi hành trang được xác nhận");
                    return;
                };
                self.peer_last_info_seq = peer.info_seq;
                self.anchor_last_info_seq = anchor.info_seq;
                let peer_ev = self.take_peer_trade_event(&peer);
                let (sender, sender_ev, receiver, receiver_ev) = if one_to_many {
                    (&anchor, anchor_event, &peer, peer_ev)
                } else {
                    (&peer, peer_ev, &anchor, anchor_event)
                };
                let sender_id = sender.account_id.as_str();
                let receiver_id = receiver.account_id.as_str();
                if matches!(sender_ev, Some(TradeEvent::Closed)) {
                    self.sender_closed = true;
                }
                if matches!(receiver_ev, Some(TradeEvent::Closed)) {
                    self.receiver_closed = true;
                }
                let confirmed = self.bag_evidence.as_ref().is_some_and(|before| {
                    before.sender_seq != sender.bag_seq && before.receiver_seq != receiver.bag_seq
                        && !before.items.is_empty()
                        && before.items.iter().all(|&(id, qty, sent, received)| {
                            sender.bag.count_item(id) == sent - qty && receiver.bag.count_item(id) == received + qty
                        })
                });
                // One close can be missed in the snapshot event stream. Still require
                // independent inventory updates with exact deltas on both accounts.
                if (self.sender_closed || self.receiver_closed) && confirmed {
                    self.pending_accept = false;
                    self.bag_evidence = None;
                    let bundle = self
                        .active_turn_plan
                        .get(self.peer_turns_done as usize)
                        .cloned()
                        .unwrap_or_default();
                    self.peer_turns_done += 1;
                    self.peer_retries = 0;
                    self.total_trades_done += 1;
                    let mut turn_detail = Vec::with_capacity(bundle.len());
                    for &(item_id, qty) in &bundle {
                        let q = qty.max(0) as u64;
                        self.total_items_traded += q;
                        *self.traded_by_item.entry(item_id).or_default() += q;
                        turn_detail.push(format!("+{q} item {item_id}"));
                    }
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "GD xong lượt {}/{} ({sender_id} -> {receiver_id}: [{}]). Tổng đã GD: {}.",
                            self.peer_turns_done,
                            self.peer_turns_target,
                            turn_detail.join(", "),
                            self.total_trades_done
                        ),
                    );
                    if self.peer_turns_done >= self.peer_turns_target {
                        self.push_log(
                            LogLevel::Info,
                            format!("Hoàn tất {peer_role} {pid}; chuyển sang acc kế tiếp."),
                        );
                        self.restore_active_peer(mgr, true);
                        self.phase = CoordPhase::PickNextPeer;
                    } else {
                        self.phase = CoordPhase::CooldownNextTrade {
                            until: now_ms.saturating_add(delay_between),
                        };
                    }
                    return;
                }
                if now_ms.saturating_sub(since) >= TRADE_SETTLEMENT_TIMEOUT_MS {
                    self.skip_unconfirmed(mgr, &format!(
                        "hết 60s chờ xác nhận: đóng khung bên gửi={}, bên nhận={}; khớp thay đổi hai túi={confirmed}",
                        self.sender_closed, self.receiver_closed
                    ));
                }
            }
            CoordPhase::CooldownNextTrade { until } => {
                if let Some((pid, peer)) = self.active_peer_snap(mgr) {
                    if self.check_peer_server_info(now_ms, &pid, &peer, mgr) {
                        return;
                    }
                }
                if now_ms >= until && now_ms >= self.next_invite_allowed_ms {
                    self.phase = CoordPhase::SendInvite { since: now_ms };
                }
            }
        }
    }

    fn interrupt_route(&mut self, mgr: &AccountManager) {
        if !matches!(self.phase, CoordPhase::PrepAnchor | CoordPhase::PrepPeer | CoordPhase::PickNextPeer) {
            self.cancel_open_trade(mgr);
        }
        if self.phase != CoordPhase::PrepAnchor || !self.route_interrupted {
            self.anchor_travel.reset();
            self.peer_travel.reset();
        }
        self.route_interrupted = true;
        self.pending_accept = false;
        self.bag_evidence = None;
        self.reset_single_trade_flags();
        self.phase = CoordPhase::PrepAnchor;
    }

    fn assign_next_peer(
        &mut self,
        next_id: &str,
        snap: &AccountSnapshot,
        plan: Vec<Vec<(i16, i32)>>,
        map_name: &str,
        zone_id: i8,
        mgr: &AccountManager,
    ) {
        let turns = plan.len() as u64;
        self.active_peer_id = Some(next_id.to_string());
        self.peer_prev_auto = snap.active_auto_kind();
        if self.peer_prev_auto != AutoKind::None {
            mgr.send(
                next_id,
                AccountCommand::StopAuto("Tạm dừng để thực hiện Auto Giao Dịch".into()),
            );
        }
        self.active_turn_plan = plan;
        self.peer_turns_target = turns;
        self.peer_turns_done = 0;
        self.peer_retries = 0;
        self.peer_travel.reset();
        self.peer_last_trade_seq = snap.trade_event_seq;
        self.peer_last_info_seq = snap.info_seq;
        self.phase = CoordPhase::PrepPeer;
        self.status = format!("Đưa {next_id} tới {map_name} K{zone_id} ({turns} lượt)");
        self.push_log(
            LogLevel::Info,
            format!(
                "Tới lượt {} {next_id}: dự kiến {turns} lượt GD.",
                self.peer_label()
            ),
        );
    }

    fn active_peer_snap(&self, mgr: &AccountManager) -> Option<(String, AccountSnapshot)> {
        let pid = self.active_peer_id.clone()?;
        let snap = mgr.snapshot(&pid)?;
        if !snap.connection.is_online() || snap.char_id == 0 {
            return None;
        }
        Some((pid, snap))
    }

    fn take_peer_trade_event(&mut self, peer: &AccountSnapshot) -> Option<TradeEvent> {
        if peer.trade_event_seq != self.peer_last_trade_seq {
            self.peer_last_trade_seq = peer.trade_event_seq;
            peer.last_trade_event.clone()
        } else {
            None
        }
    }

    fn handle_cooldown_info(&mut self, now_ms: u64, account_id: &str, text: &str) -> bool {
        let low = text.to_lowercase();
        if low.contains("vui lòng chờ") || (low.contains("chờ ") && low.contains("giây")) {
            let secs = extract_first_positive_u64(text, 5).clamp(1, 60);
            self.next_invite_allowed_ms = self
                .next_invite_allowed_ms
                .max(now_ms.saturating_add(secs * 1000 + 250));
            self.push_log(
                LogLevel::Warn,
                format!("Acc {account_id} chờ cooldown {secs}s: {text}"),
            );
            self.pending_accept = false;
            self.phase = CoordPhase::CooldownNextTrade {
                until: self.next_invite_allowed_ms,
            };
            return true;
        }
        false
    }

    fn check_peer_server_info(
        &mut self,
        now_ms: u64,
        pid: &str,
        peer: &AccountSnapshot,
        mgr: &AccountManager,
    ) -> bool {
        if peer.info_seq == self.peer_last_info_seq {
            return false;
        }
        self.peer_last_info_seq = peer.info_seq;
        let text = peer.last_server_info.clone();
        if is_fatal_trade_info(&text) {
            self.cancel_open_trade(mgr);
            self.skip_active_peer(mgr, &format!("Server: {text}"));
            return true;
        }
        self.handle_cooldown_info(now_ms, pid, &text)
    }

    fn handle_peer_retry(&mut self, now_ms: u64, mgr: &AccountManager, reason: &str) {
        self.pending_accept = false;
        self.cancel_open_trade(mgr);
        self.peer_retries += 1;
        let pid = self.active_peer_id.clone().unwrap_or_default();
        if self.peer_retries > MAX_PEER_RETRIES {
            self.skip_active_peer(mgr, &format!("{reason} (quá {MAX_PEER_RETRIES} lần thử)"));
        } else {
            self.push_log(
                LogLevel::Warn,
                format!(
                    "Acc {pid}: {reason} — thử lại lần {}/{MAX_PEER_RETRIES}.",
                    self.peer_retries
                ),
            );
            self.phase = CoordPhase::CooldownNextTrade {
                until: now_ms.saturating_add(1_500),
            };
        }
    }

    fn skip_active_peer(&mut self, mgr: &AccountManager, reason: &str) {
        self.pending_accept = false;
        let pid = self.active_peer_id.clone().unwrap_or_default();
        self.push_log(
            LogLevel::Warn,
            format!("Bỏ qua {} {pid}: {reason}", self.peer_label()),
        );
        self.restore_active_peer(mgr, true);
        self.phase = CoordPhase::PickNextPeer;
    }

    pub fn snapshot(&self, mgr: &AccountManager) -> TradeCoordinatorSnapshot {
        let rules = self.active_rules();
        let primary_item_id = rules.first().map_or(self.config.item_id, |r| r.item_id);
        let one_to_many = self.is_one_to_many();

        let queue_items = self
            .active_queue()
            .iter()
            .map(|id| {
                let snap = mgr.snapshot(id);
                let item_counts: Vec<TradeItemQty> = rules
                    .iter()
                    .map(|r| TradeItemQty {
                        item_id: r.item_id,
                        qty: snap
                            .as_ref()
                            .map_or(0, |s| s.bag.count_item(r.item_id).max(0) as u64),
                    })
                    .collect();
                let item_qty = snap
                    .as_ref()
                    .map_or(0, |s| s.bag.count_item(primary_item_id));
                let turns = if one_to_many {
                    rules
                        .iter()
                        .map(|r| u64::from(r.trade_count.max(1)))
                        .max()
                        .unwrap_or(0)
                } else {
                    snap.as_ref()
                        .and_then(|s| build_bundled_trade_turns(rules, &s.bag, false).ok())
                        .map_or(0, |p| p.len() as u64)
                };
                TradeQueueRow {
                    account_id: id.clone(),
                    char_name: snap
                        .as_ref()
                        .map(|s| s.display_name().to_string())
                        .unwrap_or_else(|| id.clone()),
                    online: snap.as_ref().is_some_and(|s| s.connection.is_online()),
                    item_qty,
                    item_counts,
                    turns,
                    active: self.active_peer_id.as_deref() == Some(id.as_str()),
                }
            })
            .collect();

        let receiver_info = self.active_anchor_id().map(|id| {
            let snap = mgr.snapshot(id);
            let item_counts: Vec<TradeItemQty> = rules
                .iter()
                .map(|r| TradeItemQty {
                    item_id: r.item_id,
                    qty: snap
                        .as_ref()
                        .map_or(0, |s| s.bag.count_item(r.item_id).max(0) as u64),
                })
                .collect();
            TradeReceiverRow {
                account_id: id.to_string(),
                char_name: snap
                    .as_ref()
                    .map(|s| s.display_name().to_string())
                    .unwrap_or_else(|| id.to_string()),
                online: snap.as_ref().is_some_and(|s| s.connection.is_online()),
                map_name: snap.as_ref().map_or_else(String::new, |s| s.map_name.clone()),
                zone_id: snap.as_ref().map_or(-1, |s| s.zone_id),
                map_zone: snap
                    .as_ref()
                    .map(|s| s.map_zone_label())
                    .unwrap_or_else(|| "--".to_string()),
                item_qty: snap
                    .as_ref()
                    .map_or(0, |s| s.bag.count_item(primary_item_id)),
                item_counts,
            }
        });

        let disconnect_remaining_secs = if self.running {
            self.disconnect_deadline_instant
                .map(|t| t.saturating_duration_since(std::time::Instant::now()).as_secs())
        } else {
            None
        };

        let traded_by_item = self
            .traded_by_item
            .iter()
            .map(|(&item_id, &qty)| TradeItemQty { item_id, qty })
            .collect();

        let active_sender_id = if one_to_many {
            self.config.distribute.sender_id.clone()
        } else {
            self.active_peer_id.clone()
        };

        TradeCoordinatorSnapshot {
            mode: self.config.mode,
            config: self.config.clone(),
            running: self.running,
            status: self.status.clone(),
            active_sender_id,
            active_peer_id: self.active_peer_id.clone(),
            active_sender_turn: self.peer_turns_done,
            active_sender_target: self.peer_turns_target,
            total_trades_done: self.total_trades_done,
            total_items_traded: self.total_items_traded,
            traded_by_item,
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

fn normalize_rules(rules: &mut Vec<TradeItemRule>, min_trade_count: u32) {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for mut r in rules.drain(..) {
        if r.item_id < 0 || seen.contains(&r.item_id) {
            continue;
        }
        seen.push(r.item_id);
        r.keep_qty = r.keep_qty.max(0);
        r.qty_per_trade = r.qty_per_trade.max(1);
        r.trade_count = r.trade_count.max(min_trade_count);
        out.push(r);
    }
    *rules = out;
}

fn normalize_trade_config(cfg: &mut TradeQueueConfig) {
    let default_legacy = (ITEM_ID_RUONG_HONG_NGOC, 400_000i64, 200_000i32);
    let default_rules = TradeQueueConfig::default().items;
    cfg.qty_per_trade = cfg.qty_per_trade.max(1);
    cfg.keep_qty = cfg.keep_qty.max(0);
    if cfg.items.is_empty()
        || (cfg.items == default_rules
            && (cfg.item_id, cfg.keep_qty, cfg.qty_per_trade) != default_legacy)
    {
        cfg.items = vec![TradeItemRule {
            item_id: cfg.item_id.max(0),
            keep_qty: cfg.keep_qty,
            qty_per_trade: cfg.qty_per_trade,
            trade_count: 0,
        }];
    }
    normalize_rules(&mut cfg.items, 0);
    if cfg.items.is_empty() {
        cfg.items = default_rules;
    }
    cfg.item_id = cfg.items[0].item_id;
    cfg.keep_qty = cfg.items[0].keep_qty;
    cfg.qty_per_trade = cfg.items[0].qty_per_trade;

    cfg.delay_between_trades_ms = cfg.delay_between_trades_ms.clamp(200, 60_000);
    cfg.delay_lock_accept_ms = cfg.delay_lock_accept_ms.clamp(50, 10_000);
    cfg.zone_id = cfg.zone_id.clamp(0, 99);
    cfg.auto_disconnect_minutes = cfg.auto_disconnect_minutes.clamp(1, 10_080);
    cfg.map_name = cfg.map_name.trim().to_string();
    if cfg.map_name.is_empty() {
        cfg.map_name = "Làng Moori".to_string();
    }
    let mut seen_senders = Vec::new();
    for id in cfg.sender_ids.drain(..) {
        if cfg.receiver_id.as_deref() != Some(id.as_str()) && !seen_senders.contains(&id) {
            seen_senders.push(id);
        }
    }
    cfg.sender_ids = seen_senders;

    // Chuẩn hóa cấu hình chế độ mới (1 -> Nhiều)
    normalize_rules(&mut cfg.distribute.items, 1);
    if cfg.distribute.items.is_empty() {
        cfg.distribute.items = DistributeTradeConfig::default().items;
    }
    cfg.distribute.delay_between_trades_ms =
        cfg.distribute.delay_between_trades_ms.clamp(200, 60_000);
    cfg.distribute.delay_lock_accept_ms = cfg.distribute.delay_lock_accept_ms.clamp(50, 10_000);
    cfg.distribute.zone_id = cfg.distribute.zone_id.clamp(0, 99);
    cfg.distribute.auto_disconnect_minutes =
        cfg.distribute.auto_disconnect_minutes.clamp(1, 10_080);
    cfg.distribute.map_name = cfg.distribute.map_name.trim().to_string();
    if cfg.distribute.map_name.is_empty() {
        cfg.distribute.map_name = "Làng Moori".to_string();
    }
    let mut seen_receivers = Vec::new();
    for id in cfg.distribute.receiver_ids.drain(..) {
        if cfg.distribute.sender_id.as_deref() != Some(id.as_str()) && !seen_receivers.contains(&id)
        {
            seen_receivers.push(id);
        }
    }
    cfg.distribute.receiver_ids = seen_receivers;
}

pub(crate) fn normalize_map_name(s: &str) -> String {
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

pub(crate) fn map_matches(current: &str, target: &str) -> bool {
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

pub(crate) fn is_reconnecting(snap: &AccountSnapshot) -> bool {
    matches!(
        snap.connection,
        crate::state::ConnectionStatus::Connecting
            | crate::state::ConnectionStatus::LoggingIn
            | crate::state::ConnectionStatus::Reconnecting { .. }
            | crate::state::ConnectionStatus::ReconnectWaiting { .. }
    )
}

pub(crate) fn is_fatal_trade_info(text: &str) -> bool {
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

pub(crate) fn extract_first_positive_u64(text: &str, fallback: u64) -> u64 {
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
    use crate::state::ConnectionStatus;
    use nro_autos::ToolSettings;
    use nro_protocol::BagItem;

    fn make_item(slot: usize, id: i16, qty: i32) -> Option<BagItem> {
        Some(BagItem {
            index_ui: slot,
            template_id: id,
            quantity: qty,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })
    }

    fn make_online_snap(id: &str, char_id: i32, map: &str, zone: i8, slots: Vec<Option<BagItem>>) -> AccountSnapshot {
        let mut s = AccountSnapshot::new(
            id.into(),
            "FARM".into(),
            id.into(),
            "default_farm".into(),
            ToolSettings::default(),
        );
        s.connection = ConnectionStatus::Online;
        s.char_id = char_id;
        s.char_name = id.into();
        s.map_id = 7;
        s.map_name = map.into();
        s.zone_id = zone;
        s.x = 200;
        s.y = 336;
        s.bag.set_full_bag(slots);
        s
    }

    #[test]
    fn compute_trade_turns_matches_floor_formula_and_edge_cases() {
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
    fn bundled_trade_turns_matches_user_example_and_missing_check() {
        let mut bag = BagState::default();
        bag.set_full_bag(vec![
            make_item(0, 1, 200),
            make_item(1, 2, 40),
        ]);
        let rules = vec![
            TradeItemRule {
                item_id: 1,
                keep_qty: 0,
                qty_per_trade: 100,
                trade_count: 1,
            },
            TradeItemRule {
                item_id: 2,
                keep_qty: 0,
                qty_per_trade: 10,
                trade_count: 2,
            },
        ];
        let plan = build_bundled_trade_turns(&rules, &bag, true).unwrap();
        assert_eq!(plan, vec![vec![(1, 100), (2, 10)], vec![(2, 10)]]);

        // Nếu giữ lại 150 item 1 thì chỉ còn 50 khả dụng (< 100 cần) -> báo thiếu item 1
        let rules_with_keep = vec![
            TradeItemRule {
                item_id: 1,
                keep_qty: 150,
                qty_per_trade: 100,
                trade_count: 1,
            },
            rules[1].clone(),
        ];
        let err = build_bundled_trade_turns(&rules_with_keep, &bag, true).unwrap_err();
        assert!(err.contains("item 1"));
    }

    #[tokio::test]
    async fn settlement_timeout_skips_peer_and_keeps_the_next_account_queued() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);
        let (_tx_a, mut rx_a) = mgr.insert_mock_account(make_online_snap("receiver", 1, "Làng Moori", 5, vec![]));
        let (_tx_b, mut rx_b) = mgr.insert_mock_account(make_online_snap("sender", 2, "Làng Moori", 5, vec![make_item(0, 1581, 600_000)]));
        let (_tx_c, _rx_c) = mgr.insert_mock_account(make_online_snap("next", 3, "Làng Moori", 5, vec![make_item(0, 1581, 600_000)]));
        let mut c = TradeCoordinator::new(TradeQueueConfig {
            receiver_id: Some("receiver".into()),
            sender_ids: vec!["sender".into(), "next".into()],
            ..Default::default()
        });
        c.running = true;
        c.active_peer_id = Some("sender".into());
        c.pending_accept = true;
        c.phase = CoordPhase::WaitClose { since: 0 };
        c.step(TRADE_SETTLEMENT_TIMEOUT_MS, &mgr);
        assert_eq!(c.total_trades_done, 0);
        assert!(!c.checkpoint().unwrap().pending_accept);
        assert_eq!(c.config.sender_ids, ["next"]);
        for rx in [&mut rx_a, &mut rx_b] {
            assert!(matches!(rx.try_recv(), Ok(AccountCommand::SendTrade { action: 3, .. })));
            assert!(rx.try_recv().is_err());
        }
        c.step(TRADE_SETTLEMENT_TIMEOUT_MS + 1, &mgr);
        c.step(TRADE_SETTLEMENT_TIMEOUT_MS + 2, &mgr);
        assert_eq!(c.active_peer_id.as_deref(), Some("next"));
    }

    #[tokio::test]
    async fn restart_reconnects_and_preserves_confirmed_progress_and_zone() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);
        let mut anchor = make_online_snap("receiver", 10, "Làng Moori", 7, vec![]);
        anchor.connection = ConnectionStatus::Offline;
        let (receiver, mut rx_receiver) = mgr.insert_mock_account(anchor);
        let mut peer = make_online_snap("sender", 11, "Làng Moori", 7, vec![make_item(0, 1581, 600_000)]);
        peer.connection = ConnectionStatus::Offline;
        let (sender, mut rx_sender) = mgr.insert_mock_account(peer);
        let cfg = TradeQueueConfig {
            sender_ids: vec!["sender".into()], receiver_id: Some("receiver".into()),
            ..Default::default()
        };
        let mut coordinator = TradeCoordinator::new(cfg);
        coordinator.running = true;
        coordinator.active_peer_id = Some("sender".into());
        coordinator.active_turn_plan = vec![vec![(1581, 200_000)]; 2];
        coordinator.peer_turns_done = 1;
        coordinator.total_trades_done = 1;
        coordinator.relocated_zone = Some(7);
        let saved = coordinator.checkpoint().unwrap();
        let mut restarted = TradeCoordinator::default();
        restarted.restore_checkpoint(saved.clone());
        restarted.step_persisted(100, &mgr, Some(&saved));
        assert!(matches!(rx_receiver.try_recv(), Ok(AccountCommand::Connect)));
        assert!(matches!(rx_sender.try_recv(), Ok(AccountCommand::Connect)));
        receiver.send_modify(|s| s.connection = ConnectionStatus::Online);
        sender.send_modify(|s| s.connection = ConnectionStatus::Online);
        restarted.step_persisted(200, &mgr, Some(&saved));
        restarted.step_persisted(250, &mgr, Some(&saved));
        assert!(matches!(rx_sender.try_recv(), Ok(AccountCommand::MoveTo { .. })));
        assert!(rx_receiver.try_recv().is_err(), "already in relocated zone");
        assert_eq!(restarted.peer_turns_done, 1);
        assert_eq!(restarted.peer_turns_target, 2);
        assert_eq!(restarted.total_trades_done, 1);
    }

    #[tokio::test]
    async fn gather_requires_capsule_only_when_receiver_must_change_maps() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);
        let (_tx, mut commands) = mgr.insert_mock_account(make_online_snap(
            "receiver", 100, "Làng Aru", 2, vec![],
        ));
        let mut cfg = TradeQueueConfig {
            sender_ids: vec!["sender".into()],
            receiver_id: Some("receiver".into()),
            ..Default::default()
        };
        let mut coord = TradeCoordinator::new(cfg.clone());
        assert!(coord.start(1000, &mgr).unwrap_err().contains("ID 194"));
        assert!(!coord.is_running());
        assert!(commands.try_recv().is_err());
        cfg.map_name = "Làng Aru".into();
        cfg.zone_id = 3;
        coord.update_config(cfg).unwrap();
        coord.start(1100, &mgr).unwrap();
        assert!(coord.is_running());
        assert!(matches!(commands.try_recv(), Ok(AccountCommand::ChangeZone(3))));
    }

    #[test]
    fn select_trade_slots_handles_multiple_items_and_split_stacks() {
        let mut bag = BagState::default();
        bag.set_full_bag(vec![
            make_item(0, 1581, 60),
            make_item(1, 459, 25),
            make_item(2, 1581, 70),
        ]);
        let picks = select_trade_slots(&bag, &[(1581, 100), (459, 10)]).unwrap();
        assert_eq!(picks, vec![(0, 60), (2, 40), (1, 10)]);
        assert_eq!(select_trade_slots(&bag, &[(1581, 200)]), Err(1581));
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
    fn update_config_preserves_both_directions_and_deduplicates() {
        let mut c = TradeCoordinator::default();
        let cfg = TradeQueueConfig {
            mode: TradeDirection::OneToMany,
            sender_ids: vec![
                "acc_01".into(),
                "acc_02".into(),
                "acc_01".into(),
                "acc_recv".into(),
            ],
            receiver_id: Some("acc_recv".into()),
            qty_per_trade: 200_000,
            keep_qty: 400_000,
            distribute: DistributeTradeConfig {
                sender_id: Some("acc_A".into()),
                receiver_ids: vec![
                    "acc_B".into(),
                    "acc_A".into(),
                    "acc_C".into(),
                    "acc_B".into(),
                ],
                items: vec![
                    TradeItemRule {
                        item_id: 1,
                        keep_qty: 0,
                        qty_per_trade: 100,
                        trade_count: 1,
                    },
                    TradeItemRule {
                        item_id: 2,
                        keep_qty: 0,
                        qty_per_trade: 10,
                        trade_count: 2,
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        c.update_config(cfg).unwrap();
        assert_eq!(c.config().mode, TradeDirection::OneToMany);
        assert_eq!(c.config().sender_ids, vec!["acc_01", "acc_02"]);
        assert_eq!(
            c.config().distribute.receiver_ids,
            vec!["acc_B", "acc_C"]
        );
        assert_eq!(c.config().distribute.items.len(), 2);
    }

    #[tokio::test]
    async fn one_to_many_distributes_bundled_items_to_two_receivers_and_stops_when_short() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);
        // Acc A có đủ cho 2 acc nhận (200 item 1, 40 item 2), thiếu cho acc nhận thứ 3
        let (tx_a, mut rx_a) = mgr.insert_mock_account(make_online_snap(
            "acc_A",
            100,
            "Làng Moori",
            5,
            vec![make_item(0, 1, 200), make_item(1, 2, 40)],
        ));
        let (tx_b, mut rx_b) = mgr.insert_mock_account(make_online_snap(
            "acc_B",
            200,
            "Làng Moori",
            5,
            vec![],
        ));
        let (tx_c, mut rx_c) = mgr.insert_mock_account(make_online_snap(
            "acc_C",
            300,
            "Làng Moori",
            5,
            vec![],
        ));
        let (_tx_d, _rx_d) = mgr.insert_mock_account(make_online_snap(
            "acc_D",
            400,
            "Làng Moori",
            5,
            vec![],
        ));

        let mut c = TradeCoordinator::new(TradeQueueConfig {
            mode: TradeDirection::OneToMany,
            distribute: DistributeTradeConfig {
                sender_id: Some("acc_A".into()),
                receiver_ids: vec!["acc_B".into(), "acc_C".into(), "acc_D".into()],
                items: vec![
                    TradeItemRule {
                        item_id: 1,
                        keep_qty: 0,
                        qty_per_trade: 100,
                        trade_count: 1,
                    },
                    TradeItemRule {
                        item_id: 2,
                        keep_qty: 0,
                        qty_per_trade: 10,
                        trade_count: 2,
                    },
                ],
                delay_between_trades_ms: 200,
                delay_lock_accept_ms: 50,
                map_name: "Làng Moori".into(),
                zone_id: 5,
                resume_auto: false,
                ..Default::default()
            },
            ..Default::default()
        });

        let mut now = 1_000u64;
        c.start(now, &mgr).unwrap();
        assert!(c.is_running());

        // Helper xử lý 1 lượt GD giữa acc_A và acc nhận
        let mut run_one_turn = |now: &mut u64,
                            c: &mut TradeCoordinator,
                            mgr: &AccountManager,
                            tx_recv: &tokio::sync::watch::Sender<AccountSnapshot>,
                            rx_recv: &mut tokio::sync::mpsc::UnboundedReceiver<AccountCommand>,
                            recv_char: i32,
                            expected_slots: Vec<(i8, i32)>| {
            // Đợi qua ApproachDelay (nếu lượt đầu) và gửi SendInvite
            *now += 350;
            c.step(*now, mgr);
            while rx_recv.try_recv().is_ok() {}
            *now += 20;
            c.step(*now, mgr);
            let invite = rx_a.try_recv().unwrap();
            assert!(matches!(
                invite,
                AccountCommand::SendTrade { action: 0, player_id, .. } if player_id == recv_char
            ));

            // Server gửi Invite cho Receiver -> Receiver đồng ý (action 1)
            tx_recv.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::Invite { player_id: 100 });
            });
            *now += 20;
            c.step(*now, mgr);
            assert!(matches!(
                rx_recv.try_recv().unwrap(),
                AccountCommand::SendTrade { action: 1, player_id: 100, .. }
            ));

            // Cả 2 nhận Opened -> Sender bỏ items
            tx_a.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::Opened { player_id: recv_char });
            });
            tx_recv.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::Opened { player_id: 100 });
            });
            *now += 20;
            c.step(*now, mgr);
            for &(exp_slot, exp_qty) in &expected_slots {
                assert!(matches!(
                    rx_a.try_recv().unwrap(),
                    AccountCommand::SendTrade { action: 2, index, num, .. }
                    if index == exp_slot && num == exp_qty
                ));
            }

            // Lock delay -> cả 2 lock -> PartnerLocked -> Accept delay -> Accept -> Closed
            *now += 60;
            c.step(*now, mgr);
            assert!(matches!(rx_a.try_recv().unwrap(), AccountCommand::SendTrade { action: 5, .. }));
            assert!(matches!(rx_recv.try_recv().unwrap(), AccountCommand::SendTrade { action: 5, .. }));
            tx_a.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::PartnerLocked);
            });
            tx_recv.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::PartnerLocked);
            });
            *now += 20;
            c.step(*now, mgr);
            *now += 60;
            let unarmed = c.checkpoint().unwrap();
            c.step_persisted(*now, mgr, Some(&unarmed));
            assert!(rx_a.try_recv().is_err(), "no acceptance before durable write");
            assert!(rx_recv.try_recv().is_err());
            let armed = c.checkpoint().unwrap();
            assert!(armed.pending_accept);
            let mut recovered = TradeCoordinator::default();
            recovered.restore_checkpoint(serde_json::from_str(&serde_json::to_string(&armed).unwrap()).unwrap());
            recovered.step_persisted(*now, mgr, Some(&armed));
            assert_eq!(recovered.total_trades_done, c.total_trades_done);
            assert!(recovered.active_peer_id.is_none());
            assert!(!recovered.pending_accept);
            assert!(matches!(rx_a.try_recv(), Ok(AccountCommand::SendTrade { action: 3, .. })));
            assert!(matches!(rx_recv.try_recv(), Ok(AccountCommand::SendTrade { action: 3, .. })));
            assert!(rx_a.try_recv().is_err(), "restart must not replay acceptance");
            c.step_persisted(*now, mgr, Some(&armed));
            assert!(matches!(rx_a.try_recv().unwrap(), AccountCommand::SendTrade { action: 7, .. }));
            assert!(matches!(rx_recv.try_recv().unwrap(), AccountCommand::SendTrade { action: 7, .. }));
            // Closed alone (e.g. server cancels) must not increment confirmed progress.
            tx_a.send_modify(|s| {
                s.trade_event_seq += 1;
                s.last_trade_event = Some(TradeEvent::Closed);
            });
            // The receiver close event is missing; only inventory can corroborate the transfer.
            let previous = c.total_trades_done;
            *now += TRADE_STEP_TIMEOUT_MS + 1;
            c.step(*now, mgr);
            assert_eq!(c.total_trades_done, previous);
            assert!(c.pending_accept);
            assert!(matches!(c.phase, CoordPhase::WaitClose { .. }));
            assert!(rx_a.try_recv().is_err(), "must never resend acceptance while waiting");
            tx_a.send_modify(|s| {
                s.bag_seq += 1;
                for &(slot, qty) in &expected_slots {
                    let slot = slot as usize;
                    let current = s.bag.slots[slot].as_ref().unwrap().quantity;
                    s.bag.update_quantity(slot, current - qty);
                }
            });
            tx_recv.send_modify(|s| {
                s.bag_seq += 1;
                s.bag.slots.resize(2, None);
                for &(slot, qty) in &expected_slots {
                    let slot = slot as usize;
                    let prior = s.bag.slots[slot].as_ref().map_or(0, |item| item.quantity);
                    s.bag.slots[slot] = make_item(slot, slot as i16 + 1, prior + qty);
                }
            });
            *now += 20;
            c.step(*now, mgr);
            assert_eq!(c.total_trades_done, previous + 1);
            assert!(!c.pending_accept);
        };

        // PickNextPeer -> PrepPeer -> Ready (acc_B)
        now += 50;
        c.step(now, &mgr);
        now += 50;
        c.step(now, &mgr);
        // Lượt 1 acc_B: 100 item 1 + 10 item 2
        run_one_turn(&mut now, &mut c, &mgr, &tx_b, &mut rx_b, 200, vec![(0, 100), (1, 10)]);
        // Cooldown -> Lượt 2 acc_B: 10 item 2
        now += 250;
        c.step(now, &mgr);
        run_one_turn(&mut now, &mut c, &mgr, &tx_b, &mut rx_b, 200, vec![(1, 10)]);

        // Chuyển sang acc_C
        now += 50;
        c.step(now, &mgr);
        now += 50;
        c.step(now, &mgr);
        run_one_turn(&mut now, &mut c, &mgr, &tx_c, &mut rx_c, 300, vec![(0, 100), (1, 10)]);
        now += 250;
        c.step(now, &mgr);
        run_one_turn(&mut now, &mut c, &mgr, &tx_c, &mut rx_c, 300, vec![(1, 10)]);

        // Sang acc_D -> túi acc_A hết đồ -> phải tự dừng và báo thiếu item
        now += 50;
        c.step(now, &mgr);
        assert!(!c.is_running());
        assert!(c.status.contains("thiếu item 1"));
        assert_eq!(c.total_trades_done, 4);
        assert_eq!(c.traded_by_item.get(&1), Some(&200));
        assert_eq!(c.traded_by_item.get(&2), Some(&40));
        assert!(c.checkpoint().is_none());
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
        c.phase = CoordPhase::PrepAnchor;
        c.disconnect_deadline_ms = Some(120_000);
        c.step(120_000, &mgr);
        assert!(!c.is_running());
        assert!(c
            .logs
            .back()
            .is_some_and(|l| l.message.contains("Acc nhận r1")));
    }
}
