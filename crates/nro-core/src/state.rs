//! Trạng thái thời gian thực của từng tài khoản (`AccountSnapshot`) & bộ đếm hành trang `1581`/`459`.

use std::collections::VecDeque;

use chrono::{DateTime, Local};
use nro_autos::{
    AutoRunStatus, DragonWishCompleted, FarmQuaiTelemetry, RongThanTelemetry, SanBossTelemetry,
    ToolSettings, TrichXuatTelemetry,
};
use nro_protocol::{
    ActiveItemTime, BagItem, CapsuleDestination, ClientInputPacket, MapCharEntry, MapItemEntry,
    MapMobEntry, MapWaypointEntry, NpcEntry, NpcMenuPacket, ShopPacket, SkillInfo, TopBossEntry,
    TradeEvent, ZoneInfo, ITEM_ID_PHIEU_GIAM_GIA, ITEM_ID_RUONG_HONG_NGOC,
};
use serde::{Deserialize, Serialize};

pub const MAX_LOGS_PER_ACCOUNT: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ConnectionStatus {
    #[default]
    Offline,
    Connecting,
    LoggingIn,
    Online,
    Reconnecting {
        attempt: u32,
        max: u32,
    },
    ReconnectWaiting {
        remaining_secs: u64,
    },
    DragonWaiting {
        remaining_secs: u64,
        login_in_secs: u64,
    },
    Error(String),
}

impl ConnectionStatus {
    pub fn is_online(&self) -> bool {
        matches!(self, ConnectionStatus::Online)
    }

