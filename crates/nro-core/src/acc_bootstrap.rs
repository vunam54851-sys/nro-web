//! Điều phối chức năng "Tạo Acc Treo" (chạy hàng loạt nhiều acc mới):
//! 1. Tự đi từ Nhà (21/22/23) ra Làng (0/7/14) -> mở NPC (7/8/9) -> Cửa hàng -> tab Đặc biệt -> mua Capsule VIP (194).
//!    (Bỏ qua Bước 1 nếu trong túi đã có sẵn Capsule VIP 194).
//! 2. Dùng Capsule 194 bay sang Map & Khu hiện tại của Acc gửi -> xếp hàng giao dịch 1->Nhiều
//!    dùng chung cấu hình vật phẩm từ `TradeQueueConfig.distribute`.
//! 3. Acc nào GD xong lập tức bay sang Đảo Kamê (map 5) -> gặp NPC Thần Mèo (18) đổi toàn bộ vé Zeno (1583) trong 1 lần,
//!    rồi tự bật Auto tiếp theo nếu được cấu hình.

use std::collections::{BTreeMap, VecDeque};

use nro_autos::automation::{normalized, resource_error};
use nro_autos::xmap::find_waypoint_for_map;
use nro_autos::AutoKind;
use nro_protocol::{is_quantity_input, TradeEvent, ITEM_ID_CAPSULE_VIP};
use serde::{Deserialize, Serialize};

use crate::manager::{AccountCommand, AccountManager};
use crate::state::{AccountSnapshot, LogEntry, LogLevel};
use crate::trade_coordinator::{
    build_bundled_trade_turns, extract_first_positive_u64, is_fatal_trade_info, is_reconnecting,
    select_trade_slots, TradeQueueConfig, TravelDriver, TravelStep,
};

const MAX_BOOTSTRAP_LOGS: usize = 250;
const STEP_WAIT_TIMEOUT_MS: u64 = 4_500;
const TRADE_STEP_TIMEOUT_MS: u64 = 15_000;
const ZENO_RESULT_WAIT_MS: u64 = 1_500;
const DEFAULT_ZENO_TICKET_ID: i16 = 1583;
const KARIN_NPC_ID: i16 = 18;
const KAME_MAP_NAME: &str = "Đảo Kamê";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccBootstrapConfig {
    pub account_ids: Vec<String>,
    pub post_auto: AutoKind,
    pub action_delay_ms: u64,
    pub zeno_ticket_id: i16,
}