    pub fn label(&self) -> String {
        match self {
            ConnectionStatus::Offline => "Chưa kết nối".to_string(),
            ConnectionStatus::Connecting => "Đang kết nối...".to_string(),
            ConnectionStatus::LoggingIn => "Đang đăng nhập...".to_string(),
            ConnectionStatus::Online => "Online".to_string(),
            ConnectionStatus::Reconnecting { attempt, max } => {
                format!("Reconnect ({attempt}/{max})")
            }
            ConnectionStatus::ReconnectWaiting { remaining_secs } => {
                format!(
                    "Đợi reconnect {:02}:{:02}",
                    remaining_secs / 60,
                    remaining_secs % 60
                )
            }
            ConnectionStatus::DragonWaiting {
                remaining_secs,
                login_in_secs,
            } => {
                format!(
                    "Chờ Rồng {:02}:{:02} (login {:02}:{:02})",
                    remaining_secs / 60,
                    remaining_secs % 60,
                    login_in_secs / 60,
                    login_in_secs % 60
                )
            }
            ConnectionStatus::Error(msg) => format!("Lỗi: {msg}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Server,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub time: String,
    pub level: LogLevel,
    pub message: String,
}

impl LogEntry {
    pub fn now(level: LogLevel, message: impl Into<String>) -> Self {
        let now: DateTime<Local> = Local::now();
        Self {
            time: now.format("%H:%M:%S").to_string(),
            level,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BagState {
    pub slots: Vec<Option<BagItem>>,
    pub box_slots: Vec<Option<BagItem>>,
}

impl BagState {
    pub fn set_full_bag(&mut self, slots: Vec<Option<BagItem>>) {
        self.slots = slots;
    }

    pub fn set_full_box(&mut self, slots: Vec<Option<BagItem>>) {
        self.box_slots = slots;
    }

    pub fn update_quantity(&mut self, slot: usize, quantity: i32) {
        if let Some(entry) = self.slots.get_mut(slot) {
            if quantity <= 0 {
                *entry = None;
            } else if let Some(item) = entry.as_mut() {
                item.quantity = quantity;
            }
        }
    }

    pub fn clear_slot(&mut self, slot: usize) {
        if let Some(entry) = self.slots.get_mut(slot) {
            *entry = None;
        }
    }

    /// Đếm tổng số lượng của 1 `template_id` trên toàn bộ hành trang (`arrItemBag`).
    pub fn count_item(&self, template_id: i16) -> i64 {
        self.slots
            .iter()
            .filter_map(|s| s.as_ref())
            .filter(|it| it.template_id == template_id && it.quantity > 0)
            .map(|it| it.quantity as i64)
            .sum()
    }

    /// Số lượng Rương Hồng Ngọc (`ID: 1581`) đang có trong hành trang.
    pub fn ruong_hong_ngoc_count(&self) -> i64 {
        self.count_item(ITEM_ID_RUONG_HONG_NGOC)
    }

    /// Số lượng Phiếu Giảm Giá (`ID: 459`) đang có trong hành trang.
    pub fn phieu_giam_gia_count(&self) -> i64 {
        self.count_item(ITEM_ID_PHIEU_GIAM_GIA)
    }

    pub fn used_slots(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub fn total_slots(&self) -> usize {
        self.slots.len()
    }

    pub fn find_first_slot(&self, template_id: i16) -> Option<usize> {
        self.slots.iter().enumerate().find_map(|(i, s)| {
            s.as_ref()
                .filter(|it| it.template_id == template_id && it.quantity > 0)
                .map(|_| i)
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TradeDeath {
    pub(crate) seq: u64,
    pub(crate) map_name: String,
    pub(crate) zone_id: i8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSnapshot {
    pub account_id: String,
    pub server: String,
    pub username: String,
    pub preset_name: String,

    pub connection: ConnectionStatus,
    pub char_id: i32,
    pub char_name: String,
    pub hp: i32,
    pub hp_full: i32,
    pub mp: i32,
    pub mp_full: i32,
    pub is_dead: bool,

    pub map_id: u8,
    pub map_name: String,
    pub zone_id: i8,
    pub x: i16,
    pub y: i16,
    pub npcs: Vec<NpcEntry>,
    pub npc_menu: Option<NpcMenuPacket>,
    pub client_input: Option<ClientInputPacket>,
    pub shop: Option<ShopPacket>,
    pub interaction_revision: u64,
    pub bulk_buy_enabled: bool,
    pub focused_npc: Option<i16>,

    pub xu: i64,
    pub luong: i32,
    pub luong_khoa: i32,

    pub bag: BagState,
    pub auto_status: AutoRunStatus,
    #[serde(skip)]
    pub auto_restart_generation: u64,
    #[serde(skip)]
    pub auto_restart_record: Option<nro_autos::AutoKind>,
    #[serde(default)]
    pub gender: i8,
    #[serde(default)]
    pub owned_skill_ids: Vec<i16>,
    #[serde(default)]
    pub skills: Vec<SkillInfo>,
    #[serde(default)]
    pub boss_list_normal: Vec<TopBossEntry>,
    #[serde(default)]
    pub boss_list_vip: Vec<TopBossEntry>,
    #[serde(default)]
    pub san_boss_stats: SanBossTelemetry,
    #[serde(default)]
    pub trich_xuat_stats: TrichXuatTelemetry,
    #[serde(default)]
    pub farm_quai_stats: FarmQuaiTelemetry,
    #[serde(default)]
    pub rong_than_stats: RongThanTelemetry,
    #[serde(skip)]
    pub map_chars: Vec<MapCharEntry>,
    #[serde(skip)]
    pub mobs: Vec<MapMobEntry>,
    #[serde(skip)]
    pub waypoints: Vec<MapWaypointEntry>,
    #[serde(skip)]
    pub item_maps: Vec<MapItemEntry>,
    #[serde(default)]
    pub active_item_times: Vec<ActiveItemTime>,
    #[serde(default)]
    pub travel_retry_available: bool,
    #[serde(default)]
    pub auto_restart_remaining_secs: Option<u64>,
    #[serde(default)]
    pub auto_restart_attempts: u8,
    #[serde(default)]
    pub auto_disconnect_remaining_secs: Option<u64>,
    #[serde(default)]
    pub auto_disconnect_at_label: String,
    pub last_server_info: String,
    pub logs: VecDeque<LogEntry>,
    pub settings: ToolSettings,
    #[serde(skip)]
    pub(crate) coupon_refill_retry_at: u64,
    #[serde(skip)]
    pub(crate) auto_recovery: crate::auto_recovery::AutoRecovery,
    #[serde(skip)]
    pub(crate) death_recovery: crate::death_recovery::DeathRecovery,
    #[serde(skip)]
    pub(crate) death_seq: u64,
    #[serde(skip)]
    pub(crate) recent_deaths: VecDeque<TradeDeath>,
    #[serde(skip)]
    pub(crate) trade_map_seq: u64,
    #[serde(skip)]
    pub(crate) zone_list_seq: u64,
    #[serde(skip)]
    pub(crate) last_zone_list: Option<Vec<ZoneInfo>>,
    #[serde(skip)]
    pub trade_event_seq: u64,
    #[serde(skip)]
    pub last_trade_event: Option<TradeEvent>,
    #[serde(skip)]
    pub info_seq: u64,
    #[serde(skip)]
    pub capsule_seq: u64,
    #[serde(skip)]
    pub last_capsule_maps: Vec<CapsuleDestination>,
    #[serde(skip)]
    pub bag_seq: u64,
    #[serde(skip)]
    pub(crate) pending_dragon_sleep_secs: Option<u64>,
    #[serde(skip)]
    pub(crate) pending_dragon_cooldown_secs: Option<u64>,
    #[serde(skip)]
    pub(crate) pending_dragon_wish: Option<DragonWishCompleted>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoRestartPolicy {
    Resume,
    Review,
}

pub fn restart_policy(settings: &ToolSettings, kind: nro_autos::AutoKind) -> AutoRestartPolicy {
    // Only automatic combat with no configured timer items or discard can safely
    // start a fresh runner; other runners can repeat spending or reset quotas.
    if kind == nro_autos::AutoKind::AutoFarmQuai
        && !settings.auto_farm_quai.item_auto_enabled
        && !settings.auto_discard.enabled
    {
        AutoRestartPolicy::Resume
    } else {
        AutoRestartPolicy::Review
    }
}

impl AccountSnapshot {
    pub fn new(
        account_id: String,
        server: String,
        username: String,
        preset_name: String,
        settings: ToolSettings,
    ) -> Self {
        Self {
            account_id,
            server,
            username,
            preset_name,
            connection: ConnectionStatus::Offline,
            char_id: 0,
            char_name: String::new(),
            hp: 0,
            hp_full: 0,
            mp: 0,
            mp_full: 0,
            is_dead: false,
            map_id: 0,
            map_name: String::new(),
            zone_id: -1,
            x: 0,
            y: 0,
            npcs: Vec::new(),
            npc_menu: None,
            client_input: None,
            shop: None,
            interaction_revision: 0,
            bulk_buy_enabled: false,
            focused_npc: None,
            xu: 0,
            luong: 0,
            luong_khoa: 0,
            bag: BagState::default(),
            auto_status: AutoRunStatus::Idle,
            auto_restart_generation: 0,
            auto_restart_record: None,
            gender: 0,
            owned_skill_ids: Vec::new(),
            skills: Vec::new(),
            boss_list_normal: Vec::new(),
            boss_list_vip: Vec::new(),
            san_boss_stats: SanBossTelemetry::default(),
            trich_xuat_stats: TrichXuatTelemetry::default(),
            farm_quai_stats: FarmQuaiTelemetry::default(),
            rong_than_stats: RongThanTelemetry::default(),
            map_chars: Vec::new(),
            mobs: Vec::new(),
            waypoints: Vec::new(),
            item_maps: Vec::new(),
            active_item_times: Vec::new(),
            travel_retry_available: false,
            auto_restart_remaining_secs: None,
            auto_restart_attempts: 0,
            auto_disconnect_remaining_secs: None,
            auto_disconnect_at_label: String::new(),
            last_server_info: String::new(),
            logs: VecDeque::with_capacity(MAX_LOGS_PER_ACCOUNT),
            settings,
            death_recovery: Default::default(),
            auto_recovery: Default::default(),
            coupon_refill_retry_at: 0,
            death_seq: 0,
            recent_deaths: VecDeque::new(),
            trade_map_seq: 0,
            zone_list_seq: 0,
            last_zone_list: None,
            trade_event_seq: 0,
            last_trade_event: None,
            info_seq: 0,
            capsule_seq: 0,
            last_capsule_maps: Vec::new(),
            bag_seq: 0,
            pending_dragon_sleep_secs: None,
            pending_dragon_cooldown_secs: None,
            pending_dragon_wish: None,
        }
    }

    pub(crate) fn set_dead(&mut self, is_dead: bool) {
        if is_dead && !self.is_dead {
            self.death_seq = self.death_seq.saturating_add(1);
            if self.recent_deaths.len() >= 16 {
                self.recent_deaths.pop_front();
            }
            self.recent_deaths.push_back(TradeDeath {
                seq: self.death_seq,
                map_name: self.map_name.clone(),
                zone_id: self.zone_id,
            });
        }
        self.is_dead = is_dead;
    }

    pub fn restart_policy(&self, kind: nro_autos::AutoKind) -> AutoRestartPolicy {
        restart_policy(&self.settings, kind)
    }

    pub fn active_auto_kind(&self) -> nro_autos::AutoKind {
        match self.auto_status {
            AutoRunStatus::Running { kind, .. } | AutoRunStatus::Paused { kind, .. } => kind,
            _ => nro_autos::AutoKind::None,
        }
    }

    pub fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        if self.logs.len() >= MAX_LOGS_PER_ACCOUNT {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry::now(level, message));
    }

    pub fn display_name(&self) -> &str {
        if !self.char_name.is_empty() {
            &self.char_name
        } else {
            &self.account_id
        }
    }

    pub fn map_zone_label(&self) -> String {
        if !self.connection.is_online() {
            return "--".to_string();
        }
        if self.map_name.is_empty() {
            format!("M{} K{}", self.map_id, self.zone_id)
        } else {
            format!("{} (M{} K{})", self.map_name, self.map_id, self.zone_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn bag_counts_1581_and_459_across_multiple_slots_and_updates() {
        let mut bag = BagState::default();
        bag.set_full_bag(vec![
            item(0, 1581, 99),
            item(1, 459, 12),
            None,
            item(3, 1581, 45),
            item(4, 194, 1),
            item(5, 459, 8),
        ]);

        assert_eq!(bag.ruong_hong_ngoc_count(), 144);
        assert_eq!(bag.phieu_giam_gia_count(), 20);
        assert_eq!(bag.used_slots(), 5);
        assert_eq!(bag.total_slots(), 6);

        // Giảm số lượng ô 0 xuống 50
        bag.update_quantity(0, 50);
        assert_eq!(bag.ruong_hong_ngoc_count(), 95);

        // Dùng hết ô 1 (quantity = 0 -> xóa ô)
        bag.update_quantity(1, 0);
        assert_eq!(bag.phieu_giam_gia_count(), 8);
        assert_eq!(bag.used_slots(), 4);

        // Rơi ô 3 (-18)
        bag.clear_slot(3);
        assert_eq!(bag.ruong_hong_ngoc_count(), 50);
        assert_eq!(bag.used_slots(), 3);
    }
}