impl Default for AccBootstrapConfig {
    fn default() -> Self {
        Self {
            account_ids: Vec::new(),
            post_auto: AutoKind::None,
            action_delay_ms: 350,
            zeno_ticket_id: DEFAULT_ZENO_TICKET_ID,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BootstrapStep {
    Pending,
    Step1ExitHouse,
    Step1BuyCapsule,
    Step2TravelTrade,
    Step2WaitQueue,
    Step2Trading,
    Step3TravelKame,
    Step3ExchangeZeno,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapAccountRow {
    pub account_id: String,
    pub char_name: String,
    pub online: bool,
    pub map_zone: String,
    pub step: BootstrapStep,
    pub step_label: String,
    pub detail: String,
    pub has_capsule: bool,
    pub zeno_tickets: i64,
    pub trade_turn: u64,
    pub trade_target: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccBootstrapSnapshot {
    pub config: AccBootstrapConfig,
    pub running: bool,
    pub status: String,
    pub sender_id: Option<String>,
    pub sender_map_zone: String,
    pub active_trade_account: Option<String>,
    pub completed_count: usize,
    pub failed_count: usize,
    pub total_count: usize,
    pub accounts: Vec<BootstrapAccountRow>,
    pub logs: Vec<LogEntry>,
}

/// Trả về `(target_village_map_id, shop_npc_id)` cho 3 map Nhà lúc mới tạo acc.
pub fn house_exit_route(map_id: u8) -> Option<(u8, i16)> {
    match map_id {
        21 => Some((0, 7)),  // Nhà Gôhan -> Làng Aru (Bunma)
        22 => Some((7, 8)),  // Nhà Moori -> Làng Mori (Dende)
        23 => Some((14, 9)), // Nhà Broly -> Làng Kakarot (Appule)
        _ => None,
    }
}

/// Trả về `shop_npc_id` nếu nhân vật đang đứng tại map Làng.
pub fn village_shop_npc(map_id: u8) -> Option<i16> {
    match map_id {
        0 => Some(7),
        7 => Some(8),
        14 => Some(9),
        _ => None,
    }
}

#[derive(Debug, Clone)]
enum AccountPhase {
    WaitStopAuto {
        since: u64,
    },
    Step1ExitHouse {
        target_village: u8,
        npc_id: i16,
        since: u64,
        attempts: u8,
    },
    Step1OpenShopNpc {
        npc_id: i16,
        ready_at: u64,
        npc_wait_since: u64,
        attempts: u8,
    },
    Step1WaitNpcMenu {
        npc_id: i16,
        since: u64,
        last_rev: u64,
        attempts: u8,
    },
    Step1WaitShop {
        npc_id: i16,
        since: u64,
        last_rev: u64,
        attempts: u8,
    },
    Step1WaitCapsuleBuy {
        npc_id: i16,
        since: u64,
        last_rev: u64,
        last_info_seq: u64,
        attempts: u8,
    },
    Step2TravelToSender {
        travel: TravelDriver,
    },
    Step2WaitQueue,
    Step2Trading,
    Step3TravelToKame {
        travel: TravelDriver,
    },
    Step3OpenKarin {
        ready_at: u64,
        npc_wait_since: u64,
        attempts: u8,
    },
    Step3WaitKarinRoot {
        since: u64,
        last_rev: u64,
        attempts: u8,
    },
    Step3WaitKarinChoice {
        since: u64,
        last_rev: u64,
        attempts: u8,
    },
    Step3WaitKarinInput {
        since: u64,
        last_rev: u64,
        attempts: u8,
    },
    Step3WaitKarinResult {
        since: u64,
        bag_seq_before: u64,
        last_info_seq: u64,
        qty_sent: i64,
    },
    Completed,
    Failed,
}

#[derive(Debug, Clone)]
struct AccountJob {
    phase: AccountPhase,
    detail: String,
    trade_turn: u64,
    trade_target: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TradeSessionPhase {
    ApproachDelay { until: u64 },
    SendInvite,
    WaitOpen { since: u64 },
    WaitLockDelay { until: u64 },
    WaitBothLocked { since: u64 },
    WaitAcceptDelay { until: u64 },
    WaitClose { since: u64 },
    CooldownNextTrade { until: u64 },
}

#[derive(Debug, Clone)]
struct ActiveBootstrapTrade {
    receiver_id: String,
    phase: TradeSessionPhase,
    turn_plan: Vec<Vec<(i16, i32)>>,
    turns_done: u64,
    retries: u8,
    sender_last_trade_seq: u64,
    sender_last_info_seq: u64,
    receiver_last_trade_seq: u64,
    receiver_last_info_seq: u64,
    sender_locked: bool,
    receiver_locked: bool,
    sender_saw_partner_lock: bool,
    receiver_saw_partner_lock: bool,
    sender_saw_open: bool,
    receiver_saw_open: bool,
    sender_closed: bool,
    receiver_closed: bool,
    next_invite_allowed_ms: u64,
}

pub struct AccBootstrapCoordinator {
    config: AccBootstrapConfig,
    running: bool,
    status: String,
    sender_id: Option<String>,
    sender_prev_auto: AutoKind,
    jobs: BTreeMap<String, AccountJob>,
    trade_wait_queue: VecDeque<String>,
    active_trade: Option<ActiveBootstrapTrade>,
    trade_halted_reason: Option<String>,
    logs: VecDeque<LogEntry>,
}

impl Default for AccBootstrapCoordinator {
    fn default() -> Self {
        Self::new(AccBootstrapConfig::default())
    }
}

impl AccBootstrapCoordinator {
    pub fn new(mut config: AccBootstrapConfig) -> Self {
        normalize_bootstrap_config(&mut config);
        Self {
            config,
            running: false,
            status: "Chưa chạy".to_string(),
            sender_id: None,
            sender_prev_auto: AutoKind::None,
            jobs: BTreeMap::new(),
            trade_wait_queue: VecDeque::new(),
            active_trade: None,
            trade_halted_reason: None,
            logs: VecDeque::with_capacity(MAX_BOOTSTRAP_LOGS),
        }
    }

    pub fn config(&self) -> &AccBootstrapConfig {
        &self.config
    }

    pub fn reserves_account(&self, id: &str) -> bool {
        self.running && (self.sender_id.as_deref() == Some(id) || self.config.account_ids.iter().any(|acc| acc == id))
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn update_config(&mut self, mut cfg: AccBootstrapConfig) -> Result<(), String> {
        if self.running {
            return Err("Hãy Dừng Tạo Acc Treo trước khi sửa cấu hình".into());
        }
        normalize_bootstrap_config(&mut cfg);
        self.config = cfg;
        Ok(())
    }

    fn push_log(&mut self, level: LogLevel, msg: impl Into<String>) {
        if self.logs.len() >= MAX_BOOTSTRAP_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry::now(level, msg));
    }

    pub fn start(
        &mut self,
        now_ms: u64,
        mgr: &AccountManager,
        trade_cfg: &TradeQueueConfig,
    ) -> Result<(), String> {
        if self.running {
            return Ok(());
        }
        let fail = |this: &mut Self, msg: String| -> Result<(), String> {
            this.status = format!("Không thể chạy: {msg}");
            this.push_log(LogLevel::Error, format!("Không thể chạy Tạo Acc Treo: {msg}"));
            Err(msg)
        };

        let Some(sender_id) = trade_cfg
            .distribute
            .sender_id
            .clone()
            .filter(|s| !s.is_empty())
        else {
            return fail(
                self,
                "Chưa chọn 1 Acc gửi ở Auto Giao Dịch (chế độ 1 -> Nhiều)".into(),
            );
        };
        let Some(sender_snap) = mgr.snapshot(&sender_id) else {
            return fail(self, format!("Không tìm thấy Acc gửi '{sender_id}'"));
        };
        if !sender_snap.connection.is_online() || sender_snap.char_id == 0 {
            return fail(self, format!("Acc gửi '{sender_id}' chưa Online"));
        }
        if trade_cfg.distribute.items.is_empty() {
            return fail(self, "Chưa cấu hình danh sách vật phẩm phát đồ".into());
        }
        if let Err(err) =
            build_bundled_trade_turns(&trade_cfg.distribute.items, &sender_snap.bag, true)
        {
            return fail(self, err);
        }

        let targets: Vec<String> = self
            .config
            .account_ids
            .iter()
            .filter(|id| id.as_str() != sender_id.as_str())
            .cloned()
            .collect();
        if targets.is_empty() {
            return fail(self, "Chưa chọn Acc mới nào để Tạo Acc Treo".into());
        }

        self.jobs.clear();
        self.trade_wait_queue.clear();
        self.active_trade = None;
        self.trade_halted_reason = None;
        self.sender_id = Some(sender_id.clone());
        self.sender_prev_auto = sender_snap.active_auto_kind();
        if self.sender_prev_auto != AutoKind::None {
            mgr.send(
                &sender_id,
                AccountCommand::StopAuto("Tạm dừng để phát đồ Tạo Acc Treo".into()),
            );
        }

        for id in &targets {
            let Some(snap) = mgr.snapshot(id) else {
                self.jobs.insert(
                    id.clone(),
                    AccountJob {
                        phase: AccountPhase::Failed,
                        detail: "Không tìm thấy tài khoản".into(),
                        trade_turn: 0,
                        trade_target: 0,
                    },
                );
                continue;
            };
            if !snap.connection.is_online() || snap.char_id == 0 {
                self.jobs.insert(
                    id.clone(),
                    AccountJob {
                        phase: AccountPhase::Failed,
                        detail: format!("Chưa Online ({})", snap.connection.label()),
                        trade_turn: 0,
                        trade_target: 0,
                    },
                );
                continue;
            }
            if snap.active_auto_kind() != AutoKind::None {
                mgr.send(
                    id,
                    AccountCommand::StopAuto("Tạm dừng để Tạo Acc Treo".into()),
                );
                self.jobs.insert(
                    id.clone(),
                    AccountJob {
                        phase: AccountPhase::WaitStopAuto { since: now_ms },
                        detail: "Đang dừng Auto cũ...".into(),
                        trade_turn: 0,
                        trade_target: 0,
                    },
                );
            } else {
                let job = self.init_job_from_snapshot(now_ms, &snap);
                self.jobs.insert(id.clone(), job);
            }
        }

        self.running = true;
        self.status = format!(
            "Đang chạy Tạo Acc Treo cho {} acc (Acc gửi: {sender_id})",
            targets.len()
        );
        self.push_log(
            LogLevel::Info,
            format!(
                "Bắt đầu Tạo Acc Treo: {} acc -> Acc gửi {sender_id} ({}), sau đó đổi vé Zeno {} tại Đảo Kamê.",
                targets.len(),
                sender_snap.map_zone_label(),
                self.config.zeno_ticket_id
            ),
        );
        self.step(now_ms, mgr, trade_cfg);
        Ok(())
    }

    fn init_job_from_snapshot(&self, now_ms: u64, snap: &AccountSnapshot) -> AccountJob {
        if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
            return AccountJob {
                phase: AccountPhase::Step2TravelToSender {
                    travel: TravelDriver::default(),
                },
                detail: "Đã có Capsule VIP 194 -> bay tới Acc gửi".into(),
                trade_turn: 0,
                trade_target: 0,
            };
        }
        if let Some((target_village, npc_id)) = house_exit_route(snap.map_id) {
            return AccountJob {
                phase: AccountPhase::Step1ExitHouse {
                    target_village,
                    npc_id,
                    since: 0,
                    attempts: 0,
                },
                detail: format!("Bước 1: Đang ở nhà ({}) -> ra làng", snap.map_name),
                trade_turn: 0,
                trade_target: 0,
            };
        }
        if let Some(npc_id) = village_shop_npc(snap.map_id) {
            return AccountJob {
                phase: AccountPhase::Step1OpenShopNpc {
                    npc_id,
                    ready_at: now_ms,
                    npc_wait_since: now_ms,
                    attempts: 0,
                },
                detail: format!("Bước 1: Đang ở làng ({}) -> mở NPC {npc_id}", snap.map_name),
                trade_turn: 0,
                trade_target: 0,
            };
        }
        AccountJob {
            phase: AccountPhase::Failed,
            detail: format!(
                "Chưa có Capsule VIP 194 và không ở Nhà/Làng (map {})",
                snap.map_zone_label()
            ),
            trade_turn: 0,
            trade_target: 0,
        }
    }

    pub fn stop(&mut self, mgr: &AccountManager, reason: &str) {
        if !self.running {
            return;
        }
        self.cancel_active_trade(mgr);
        self.restore_sender(mgr);
        self.running = false;
        self.trade_wait_queue.clear();
        self.active_trade = None;
        self.status = format!("Đã dừng: {reason}");
        self.push_log(LogLevel::Warn, format!("Dừng Tạo Acc Treo: {reason}"));
    }

    fn cancel_active_trade(&self, mgr: &AccountManager) {
        if let Some(ref tr) = self.active_trade {
            if let Some(ref sid) = self.sender_id {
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
            mgr.send(
                &tr.receiver_id,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
    }

    fn restore_sender(&mut self, mgr: &AccountManager) {
        let prev = self.sender_prev_auto;
        self.sender_prev_auto = AutoKind::None;
        if prev != AutoKind::None {
            if let Some(ref sid) = self.sender_id {
                mgr.send(sid, AccountCommand::StartAuto(prev));
                self.push_log(
                    LogLevel::Info,
                    format!("Khôi phục Auto {:?} cho Acc gửi {sid}.", prev),
                );
            }
        }
    }

    pub fn step(
        &mut self,
        now_ms: u64,
        mgr: &AccountManager,
        trade_cfg: &TradeQueueConfig,
    ) {
        if !self.running {
            return;
        }
        let sender_id = self.sender_id.clone();
        let sender_snap = sender_id.as_deref().and_then(|id| mgr.snapshot(id));

        // Kiểm tra Acc gửi nếu vẫn còn acc cần bước 2
        let has_step2_pending = self.active_trade.is_some()
            || !self.trade_wait_queue.is_empty()
            || self.jobs.values().any(|j| {
                matches!(
                    j.phase,
                    AccountPhase::WaitStopAuto { .. }
                        | AccountPhase::Step1ExitHouse { .. }
                        | AccountPhase::Step1OpenShopNpc { .. }
                        | AccountPhase::Step1WaitNpcMenu { .. }
                        | AccountPhase::Step1WaitShop { .. }
                        | AccountPhase::Step1WaitCapsuleBuy { .. }
                        | AccountPhase::Step2TravelToSender { .. }
                        | AccountPhase::Step2WaitQueue
                        | AccountPhase::Step2Trading
                )
            });

        if has_step2_pending && self.trade_halted_reason.is_none() {
            match (&sender_id, &sender_snap) {
                (Some(sid), Some(ss)) if ss.connection.is_online() && ss.char_id != 0 => {
                    let _ = sid;
                }
                (Some(sid), Some(ss)) if is_reconnecting(ss) => {
                    // Tạm chờ Acc gửi reconnect mà không làm gián đoạn Bước 1 & Bước 3 của các acc khác
                }
                (Some(sid), _) => {
                    self.halt_step2_jobs(
                        mgr,
                        &format!("Acc gửi {sid} mất kết nối; không thể giao dịch tiếp"),
                    );
                }
                (None, _) => {
                    self.halt_step2_jobs(mgr, "Mất cấu hình Acc gửi");
                }
            }
        }

        // 1. Điều phối từng acc (Bước 1, di chuyển Bước 2, và Bước 3 độc lập)
        let ids: Vec<String> = self.jobs.keys().cloned().collect();
        for acc_id in ids {
            self.step_single_account(now_ms, &acc_id, mgr, sender_snap.as_ref());
        }

        // 2. Điều phối hàng đợi giao dịch 1 -> Nhiều tại Bước 2
        if self.trade_halted_reason.is_none() {
            if let (Some(sid), Some(ss)) = (sender_id.as_deref(), sender_snap.as_ref()) {
                if ss.connection.is_online() && ss.char_id != 0 {
                    self.step_trade_queue(now_ms, sid, ss, mgr, trade_cfg);
                }
            }
        }

        // 3. Kiểm tra hoàn tất toàn bộ
        let total = self.jobs.len();
        let completed = self
            .jobs
            .values()
            .filter(|j| matches!(j.phase, AccountPhase::Completed))
            .count();
        let failed = self
            .jobs
            .values()
            .filter(|j| matches!(j.phase, AccountPhase::Failed))
            .count();

        if completed + failed == total {
            self.restore_sender(mgr);
            self.running = false;
            self.active_trade = None;
            self.trade_wait_queue.clear();
            self.status = if let Some(ref halt) = self.trade_halted_reason {
                format!("Kết thúc ({completed}/{total} xong, {failed} lỗi): {halt}")
            } else {
                format!("Hoàn tất! {completed}/{total} acc xong ({failed} lỗi)")
            };
            self.push_log(LogLevel::Info, self.status.clone());
        } else {
            let trading = self
                .active_trade
                .as_ref()
                .map(|t| t.receiver_id.as_str())
                .unwrap_or("--");
            self.status = format!(
                "Đang chạy: {completed}/{total} xong · {failed} lỗi · Đang GD: {trading} · Chờ GD: {}",
                self.trade_wait_queue.len()
            );
        }
    }

    fn halt_step2_jobs(&mut self, mgr: &AccountManager, reason: &str) {
        if self.trade_halted_reason.is_some() {
            return;
        }
        self.cancel_active_trade(mgr);
        self.active_trade = None;
        self.trade_wait_queue.clear();
        self.trade_halted_reason = Some(reason.to_string());
        self.push_log(LogLevel::Error, format!("Dừng phát đồ Bước 2: {reason}"));
        for job in self.jobs.values_mut() {
            if matches!(
                job.phase,
                AccountPhase::Step2TravelToSender { .. }
                    | AccountPhase::Step2WaitQueue
                    | AccountPhase::Step2Trading
            ) {
                job.phase = AccountPhase::Failed;
                job.detail = reason.to_string();
            }
        }
    }

    fn step_single_account(
        &mut self,
        now_ms: u64,
        acc_id: &str,
        mgr: &AccountManager,
        sender_snap: Option<&AccountSnapshot>,
    ) {
        let Some(mut job) = self.jobs.get(acc_id).cloned() else {
            return;
        };
        if matches!(
            job.phase,
            AccountPhase::Completed | AccountPhase::Failed | AccountPhase::Step2Trading
        ) {
            return;
        }
        let Some(snap) = mgr.snapshot(acc_id) else {
            job.phase = AccountPhase::Failed;
            job.detail = "Tài khoản không còn tồn tại".into();
            self.jobs.insert(acc_id.to_string(), job);
            return;
        };
        if !snap.connection.is_online() || snap.char_id == 0 {
            if is_reconnecting(&snap) {
                return;
            }
            if matches!(job.phase, AccountPhase::Step2WaitQueue) {
                self.trade_wait_queue.retain(|x| x != acc_id);
            }
            job.phase = AccountPhase::Failed;
            job.detail = format!("Mất kết nối ({})", snap.connection.label());
            self.push_log(LogLevel::Warn, format!("[{acc_id}] {}", job.detail));
            self.jobs.insert(acc_id.to_string(), job);
            return;
        }

        let delay = self.config.action_delay_ms;
        match job.phase.clone() {
            AccountPhase::WaitStopAuto { since } => {
                if snap.active_auto_kind() == AutoKind::None || now_ms.saturating_sub(since) >= 1_500
                {
                    job = self.init_job_from_snapshot(now_ms, &snap);
                }
            }
            AccountPhase::Step1ExitHouse {
                target_village,
                npc_id,
                since,
                attempts,
            } => {
                if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
                    job.phase = AccountPhase::Step2TravelToSender {
                        travel: TravelDriver::default(),
                    };
                    job.detail = "Đã có Capsule VIP 194 -> chuyển sang Bước 2".into();
                } else if snap.map_id == target_village {
                    job.phase = AccountPhase::Step1OpenShopNpc {
                        npc_id,
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts: 0,
                    };
                    job.detail = format!(
                        "Đã ra {} -> tìm NPC {npc_id} mua Capsule VIP",
                        snap.map_name
                    );
                    self.push_log(LogLevel::Info, format!("[{acc_id}] {}", job.detail));
                } else if since == 0 || now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    if attempts >= 3 {
                        job.phase = AccountPhase::Failed;
                        job.detail = "Không ra được làng từ nhà sau 3 lần thử".into();
                        self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                    } else if let Some(wp) =
                        find_waypoint_for_map(&snap.waypoints, target_village)
                            .or_else(|| snap.waypoints.first())
                    {
                        let (wx, wy) = wp.target_xy();
                        mgr.send(acc_id, AccountCommand::MoveTo { x: wx, y: wy });
                        mgr.send(
                            acc_id,
                            AccountCommand::ChangeMap {
                                is_offline: wp.is_offline,
                            },
                        );
                        job.phase = AccountPhase::Step1ExitHouse {
                            target_village,
                            npc_id,
                            since: now_ms,
                            attempts: attempts + 1,
                        };
                        job.detail = format!(
                            "Đang đi ra cửa nhà tới map {target_village} (lần {}/3)...",
                            attempts + 1
                        );
                    } else if since == 0 {
                        job.phase = AccountPhase::Step1ExitHouse {
                            target_village,
                            npc_id,
                            since: now_ms,
                            attempts,
                        };
                        job.detail = "Đang chờ tải waypoint cửa nhà...".into();
                    } else {
                        job.phase = AccountPhase::Failed;
                        job.detail = "Không tìm thấy waypoint ra làng trong nhà".into();
                    }
                }
            }
            AccountPhase::Step1OpenShopNpc {
                npc_id,
                ready_at,
                npc_wait_since,
                attempts,
            } => {
                if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
                    job.phase = AccountPhase::Step2TravelToSender {
                        travel: TravelDriver::default(),
                    };
                    job.detail = "Đã có Capsule VIP 194 -> chuyển sang Bước 2".into();
                } else if now_ms >= ready_at {
                    if !snap.npcs.iter().any(|n| i16::from(n.template_id) == npc_id) {
                        if now_ms.saturating_sub(npc_wait_since) >= STEP_WAIT_TIMEOUT_MS {
                            job.phase = AccountPhase::Failed;
                            job.detail = format!("Không tìm thấy NPC {npc_id} trong làng");
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    } else if attempts >= 3 {
                        job.phase = AccountPhase::Failed;
                        job.detail = "Không mua được Capsule VIP 194 sau 3 lần thử".into();
                        self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                    } else {
                        let last_rev = snap.interaction_revision;
                        mgr.send(acc_id, AccountCommand::OpenNpcMenu(npc_id));
                        job.phase = AccountPhase::Step1WaitNpcMenu {
                            npc_id,
                            since: now_ms,
                            last_rev,
                            attempts: attempts + 1,
                        };
                        job.detail =
                            format!("Mở NPC {npc_id} để vào Cửa hàng (lần {}/3)...", attempts + 1);
                    }
                }
            }
            AccountPhase::Step1WaitNpcMenu {
                npc_id,
                since,
                last_rev,
                attempts,
            } => {
                if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
                    job.phase = AccountPhase::Step2TravelToSender {
                        travel: TravelDriver::default(),
                    };
                    job.detail = "Đã có Capsule VIP 194 -> chuyển sang Bước 2".into();
                } else if snap.interaction_revision != last_rev {
                    if let Some(menu) = snap.npc_menu.as_ref().filter(|m| m.npc_id == npc_id) {
                        let option = menu
                            .options
                            .iter()
                            .position(|o| {
                                let lo = normalized(o);
                                lo.contains("cửa hàng") || lo.contains("cua hang") || lo.contains("shop")
                            })
                            .unwrap_or(0);
                        if option < menu.options.len() {
                            mgr.send(
                                acc_id,
                                AccountCommand::ConfirmNpcMenu {
                                    npc_id,
                                    option,
                                    revision: snap.interaction_revision,
                                },
                            );
                            job.phase = AccountPhase::Step1WaitShop {
                                npc_id,
                                since: now_ms,
                                last_rev: snap.interaction_revision,
                                attempts,
                            };
                            job.detail = format!("Chọn Cửa hàng (index {option})...");
                        } else {
                            job.phase = AccountPhase::Failed;
                            job.detail = format!("Menu NPC {npc_id} trống");
                        }
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step1OpenShopNpc {
                        npc_id,
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step1WaitShop {
                npc_id,
                since,
                last_rev,
                attempts,
            } => {
                if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
                    job.phase = AccountPhase::Step2TravelToSender {
                        travel: TravelDriver::default(),
                    };
                    job.detail = "Đã có Capsule VIP 194 -> chuyển sang Bước 2".into();
                } else if snap.interaction_revision != last_rev {
                    if let Some(shop) = snap.shop.as_ref() {
                        // Ưu tiên tìm ở tab "Đặc biệt" (index 2) theo đúng UI game, fallback toàn shop
                        let special_item = shop
                            .tabs
                            .get(2)
                            .and_then(|t| t.items.iter().flatten().find(|it| it.template_id == ITEM_ID_CAPSULE_VIP));
                        let found = special_item.or_else(|| shop.find(i32::from(ITEM_ID_CAPSULE_VIP)));
                        if let Some(item) = found {
                            mgr.send(
                                acc_id,
                                AccountCommand::BuyShopItem {
                                    buy_type: item.buy_type,
                                    item_id: ITEM_ID_CAPSULE_VIP,
                                    quantity: 1,
                                },
                            );
                            job.phase = AccountPhase::Step1WaitCapsuleBuy {
                                npc_id,
                                since: now_ms,
                                last_rev: snap.interaction_revision,
                                last_info_seq: snap.info_seq,
                                attempts,
                            };
                            job.detail = "Đã gửi lệnh mua Capsule VIP (194)...".into();
                        } else {
                            job.phase = AccountPhase::Failed;
                            job.detail = "Cửa hàng không có Capsule VIP (194)".into();
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step1OpenShopNpc {
                        npc_id,
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step1WaitCapsuleBuy {
                npc_id,
                since,
                last_rev,
                last_info_seq,
                attempts,
            } => {
                if snap.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some() {
                    job.phase = AccountPhase::Step2TravelToSender {
                        travel: TravelDriver::default(),
                    };
                    job.detail = "Đã mua Capsule VIP 194 -> bay sang Acc gửi".into();
                    self.push_log(LogLevel::Info, format!("[{acc_id}] Đã mua xong Capsule VIP (194)."));
                } else if snap.info_seq != last_info_seq && resource_error(&snap.last_server_info) {
                    job.phase = AccountPhase::Failed;
                    job.detail = snap.last_server_info.clone();
                    self.push_log(LogLevel::Error, format!("[{acc_id}] Lỗi mua Capsule: {}", job.detail));
                } else if snap.interaction_revision != last_rev {
                    if let Some(input) = snap.client_input.as_ref().filter(|i| is_quantity_input(i)) {
                        let _ = input;
                        mgr.send(
                            acc_id,
                            AccountCommand::SubmitClientInput {
                                values: vec!["1".into()],
                                revision: snap.interaction_revision,
                            },
                        );
                        job.phase = AccountPhase::Step1WaitCapsuleBuy {
                            npc_id,
                            since: now_ms,
                            last_rev: snap.interaction_revision,
                            last_info_seq: snap.info_seq,
                            attempts,
                        };
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step1OpenShopNpc {
                        npc_id,
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step2TravelToSender { mut travel } => {
                if let Some(ref halt) = self.trade_halted_reason {
                    job.phase = AccountPhase::Failed;
                    job.detail = halt.clone();
                } else if let Some(ss) = sender_snap.filter(|s| s.connection.is_online() && s.char_id != 0)
                {
                    match travel.step(
                        now_ms,
                        acc_id,
                        &snap,
                        &ss.map_name,
                        Some(ss.zone_id),
                        mgr,
                    ) {
                        TravelStep::InProgress(note) => {
                            if let Some(msg) = note {
                                job.detail = msg;
                            }
                            job.phase = AccountPhase::Step2TravelToSender { travel };
                        }
                        TravelStep::Ready => {
                            if !self.trade_wait_queue.iter().any(|x| x == acc_id) {
                                self.trade_wait_queue.push_back(acc_id.to_string());
                            }
                            job.phase = AccountPhase::Step2WaitQueue;
                            job.detail = format!(
                                "Đã tới {} K{} -> xếp hàng GD",
                                ss.map_name, ss.zone_id
                            );
                            self.push_log(LogLevel::Info, format!("[{acc_id}] {}", job.detail));
                        }
                        TravelStep::Failed(err) => {
                            job.phase = AccountPhase::Failed;
                            job.detail = err;
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    }
                }
            }
            AccountPhase::Step2WaitQueue => {
                if let Some(ref halt) = self.trade_halted_reason {
                    job.phase = AccountPhase::Failed;
                    job.detail = halt.clone();
                }
            }
            AccountPhase::Step3TravelToKame { mut travel } => {
                match travel.step(now_ms, acc_id, &snap, KAME_MAP_NAME, None, mgr) {
                    TravelStep::InProgress(note) => {
                        if let Some(msg) = note {
                            job.detail = msg;
                        }
                        job.phase = AccountPhase::Step3TravelToKame { travel };
                    }
                    TravelStep::Ready => {
                        let zeno_qty = snap.bag.count_item(self.config.zeno_ticket_id);
                        if zeno_qty <= 0 {
                            self.finish_account(acc_id, &mut job, mgr, "Không có vé Zeno trong túi -> hoàn tất");
                        } else {
                            job.phase = AccountPhase::Step3OpenKarin {
                                ready_at: now_ms.saturating_add(delay),
                                npc_wait_since: now_ms,
                                attempts: 0,
                            };
                            job.detail = format!(
                                "Đã tới Đảo Kamê -> chuẩn bị đổi {zeno_qty} vé Zeno tại Thần Mèo"
                            );
                            self.push_log(LogLevel::Info, format!("[{acc_id}] {}", job.detail));
                        }
                    }
                    TravelStep::Failed(err) => {
                        job.phase = AccountPhase::Failed;
                        job.detail = err;
                        self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                    }
                }
            }
            AccountPhase::Step3OpenKarin {
                ready_at,
                npc_wait_since,
                attempts,
            } => {
                if now_ms >= ready_at {
                    if !snap
                        .npcs
                        .iter()
                        .any(|n| i16::from(n.template_id) == KARIN_NPC_ID)
                    {
                        if now_ms.saturating_sub(npc_wait_since) >= STEP_WAIT_TIMEOUT_MS {
                            job.phase = AccountPhase::Failed;
                            job.detail = "Không tìm thấy NPC Thần Mèo (18) ở Đảo Kamê".into();
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    } else if attempts >= 3 {
                        job.phase = AccountPhase::Failed;
                        job.detail = "NPC Thần Mèo (18) không phản hồi sau 3 lần thử".into();
                        self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                    } else {
                        let last_rev = snap.interaction_revision;
                        mgr.send(acc_id, AccountCommand::OpenNpcMenu(KARIN_NPC_ID));
                        job.phase = AccountPhase::Step3WaitKarinRoot {
                            since: now_ms,
                            last_rev,
                            attempts: attempts + 1,
                        };
                        job.detail = format!("Mở NPC Thần Mèo (18) (lần {}/3)...", attempts + 1);
                    }
                }
            }
            AccountPhase::Step3WaitKarinRoot {
                since,
                last_rev,
                attempts,
            } => {
                if snap.interaction_revision != last_rev {
                    if let Some(menu) = snap
                        .npc_menu
                        .as_ref()
                        .filter(|m| m.npc_id == KARIN_NPC_ID)
                    {
                        if let Some(option) = menu
                            .options
                            .iter()
                            .position(|s| normalized(s).contains("đổi tiên phù"))
                        {
                            mgr.send(
                                acc_id,
                                AccountCommand::ConfirmNpcMenu {
                                    npc_id: KARIN_NPC_ID,
                                    option,
                                    revision: snap.interaction_revision,
                                },
                            );
                            job.phase = AccountPhase::Step3WaitKarinChoice {
                                since: now_ms,
                                last_rev: snap.interaction_revision,
                                attempts,
                            };
                            job.detail = "Chọn Đổi tiên phù...".into();
                        } else {
                            job.phase = AccountPhase::Failed;
                            job.detail = "Menu Thần Mèo (18) thiếu mục Đổi tiên phù".into();
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step3OpenKarin {
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step3WaitKarinChoice {
                since,
                last_rev,
                attempts,
            } => {
                if snap.interaction_revision != last_rev {
                    if let Some(menu) = snap
                        .npc_menu
                        .as_ref()
                        .filter(|m| m.npc_id == KARIN_NPC_ID)
                    {
                        // Bỏ qua nếu server gửi trùng lại root menu
                        if menu
                            .options
                            .iter()
                            .any(|s| normalized(s).contains("đổi tiên phù"))
                        {
                            job.phase = AccountPhase::Step3WaitKarinChoice {
                                since,
                                last_rev: snap.interaction_revision,
                                attempts,
                            };
                        } else if let Some(option) = menu.options.iter().position(|s| {
                            let lo = normalized(s);
                            lo.contains("zeno") || lo.contains("tiên phù")
                        }) {
                            mgr.send(
                                acc_id,
                                AccountCommand::ConfirmNpcMenu {
                                    npc_id: KARIN_NPC_ID,
                                    option,
                                    revision: snap.interaction_revision,
                                },
                            );
                            job.phase = AccountPhase::Step3WaitKarinInput {
                                since: now_ms,
                                last_rev: snap.interaction_revision,
                                attempts,
                            };
                            job.detail = "Chọn Tiên Phù Zeno...".into();
                        } else {
                            job.phase = AccountPhase::Failed;
                            job.detail = "Menu Karin thiếu lựa chọn Tiên Phù Zeno".into();
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        }
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step3OpenKarin {
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step3WaitKarinInput {
                since,
                last_rev,
                attempts,
            } => {
                if snap.interaction_revision != last_rev {
                    if let Some(input) = snap.client_input.as_ref() {
                        if !is_quantity_input(input) {
                            job.phase = AccountPhase::Failed;
                            job.detail = "NPC Thần Mèo trả ô nhập không phải số lượng".into();
                            self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                        } else {
                            let qty = snap.bag.count_item(self.config.zeno_ticket_id);
                            if qty <= 0 {
                                self.finish_account(
                                    acc_id,
                                    &mut job,
                                    mgr,
                                    "Túi hết vé Zeno -> hoàn tất",
                                );
                            } else {
                                mgr.send(
                                    acc_id,
                                    AccountCommand::SubmitClientInput {
                                        values: vec![qty.to_string()],
                                        revision: snap.interaction_revision,
                                    },
                                );
                                job.phase = AccountPhase::Step3WaitKarinResult {
                                    since: now_ms,
                                    bag_seq_before: snap.bag_seq,
                                    last_info_seq: snap.info_seq,
                                    qty_sent: qty,
                                };
                                job.detail = format!("Đã gửi đổi {qty} vé Zeno (1 lần)...");
                            }
                        }
                    }
                } else if now_ms.saturating_sub(since) >= STEP_WAIT_TIMEOUT_MS {
                    job.phase = AccountPhase::Step3OpenKarin {
                        ready_at: now_ms.saturating_add(delay),
                        npc_wait_since: now_ms,
                        attempts,
                    };
                }
            }
            AccountPhase::Step3WaitKarinResult {
                since,
                bag_seq_before,
                last_info_seq,
                qty_sent,
            } => {
                if snap.info_seq != last_info_seq && resource_error(&snap.last_server_info) {
                    job.phase = AccountPhase::Failed;
                    job.detail = snap.last_server_info.clone();
                    self.push_log(LogLevel::Error, format!("[{acc_id}] {}", job.detail));
                } else {
                    let rem = snap.bag.count_item(self.config.zeno_ticket_id);
                    if (snap.bag_seq != bag_seq_before && rem == 0)
                        || now_ms.saturating_sub(since) >= ZENO_RESULT_WAIT_MS
                    {
                        let msg = if rem == 0 {
                            format!("Đã đổi hết {qty_sent} vé Zeno tại Thần Mèo")
                        } else {
                            format!("Đã gửi đổi {qty_sent} vé Zeno (túi còn {rem})")
                        };
                        self.finish_account(acc_id, &mut job, mgr, &msg);
                    }
                }
            }
            AccountPhase::Step2Trading | AccountPhase::Completed | AccountPhase::Failed => {}
        }

        self.jobs.insert(acc_id.to_string(), job);
    }

    fn finish_account(
        &mut self,
        acc_id: &str,
        job: &mut AccountJob,
        mgr: &AccountManager,
        note: &str,
    ) {
        job.phase = AccountPhase::Completed;
        if self.config.post_auto != AutoKind::None {
            mgr.send(acc_id, AccountCommand::StartAuto(self.config.post_auto));
            job.detail = format!("{note} -> Bật {}", self.config.post_auto.display_name());
        } else {
            job.detail = note.to_string();
        }
        self.push_log(LogLevel::Info, format!("[{acc_id}] {}", job.detail));
    }

    fn step_trade_queue(
        &mut self,
        now_ms: u64,
        sender_id: &str,
        sender_snap: &AccountSnapshot,
        mgr: &AccountManager,
        trade_cfg: &TradeQueueConfig,
    ) {
        // Nếu chưa có phiên GD nào -> lấy acc tiếp theo từ hàng chờ
        if self.active_trade.is_none() {
            while let Some(next_id) = self.trade_wait_queue.pop_front() {
                let Some(recv_snap) = mgr.snapshot(&next_id) else {
                    if let Some(j) = self.jobs.get_mut(&next_id) {
                        j.phase = AccountPhase::Failed;
                        j.detail = "Không tìm thấy tài khoản".into();
                    }
                    continue;
                };
                if !recv_snap.connection.is_online() || recv_snap.char_id == 0 {
                    if let Some(j) = self.jobs.get_mut(&next_id) {
                        j.phase = AccountPhase::Failed;
                        j.detail = "Mất kết nối khi chờ GD".into();
                    }
                    continue;
                }
                let plan = match build_bundled_trade_turns(
                    &trade_cfg.distribute.items,
                    &sender_snap.bag,
                    true,
                ) {
                    Ok(p) => p,
                    Err(err) => {
                        if let Some(j) = self.jobs.get_mut(&next_id) {
                            j.phase = AccountPhase::Failed;
                            j.detail = err.clone();
                        }
                        self.halt_step2_jobs(mgr, &err);
                        return;
                    }
                };
                // Áp sát tọa độ Acc gửi trước khi gửi lời mời
                mgr.send(
                    &next_id,
                    AccountCommand::MoveTo {
                        x: sender_snap.x,
                        y: sender_snap.y,
                    },
                );
                let target_turns = plan.len() as u64;
                if let Some(j) = self.jobs.get_mut(&next_id) {
                    j.phase = AccountPhase::Step2Trading;
                    j.trade_turn = 0;
                    j.trade_target = target_turns;
                    j.detail = format!("Đang GD với {sender_id} (0/{target_turns} lượt)...");
                }
                self.push_log(
                    LogLevel::Info,
                    format!("Bắt đầu phát đồ: {sender_id} -> {next_id} ({target_turns} lượt)."),
                );
                self.active_trade = Some(ActiveBootstrapTrade {
                    receiver_id: next_id,
                    phase: TradeSessionPhase::ApproachDelay {
                        until: now_ms.saturating_add(300),
                    },
                    turn_plan: plan,
                    turns_done: 0,
                    retries: 0,
                    sender_last_trade_seq: sender_snap.trade_event_seq,
                    sender_last_info_seq: sender_snap.info_seq,
                    receiver_last_trade_seq: recv_snap.trade_event_seq,
                    receiver_last_info_seq: recv_snap.info_seq,
                    sender_locked: false,
                    receiver_locked: false,
                    sender_saw_partner_lock: false,
                    receiver_saw_partner_lock: false,
                    sender_saw_open: false,
                    receiver_saw_open: false,
                    sender_closed: false,
                    receiver_closed: false,
                    next_invite_allowed_ms: now_ms,
                });
                break;
            }
        }

        let Some(mut tr) = self.active_trade.take() else {
            return;
        };
        let rid = tr.receiver_id.clone();
        let Some(recv_snap) = mgr.snapshot(&rid) else {
            if let Some(j) = self.jobs.get_mut(&rid) {
                j.phase = AccountPhase::Failed;
                j.detail = "Tài khoản biến mất khi đang GD".into();
            }
            return;
        };
        if !recv_snap.connection.is_online() || recv_snap.char_id == 0 {
            self.cancel_trade_pair(mgr, sender_id, &rid);
            if let Some(j) = self.jobs.get_mut(&rid) {
                j.phase = AccountPhase::Failed;
                j.detail = format!("Mất kết nối khi GD ({})", recv_snap.connection.label());
            }
            return;
        }

        // Kiểm tra thông báo lỗi / cooldown trên Acc gửi
        if sender_snap.info_seq != tr.sender_last_info_seq {
            tr.sender_last_info_seq = sender_snap.info_seq;
            if is_fatal_trade_info(&sender_snap.last_server_info) {
                self.cancel_trade_pair(mgr, sender_id, &rid);
                self.halt_step2_jobs(
                    mgr,
                    &format!("Acc gửi {sender_id} báo lỗi: {}", sender_snap.last_server_info),
                );
                return;
            }
            if handle_trade_cooldown(&mut tr, now_ms, sender_id, &sender_snap.last_server_info, &mut self.logs) {
                self.active_trade = Some(tr);
                return;
            }
        }
        // Kiểm tra thông báo lỗi / cooldown trên Acc nhận
        if recv_snap.info_seq != tr.receiver_last_info_seq {
            tr.receiver_last_info_seq = recv_snap.info_seq;
            if is_fatal_trade_info(&recv_snap.last_server_info) {
                self.cancel_trade_pair(mgr, sender_id, &rid);
                if let Some(j) = self.jobs.get_mut(&rid) {
                    j.phase = AccountPhase::Failed;
                    j.detail = recv_snap.last_server_info.clone();
                }
                self.push_log(
                    LogLevel::Error,
                    format!("[{rid}] Lỗi GD: {}", recv_snap.last_server_info),
                );
                return;
            }
            if handle_trade_cooldown(&mut tr, now_ms, &rid, &recv_snap.last_server_info, &mut self.logs) {
                self.active_trade = Some(tr);
                return;
            }
        }

        let sender_ev = if sender_snap.trade_event_seq != tr.sender_last_trade_seq {
            tr.sender_last_trade_seq = sender_snap.trade_event_seq;
            sender_snap.last_trade_event.clone()
        } else {
            None
        };
        let recv_ev = if recv_snap.trade_event_seq != tr.receiver_last_trade_seq {
            tr.receiver_last_trade_seq = recv_snap.trade_event_seq;
            recv_snap.last_trade_event.clone()
        } else {
            None
        };

        let delay_between = trade_cfg.distribute.delay_between_trades_ms;
        let delay_lock_accept = trade_cfg.distribute.delay_lock_accept_ms;

        match tr.phase.clone() {
            TradeSessionPhase::ApproachDelay { until } => {
                if now_ms >= until {
                    reset_flags(&mut tr);
                    tr.phase = TradeSessionPhase::SendInvite;
                }
            }
            TradeSessionPhase::SendInvite => {
                if now_ms < tr.next_invite_allowed_ms {
                    self.active_trade = Some(tr);
                    return;
                }
                if (tr.turns_done as usize) >= tr.turn_plan.len() {
                    self.promote_to_step3(now_ms, &rid, mgr);
                    return;
                }
                // Kiểm tra lại Acc gửi còn đủ vật phẩm cho các lượt còn lại của acc này
                let mut rem_need: BTreeMap<i16, i64> = BTreeMap::new();
                for bundle in &tr.turn_plan[tr.turns_done as usize..] {
                    for &(item_id, qty) in bundle {
                        *rem_need.entry(item_id).or_default() += i64::from(qty);
                    }
                }
                for (item_id, need_qty) in rem_need {
                    let keep = trade_cfg
                        .distribute
                        .items
                        .iter()
                        .find(|r| r.item_id == item_id)
                        .map_or(0, |r| r.keep_qty.max(0));
                    let bag_qty = sender_snap.bag.count_item(item_id);
                    if bag_qty.saturating_sub(keep) < need_qty {
                        let msg = format!(
                            "Acc gửi thiếu item {item_id} (túi {bag_qty}, giữ lại {keep}, cần {need_qty})"
                        );
                        self.halt_step2_jobs(mgr, &msg);
                        return;
                    }
                }
                reset_flags(&mut tr);
                mgr.send(
                    sender_id,
                    AccountCommand::SendTrade {
                        action: 0,
                        player_id: recv_snap.char_id,
                        index: -1,
                        num: -1,
                    },
                );
                tr.phase = TradeSessionPhase::WaitOpen { since: now_ms };
            }
            TradeSessionPhase::WaitOpen { since } => {
                if let Some(TradeEvent::Invite { player_id }) = recv_ev.clone() {
                    if player_id == sender_snap.char_id {
                        mgr.send(
                            &rid,
                            AccountCommand::SendTrade {
                                action: 1,
                                player_id: sender_snap.char_id,
                                index: -1,
                                num: -1,
                            },
                        );
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = recv_ev {
                    if player_id == sender_snap.char_id {
                        tr.receiver_saw_open = true;
                    }
                }
                if let Some(TradeEvent::Opened { player_id }) = sender_ev {
                    if player_id == recv_snap.char_id {
                        tr.sender_saw_open = true;
                    }
                }
                if tr.sender_saw_open && tr.receiver_saw_open {
                    let Some(bundle) = tr.turn_plan.get(tr.turns_done as usize).cloned() else {
                        self.cancel_trade_pair(mgr, sender_id, &rid);
                        self.promote_to_step3(now_ms, &rid, mgr);
                        return;
                    };
                    match select_trade_slots(&sender_snap.bag, &bundle) {
                        Ok(slots) => {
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
                            tr.phase = TradeSessionPhase::WaitLockDelay {
                                until: now_ms.saturating_add(delay_lock_accept),
                            };
                        }
                        Err(missing_id) => {
                            self.cancel_trade_pair(mgr, sender_id, &rid);
                            self.halt_step2_jobs(
                                mgr,
                                &format!("Acc gửi thiếu item {missing_id} trong hành trang"),
                            );
                            return;
                        }
                    }
                } else if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    if !self.retry_trade(&mut tr, now_ms, mgr, sender_id, "Hết thời gian chờ mở GD")
                    {
                        return;
                    }
                }
            }
            TradeSessionPhase::WaitLockDelay { until } => {
                if now_ms >= until {
                    if !tr.sender_locked {
                        tr.sender_locked = true;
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
                    if !tr.receiver_locked {
                        tr.receiver_locked = true;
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
                    tr.phase = TradeSessionPhase::WaitBothLocked { since: now_ms };
                }
            }
            TradeSessionPhase::WaitBothLocked { since } => {
                if matches!(sender_ev, Some(TradeEvent::PartnerLocked)) {
                    tr.sender_saw_partner_lock = true;
                }
                if matches!(recv_ev, Some(TradeEvent::PartnerLocked)) {
                    tr.receiver_saw_partner_lock = true;
                }
                if matches!(sender_ev, Some(TradeEvent::Closed))
                    || matches!(recv_ev, Some(TradeEvent::Closed))
                {
                    if !self.retry_trade(
                        &mut tr,
                        now_ms,
                        mgr,
                        sender_id,
                        "Phiên GD bị đóng trước khi khóa xong",
                    ) {
                        return;
                    }
                } else if tr.sender_saw_partner_lock && tr.receiver_saw_partner_lock {
                    tr.phase = TradeSessionPhase::WaitAcceptDelay {
                        until: now_ms.saturating_add(delay_lock_accept),
                    };
                } else if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    if !self.retry_trade(&mut tr, now_ms, mgr, sender_id, "Hết thời gian chờ khóa GD")
                    {
                        return;
                    }
                }
            }
            TradeSessionPhase::WaitAcceptDelay { until } => {
                if now_ms >= until {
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
                        &rid,
                        AccountCommand::SendTrade {
                            action: 7,
                            player_id: -1,
                            index: -1,
                            num: -1,
                        },
                    );
                    tr.phase = TradeSessionPhase::WaitClose { since: now_ms };
                }
            }
            TradeSessionPhase::WaitClose { since } => {
                if matches!(sender_ev, Some(TradeEvent::Closed)) {
                    tr.sender_closed = true;
                }
                if matches!(recv_ev, Some(TradeEvent::Closed)) {
                    tr.receiver_closed = true;
                }
                if tr.sender_closed && tr.receiver_closed {
                    tr.turns_done += 1;
                    tr.retries = 0;
                    let total_turns = tr.turn_plan.len() as u64;
                    if let Some(j) = self.jobs.get_mut(&rid) {
                        j.trade_turn = tr.turns_done;
                        j.trade_target = total_turns;
                        j.detail = format!("Đang GD ({}/{total_turns} lượt)", tr.turns_done);
                    }
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "[Tạo Acc Treo] GD xong lượt {}/{total_turns} ({sender_id} -> {rid}).",
                            tr.turns_done
                        ),
                    );
                    if tr.turns_done >= total_turns {
                        self.promote_to_step3(now_ms, &rid, mgr);
                        return;
                    }
                    tr.phase = TradeSessionPhase::CooldownNextTrade {
                        until: now_ms.saturating_add(delay_between),
                    };
                } else if now_ms.saturating_sub(since) >= TRADE_STEP_TIMEOUT_MS {
                    if !self.retry_trade(&mut tr, now_ms, mgr, sender_id, "Hết thời gian chờ đóng GD")
                    {
                        return;
                    }
                }
            }
            TradeSessionPhase::CooldownNextTrade { until } => {
                if now_ms >= until && now_ms >= tr.next_invite_allowed_ms {
                    tr.phase = TradeSessionPhase::SendInvite;
                }
            }
        }

        self.active_trade = Some(tr);
    }

    fn cancel_trade_pair(&self, mgr: &AccountManager, sender_id: &str, receiver_id: &str) {
        for id in [sender_id, receiver_id] {
            mgr.send(
                id,
                AccountCommand::SendTrade {
                    action: 3,
                    player_id: -1,
                    index: -1,
                    num: -1,
                },
            );
        }
    }

    fn retry_trade(
        &mut self,
        tr: &mut ActiveBootstrapTrade,
        now_ms: u64,
        mgr: &AccountManager,
        sender_id: &str,
        reason: &str,
    ) -> bool {
        self.cancel_trade_pair(mgr, sender_id, &tr.receiver_id);
        tr.retries += 1;
        if tr.retries > 3 {
            if let Some(j) = self.jobs.get_mut(&tr.receiver_id) {
                j.phase = AccountPhase::Failed;
                j.detail = format!("{reason} (quá 3 lần thử)");
            }
            self.push_log(
                LogLevel::Error,
                format!("[{}] Bỏ qua GD: {reason}", tr.receiver_id),
            );
            return false;
        }
        self.push_log(
            LogLevel::Warn,
            format!("[{}] {reason} — thử lại lần {}/3.", tr.receiver_id, tr.retries),
        );
        tr.phase = TradeSessionPhase::CooldownNextTrade {
            until: now_ms.saturating_add(1_500),
        };
        true
    }

    fn promote_to_step3(&mut self, _now_ms: u64, acc_id: &str, _mgr: &AccountManager) {
        if let Some(j) = self.jobs.get_mut(acc_id) {
            j.phase = AccountPhase::Step3TravelToKame {
                travel: TravelDriver::default(),
            };
            j.detail = "Bước 3: Đang bay sang Đảo Kamê để đổi vé Zeno".into();
        }
        self.push_log(
            LogLevel::Info,
            format!("[{acc_id}] Nhận đồ xong -> bay Đảo Kamê đổi hết vé Zeno."),
        );
    }

    pub fn snapshot(
        &self,
        mgr: &AccountManager,
        trade_cfg: &TradeQueueConfig,
    ) -> AccBootstrapSnapshot {
        let sender_id = self
            .sender_id
            .clone()
            .or_else(|| trade_cfg.distribute.sender_id.clone());
        let sender_map_zone = sender_id
            .as_deref()
            .and_then(|id| mgr.snapshot(id))
            .map_or_else(|| "--".to_string(), |s| s.map_zone_label());

        let accounts: Vec<BootstrapAccountRow> = self
            .config
            .account_ids
            .iter()
            .map(|id| {
                let snap = mgr.snapshot(id);
                let job = self.jobs.get(id);
                let step = job.map_or(BootstrapStep::Pending, |j| phase_to_step(&j.phase));
                BootstrapAccountRow {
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
                    step,
                    step_label: step_label(step).to_string(),
                    detail: job
                        .map(|j| j.detail.clone())
                        .unwrap_or_else(|| "Sẵn sàng".to_string()),
                    has_capsule: snap
                        .as_ref()
                        .is_some_and(|s| s.bag.find_first_slot(ITEM_ID_CAPSULE_VIP).is_some()),
                    zeno_tickets: snap
                        .as_ref()
                        .map_or(0, |s| s.bag.count_item(self.config.zeno_ticket_id)),
                    trade_turn: job.map_or(0, |j| j.trade_turn),
                    trade_target: job.map_or(0, |j| j.trade_target),
                }
            })
            .collect();

        let total_count = accounts.len();
        let completed_count = accounts
            .iter()
            .filter(|a| a.step == BootstrapStep::Completed)
            .count();
        let failed_count = accounts
            .iter()
            .filter(|a| a.step == BootstrapStep::Failed)
            .count();

        AccBootstrapSnapshot {
            config: self.config.clone(),
            running: self.running,
            status: self.status.clone(),
            sender_id,
            sender_map_zone,
            active_trade_account: self.active_trade.as_ref().map(|t| t.receiver_id.clone()),
            completed_count,
            failed_count,
            total_count,
            accounts,
            logs: self.logs.iter().cloned().collect(),
        }
    }
}

fn reset_flags(tr: &mut ActiveBootstrapTrade) {
    tr.sender_locked = false;
    tr.receiver_locked = false;
    tr.sender_saw_partner_lock = false;
    tr.receiver_saw_partner_lock = false;
    tr.sender_saw_open = false;
    tr.receiver_saw_open = false;
    tr.sender_closed = false;
    tr.receiver_closed = false;
}

fn handle_trade_cooldown(
    tr: &mut ActiveBootstrapTrade,
    now_ms: u64,
    account_id: &str,
    text: &str,
    logs: &mut VecDeque<LogEntry>,
) -> bool {
    let low = text.to_lowercase();
    if low.contains("vui lòng chờ") || (low.contains("chờ ") && low.contains("giây")) {
        let secs = extract_first_positive_u64(text, 5).clamp(1, 60);
        tr.next_invite_allowed_ms = tr
            .next_invite_allowed_ms
            .max(now_ms.saturating_add(secs * 1000 + 250));
        if logs.len() >= MAX_BOOTSTRAP_LOGS {
            logs.pop_front();
        }
        logs.push_back(LogEntry::now(
            LogLevel::Warn,
            format!("[{account_id}] Chờ cooldown {secs}s: {text}"),
        ));
        tr.phase = TradeSessionPhase::CooldownNextTrade {
            until: tr.next_invite_allowed_ms,
        };
        return true;
    }
    false
}

fn phase_to_step(phase: &AccountPhase) -> BootstrapStep {
    match phase {
        AccountPhase::WaitStopAuto { .. } => BootstrapStep::Pending,
        AccountPhase::Step1ExitHouse { .. } => BootstrapStep::Step1ExitHouse,
        AccountPhase::Step1OpenShopNpc { .. }
        | AccountPhase::Step1WaitNpcMenu { .. }
        | AccountPhase::Step1WaitShop { .. }
        | AccountPhase::Step1WaitCapsuleBuy { .. } => BootstrapStep::Step1BuyCapsule,
        AccountPhase::Step2TravelToSender { .. } => BootstrapStep::Step2TravelTrade,
        AccountPhase::Step2WaitQueue => BootstrapStep::Step2WaitQueue,
        AccountPhase::Step2Trading => BootstrapStep::Step2Trading,
        AccountPhase::Step3TravelToKame { .. } => BootstrapStep::Step3TravelKame,
        AccountPhase::Step3OpenKarin { .. }
        | AccountPhase::Step3WaitKarinRoot { .. }
        | AccountPhase::Step3WaitKarinChoice { .. }
        | AccountPhase::Step3WaitKarinInput { .. }
        | AccountPhase::Step3WaitKarinResult { .. } => BootstrapStep::Step3ExchangeZeno,
        AccountPhase::Completed => BootstrapStep::Completed,
        AccountPhase::Failed => BootstrapStep::Failed,
    }
}

fn step_label(step: BootstrapStep) -> &'static str {
    match step {
        BootstrapStep::Pending => "Chờ chạy",
        BootstrapStep::Step1ExitHouse => "B1 · Ra làng",
        BootstrapStep::Step1BuyCapsule => "B1 · Mua Capsule",
        BootstrapStep::Step2TravelTrade => "B2 · Bay tới GD",
        BootstrapStep::Step2WaitQueue => "B2 · Chờ lượt GD",
        BootstrapStep::Step2Trading => "B2 · Đang GD",
        BootstrapStep::Step3TravelKame => "B3 · Bay Đảo Kamê",
        BootstrapStep::Step3ExchangeZeno => "B3 · Đổi vé Zeno",
        BootstrapStep::Completed => "Hoàn tất",
        BootstrapStep::Failed => "Lỗi",
    }
}

fn normalize_bootstrap_config(cfg: &mut AccBootstrapConfig) {
    let mut seen = Vec::new();
    for id in cfg.account_ids.drain(..) {
        let trimmed = id.trim().to_string();
        if !trimmed.is_empty() && !seen.contains(&trimmed) {
            seen.push(trimmed);
        }
    }
    cfg.account_ids = seen;
    cfg.action_delay_ms = cfg.action_delay_ms.clamp(100, 10_000);
    if cfg.zeno_ticket_id <= 0 {
        cfg.zeno_ticket_id = DEFAULT_ZENO_TICKET_ID;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ConnectionStatus;
    use crate::trade_coordinator::{DistributeTradeConfig, TradeItemRule};
    use nro_autos::ToolSettings;
    use nro_protocol::{
        BagItem, CapsuleDestination, ClientInputPacket, MapWaypointEntry, NpcEntry, NpcMenuPacket,
        ShopItem, ShopPacket, ShopTab,
    };

    fn item(slot: usize, id: i16, qty: i32) -> Option<BagItem> {
        Some(BagItem {
            index_ui: slot,
            template_id: id,
            quantity: qty,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })
    }

    fn online_acc(
        id: &str,
        char_id: i32,
        map_id: u8,
        map_name: &str,
        zone_id: i8,
        slots: Vec<Option<BagItem>>,
    ) -> AccountSnapshot {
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
        s.map_id = map_id;
        s.map_name = map_name.into();
        s.zone_id = zone_id;
        s.x = 120;
        s.y = 336;
        s.bag.set_full_bag(slots);
        s
    }

    #[test]
    fn house_and_village_routes_match_all_three_planets() {
        assert_eq!(house_exit_route(21), Some((0, 7)));
        assert_eq!(house_exit_route(22), Some((7, 8)));
        assert_eq!(house_exit_route(23), Some((14, 9)));
        assert_eq!(house_exit_route(5), None);
        assert_eq!(village_shop_npc(0), Some(7));
        assert_eq!(village_shop_npc(7), Some(8));
        assert_eq!(village_shop_npc(14), Some(9));
    }

    #[tokio::test]
    async fn full_bootstrap_flow_house_buy_capsule_trade_and_single_zeno_exchange() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);

        // Acc gửi đứng tại Làng Moori K5 có sẵn 1000 vé Zeno (1583) để phát cho 2 acc mới
        let (tx_sender, mut rx_sender) = mgr.insert_mock_account(online_acc(
            "acc_sender",
            100,
            7,
            "Làng Moori",
            5,
            vec![item(0, 1583, 1000)],
        ));

        // Acc mới 1: ở Nhà Gôhan (21), chưa có Capsule 194
        let mut acc1 = online_acc("new_01", 201, 21, "Nhà Gôhan", 0, vec![]);
        acc1.waypoints = vec![MapWaypointEntry {
            min_x: 10,
            min_y: 300,
            max_x: 40,
            max_y: 336,
            is_enter: false,
            is_offline: true,
            name: "Làng Aru".into(),
        }];
        let (tx_1, mut rx_1) = mgr.insert_mock_account(acc1);

        // Acc mới 2: đã có sẵn Capsule 194 -> bỏ qua Bước 1 sang thẳng Bước 2
        let (tx_2, mut rx_2) = mgr.insert_mock_account(online_acc(
            "new_02",
            202,
            22,
            "Nhà Moori",
            0,
            vec![item(0, ITEM_ID_CAPSULE_VIP, 1)],
        ));

        let trade_cfg = TradeQueueConfig {
            distribute: DistributeTradeConfig {
                sender_id: Some("acc_sender".into()),
                items: vec![TradeItemRule {
                    item_id: 1583,
                    keep_qty: 0,
                    qty_per_trade: 500,
                    trade_count: 1,
                }],
                delay_between_trades_ms: 200,
                delay_lock_accept_ms: 50,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut coord = AccBootstrapCoordinator::new(AccBootstrapConfig {
            account_ids: vec!["new_01".into(), "new_02".into()],
            post_auto: AutoKind::AutoFarmQuai,
            action_delay_ms: 100,
            zeno_ticket_id: 1583,
        });

        let mut now = 1_000u64;
        coord.start(now, &mgr, &trade_cfg).unwrap();
        assert!(coord.is_running());

        // new_01 đã gửi MoveTo + ChangeMap ra Làng Aru; new_02 đã gửi UseItemById(194)
        assert!(matches!(rx_1.try_recv().unwrap(), AccountCommand::MoveTo { .. }));
        assert!(matches!(
            rx_1.try_recv().unwrap(),
            AccountCommand::ChangeMap { is_offline: true }
        ));
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::UseItemById(194)));

        // --- new_02 bay tới Làng Moori K5 ---
        tx_2.send_modify(|s| {
            s.capsule_seq += 1;
            s.last_capsule_maps = vec![
                CapsuleDestination {
                    map_name: "Làng Moori".into(),
                    planet_name: "Namếc".into(),
                },
                CapsuleDestination {
                    map_name: "Đảo Kamê".into(),
                    planet_name: "Trái Đất".into(),
                },
            ];
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::SelectCapsule(0)));
        tx_2.send_modify(|s| {
            s.map_id = 7;
            s.map_name = "Làng Moori".into();
            s.zone_id = 5;
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::MoveTo { .. }));
        // new_02 vào Bước 2 GD với acc_sender (ApproachDelay -> SendInvite)
        now += 350;
        coord.step(now, &mgr, &trade_cfg);
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_sender.try_recv().unwrap(),
            AccountCommand::SendTrade { action: 0, player_id: 202, .. }
        ));

        // --- new_01 tới Làng Aru (map 0) -> mở NPC Bunma (7) -> Cửa hàng (0) -> tab Đặc biệt (2) -> mua 194 ---
        tx_1.send_modify(|s| {
            s.map_id = 0;
            s.map_name = "Làng Aru".into();
            s.npcs = vec![NpcEntry {
                index: 0,
                status: 0,
                x: 200,
                y: 336,
                template_id: 7,
                avatar: 0,
            }];
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        now += 120;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_1.try_recv().unwrap(), AccountCommand::OpenNpcMenu(7)));
        tx_1.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = Some(NpcMenuPacket {
                npc_id: 7,
                say: "Xin chào".into(),
                options: vec!["Cửa hàng".into(), "Đóng".into()],
            });
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_1.try_recv().unwrap(),
            AccountCommand::ConfirmNpcMenu { npc_id: 7, option: 0, .. }
        ));
        tx_1.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = None;
            s.shop = Some(ShopPacket {
                shop_type: 0,
                tabs: vec![
                    ShopTab { name: "Áo Quần".into(), max_pages: None, items: vec![] },
                    ShopTab { name: "Phụ kiện".into(), max_pages: None, items: vec![] },
                    ShopTab {
                        name: "Đặc biệt".into(),
                        max_pages: None,
                        items: vec![Some(ShopItem {
                            template_id: 194,
                            item_id: None,
                            coin: 0,
                            gold: 1000,
                            special_currency: None,
                            special_price: 0,
                            quantity: 1,
                            buy_type: 1,
                            reason: String::new(),
                            power_required: 0,
                            options: vec![],
                        })],
                    },
                ],
            });
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_1.try_recv().unwrap(),
            AccountCommand::BuyShopItem { buy_type: 1, item_id: 194, quantity: 1 }
        ));

        // Server trả về túi đã có Capsule 194 -> new_01 sang Bước 2 bay sang Làng Moori K5
        tx_1.send_modify(|s| {
            s.bag.set_full_bag(vec![item(0, 194, 1)]);
        });
        now += 50;
        coord.step(now, &mgr, &trade_cfg);
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_1.try_recv().unwrap(), AccountCommand::UseItemById(194)));

        // --- Hoàn tất lượt GD cho new_02 ---
        tx_2.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::Invite { player_id: 100 });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_2.try_recv().unwrap(),
            AccountCommand::SendTrade { action: 1, player_id: 100, .. }
        ));
        tx_sender.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::Opened { player_id: 202 });
        });
        tx_2.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::Opened { player_id: 100 });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_sender.try_recv().unwrap(),
            AccountCommand::SendTrade { action: 2, index: 0, num: 500, .. }
        ));
        now += 60;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_sender.try_recv().unwrap(), AccountCommand::SendTrade { action: 5, .. }));
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::SendTrade { action: 5, .. }));
        tx_sender.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::PartnerLocked);
        });
        tx_2.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::PartnerLocked);
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        now += 60;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_sender.try_recv().unwrap(), AccountCommand::SendTrade { action: 7, .. }));
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::SendTrade { action: 7, .. }));
        tx_sender.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::Closed);
            s.bag.update_quantity(0, 500);
        });
        tx_2.send_modify(|s| {
            s.trade_event_seq += 1;
            s.last_trade_event = Some(TradeEvent::Closed);
            s.bag.set_full_bag(vec![item(0, 194, 1), item(1, 1583, 500)]);
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);

        // --- new_02 ngay lập tức bước vào Bước 3 (bay Đảo Kamê & đổi toàn bộ 500 vé Zeno trong 1 lần) ---
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::UseItemById(194)));
        tx_2.send_modify(|s| {
            s.capsule_seq += 1;
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::SelectCapsule(1)));
        tx_2.send_modify(|s| {
            s.map_id = 5;
            s.map_name = "Đảo Kamê".into();
            s.npcs = vec![NpcEntry {
                index: 0,
                status: 0,
                x: 300,
                y: 336,
                template_id: 18,
                avatar: 0,
            }];
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        now += 120;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(rx_2.try_recv().unwrap(), AccountCommand::OpenNpcMenu(18)));
        tx_2.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = Some(NpcMenuPacket {
                npc_id: 18,
                say: "Thần Mèo".into(),
                options: vec!["Nói chuyện".into(), "Đổi tiên phù".into()],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_2.try_recv().unwrap(),
            AccountCommand::ConfirmNpcMenu { npc_id: 18, option: 1, .. }
        ));
        // Kiểm tra bỏ qua duplicate root menu rồi xử lý submenu
        tx_2.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = Some(NpcMenuPacket {
                npc_id: 18,
                say: "Chọn".into(),
                options: vec!["Tiên Phù Zeno".into()],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_2.try_recv().unwrap(),
            AccountCommand::ConfirmNpcMenu { npc_id: 18, option: 0, .. }
        ));
        tx_2.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = None;
            s.client_input = Some(ClientInputPacket {
                title: "Nhập số lượng".into(),
                field_names: vec!["Số lượng".into()],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        let cmd = rx_2.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AccountCommand::SubmitClientInput { ref values, .. } if values == &vec!["500".to_string()]
        ));
        tx_2.send_modify(|s| {
            s.bag_seq += 1;
            s.bag.update_quantity(1, 0);
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx_2.try_recv().unwrap(),
            AccountCommand::StartAuto(AutoKind::AutoFarmQuai)
        ));
        let snap = coord.snapshot(&mgr, &trade_cfg);
        assert_eq!(snap.accounts[1].step, BootstrapStep::Completed);
        assert!(coord.is_running()); // new_01 vẫn đang chạy
    }

    #[tokio::test]
    async fn capsule_buy_handles_quantity_input_form_and_skips_when_already_owned() {
        let store = crate::config_store::AppConfigStore {
            config_dir: std::path::PathBuf::new(),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        let mut mgr = AccountManager::from_store(&store);
        mgr.insert_mock_account(online_acc(
            "acc_sender",
            100,
            7,
            "Làng Moori",
            5,
            vec![item(0, 1583, 100)],
        ));
        let mut acc = online_acc("new_03", 203, 7, "Làng Mori", 0, vec![]);
        acc.npcs = vec![NpcEntry {
            index: 0,
            status: 0,
            x: 150,
            y: 336,
            template_id: 8,
            avatar: 0,
        }];
        let (tx, mut rx) = mgr.insert_mock_account(acc);

        let trade_cfg = TradeQueueConfig {
            distribute: DistributeTradeConfig {
                sender_id: Some("acc_sender".into()),
                items: vec![TradeItemRule {
                    item_id: 1583,
                    keep_qty: 0,
                    qty_per_trade: 50,
                    trade_count: 1,
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut coord = AccBootstrapCoordinator::new(AccBootstrapConfig {
            account_ids: vec!["new_03".into()],
            post_auto: AutoKind::None,
            action_delay_ms: 100,
            zeno_ticket_id: 1583,
        });
        let mut now = 1_000u64;
        coord.start(now, &mgr, &trade_cfg).unwrap();
        assert!(matches!(rx.try_recv().unwrap(), AccountCommand::OpenNpcMenu(8)));
        tx.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = Some(NpcMenuPacket {
                npc_id: 8,
                say: "Dende".into(),
                options: vec!["Cửa hàng".into()],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx.try_recv().unwrap(),
            AccountCommand::ConfirmNpcMenu { npc_id: 8, option: 0, .. }
        ));
        tx.send_modify(|s| {
            s.interaction_revision += 1;
            s.npc_menu = None;
            s.shop = Some(ShopPacket {
                shop_type: 0,
                tabs: vec![
                    ShopTab { name: "Áo".into(), max_pages: None, items: vec![] },
                    ShopTab { name: "Quần".into(), max_pages: None, items: vec![] },
                    ShopTab {
                        name: "Đặc biệt".into(),
                        max_pages: None,
                        items: vec![Some(ShopItem {
                            template_id: 194,
                            item_id: None,
                            coin: 0,
                            gold: 1000,
                            special_currency: None,
                            special_price: 0,
                            quantity: 1,
                            buy_type: 1,
                            reason: String::new(),
                            power_required: 0,
                            options: vec![],
                        })],
                    },
                ],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx.try_recv().unwrap(),
            AccountCommand::BuyShopItem { buy_type: 1, item_id: 194, quantity: 1 }
        ));
        tx.send_modify(|s| {
            s.interaction_revision += 1;
            s.shop = None;
            s.client_input = Some(ClientInputPacket {
                title: "Mua Capsule".into(),
                field_names: vec!["Số lượng".into()],
            });
        });
        now += 20;
        coord.step(now, &mgr, &trade_cfg);
        assert!(matches!(
            rx.try_recv().unwrap(),
            AccountCommand::SubmitClientInput { ref values, .. } if values == &vec!["1".to_string()]
        ));
    }
}
