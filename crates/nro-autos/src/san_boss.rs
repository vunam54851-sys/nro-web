//! State machine Auto Săn Boss (đối chiếu `DecompiledSource/Game1.Mod/AutoSanBoss.cs`).
//! Hỗ trợ 2 danh sách boss riêng biệt cho máy dò thường (1296) và máy dò VIP (1728),
//! chọn skill thủ công hoặc tự động, ăn đậu, nhặt đồ có xác minh, tàn sát người,
//! tự về nhà khi hết boss, phát hiện kẹt để `AutoRecovery` reconnect.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use nro_protocol::{
    build_attack_players, build_capsule_select, build_char_move, build_confirm_menu,
    build_magic_tree, build_pick_item, build_request_change_zone, build_select_skill,
    build_send_thach_dau, build_send_top, build_use_item, is_pean_item_id, BagItem,
    CapsuleDestination, ItemActionRequest, MapCharEntry, MapItemEntry, Message, NpcMenuPacket,
    NpcSayPacket, SkillInfo, TopBossEntry, TopListPacket, ITEM_ID_BOSS_DETECTOR_NORMAL,
    ITEM_ID_BOSS_DETECTOR_VIP, ITEM_ID_CAPSULE_NORMAL, ITEM_ID_CAPSULE_VIP,
    ITEM_ID_RUONG_HONG_NGOC,
};

use crate::{
    automation::{normalized, stopped, AutoContext, AutoEvent},
    boss_sync::BossSyncBus,
    trich_xuat::strip_color_tags,
    xmap::{pick_capsule_packet, XmapNavigator},
    AutoKind, AutoRunStatus, AutoSanBossConfig, AutoTickOutput, BossQueueEntry, SanBossTelemetry,
};

pub const BOSS_SPAWN_IMMUNITY_MS: u64 = 15_000;
pub const BOSS_TELEPORT_LEAD_MS: u64 = 1_000;
pub const PHAP_TAC_ITEM_START: i16 = 1802;
pub const PHAP_TAC_ITEM_END: i16 = 1819;
pub const PHAP_TAC_TOTAL_TYPES: usize = 18;
pub const PHAP_TAC_MAP_ID: u8 = 20;
pub const PHAP_TAC_NPC_ID: i16 = 15;
pub const PHAP_TAC_MENU_OPEN_INDEX: i8 = 0;
pub const PHAP_TAC_MENU_CONFIRM_INDEX: i8 = 0;
const PHAP_TAC_TRAVEL_TIMEOUT_MS: u64 = 45_000;
const PHAP_TAC_NPC_LOAD_TIMEOUT_MS: u64 = 5_000;
const PHAP_TAC_MENU_TIMEOUT_MS: u64 = 3_000;
const PHAP_TAC_CONFIRM_TIMEOUT_MS: u64 = 3_000;
const PHAP_TAC_CONFIRM_SETTLE_MS: u64 = 350;
const PHAP_TAC_DISCARD_TIMEOUT_MS: u64 = 2_500;
const PHAP_TAC_DISCARD_PACING_MS: u64 = 250;
const PHAP_TAC_RUBY_PACING_MS: u64 = 50;
const PHAP_TAC_RUBY_ACK_TIMEOUT_MS: u64 = 1_500;
const PHAP_TAC_RETRY_COOLDOWN_MS: u64 = 30_000;
const PHAP_TAC_MAX_RETRIES: u8 = 3;
const PHAP_TAC_MAX_RUBY_ROUNDS: u8 = 3;
const WAIT_BOSS_LIST_TIMEOUT_MS: u64 = 3000;
const WAIT_ARRIVE_TIMEOUT_MS: u64 = 4500;
const FIGHT_NO_DAMAGE_EXTRA_MS: u64 = 8000;
const MAX_BOSS_DAMAGE_TIMEOUT_SEC: i32 = 999_999;
const PRE_PK_WAIT_TIMEOUT_MS: u64 = 22_000;
const LOOT_DROP_GRACE_MS: u64 = 500;
const LOOT_MOVE_SETTLE_MS: u64 = 70;
const LOOT_ACK_TIMEOUT_MS: u64 = 400;
const LOOT_FINAL_VERIFY_MS: u64 = 250;
const LOOT_TOTAL_TIMEOUT_MS: u64 = 15_000;
const MAX_PICK_ATTEMPTS: u8 = 8;
const COMBAT_PICK_RANGE: i32 = 40;
const COMBAT_PICK_ITEM_RETRY_MS: u64 = 250;
const MAX_COMBAT_PICK_ATTEMPTS: u8 = 4;
const COMBAT_PICK_BURST_CAP: usize = 3;
const SKIP_BOSS_COOLDOWN_MS: u64 = 45_000;
const ARRIVE_SKIP_COOLDOWN_MS: u64 = 15_000;
const MAX_CAPSULE_RETRIES: u8 = 3;
const MAX_SCAN_RETRIES: u8 = 3;
const MAX_STUCK_SCAN_CYCLES: u8 = 3;
const EAT_PEAN_COOLDOWN_MS: u64 = 500;
const HARVEST_PEA_COOLDOWN_MS: u64 = 3000;
const FAST_ATTACK_PACING_MS: u64 = 50;
const FAST_MOVE_PACING_MS: u64 = 60;
const FAST_DETECTOR_SWITCH_PACING_MS: u64 = 50;
const FAST_SKILL_COOLDOWN_BUFFER_MS: u64 = 5;
const CLASSIC_ATTACK_PACING_MS: u64 = 120;
const CLASSIC_MOVE_PACING_MS: u64 = 150;
const CLASSIC_DETECTOR_SWITCH_PACING_MS: u64 = 350;
const CLASSIC_SKILL_COOLDOWN_BUFFER_MS: u64 = 25;
const STAY_IN_MAP_FOR_UPCOMING_BOSS_MS: u64 = 15_000;
const RANGED_NO_DAMAGE_FALLBACK_MS: u64 = 1_000;
const SYNC_ALIVE_TTL_MS: u64 = 25_000;
const SYNC_DEAD_TTL_MS: u64 = 12_000;
const SCOUT_FRESH_SKIP_MS: u64 = 15_000;
const SCOUT_REPORTED_COOLDOWN_MS: u64 = 20_000;
const ZONE_CHANGE_COOLDOWN_MS: u64 = 10_200;
const SYNC_POLL_INTERVAL_MS: u64 = 150;
const SYNC_REPUBLISH_INTERVAL_MS: u64 = 1_000;
const SYNC_JUMP_TIMEOUT_MS: u64 = 2_200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SanBossState {
    ScanBoss,
    WaitBossList,
    WaitArriveBoss,
    FightBoss,
    LootItems,
    DelayNextBoss,
    GoHomeCapsule,
    WaitCapsuleHome,
    WaitAtHome,
    PhapTacDiscardExcess,
    PhapTacTravel,
    PhapTacOpenNpc,
    PhapTacWaitMenu,
    PhapTacWaitConfirmResult,
    PhapTacUseRubyBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhapTacMenuStep {
    WaitRootMenu,
    WaitConfirmMenu,
}

#[derive(Debug, Clone)]
struct PendingPhapTacDiscard {
    slot: usize,
    template_id: i16,
    quantity: i32,
    since: u64,
    confirmed: bool,
}

#[derive(Debug, Clone)]
struct TrackedBoss {
    name: String,
    is_vip: bool,
    ready_at_ms: u64,
    announced_at_ms: Option<u64>,
    alive: bool,
    info: String,
}

#[derive(Debug, Clone)]
pub struct SanBossRunner {
    kind: AutoKind,
    cfg: AutoSanBossConfig,
    state: SanBossState,
    state_entered_at: u64,
    next_scan_ready_at: u64,
    killed_count: u32,
    ks_count: u32,
    skipped_count: u32,
    picked_item_count: u32,
    noel_loot_paused_at: Option<u64>,
    skip_cooldown_until: HashMap<String, u64>,
    tracked_bosses: HashMap<String, TrackedBoss>,
    initial_scan_done_normal: bool,
    initial_scan_done_vip: bool,
    last_alive_normal: HashSet<String>,
    last_alive_vip: HashSet<String>,
    scan_queue: Vec<i16>,
    scan_queue_index: usize,
    scan_retry_count: u8,
    consecutive_stuck_cycles: u8,
    warned_empty_normal: bool,
    warned_empty_vip: bool,

    active_boss_name: String,
    active_boss_key: String,
    active_boss_char_id: i32,
    active_boss_initial_hp: i64,
    boss_seen_in_map: bool,
    damage_started_at: Option<u64>,
    ranged_attack_started_at: Option<u64>,
    force_close_range: bool,
    boss_was_pre_pk: bool,
    pk_unlocked_at: Option<u64>,
    early_penalty_started_at: Option<u64>,
    early_penalty_until: Option<u64>,
    boss_killed_by_me: bool,
    boss_killed_by_other: bool,
    tentative_kill_counted_as_me: bool,
    last_boss_death_at: u64,
    loot_picked_any_by_me: bool,
    loot_other_owner_rejected: bool,
    map_before_teleport: u8,
    zone_before_teleport: i8,
    has_map_changed_since_tp: bool,
    map_loaded_at: Option<u64>,

    sync_bus: Arc<BossSyncBus>,
    active_detector_item_id: Option<i16>,
    reroll_requested: bool,
    reroll_attempt_count: u32,
    total_reroll_count: u32,
    waiting_sync_zone_jump: bool,
    sync_jump_target_zone: i8,
    sync_jump_sent_at: u64,
    zone_change_ready_at: u64,
    last_sync_poll_at: u64,
    last_sync_publish_at: u64,
    reported_boss_count: u32,
    last_synced_hint: String,

    last_attack_at: u64,
    last_move_at: u64,
    last_pean_at: u64,
    last_harvest_at: u64,
    selected_skill_template: Option<i8>,
    skill_last_used_at: HashMap<i16, u64>,

    capsule_waiting_list: bool,
    capsule_retry_count: u8,

    current_pick_item_id: Option<i16>,
    pick_attempts: HashMap<i16, u8>,
    pending_ack_item: Option<(i16, u64)>,
    loot_move_settle_until: u64,
    loot_clear_verified_since: Option<u64>,
    last_pick_at: u64,
    rejected_loot_ids: HashSet<i16>,
    combat_pick_attempts: HashMap<i16, (u8, u64)>,
    combat_rejected_loot_ids: HashSet<i16>,
    combat_pick_recent_queue: VecDeque<i16>,

    phap_tac_xmap: XmapNavigator,
    phap_tac_progress_pct: Option<u8>,
    phap_tac_done_count: u32,
    phap_tac_suspended: bool,
    phap_tac_suspend_reason: String,
    phap_tac_retry_cooldown_until: u64,
    phap_tac_discard_cooldown_until: u64,
    phap_tac_bag_full_warned: bool,
    phap_tac_discard_targets: Vec<i16>,
    phap_tac_pending_discard: Option<PendingPhapTacDiscard>,
    phap_tac_discard_next_at: u64,
    phap_tac_discard_failures: u8,
    phap_tac_discarded_session: u32,
    phap_tac_menu_step: PhapTacMenuStep,
    phap_tac_retry_count: u8,
    phap_tac_total_orbs_before: i64,
    phap_tac_confirm_confirmed: bool,
    phap_tac_confirm_done_at: u64,
    phap_tac_ruby_target: u64,
    phap_tac_ruby_left: u64,
    phap_tac_ruby_pending: Option<(i64, u64)>,
    phap_tac_ruby_last_use_at: u64,
    phap_tac_ruby_no_progress: u8,
    phap_tac_ruby_rounds_since_success: u8,

    status_text: String,
    pending_logs: Vec<String>,
}

impl SanBossRunner {
    pub fn new(cfg: AutoSanBossConfig) -> Self {
        Self::new_with_kind(AutoKind::AutoSanBoss, cfg)
    }

    pub fn new_with_kind(kind: AutoKind, cfg: AutoSanBossConfig) -> Self {
        let label = kind.display_name();
        Self {
            kind,
            cfg,
            state: SanBossState::ScanBoss,
            state_entered_at: 0,
            next_scan_ready_at: 0,
            killed_count: 0,
            ks_count: 0,
            skipped_count: 0,
            picked_item_count: 0,
            noel_loot_paused_at: None,
            skip_cooldown_until: HashMap::new(),
            tracked_bosses: HashMap::new(),
            initial_scan_done_normal: false,
            initial_scan_done_vip: false,
            last_alive_normal: HashSet::new(),
            last_alive_vip: HashSet::new(),
            scan_queue: Vec::new(),
            scan_queue_index: 0,
            scan_retry_count: 0,
            consecutive_stuck_cycles: 0,
            warned_empty_normal: false,
            warned_empty_vip: false,
            active_boss_name: String::new(),
            active_boss_key: String::new(),
            active_boss_char_id: 0,
            active_boss_initial_hp: -1,
            boss_seen_in_map: false,
            damage_started_at: None,
            ranged_attack_started_at: None,
            force_close_range: false,
            boss_was_pre_pk: false,
            pk_unlocked_at: None,
            early_penalty_started_at: None,
            early_penalty_until: None,
            boss_killed_by_me: false,
            boss_killed_by_other: false,
            tentative_kill_counted_as_me: false,
            last_boss_death_at: 0,
            loot_picked_any_by_me: false,
            loot_other_owner_rejected: false,
            map_before_teleport: 0,
            zone_before_teleport: -1,
            has_map_changed_since_tp: false,
            map_loaded_at: None,
            sync_bus: Arc::new(BossSyncBus::new()),
            active_detector_item_id: None,
            reroll_requested: false,
            reroll_attempt_count: 0,
            total_reroll_count: 0,
            waiting_sync_zone_jump: false,
            sync_jump_target_zone: -1,
            sync_jump_sent_at: 0,
            zone_change_ready_at: 0,
            last_sync_poll_at: 0,
            last_sync_publish_at: 0,
            reported_boss_count: 0,
            last_synced_hint: String::new(),
            last_attack_at: 0,
            last_move_at: 0,
            last_pean_at: 0,
            last_harvest_at: 0,
            selected_skill_template: None,
            skill_last_used_at: HashMap::new(),
            capsule_waiting_list: false,
            capsule_retry_count: 0,
            current_pick_item_id: None,
            pick_attempts: HashMap::new(),
            pending_ack_item: None,
            loot_move_settle_until: 0,
            loot_clear_verified_since: None,
            last_pick_at: 0,
            rejected_loot_ids: HashSet::new(),
            combat_pick_attempts: HashMap::new(),
            combat_rejected_loot_ids: HashSet::new(),
            combat_pick_recent_queue: VecDeque::new(),
            phap_tac_xmap: XmapNavigator::new(PHAP_TAC_MAP_ID),
            phap_tac_progress_pct: None,
            phap_tac_done_count: 0,
            phap_tac_suspended: false,
            phap_tac_suspend_reason: String::new(),
            phap_tac_retry_cooldown_until: 0,
            phap_tac_discard_cooldown_until: 0,
            phap_tac_bag_full_warned: false,
            phap_tac_discard_targets: Vec::new(),
            phap_tac_pending_discard: None,
            phap_tac_discard_next_at: 0,
            phap_tac_discard_failures: 0,
            phap_tac_discarded_session: 0,
            phap_tac_menu_step: PhapTacMenuStep::WaitRootMenu,
            phap_tac_retry_count: 0,
            phap_tac_total_orbs_before: 0,
            phap_tac_confirm_confirmed: false,
            phap_tac_confirm_done_at: 0,
            phap_tac_ruby_target: 0,
            phap_tac_ruby_left: 0,
            phap_tac_ruby_pending: None,
            phap_tac_ruby_last_use_at: 0,
            phap_tac_ruby_no_progress: 0,
            phap_tac_ruby_rounds_since_success: 0,
            status_text: format!("Khởi động {label}..."),
            pending_logs: vec![format!("Bắt đầu {label}.")],
        }
    }

    pub fn kind(&self) -> AutoKind {
        self.kind
    }

    fn is_noel_mode(&self) -> bool {
        self.kind == AutoKind::AutoSanQuaNoel
    }

    fn is_van_khi_follow_only(&self) -> bool {
        self.kind == AutoKind::AutoSanVanKhi && self.cfg.follow_only_no_attack
    }

    fn is_mid_fight_priority_loot_active(&self) -> bool {
        self.cfg.auto_pick && (self.is_noel_mode() || self.is_van_khi_follow_only())
    }

    fn matches_priority_item_filter(&self, item: &MapItemEntry) -> bool {
        if self.is_noel_mode()
            && !self.cfg.noel_auto_pick_all
            && !self.cfg.noel_item_ids.is_empty()
        {
            return self.cfg.noel_item_ids.contains(&item.template_id);
        }
        true
    }

    pub fn sync_config(&mut self, cfg: &AutoSanBossConfig) {
        self.cfg = cfg.clone();
        self.warned_empty_normal = false;
        self.warned_empty_vip = false;
        self.phap_tac_suspended = false;
        self.phap_tac_suspend_reason.clear();
        self.phap_tac_bag_full_warned = false;
        self.phap_tac_retry_cooldown_until = 0;
        self.phap_tac_discard_cooldown_until = 0;
        if !self.cfg.auto_linh_hoi_phap_tac && self.is_phap_tac_state() {
            self.reset_phap_tac_transient();
            self.state = SanBossState::ScanBoss;
            self.state_entered_at = 0;
            self.status_text = "Đã tắt Auto Lĩnh Hội -> Quay lại Săn Boss...".to_string();
        }
        let normal_set = selected_name_set(&self.cfg.selected_bosses_normal);
        let vip_set = selected_name_set(&self.cfg.selected_bosses_vip);
        let skip_ht = self.cfg.skip_hao_tai;
        self.tracked_bosses.retain(|_, t| {
            if skip_ht && is_hao_tai_boss_name(&t.name) {
                return false;
            }
            let norm = normalized(&t.name);
            if t.is_vip {
                vip_set.contains(&norm)
            } else {
                normal_set.contains(&norm)
            }
        });
    }

    pub fn set_sync_bus(&mut self, bus: Arc<BossSyncBus>) {
        if !Arc::ptr_eq(&self.sync_bus, &bus) {
            self.sync_bus = bus;
        }
    }

    pub fn reset_stats(&mut self) {
        self.killed_count = 0;
        self.ks_count = 0;
        self.skipped_count = 0;
        self.picked_item_count = 0;
        self.reroll_attempt_count = 0;
        self.total_reroll_count = 0;
        self.reported_boss_count = 0;
        self.last_synced_hint.clear();
        self.skip_cooldown_until.clear();
        self.phap_tac_done_count = 0;
        self.phap_tac_suspended = false;
        self.phap_tac_suspend_reason.clear();
        self.phap_tac_bag_full_warned = false;
        self.phap_tac_retry_cooldown_until = 0;
        self.phap_tac_discard_cooldown_until = 0;
        self.pending_logs
            .push("Đã xóa danh sách skip & đặt lại thống kê Săn Boss.".to_string());
    }

    pub fn prepare_reconnect(&mut self) {
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = 0;
        self.next_scan_ready_at = 0;
        self.scan_queue.clear();
        self.scan_queue_index = 0;
        self.scan_retry_count = 0;
        self.consecutive_stuck_cycles = 0;
        self.initial_scan_done_normal = false;
        self.initial_scan_done_vip = false;
        self.last_alive_normal.clear();
        self.last_alive_vip.clear();
        self.clear_active_target();
        self.selected_skill_template = None;
        self.capsule_waiting_list = false;
        self.capsule_retry_count = 0;
        self.reset_loot_trackers();
        self.reset_phap_tac_transient();
    }

    pub fn on_map_changed(&mut self) {
        self.has_map_changed_since_tp = true;
        self.map_loaded_at = None;
        self.selected_skill_template = None;
        self.combat_pick_attempts.clear();
        self.combat_rejected_loot_ids.clear();
        self.combat_pick_recent_queue.clear();
        self.noel_loot_paused_at = None;
    }

    pub fn on_map_id_changed(&mut self, new_map_id: u8) {
        self.phap_tac_xmap.on_map_changed(new_map_id);
    }

    pub fn state(&self) -> SanBossState {
        self.state
    }

    fn reset_fight_trackers(&mut self) {
        self.boss_was_pre_pk = false;
        self.pk_unlocked_at = None;
        self.early_penalty_started_at = None;
        self.early_penalty_until = None;
        self.boss_killed_by_me = false;
        self.boss_killed_by_other = false;
        self.tentative_kill_counted_as_me = false;
        self.loot_picked_any_by_me = false;
        self.loot_other_owner_rejected = false;
        self.combat_pick_attempts.clear();
        self.combat_rejected_loot_ids.clear();
        self.combat_pick_recent_queue.clear();
        self.noel_loot_paused_at = None;
    }

    fn clear_active_target(&mut self) {
        self.active_boss_name.clear();
        self.active_boss_key.clear();
        self.active_boss_char_id = 0;
        self.active_boss_initial_hp = -1;
        self.boss_seen_in_map = false;
        self.damage_started_at = None;
        self.ranged_attack_started_at = None;
        self.force_close_range = false;
        self.has_map_changed_since_tp = false;
        self.map_loaded_at = None;
        self.reroll_requested = false;
        self.reroll_attempt_count = 0;
        self.waiting_sync_zone_jump = false;
        self.sync_jump_target_zone = -1;
        self.active_detector_item_id = None;
        self.reset_fight_trackers();
    }

    fn reset_loot_trackers(&mut self) {
        self.current_pick_item_id = None;
        self.pick_attempts.clear();
        self.pending_ack_item = None;
        self.loot_move_settle_until = 0;
        self.loot_clear_verified_since = None;
        self.last_pick_at = 0;
        self.rejected_loot_ids.clear();
        self.noel_loot_paused_at = None;
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        self.pending_logs.push(msg.into());
    }

    fn teleport_lead_ms(&self) -> u64 {
        self.cfg.boss_teleport_lead_ms.clamp(0, 15_000) as u64
    }

    pub(crate) fn telemetry(&self, now: u64, bag: &[Option<BagItem>]) -> SanBossTelemetry {
        let phap_tac_types_owned = count_phap_tac_types(bag);
        let active_skip_count = self
            .skip_cooldown_until
            .values()
            .filter(|&&until| until > now)
            .count();
        let damage_elapsed_ms = if self.state == SanBossState::FightBoss {
            let effective_now = self.early_penalty_started_at.unwrap_or(now);
            self.damage_started_at
                .map_or(0, |s| effective_now.saturating_sub(s))
        } else {
            0
        };
        let mut boss_queue: Vec<(u64, BossQueueEntry)> = self
            .tracked_bosses
            .values()
            .filter(|t| !(self.cfg.skip_hao_tai && is_hao_tai_boss_name(&t.name)))
            .map(|t| {
                let rem_ms = t.ready_at_ms.saturating_sub(now);
                let remaining_secs = rem_ms.div_ceil(1000) as u32;
                let lead_ms = self.teleport_lead_ms();
                (
                    t.ready_at_ms,
                    BossQueueEntry {
                        name: t.name.clone(),
                        is_vip: t.is_vip,
                        remaining_secs,
                        ready: is_ready_to_teleport(t.ready_at_ms, now, lead_ms),
                        alive: t.alive,
                        info: t.info.clone(),
                    },
                )
            })
            .collect();
        boss_queue.sort_by(|a, b| {
            b.1.ready
                .cmp(&a.1.ready)
                .then_with(|| a.1.remaining_secs.cmp(&b.1.remaining_secs))
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.name.cmp(&b.1.name))
        });
        SanBossTelemetry {
            killed_count: self.killed_count,
            ks_count: self.ks_count,
            skipped_count: self.skipped_count,
            active_skip_count,
            active_boss_name: self.active_boss_name.clone(),
            damage_elapsed_ms,
            damage_timeout_sec: self
                .cfg
                .boss_damage_timeout_sec
                .clamp(1, MAX_BOSS_DAMAGE_TIMEOUT_SEC),
            state_label: self.status_text.clone(),
            boss_queue: boss_queue.into_iter().map(|(_, e)| e).collect(),
            phap_tac_types_owned,
            phap_tac_progress_pct: self.phap_tac_progress_pct,
            phap_tac_done_count: self.phap_tac_done_count,
            phap_tac_state_label: self.phap_tac_state_label(phap_tac_types_owned),
            picked_item_count: self.picked_item_count,
            reroll_attempt_count: self.reroll_attempt_count,
            total_reroll_count: self.total_reroll_count,
            reported_boss_count: self.reported_boss_count,
            last_synced_hint: self.last_synced_hint.clone(),
        }
    }

    fn output(&mut self, _now: u64, packets: Vec<Message>) -> AutoTickOutput {
        let logs = std::mem::take(&mut self.pending_logs);
        let progress = if self.is_noel_mode() || self.kind == AutoKind::AutoSanVanKhi {
            format!(
                "Nhặt: {} | Hạ: {} | Bỏ qua: {}",
                self.picked_item_count, self.killed_count, self.skipped_count
            )
        } else {
            format!(
                "Hạ: {} | KS: {} | Bỏ qua: {}",
                self.killed_count, self.ks_count, self.skipped_count
            )
        };
        AutoTickOutput {
            packets,
            status: AutoRunStatus::Running {
                kind: self.kind,
                step: self.status_text.clone(),
                progress,
            },
            stopped: false,
            log: None,
            logs,
            ..Default::default()
        }
    }

    fn stop_with_logs(&mut self, _now: u64, reason: impl Into<String>) -> AutoTickOutput {
        let mut out = stopped(self.kind, reason);
        out.logs = std::mem::take(&mut self.pending_logs);
        out
    }

    fn attack_pacing_ms(&self) -> u64 {
        if self.cfg.fast_hunt_mode {
            FAST_ATTACK_PACING_MS
        } else {
            CLASSIC_ATTACK_PACING_MS
        }
    }

    fn move_pacing_ms(&self) -> u64 {
        if self.cfg.fast_hunt_mode {
            FAST_MOVE_PACING_MS
        } else {
            CLASSIC_MOVE_PACING_MS
        }
    }

    fn detector_switch_pacing_ms(&self) -> u64 {
        if self.cfg.fast_hunt_mode {
            FAST_DETECTOR_SWITCH_PACING_MS
        } else {
            CLASSIC_DETECTOR_SWITCH_PACING_MS
        }
    }

    fn skill_cooldown_buffer_ms(&self) -> u64 {
        if self.cfg.fast_hunt_mode {
            FAST_SKILL_COOLDOWN_BUFFER_MS
        } else {
            CLASSIC_SKILL_COOLDOWN_BUFFER_MS
        }
    }

    fn build_scan_queue(&mut self, bag: &[Option<BagItem>]) -> bool {
        self.scan_queue.clear();
        self.scan_queue_index = 0;
        let has_normal = self.cfg.use_detector_normal
            && find_bag_slot(bag, ITEM_ID_BOSS_DETECTOR_NORMAL).is_some();
        let has_vip =
            self.cfg.use_detector_vip && find_bag_slot(bag, ITEM_ID_BOSS_DETECTOR_VIP).is_some();

        if self.cfg.fast_hunt_mode && has_normal && has_vip {
            let mut earliest_normal: Option<u64> = None;
            let mut earliest_vip: Option<u64> = None;
            for t in self.tracked_bosses.values() {
                if !t.alive || (self.cfg.skip_hao_tai && is_hao_tai_boss_name(&t.name)) {
                    continue;
                }
                let slot = if t.is_vip {
                    &mut earliest_vip
                } else {
                    &mut earliest_normal
                };
                *slot = Some(slot.map_or(t.ready_at_ms, |prev| prev.min(t.ready_at_ms)));
            }
            if let Some(v) = earliest_vip {
                if earliest_normal.is_none_or(|n| v < n) {
                    self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_VIP);
                    self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_NORMAL);
                    return true;
                }
            }
            self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_NORMAL);
            self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_VIP);
        } else {
            if has_normal {
                self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_NORMAL);
            }
            if has_vip {
                self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_VIP);
            }
        }
        !self.scan_queue.is_empty()
    }

    fn cleanup_expired_skips(&mut self, now: u64) {
        self.skip_cooldown_until.retain(|_, until| *until > now);
    }

    fn maybe_eat_pean_and_harvest(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) {
        if !self.cfg.auto_eat_pean || ctx.is_dead {
            return;
        }
        if should_eat_pean(
            ctx.hp,
            ctx.hp_full,
            ctx.mp,
            ctx.mp_full,
            self.cfg.eat_pean_percent,
        ) && now.saturating_sub(self.last_pean_at) >= EAT_PEAN_COOLDOWN_MS
        {
            if let Some(pean_tid) = find_pean_template_id(ctx.bag) {
                packets.push(build_use_item(0, 1, -1, pean_tid));
                self.last_pean_at = now;
            }
        }
        if is_home_map(ctx.map_id)
            && now.saturating_sub(self.last_harvest_at) >= HARVEST_PEA_COOLDOWN_MS
        {
            packets.push(build_magic_tree(1));
            self.last_harvest_at = now;
        }
    }

    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.reset_phap_tac_bag_warning(ctx.bag);
        let mut packets = Vec::new();
        self.maybe_eat_pean_and_harvest(now, ctx, &mut packets);

        if self.state_entered_at == 0 {
            self.state_entered_at = now;
        }

        let mut out = match self.state {
            SanBossState::ScanBoss => self.tick_scan_boss(now, ctx, &mut packets),
            SanBossState::WaitBossList => self.tick_wait_boss_list(now, ctx, &mut packets),
            SanBossState::WaitArriveBoss => self.tick_wait_arrive_boss(now, ctx, &mut packets),
            SanBossState::FightBoss => self.tick_fight_boss(now, ctx, &mut packets),
            SanBossState::LootItems => self.tick_loot_items(now, ctx, &mut packets),
            SanBossState::DelayNextBoss => self.tick_delay_next_boss(now, ctx),
            SanBossState::GoHomeCapsule => self.tick_go_home_capsule(now, ctx, &mut packets),
            SanBossState::WaitCapsuleHome => self.tick_wait_capsule_home(now, ctx),
            SanBossState::WaitAtHome => self.tick_wait_at_home(now, ctx, &mut packets),
            SanBossState::PhapTacDiscardExcess => {
                self.tick_phap_tac_discard_excess(now, ctx, &mut packets)
            }
            SanBossState::PhapTacTravel => self.tick_phap_tac_travel(now, ctx, &mut packets),
            SanBossState::PhapTacOpenNpc => self.tick_phap_tac_open_npc(now, ctx, &mut packets),
            SanBossState::PhapTacWaitMenu => self.tick_phap_tac_wait_menu(now, &mut packets),
            SanBossState::PhapTacWaitConfirmResult => {
                self.tick_phap_tac_wait_confirm_result(now, ctx, &mut packets)
            }
            SanBossState::PhapTacUseRubyBox => {
                self.tick_phap_tac_use_ruby_box(now, ctx, &mut packets)
            }
        };
        if out.stopped {
            out.san_boss_stats = Some(self.telemetry(now, ctx.bag));
        }
        out
    }

    fn tick_scan_boss(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if self.maybe_trigger_phap_tac(now, ctx) {
            return self.output(now, std::mem::take(packets));
        }
        if self.next_scan_ready_at > 0 && now < self.next_scan_ready_at {
            return self.output(now, packets.drain(..).collect());
        }
        if self.reroll_requested {
            if let Some(det_id) = self.active_detector_item_id {
                if let Some(slot) = find_bag_slot(ctx.bag, det_id) {
                    packets.push(build_use_item(0, 1, slot as i8, -1));
                    self.state = SanBossState::WaitBossList;
                    self.state_entered_at = now;
                    let max_attempts = self.cfg.max_reroll_attempts.clamp(1, 100);
                    self.status_text = format!(
                        "Dò lại khu ({}/{}): {}",
                        self.reroll_attempt_count, max_attempts, self.active_boss_name
                    );
                    return self.output(now, std::mem::take(packets));
                }
            }
            self.reroll_requested = false;
            self.reroll_attempt_count = 0;
            self.active_detector_item_id = None;
        }
        if !self.cfg.use_detector_normal && !self.cfg.use_detector_vip {
            return self.stop_with_logs(now, "Chưa bật máy dò Boss nào (1296 hoặc 1728)");
        }
        if self.scan_queue.is_empty() || self.scan_queue_index >= self.scan_queue.len() {
            if !self.build_scan_queue(ctx.bag) {
                return self.stop_with_logs(
                    now,
                    "Không tìm thấy máy dò Boss đã chọn (1296 / 1728) trong hành trang",
                );
            }
        }
        let detector_id = self.scan_queue[self.scan_queue_index];
        let Some(slot) = find_bag_slot(ctx.bag, detector_id) else {
            self.scan_queue_index += 1;
            if self.scan_queue_index < self.scan_queue.len() {
                return self.output(now, packets.drain(..).collect());
            }
            return self.stop_with_logs(now, "Hết máy dò Boss trong hành trang");
        };

        packets.push(build_use_item(0, 1, slot as i8, -1));
        self.state = SanBossState::WaitBossList;
        self.state_entered_at = now;
        let label = if detector_id == ITEM_ID_BOSS_DETECTOR_VIP {
            "Đang dò Boss VIP (1728)..."
        } else {
            "Đang dò Boss thường (1296)..."
        };
        self.status_text = label.to_string();
        self.output(now, std::mem::take(packets))
    }

    fn tick_wait_boss_list(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if now.saturating_sub(self.state_entered_at) < WAIT_BOSS_LIST_TIMEOUT_MS {
            return self.output(now, std::mem::take(packets));
        }
        self.scan_retry_count += 1;
        if self.scan_retry_count >= MAX_SCAN_RETRIES {
            self.scan_retry_count = 0;
            self.scan_queue_index += 1;
            if self.scan_queue_index < self.scan_queue.len() {
                self.state = SanBossState::ScanBoss;
                self.state_entered_at = now;
                self.status_text = "Không nhận được danh sách -> Thử máy tiếp...".to_string();
            } else {
                self.consecutive_stuck_cycles += 1;
                self.push_log(format!(
                    "Máy dò Boss không phản hồi ({}/{} chu kỳ).",
                    self.consecutive_stuck_cycles, MAX_STUCK_SCAN_CYCLES
                ));
                if self.consecutive_stuck_cycles >= MAX_STUCK_SCAN_CYCLES {
                    return self.stop_with_logs(
                        now,
                        "Kẹt không nhận phản hồi máy dò Boss -> Chờ tự phục hồi/reconnect",
                    );
                }
                self.enter_go_home(now, ctx);
            }
            return self.output(now, std::mem::take(packets));
        }
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = now;
        self.status_text = format!(
            "Thử mở lại máy dò ({}/{})...",
            self.scan_retry_count, MAX_SCAN_RETRIES
        );
        self.output(now, std::mem::take(packets))
    }

    fn tick_wait_arrive_boss(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        let changed = self.has_map_changed_since_tp
            || ctx.map_id != self.map_before_teleport
            || ctx.zone_id != self.zone_before_teleport;
        if changed && self.map_loaded_at.is_none() {
            self.map_loaded_at = Some(now);
        }
        if let Some(boss) = find_target_boss_in_map(
            ctx,
            self.active_boss_char_id,
            &self.active_boss_name,
            true,
            self.cfg.skip_hao_tai,
        )
        .cloned()
        {
            let settle_ms = if self.cfg.fast_hunt_mode || self.cfg.auto_attack_ak {
                300
            } else {
                500
            };
            if changed || now.saturating_sub(self.state_entered_at) >= settle_ms {
                self.reroll_requested = false;
                self.reroll_attempt_count = 0;
                self.waiting_sync_zone_jump = false;
                self.sync_jump_target_zone = -1;
                let name = if boss.name.is_empty() {
                    self.active_boss_name.clone()
                } else {
                    boss.name.clone()
                };
                if self.cfg.multi_acc_role > 0 && !self.active_boss_key.is_empty() {
                    self.sync_bus.publish_alive(
                        self.cfg.multi_acc_group,
                        &self.active_boss_key,
                        &name,
                        ctx.map_id,
                        ctx.zone_id,
                        boss.hp,
                        now,
                        ctx.char_id,
                    );
                    self.last_sync_publish_at = now;
                    self.last_synced_hint = format!("Team: M{} K{}", ctx.map_id, ctx.zone_id);
                }
                // Chế độ Trinh sát (1): báo tọa độ xong đi dò boss khác ngay, không đánh
                if self.cfg.multi_acc_role == 1 {
                    self.reported_boss_count = self.reported_boss_count.saturating_add(1);
                    if !self.active_boss_key.is_empty() {
                        self.skip_cooldown_until
                            .insert(self.active_boss_key.clone(), now + SCOUT_REPORTED_COOLDOWN_MS);
                    }
                    self.push_log(format!(
                        "Trinh sát báo: {name} [Map {} Khu {}]",
                        ctx.map_id, ctx.zone_id
                    ));
                    self.clear_active_target();
                    self.build_scan_queue(ctx.bag);
                    self.state = SanBossState::ScanBoss;
                    self.state_entered_at = now;
                    self.next_scan_ready_at = now + 200;
                    self.status_text = format!(
                        "Đã báo {name} [M{} K{}]",
                        ctx.map_id, ctx.zone_id
                    );
                    return self.output(now, std::mem::take(packets));
                }
                self.active_boss_char_id = boss.char_id;
                self.active_boss_initial_hp = boss.hp;
                self.boss_seen_in_map = true;
                self.damage_started_at = None;
                self.ranged_attack_started_at = None;
                self.force_close_range = false;
                self.reset_fight_trackers();
                self.reset_loot_trackers();
                self.state = SanBossState::FightBoss;
                self.state_entered_at = now;
                if self.is_van_khi_follow_only() {
                    if !self.is_mid_fight_priority_loot_active()
                        || !self.try_priority_loot_mid_fight(now, ctx, packets)
                    {
                        if (ctx.x as i32 - boss.x as i32).abs() > 36
                            || (ctx.y as i32 - boss.y as i32).abs() > 36
                        {
                            packets.push(build_char_move(
                                boss.x,
                                boss.y,
                                boss.y < ctx.y.saturating_sub(24),
                            ));
                            self.last_move_at = now;
                        }
                        self.status_text = format!("Đang bám theo: {name} (không đánh)");
                    }
                    self.push_log(format!(
                        "Đã tới map {} khu {} — bám theo {name} (không đánh).",
                        ctx.map_id, ctx.zone_id
                    ));
                    return self.output(now, std::mem::take(packets));
                }
                if self.is_noel_mode()
                    && self.cfg.auto_pick
                    && self.try_priority_loot_mid_fight(now, ctx, packets)
                {
                    self.push_log(format!(
                        "Đã tới map {} khu {} — ưu tiên nhặt quà trước khi đánh {name}.",
                        ctx.map_id, ctx.zone_id
                    ));
                    return self.output(now, std::mem::take(packets));
                }
                if boss.type_pk != 5 {
                    self.boss_was_pre_pk = true;
                    if self.cfg.auto_attack_ak {
                        if !self.cfg.fast_hunt_mode {
                            self.attack_char_classic(now, ctx, &boss, true, packets);
                        } else {
                            self.pre_pk_engage(now, ctx, &boss, packets);
                        }
                        self.status_text = format!("AK chờ nhận dame: {name}...");
                    } else {
                        self.pre_pk_position(now, ctx, &boss, packets);
                        self.status_text = format!("Chờ mở PK (đã áp sát): {name}...");
                    }
                } else if self.cfg.fast_hunt_mode {
                    let attacked = self.attack_char(now, ctx, &boss, true, packets);
                    if attacked && self.damage_started_at.is_none() {
                        self.damage_started_at = Some(now);
                    }
                    self.status_text = format!("Đang đánh: {name}");
                } else {
                    self.status_text = format!("Đang đánh: {name}");
                }
                self.try_fast_pick_while_fighting(now, ctx, Some(&boss), packets);
                self.push_log(format!("Đã tới map {} khu {} — đánh {name}.", ctx.map_id, ctx.zone_id));
                return self.output(now, std::mem::take(packets));
            }
        }
        // Đa acc (Săn chính / Đồng đội): poll tọa độ Boss từ Trinh sát / Đồng đội
        if matches!(self.cfg.multi_acc_role, 2 | 3)
            && !self.active_boss_key.is_empty()
            && now >= self.last_sync_poll_at.saturating_add(SYNC_POLL_INTERVAL_MS)
        {
            self.last_sync_poll_at = now;
            if let Some(entry) = self.sync_bus.find_entry(
                self.cfg.multi_acc_group,
                &self.active_boss_key,
                now,
                SYNC_ALIVE_TTL_MS,
                SYNC_DEAD_TTL_MS,
            ) {
                if !entry.alive && now.saturating_sub(entry.updated_at_ms) <= 5_000 {
                    self.reroll_requested = false;
                    self.reroll_attempt_count = 0;
                    self.waiting_sync_zone_jump = false;
                    self.sync_jump_target_zone = -1;
                    self.skip_cooldown_until
                        .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
                    self.state = SanBossState::DelayNextBoss;
                    self.state_entered_at = now;
                    self.status_text = "Team báo boss đã hạ -> Đổi boss...".to_string();
                    return self.output(now, std::mem::take(packets));
                }
                if entry.alive && entry.map_id == ctx.map_id && entry.zone_id != ctx.zone_id {
                    self.last_synced_hint =
                        format!("Team: M{} K{}", entry.map_id, entry.zone_id);
                    if !self.waiting_sync_zone_jump && now >= self.zone_change_ready_at {
                        packets.push(build_request_change_zone(entry.zone_id, -1));
                        self.zone_change_ready_at = now.saturating_add(ZONE_CHANGE_COOLDOWN_MS);
                        self.waiting_sync_zone_jump = true;
                        self.sync_jump_target_zone = entry.zone_id;
                        self.sync_jump_sent_at = now;
                        self.has_map_changed_since_tp = false;
                        self.map_before_teleport = ctx.map_id;
                        self.zone_before_teleport = ctx.zone_id;
                        self.map_loaded_at = None;
                        self.reroll_requested = false;
                        self.status_text =
                            format!("Team báo Khu {} -> Nhảy khu!", entry.zone_id);
                        return self.output(now, std::mem::take(packets));
                    }
                }
            }
        }

        let reroll_delay = self.cfg.reroll_check_delay_ms.clamp(50, 3_000) as u64;
        if self.waiting_sync_zone_jump {
            if (changed && self.map_loaded_at.is_some_and(|t| now.saturating_sub(t) >= reroll_delay))
                || now.saturating_sub(self.sync_jump_sent_at) >= SYNC_JUMP_TIMEOUT_MS
            {
                self.waiting_sync_zone_jump = false;
                self.sync_jump_target_zone = -1;
            } else {
                return self.output(now, std::mem::take(packets));
            }
        }

        // Spam máy dò liên tục (dò lại khu ngẫu nhiên khi chưa thấy boss)
        let max_attempts = self.cfg.max_reroll_attempts.clamp(1, 100) as u32;
        if self.cfg.detector_reroll
            && changed
            && self.active_detector_item_id.is_some()
            && self
                .map_loaded_at
                .is_some_and(|t| now.saturating_sub(t) >= reroll_delay)
        {
            if self.reroll_attempt_count < max_attempts {
                self.reroll_attempt_count = self.reroll_attempt_count.saturating_add(1);
                self.total_reroll_count = self.total_reroll_count.saturating_add(1);
                self.reroll_requested = true;
                self.state = SanBossState::ScanBoss;
                self.state_entered_at = now;
                self.next_scan_ready_at = 0;
                self.status_text = format!(
                    "Dò lại khu ({}/{}): {}",
                    self.reroll_attempt_count, max_attempts, self.active_boss_name
                );
                return self.output(now, std::mem::take(packets));
            }
            if !self.active_boss_key.is_empty() {
                self.skip_cooldown_until
                    .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
            }
            self.push_log(format!(
                "Hết lượt dò lại ({max_attempts}) cho {} -> Đổi boss khác.",
                self.active_boss_name
            ));
            self.reroll_requested = false;
            self.reroll_attempt_count = 0;
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Hết lượt dò lại -> Đổi boss...".to_string();
            return self.output(now, std::mem::take(packets));
        }

        if now.saturating_sub(self.state_entered_at) >= WAIT_ARRIVE_TIMEOUT_MS {
            if !self.active_boss_key.is_empty() {
                self.skip_cooldown_until
                    .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
            }
            self.reroll_requested = false;
            self.reroll_attempt_count = 0;
            self.waiting_sync_zone_jump = false;
            self.sync_jump_target_zone = -1;
            self.push_log(format!(
                "Không thấy boss {} tại map -> Đổi boss khác.",
                self.active_boss_name
            ));
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Không thấy boss tại map -> Đổi boss...".to_string();
        }
        self.output(now, std::mem::take(packets))
    }

    fn tick_fight_boss(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if let Some(boss) = find_target_boss_in_map(
            ctx,
            self.active_boss_char_id,
            &self.active_boss_name,
            true,
            self.cfg.skip_hao_tai,
        )
        .cloned()
        {
            self.boss_seen_in_map = true;
            if self.active_boss_char_id != boss.char_id {
                self.active_boss_char_id = boss.char_id;
                self.active_boss_initial_hp = boss.hp;
                self.damage_started_at = None;
                self.ranged_attack_started_at = None;
                self.force_close_range = false;
                self.reset_fight_trackers();
            }
            let bname = if boss.name.is_empty() {
                self.active_boss_name.clone()
            } else {
                boss.name.clone()
            };
            if self.cfg.multi_acc_role > 0
                && !self.active_boss_key.is_empty()
                && now >= self.last_sync_publish_at.saturating_add(SYNC_REPUBLISH_INTERVAL_MS)
            {
                self.sync_bus.publish_alive(
                    self.cfg.multi_acc_group,
                    &self.active_boss_key,
                    &bname,
                    ctx.map_id,
                    ctx.zone_id,
                    boss.hp,
                    now,
                    ctx.char_id,
                );
                self.last_sync_publish_at = now;
            }

            if let Some(until) = self.early_penalty_until {
                if now >= until {
                    let paused_dur =
                        now.saturating_sub(self.early_penalty_started_at.unwrap_or(now));
                    self.damage_started_at =
                        self.damage_started_at.map(|s| s.saturating_add(paused_dur));
                    self.state_entered_at = self.state_entered_at.saturating_add(paused_dur);
                    self.early_penalty_started_at = None;
                    self.early_penalty_until = None;
                    self.last_attack_at = 0;
                    self.push_log(format!(
                        "Hết thời gian chờ phạt đánh sớm -> Đánh tiếp {bname}."
                    ));
                } else {
                    if self.is_mid_fight_priority_loot_active()
                        && self.try_priority_loot_mid_fight(now, ctx, packets)
                    {
                        return self.output(now, std::mem::take(packets));
                    }
                    self.pre_pk_position(now, ctx, &boss, packets);
                    self.try_fast_pick_while_fighting(now, ctx, Some(&boss), packets);
                    let rem_sec = until.saturating_sub(now) as f64 / 1000.0;
                    self.status_text = format!("Ngừng đánh phạt sớm (còn {rem_sec:.1}s): {bname}");
                    return self.output(now, std::mem::take(packets));
                }
            }

            if self.is_mid_fight_priority_loot_active() {
                if self.try_priority_loot_mid_fight(now, ctx, packets) {
                    return self.output(now, std::mem::take(packets));
                }
                if let Some(paused_at) = self.noel_loot_paused_at.take() {
                    let dur = now.saturating_sub(paused_at);
                    self.damage_started_at = self.damage_started_at.map(|s| s.saturating_add(dur));
                    self.state_entered_at = self.state_entered_at.saturating_add(dur);
                    self.last_attack_at = 0;
                }
            }

            if self.is_van_khi_follow_only() {
                if ((ctx.x as i32 - boss.x as i32).abs() > 36
                    || (ctx.y as i32 - boss.y as i32).abs() > 36)
                    && now.saturating_sub(self.last_move_at) >= self.move_pacing_ms()
                {
                    packets.push(build_char_move(
                        boss.x,
                        boss.y,
                        boss.y < ctx.y.saturating_sub(24),
                    ));
                    self.last_move_at = now;
                }
                self.status_text = format!("Đang bám theo: {bname} (không đánh)");
                return self.output(now, std::mem::take(packets));
            }

            if boss.type_pk != 5 {
                self.boss_was_pre_pk = true;
                if !self.cfg.auto_attack_ak {
                    if now.saturating_sub(self.state_entered_at) >= PRE_PK_WAIT_TIMEOUT_MS {
                        self.skipped_count += 1;
                        if !self.active_boss_key.is_empty() {
                            self.skip_cooldown_until
                                .insert(self.active_boss_key.clone(), now + SKIP_BOSS_COOLDOWN_MS);
                        }
                        self.push_log(format!(
                            "Bỏ qua {bname} (chờ mở PK quá {}s, Tổng bỏ qua: {}).",
                            PRE_PK_WAIT_TIMEOUT_MS / 1000,
                            self.skipped_count
                        ));
                        self.state = SanBossState::DelayNextBoss;
                        self.state_entered_at = now;
                        self.status_text = "Chờ mở PK quá lâu -> Chuyển boss".to_string();
                        return self.output(now, std::mem::take(packets));
                    }
                    self.pre_pk_position(now, ctx, &boss, packets);
                    self.try_fast_pick_while_fighting(now, ctx, Some(&boss), packets);
                    self.status_text = format!("Chờ mở PK (đã áp sát): {bname}...");
                    return self.output(now, std::mem::take(packets));
                }
            } else {
                if self.boss_was_pre_pk && self.pk_unlocked_at.is_none() {
                    self.pk_unlocked_at = Some(now);
                    self.state_entered_at = now;
                }
                let pk_delay = self.cfg.attack_after_pk_delay_ms.clamp(0, 5_000) as u64;
                if self.boss_was_pre_pk && pk_delay > 0 {
                    if let Some(unlocked) = self.pk_unlocked_at {
                        let elapsed = now.saturating_sub(unlocked);
                        if elapsed < pk_delay {
                            self.pre_pk_position(now, ctx, &boss, packets);
                            self.try_fast_pick_while_fighting(now, ctx, Some(&boss), packets);
                            self.status_text = format!(
                                "Chờ sau mở PK ({}ms): {bname}...",
                                pk_delay - elapsed
                            );
                            return self.output(now, std::mem::take(packets));
                        }
                    }
                }
            }

            if self.active_boss_initial_hp > 0 && boss.hp < self.active_boss_initial_hp {
                self.ranged_attack_started_at = None;
                if self.damage_started_at.is_none() {
                    self.damage_started_at = Some(now);
                }
            } else if !self.force_close_range
                && self
                    .ranged_attack_started_at
                    .is_some_and(|s| now.saturating_sub(s) >= RANGED_NO_DAMAGE_FALLBACK_MS)
            {
                self.force_close_range = true;
            }

            if !self.cfg.fight_until_boss_dead {
                let timeout_ms = (self
                    .cfg
                    .boss_damage_timeout_sec
                    .clamp(1, MAX_BOSS_DAMAGE_TIMEOUT_SEC) as u64)
                    * 1000;
                if let Some(started) = self.damage_started_at {
                    if now.saturating_sub(started) >= timeout_ms {
                        self.skipped_count += 1;
                        if !self.active_boss_key.is_empty() {
                            self.skip_cooldown_until
                                .insert(self.active_boss_key.clone(), now + SKIP_BOSS_COOLDOWN_MS);
                        }
                        self.push_log(format!(
                            "Bỏ qua {bname} (quá {}s chưa hạ, Tổng bỏ qua: {}).",
                            self.cfg.boss_damage_timeout_sec, self.skipped_count
                        ));
                        self.state = SanBossState::DelayNextBoss;
                        self.state_entered_at = now;
                        self.status_text = format!(
                            "Quá {}s -> Chuyển boss khác",
                            self.cfg.boss_damage_timeout_sec
                        );
                        return self.output(now, std::mem::take(packets));
                    }
                } else if now.saturating_sub(self.state_entered_at)
                    >= timeout_ms + FIGHT_NO_DAMAGE_EXTRA_MS
                {
                    self.skipped_count += 1;
                    if !self.active_boss_key.is_empty() {
                        self.skip_cooldown_until
                            .insert(self.active_boss_key.clone(), now + SKIP_BOSS_COOLDOWN_MS);
                    }
                    self.push_log(format!(
                        "Bỏ qua {} (không thể gây dame, Tổng bỏ qua: {}).",
                        self.active_boss_name, self.skipped_count
                    ));
                    self.state = SanBossState::DelayNextBoss;
                    self.state_entered_at = now;
                    self.status_text = "Không thể gây dame -> Chuyển boss".to_string();
                    return self.output(now, std::mem::take(packets));
                }
            }

            let attacked = if !self.cfg.fast_hunt_mode {
                self.attack_char_classic(now, ctx, &boss, true, packets)
            } else if boss.type_pk != 5 && self.cfg.auto_attack_ak {
                self.pre_pk_engage(now, ctx, &boss, packets)
            } else {
                self.attack_char(now, ctx, &boss, true, packets)
            };
            if attacked && boss.type_pk == 5 && self.damage_started_at.is_none() {
                self.damage_started_at = Some(now);
            }
            if !attacked
                && self.cfg.tan_sat_nguoi
                && (!self.cfg.fast_hunt_mode || boss.type_pk == 5)
            {
                if let Some(enemy) = find_enemy_player_in_map(ctx, 120).cloned() {
                    if self.cfg.fast_hunt_mode {
                        self.attack_char(now, ctx, &enemy, false, packets);
                    } else {
                        self.attack_char_classic(now, ctx, &enemy, false, packets);
                    }
                }
            }
            self.try_fast_pick_while_fighting(now, ctx, Some(&boss), packets);
            if let Some(started) = self.damage_started_at {
                let sec = now.saturating_sub(started) as f64 / 1000.0;
                if self.cfg.fight_until_boss_dead {
                    self.status_text = format!("Đánh {bname} ({sec:.1}s · tới chết)");
                } else {
                    self.status_text = format!(
                        "Đánh {bname} ({sec:.1}/{}s)",
                        self.cfg.boss_damage_timeout_sec
                    );
                }
            } else if boss.type_pk != 5 {
                self.status_text = format!("AK đánh sớm {bname} (chờ nhận dame)...");
            } else {
                self.status_text = format!("Áp sát {bname}...");
            }
            return self.output(now, std::mem::take(packets));
        }

        // Boss đã chết hoặc rời map
        self.early_penalty_started_at = None;
        self.early_penalty_until = None;
        self.noel_loot_paused_at = None;
        let skip_loot_due_to_ks = if self.boss_seen_in_map {
            self.boss_seen_in_map = false;
            self.last_boss_death_at = now;
            let had_damage = self.damage_started_at.is_some();
            self.damage_started_at = None;
            if !self.active_boss_name.is_empty() {
                let norm = normalized(&self.active_boss_name);
                self.tracked_bosses.retain(|_, t| normalized(&t.name) != norm);
                self.last_alive_normal.remove(&norm);
                self.last_alive_vip.remove(&norm);
            }
            if self.cfg.multi_acc_role > 0 && !self.active_boss_key.is_empty() {
                self.sync_bus.publish_dead(
                    self.cfg.multi_acc_group,
                    &self.active_boss_key,
                    &self.active_boss_name,
                    ctx.map_id,
                    ctx.zone_id,
                    now,
                    ctx.char_id,
                );
            }
            if self.is_van_khi_follow_only() {
                self.push_log(format!(
                    "Boss {} đã hạ/rời map (chế độ chỉ tele theo) -> Kiểm tra nhặt đồ & chuyển boss.",
                    self.active_boss_name
                ));
                false
            } else if self.boss_killed_by_me {
                self.killed_count += 1;
                self.tentative_kill_counted_as_me = false;
                self.push_log(format!(
                    "Đã hạ boss {} (Của mình: {}, Bị KS: {}).",
                    self.active_boss_name, self.killed_count, self.ks_count
                ));
                false
            } else if self.boss_killed_by_other || !had_damage {
                self.ks_count += 1;
                self.boss_killed_by_other = true;
                self.tentative_kill_counted_as_me = false;
                self.push_log(format!(
                    "Boss {} đã bị người khác hạ (Của mình: {}, Bị KS: {}).",
                    self.active_boss_name, self.killed_count, self.ks_count
                ));
                true
            } else {
                self.killed_count += 1;
                self.tentative_kill_counted_as_me = true;
                self.push_log(format!(
                    "Đã hạ boss {} (Của mình: {}, Bị KS: {}).",
                    self.active_boss_name, self.killed_count, self.ks_count
                ));
                false
            }
        } else {
            false
        };
        if self.cfg.auto_pick && !skip_loot_due_to_ks {
            self.reset_loot_trackers();
            self.state = SanBossState::LootItems;
            self.state_entered_at = now;
            self.status_text = "Boss đã hạ -> Chờ & nhặt đồ rơi...".to_string();
        } else {
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = if skip_loot_due_to_ks {
                "Bị KS -> Bỏ nhặt đồ, chuyển boss...".to_string()
            } else {
                "Boss đã hạ -> Chuẩn bị chuyển boss...".to_string()
            };
        }
        self.output(now, std::mem::take(packets))
    }

    fn pick_probe_skill(&self, ctx: &AutoContext<'_>) -> Option<SkillInfo> {
        let mut candidates: Vec<&SkillInfo> = ctx
            .skills
            .iter()
            .filter(|s| {
                s.is_attack_skill()
                    && (s.point > 0
                        || s.template_id == 0
                        || s.template_id == 2
                        || s.template_id == 4)
                    && ctx.mp >= s.mana_needed(ctx.mp_full)
            })
            .collect();
        if !self.cfg.selected_skill_ids.is_empty() {
            let preferred: Vec<&SkillInfo> = candidates
                .iter()
                .copied()
                .filter(|s| self.cfg.selected_skill_ids.contains(&s.template_id))
                .collect();
            if !preferred.is_empty() {
                candidates = preferred;
            }
        }
        candidates
            .into_iter()
            .min_by_key(|s| (s.cool_down.max(0), s.skill_id))
            .cloned()
    }

    /// Di chuyển áp sát sẵn & chọn trước skill khi boss còn bảo hộ (KHÔNG gửi gói tấn công -60).
    fn pre_pk_position(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        boss: &MapCharEntry,
        packets: &mut Vec<Message>,
    ) {
        let Some(probe) = self.pick_probe_skill(ctx) else {
            return;
        };
        let (rx, ry) = effective_skill_range(&probe, self.force_close_range);
        let move_pacing = self.move_pacing_ms();
        if !is_within_range(ctx, boss, rx, ry)
            && now.saturating_sub(self.last_move_at) >= move_pacing
        {
            packets.push(build_char_move(boss.x, boss.y, false));
            self.last_move_at = now;
        }
        if self.selected_skill_template != Some(probe.template_id) {
            packets.push(build_select_skill(probe.template_id as i16));
            self.selected_skill_template = Some(probe.template_id);
        }
    }

    fn pre_pk_engage(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        boss: &MapCharEntry,
        packets: &mut Vec<Message>,
    ) -> bool {
        let Some(probe) = self.pick_probe_skill(ctx) else {
            return false;
        };

        let (rx, ry) = effective_skill_range(&probe, self.force_close_range);
        let move_pacing = self.move_pacing_ms();
        let attack_pacing = self.attack_pacing_ms();
        if !is_within_range(ctx, boss, rx, ry)
            && now.saturating_sub(self.last_move_at) >= move_pacing
        {
            packets.push(build_char_move(boss.x, boss.y, false));
            self.last_move_at = now;
        }
        if self.selected_skill_template != Some(probe.template_id) {
            packets.push(build_select_skill(probe.template_id as i16));
            self.selected_skill_template = Some(probe.template_id);
        }
        if now.saturating_sub(self.last_attack_at) < attack_pacing
            || !self.is_skill_ready(&probe, now, ctx.mp, ctx.mp_full)
        {
            return false;
        }
        let cdir: i8 = if boss.x >= ctx.x { 1 } else { -1 };
        packets.push(build_attack_players(&[boss.char_id], cdir));
        self.skill_last_used_at.insert(probe.skill_id, now);
        self.last_attack_at = now;
        true
    }

    fn attack_char_classic(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        target: &MapCharEntry,
        is_boss_target: bool,
        packets: &mut Vec<Message>,
    ) -> bool {
        if (ctx.x as i32 - target.x as i32).abs() > 48 || (ctx.y as i32 - target.y as i32).abs() > 48
        {
            if now.saturating_sub(self.last_move_at) >= CLASSIC_MOVE_PACING_MS {
                packets.push(build_char_move(target.x, target.y, false));
                self.last_move_at = now;
            }
            return false;
        }
        if now.saturating_sub(self.last_attack_at) < CLASSIC_ATTACK_PACING_MS {
            return false;
        }
        let Some(skill) = self.select_attack_skill_classic(now, ctx) else {
            return false;
        };
        if self.selected_skill_template != Some(skill.template_id) {
            packets.push(build_select_skill(skill.template_id as i16));
            self.selected_skill_template = Some(skill.template_id);
        }
        let cdir: i8 = if target.x >= ctx.x { 1 } else { -1 };
        packets.push(build_attack_players(&[target.char_id], cdir));
        self.skill_last_used_at.insert(skill.skill_id, now);
        self.last_attack_at = now;
        let _ = is_boss_target;
        true
    }

    fn select_attack_skill_classic(&self, now: u64, ctx: &AutoContext<'_>) -> Option<SkillInfo> {
        let ready_skills: Vec<&SkillInfo> = ctx
            .skills
            .iter()
            .filter(|s| {
                s.is_attack_skill()
                    && (s.point > 0 || s.template_id == 0 || s.template_id == 2 || s.template_id == 4)
                    && self.is_skill_ready(s, now, ctx.mp, ctx.mp_full)
            })
            .collect();

        if !self.cfg.selected_skill_ids.is_empty() {
            let preferred: Vec<&SkillInfo> = ready_skills
                .iter()
                .copied()
                .filter(|s| self.cfg.selected_skill_ids.contains(&s.template_id))
                .collect();
            if let Some(best) = pick_best_skill_classic(&preferred) {
                return Some(best);
            }
        }
        pick_best_skill_classic(&ready_skills)
    }

    fn attack_char(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        target: &MapCharEntry,
        is_boss_target: bool,
        packets: &mut Vec<Message>,
    ) -> bool {
        let attack_pacing = self.attack_pacing_ms();
        let move_pacing = self.move_pacing_ms();
        if now.saturating_sub(self.last_attack_at) < attack_pacing {
            if !is_within_range(ctx, target, 48, 48)
                && now.saturating_sub(self.last_move_at) >= move_pacing
            {
                packets.push(build_char_move(target.x, target.y, false));
                self.last_move_at = now;
            }
            return false;
        }
        let Some(skill) = self.select_attack_skill(now, ctx, target) else {
            if !is_within_range(ctx, target, 48, 48)
                && now.saturating_sub(self.last_move_at) >= move_pacing
            {
                packets.push(build_char_move(target.x, target.y, false));
                self.last_move_at = now;
            }
            return false;
        };

        let (rx, ry) = effective_skill_range(&skill, self.force_close_range);
        let in_range = is_within_range(ctx, target, rx, ry);
        if !in_range {
            if now.saturating_sub(self.last_move_at) < move_pacing {
                return false;
            }
            packets.push(build_char_move(target.x, target.y, false));
            self.last_move_at = now;
        } else if is_boss_target && target.type_pk == 5 && !is_within_range(ctx, target, 48, 48) {
            self.ranged_attack_started_at.get_or_insert(now);
        }

        if self.selected_skill_template != Some(skill.template_id) {
            packets.push(build_select_skill(skill.template_id as i16));
            self.selected_skill_template = Some(skill.template_id);
        }
        let cdir: i8 = if target.x >= ctx.x { 1 } else { -1 };
        packets.push(build_attack_players(&[target.char_id], cdir));
        self.skill_last_used_at.insert(skill.skill_id, now);
        self.last_attack_at = now;
        true
    }

    fn select_attack_skill(
        &self,
        now: u64,
        ctx: &AutoContext<'_>,
        target: &MapCharEntry,
    ) -> Option<SkillInfo> {
        let ready_skills: Vec<&SkillInfo> = ctx
            .skills
            .iter()
            .filter(|s| {
                s.is_attack_skill()
                    && (s.point > 0 || s.template_id == 0 || s.template_id == 2 || s.template_id == 4)
                    && self.is_skill_ready(s, now, ctx.mp, ctx.mp_full)
            })
            .collect();

        if !self.cfg.selected_skill_ids.is_empty() {
            let preferred: Vec<&SkillInfo> = ready_skills
                .iter()
                .copied()
                .filter(|s| self.cfg.selected_skill_ids.contains(&s.template_id))
                .collect();
            if let Some(best) = pick_best_skill(
                &preferred,
                ctx,
                target,
                self.selected_skill_template,
                self.force_close_range,
            ) {
                return Some(best);
            }
        }
        pick_best_skill(
            &ready_skills,
            ctx,
            target,
            self.selected_skill_template,
            self.force_close_range,
        )
    }

    fn is_skill_ready(&self, skill: &SkillInfo, now: u64, mp: i32, mp_full: i32) -> bool {
        if mp < skill.mana_needed(mp_full) {
            return false;
        }
        let buffer = self.skill_cooldown_buffer_ms();
        match self.skill_last_used_at.get(&skill.skill_id) {
            Some(&last) => now.saturating_sub(last) > (skill.cool_down.max(0) as u64) + buffer,
            None => true,
        }
    }

    fn try_priority_loot_mid_fight(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> bool {
        if !self.is_mid_fight_priority_loot_active() || ctx.item_maps.is_empty() {
            return false;
        }
        let (mut cur_x, mut cur_y) = effective_pos_after_packets(ctx.x, ctx.y, packets);
        let mut candidates: Vec<&MapItemEntry> = ctx
            .item_maps
            .iter()
            .filter(|item| {
                if item.player_id > 0 && item.player_id != ctx.char_id {
                    return false;
                }
                if self.combat_rejected_loot_ids.contains(&item.item_map_id) {
                    return false;
                }
                if !self.matches_priority_item_filter(item) {
                    return false;
                }
                if let Some(&(attempts, last_at)) = self.combat_pick_attempts.get(&item.item_map_id)
                {
                    if attempts >= MAX_COMBAT_PICK_ATTEMPTS
                        || now.saturating_sub(last_at) < COMBAT_PICK_ITEM_RETRY_MS
                    {
                        return false;
                    }
                }
                true
            })
            .collect();
        if candidates.is_empty() {
            return false;
        }
        if self.early_penalty_until.is_none() && self.noel_loot_paused_at.is_none() {
            self.noel_loot_paused_at = Some(now);
        }
        let total = candidates.len();
        candidates.sort_by_key(|item| {
            let dist = (item.x as i32 - cur_x as i32).abs() + (item.y as i32 - cur_y as i32).abs();
            (dist, item.item_map_id)
        });
        for item in candidates.into_iter().take(COMBAT_PICK_BURST_CAP) {
            if (cur_x as i32 - item.x as i32).abs() > COMBAT_PICK_RANGE
                || (cur_y as i32 - item.y as i32).abs() > COMBAT_PICK_RANGE
            {
                packets.push(build_char_move(
                    item.x,
                    item.y,
                    item.y < cur_y.saturating_sub(24),
                ));
                cur_x = item.x;
                cur_y = item.y;
                self.last_move_at = now;
            }
            packets.push(build_pick_item(item.item_map_id));
            let entry = self
                .combat_pick_attempts
                .entry(item.item_map_id)
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = now;
            self.combat_pick_recent_queue.push_back(item.item_map_id);
            if self.combat_pick_recent_queue.len() > 16 {
                self.combat_pick_recent_queue.pop_front();
            }
        }
        let item_label = if self.is_noel_mode() {
            "quà Noel"
        } else {
            "đồ"
        };
        self.status_text = format!("Ưu tiên nhặt {item_label} (còn {total})...");
        true
    }

    fn try_fast_pick_while_fighting(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        boss: Option<&MapCharEntry>,
        packets: &mut Vec<Message>,
    ) -> usize {
        if !self.cfg.pick_while_fighting
            || self.is_mid_fight_priority_loot_active()
            || ctx.item_maps.is_empty()
        {
            return 0;
        }
        let (mut cur_x, mut cur_y) = effective_pos_after_packets(ctx.x, ctx.y, packets);
        let mut candidates: Vec<&MapItemEntry> = ctx
            .item_maps
            .iter()
            .filter(|item| {
                if item.player_id > 0 && item.player_id != ctx.char_id {
                    return false;
                }
                if self.combat_rejected_loot_ids.contains(&item.item_map_id) {
                    return false;
                }
                if !self.matches_priority_item_filter(item) {
                    return false;
                }
                if let Some(&(attempts, last_at)) = self.combat_pick_attempts.get(&item.item_map_id)
                {
                    if attempts >= MAX_COMBAT_PICK_ATTEMPTS
                        || now.saturating_sub(last_at) < COMBAT_PICK_ITEM_RETRY_MS
                    {
                        return false;
                    }
                }
                true
            })
            .collect();
        if candidates.is_empty() {
            return 0;
        }
        candidates.sort_by_key(|item| {
            let dist = (item.x as i32 - cur_x as i32).abs() + (item.y as i32 - cur_y as i32).abs();
            (dist, item.item_map_id)
        });
        let mut picked = 0usize;
        let mut moved_for_loot = false;
        for item in candidates.into_iter().take(COMBAT_PICK_BURST_CAP) {
            if (cur_x as i32 - item.x as i32).abs() > COMBAT_PICK_RANGE
                || (cur_y as i32 - item.y as i32).abs() > COMBAT_PICK_RANGE
            {
                packets.push(build_char_move(
                    item.x,
                    item.y,
                    item.y < cur_y.saturating_sub(24),
                ));
                cur_x = item.x;
                cur_y = item.y;
                moved_for_loot = true;
                self.last_move_at = now;
            }
            packets.push(build_pick_item(item.item_map_id));
            let entry = self
                .combat_pick_attempts
                .entry(item.item_map_id)
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = now;
            self.combat_pick_recent_queue.push_back(item.item_map_id);
            if self.combat_pick_recent_queue.len() > 16 {
                self.combat_pick_recent_queue.pop_front();
            }
            picked += 1;
        }
        if moved_for_loot {
            if let Some(b) = boss {
                if (cur_x as i32 - b.x as i32).abs() > COMBAT_PICK_RANGE
                    || (cur_y as i32 - b.y as i32).abs() > COMBAT_PICK_RANGE
                {
                    packets.push(build_char_move(
                        b.x,
                        b.y,
                        b.y < cur_y.saturating_sub(24),
                    ));
                    self.last_move_at = now;
                }
            }
        }
        picked
    }

    fn tick_loot_items(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.fast_hunt_mode && now.saturating_sub(self.state_entered_at) < LOOT_DROP_GRACE_MS
        {
            return self.output(now, std::mem::take(packets));
        }
        if now.saturating_sub(self.state_entered_at) >= LOOT_TOTAL_TIMEOUT_MS {
            self.reset_loot_trackers();
            if !self.maybe_trigger_phap_tac(now, ctx) {
                self.state = SanBossState::DelayNextBoss;
                self.state_entered_at = now;
                self.status_text = "Hết thời gian nhặt đồ -> Chuyển boss...".to_string();
            }
            return self.output(now, std::mem::take(packets));
        }

        if let Some((ack_id, sent_at)) = self.pending_ack_item {
            if now.saturating_sub(sent_at) < LOOT_ACK_TIMEOUT_MS {
                self.status_text = "Đang xác nhận nhặt đồ...".to_string();
                return self.output(now, std::mem::take(packets));
            }
            self.pending_ack_item = None;
            let attempts = self.pick_attempts.get(&ack_id).copied().unwrap_or(0);
            if attempts >= MAX_PICK_ATTEMPTS {
                self.rejected_loot_ids.insert(ack_id);
            }
        }

        let move_pacing = self.move_pacing_ms();
        let next_item = self.find_next_loot_item(ctx).cloned();
        if let Some(item) = next_item {
            self.loot_clear_verified_since = None;
            if (ctx.x as i32 - item.x as i32).abs() > 24 || (ctx.y as i32 - item.y as i32).abs() > 24
            {
                if now.saturating_sub(self.last_move_at) >= move_pacing {
                    packets.push(build_char_move(item.x, item.y, false));
                    self.last_move_at = now;
                    self.loot_move_settle_until = now + LOOT_MOVE_SETTLE_MS;
                }
                self.status_text = "Đang chạy tới đồ boss...".to_string();
                return self.output(now, std::mem::take(packets));
            }
            if self.loot_move_settle_until > now || now.saturating_sub(self.last_pick_at) < 180 {
                return self.output(now, std::mem::take(packets));
            }
            let attempts = self.pick_attempts.entry(item.item_map_id).or_insert(0);
            *attempts = attempts.saturating_add(1);
            self.current_pick_item_id = Some(item.item_map_id);
            packets.push(build_pick_item(item.item_map_id));
            self.last_pick_at = now;
            if self.cfg.verify_loot_pickup {
                self.pending_ack_item = Some((item.item_map_id, now));
            }
            self.status_text = "Đang nhặt đồ boss...".to_string();
            return self.output(now, std::mem::take(packets));
        }

        if now.saturating_sub(self.state_entered_at) < LOOT_DROP_GRACE_MS {
            return self.output(now, std::mem::take(packets));
        }

        if self.cfg.verify_loot_pickup {
            let since = *self.loot_clear_verified_since.get_or_insert(now);
            if now.saturating_sub(since) < LOOT_FINAL_VERIFY_MS {
                self.status_text = "Xác minh đã nhặt sạch đồ...".to_string();
                return self.output(now, std::mem::take(packets));
            }
        }
        self.reset_loot_trackers();
        if !self.maybe_trigger_phap_tac(now, ctx) {
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Đã nhặt xong đồ -> Chuyển boss...".to_string();
        }
        self.output(now, std::mem::take(packets))
    }

    fn find_next_loot_item<'a>(&self, ctx: &'a AutoContext<'_>) -> Option<&'a MapItemEntry> {
        let mut best: Option<&'a MapItemEntry> = None;
        let mut best_dist = i32::MAX;
        for item in ctx.item_maps {
            if self.rejected_loot_ids.contains(&item.item_map_id) {
                continue;
            }
            if self.pick_attempts.get(&item.item_map_id).copied().unwrap_or(0) >= MAX_PICK_ATTEMPTS
            {
                continue;
            }
            if !self.matches_priority_item_filter(item) {
                continue;
            }
            let dist = (item.x as i32 - ctx.x as i32).abs() + (item.y as i32 - ctx.y as i32).abs();
            if dist < best_dist {
                best_dist = dist;
                best = Some(item);
            }
        }
        best
    }

    fn tick_delay_next_boss(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        let delay = self.cfg.delay_switch_boss_ms.clamp(50, 30_000) as u64;
        if now.saturating_sub(self.state_entered_at) < delay {
            return self.output(now, vec![]);
        }
        self.clear_active_target();
        if self.maybe_trigger_phap_tac(now, ctx) {
            return self.output(now, vec![]);
        }
        if !self.build_scan_queue(ctx.bag) {
            return self.stop_with_logs(now, "Không tìm thấy máy dò Boss trong hành trang");
        }
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = now;
        self.status_text = "Quét lại máy dò Boss...".to_string();
        self.output(now, vec![])
    }

    fn enter_go_home(&mut self, now: u64, ctx: &AutoContext<'_>) {
        self.clear_active_target();
        if !self.cfg.go_home_when_empty || is_home_map(ctx.map_id) {
            self.state = SanBossState::WaitAtHome;
            self.state_entered_at = now;
            self.status_text = "Hết boss -> Đợi quét lại...".to_string();
            return;
        }
        self.capsule_waiting_list = false;
        self.capsule_retry_count = 0;
        self.state = SanBossState::GoHomeCapsule;
        self.state_entered_at = now;
        self.status_text = "Hết boss -> Đang về nhà...".to_string();
    }

    fn tick_go_home_capsule(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if is_home_map(ctx.map_id) {
            self.state = SanBossState::WaitAtHome;
            self.state_entered_at = now;
            self.status_text = "Đã ở nhà -> Chờ quét lại...".to_string();
            return self.output(now, std::mem::take(packets));
        }
        let slot = find_bag_slot(ctx.bag, ITEM_ID_CAPSULE_VIP)
            .or_else(|| find_bag_slot(ctx.bag, ITEM_ID_CAPSULE_NORMAL));
        let Some(cap_slot) = slot else {
            self.state = SanBossState::WaitAtHome;
            self.state_entered_at = now;
            self.status_text = "Không có Capsule -> Đợi tại chỗ quét lại...".to_string();
            return self.output(now, std::mem::take(packets));
        };
        packets.push(build_use_item(0, 1, cap_slot as i8, -1));
        self.capsule_waiting_list = true;
        self.state = SanBossState::WaitCapsuleHome;
        self.state_entered_at = now;
        self.status_text = "Đang dùng Capsule về nhà...".to_string();
        self.output(now, std::mem::take(packets))
    }

    fn tick_wait_capsule_home(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if is_home_map(ctx.map_id) {
            self.capsule_waiting_list = false;
            self.state = SanBossState::WaitAtHome;
            self.state_entered_at = now;
            self.status_text = "Đã về nhà -> Chờ quét lại...".to_string();
            return self.output(now, vec![]);
        }
        if now.saturating_sub(self.state_entered_at) >= 3500 {
            self.capsule_retry_count += 1;
            if self.capsule_retry_count >= MAX_CAPSULE_RETRIES {
                self.capsule_waiting_list = false;
                self.state = SanBossState::WaitAtHome;
                self.state_entered_at = now;
                self.status_text = "Không về được nhà -> Đợi quét lại...".to_string();
            } else {
                self.state = SanBossState::GoHomeCapsule;
                self.state_entered_at = now;
                self.status_text = "Thử dùng lại Capsule...".to_string();
            }
        }
        self.output(now, vec![])
    }

    fn tick_wait_at_home(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if self.maybe_trigger_phap_tac(now, ctx) {
            return self.output(now, std::mem::take(packets));
        }
        let delay = self.cfg.home_rescan_delay_ms.clamp(200, 60_000) as u64;
        let lead_ms = self.teleport_lead_ms();
        let guard_ok = self.cfg.fast_hunt_mode || now.saturating_sub(self.state_entered_at) >= 500;
        let ready_boss_waiting = guard_ok
            && self.tracked_bosses.values().any(|t| {
                t.alive
                    && is_ready_to_teleport(t.ready_at_ms, now, lead_ms)
                    && !(self.cfg.skip_hao_tai && is_hao_tai_boss_name(&t.name))
            });
        if !ready_boss_waiting && now.saturating_sub(self.state_entered_at) < delay {
            return self.output(now, std::mem::take(packets));
        }
        if !self.build_scan_queue(ctx.bag) {
            return self.stop_with_logs(now, "Không tìm thấy máy dò Boss trong hành trang");
        }
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = now;
        self.status_text = "Đang quét lại Boss...".to_string();
        if self.cfg.fast_hunt_mode {
            self.next_scan_ready_at = 0;
            self.tick_scan_boss(now, ctx, packets)
        } else {
            self.output(now, std::mem::take(packets))
        }
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        self.reset_phap_tac_bag_warning(ctx.bag);
        let mut out = match event {
            AutoEvent::TopList(top) => self.on_top_list(now, ctx, top),
            AutoEvent::CapsuleMaps(maps) => self.on_capsule_maps(now, ctx, maps),
            AutoEvent::ItemAction(req) => self.on_item_action(now, ctx, req),
            AutoEvent::Menu(menu) => self.on_npc_menu(now, ctx, menu),
            AutoEvent::NpcSay(say) => self.on_npc_say(now, ctx, say),
            AutoEvent::ItemRemoved { item_map_id, by_me } => {
                self.on_item_removed(now, item_map_id, by_me)
            }
            AutoEvent::MapCharAdded { char_id }
                if self.cfg.fast_hunt_mode
                    && char_id < 0
                    && self.state == SanBossState::WaitArriveBoss =>
            {
                let mut packets = Vec::new();
                self.tick_wait_arrive_boss(now, ctx, &mut packets)
            }
            AutoEvent::CharTypePkChanged { char_id, type_pk }
                if char_id < 0 && type_pk == 5 =>
            {
                let mut packets = Vec::new();
                match self.state {
                    SanBossState::WaitArriveBoss if self.cfg.fast_hunt_mode => {
                        self.tick_wait_arrive_boss(now, ctx, &mut packets)
                    }
                    SanBossState::FightBoss => {
                        if self.active_boss_char_id == 0 || char_id == self.active_boss_char_id {
                            if self.boss_was_pre_pk && self.pk_unlocked_at.is_none() {
                                self.pk_unlocked_at = Some(now);
                                self.state_entered_at = now;
                            }
                            if self.cfg.fast_hunt_mode {
                                self.last_attack_at = 0;
                                self.tick_fight_boss(now, ctx, &mut packets)
                            } else {
                                self.output(now, packets)
                            }
                        } else {
                            self.output(now, packets)
                        }
                    }
                    _ => self.output(now, packets),
                }
            }
            AutoEvent::CharDamaged {
                attacker_id,
                target_char_id,
                damage,
                is_die,
            } => {
                if self.state == SanBossState::FightBoss
                    && self.active_boss_char_id != 0
                    && target_char_id == self.active_boss_char_id
                {
                    let boss_hp_zero = ctx
                        .map_chars
                        .iter()
                        .find(|c| c.char_id == target_char_id)
                        .is_none_or(|c| c.hp <= 0 || c.is_dead);
                    let is_my_hit = attacker_id == ctx.char_id || attacker_id == -ctx.char_id;
                    if is_my_hit {
                        if damage > 0
                            && self.damage_started_at.is_none()
                            && self.early_penalty_until.is_none()
                        {
                            self.damage_started_at = Some(now);
                        }
                        if is_die || boss_hp_zero {
                            self.boss_killed_by_me = true;
                            self.boss_killed_by_other = false;
                        }
                    } else if (is_die || boss_hp_zero) && attacker_id != 0 && !self.boss_killed_by_me
                    {
                        self.boss_killed_by_other = true;
                    }
                }
                self.output(now, vec![])
            }
            AutoEvent::ChatMap { char_id, text } => {
                if (char_id == ctx.char_id || char_id == self.active_boss_char_id)
                    && is_early_attack_penalty_text(text)
                {
                    self.trigger_early_attack_penalty(now);
                }
                self.output(now, vec![])
            }
            AutoEvent::MapCharGone { char_id }
                if self.cfg.fast_hunt_mode
                    && self.state == SanBossState::FightBoss
                    && char_id == self.active_boss_char_id =>
            {
                let mut packets = Vec::new();
                self.tick_fight_boss(now, ctx, &mut packets)
            }
            AutoEvent::MapItemAdded { .. }
                if self.state == SanBossState::FightBoss
                    && (self.cfg.pick_while_fighting || self.is_mid_fight_priority_loot_active()) =>
            {
                let mut packets = Vec::new();
                if self.is_mid_fight_priority_loot_active() {
                    self.try_priority_loot_mid_fight(now, ctx, &mut packets);
                } else {
                    let boss = find_target_boss_in_map(
                        ctx,
                        self.active_boss_char_id,
                        &self.active_boss_name,
                        true,
                        self.cfg.skip_hao_tai,
                    )
                    .cloned();
                    self.try_fast_pick_while_fighting(now, ctx, boss.as_ref(), &mut packets);
                }
                self.output(now, packets)
            }
            AutoEvent::MapItemAdded { .. }
                if self.cfg.fast_hunt_mode && self.state == SanBossState::LootItems =>
            {
                let mut packets = Vec::new();
                self.tick_loot_items(now, ctx, &mut packets)
            }
            AutoEvent::Info(text) => self.on_server_info(now, ctx, text),
            _ => self.output(now, vec![]),
        };
        out.san_boss_stats = Some(self.telemetry(now, ctx.bag));
        out
    }

    fn on_top_list(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        top: &TopListPacket,
    ) -> AutoTickOutput {
        if self.state != SanBossState::WaitBossList || !is_boss_top_name(&top.top_name) {
            return self.output(now, vec![]);
        }
        self.consecutive_stuck_cycles = 0;
        self.cleanup_expired_skips(now);

        let is_vip = top.top_name.trim().eq_ignore_ascii_case("Boss VIP");
        let selected_set = if is_vip {
            selected_name_set(&self.cfg.selected_bosses_vip)
        } else {
            selected_name_set(&self.cfg.selected_bosses_normal)
        };
        if selected_set.is_empty() {
            if is_vip && !self.warned_empty_vip {
                self.warned_empty_vip = true;
                self.push_log("Chưa chọn boss nào cho máy dò Boss VIP (1728).".to_string());
            } else if !is_vip && !self.warned_empty_normal {
                self.warned_empty_normal = true;
                self.push_log("Chưa chọn boss nào cho máy dò Boss thường (1296).".to_string());
            }
        }

        let is_initial = if is_vip {
            !self.initial_scan_done_vip
        } else {
            !self.initial_scan_done_normal
        };
        let mut new_alive = HashSet::new();

        for entry in &top.entries {
            let norm = normalized(&entry.name);
            if !selected_set.contains(&norm) {
                continue;
            }
            if self.cfg.skip_hao_tai && is_hao_tai_boss_name(&entry.name) {
                self.tracked_bosses.remove(&queue_key(is_vip, &norm));
                continue;
            }
            let qkey = queue_key(is_vip, &norm);
            if entry.is_alive() {
                new_alive.insert(norm.clone());
                let was_alive = if is_vip {
                    self.last_alive_vip.contains(&norm)
                } else {
                    self.last_alive_normal.contains(&norm)
                };
                if let Some(tracked) = self.tracked_bosses.get_mut(&qkey) {
                    tracked.name = entry.name.clone();
                    tracked.alive = true;
                    tracked.info = entry.info.clone();
                } else {
                    let ready_at_ms = if is_initial || was_alive {
                        now
                    } else {
                        now + BOSS_SPAWN_IMMUNITY_MS
                    };
                    self.tracked_bosses.insert(
                        qkey,
                        TrackedBoss {
                            name: entry.name.clone(),
                            is_vip,
                            ready_at_ms,
                            announced_at_ms: None,
                            alive: true,
                            info: entry.info.clone(),
                        },
                    );
                }
            } else {
                // Nếu thông báo -25 vừa nổ trong vòng 2s trước khi -96 kịp cập nhật thì giữ lại đếm ngược
                let keep_recent = self
                    .tracked_bosses
                    .get(&qkey)
                    .and_then(|t| t.announced_at_ms)
                    .is_some_and(|at| now.saturating_sub(at) < 2000);
                if !keep_recent {
                    self.tracked_bosses.remove(&qkey);
                }
            }
        }

        self.tracked_bosses.retain(|_, t| {
            if t.is_vip != is_vip {
                return true;
            }
            let norm = normalized(&t.name);
            new_alive.contains(&norm)
                || t.announced_at_ms
                    .is_some_and(|at| now.saturating_sub(at) < 2000)
        });
        if is_vip {
            self.initial_scan_done_vip = true;
            self.last_alive_vip = new_alive;
        } else {
            self.initial_scan_done_normal = true;
            self.last_alive_normal = new_alive;
        }

        let lead_ms = self.teleport_lead_ms();
        let mut kept_reroll_target = false;
        let mut chosen_entry: Option<&TopBossEntry> = None;
        if self.reroll_requested && !self.active_boss_key.is_empty() {
            let found = top.entries.iter().find(|entry| {
                entry.is_alive()
                    && !(self.cfg.skip_hao_tai && is_hao_tai_boss_name(&entry.name))
                    && boss_favorite_key(entry) == self.active_boss_key
            });
            if let Some(entry) = found {
                let qkey = queue_key(is_vip, &normalized(&entry.name));
                let ready = self
                    .tracked_bosses
                    .get(&qkey)
                    .is_some_and(|t| is_ready_to_teleport(t.ready_at_ms, now, lead_ms));
                if ready {
                    chosen_entry = Some(entry);
                    kept_reroll_target = true;
                } else {
                    self.reroll_requested = false;
                    self.reroll_attempt_count = 0;
                }
            } else {
                if self.cfg.multi_acc_role > 0 {
                    self.sync_bus.publish_dead(
                        self.cfg.multi_acc_group,
                        &self.active_boss_key,
                        &self.active_boss_name,
                        ctx.map_id,
                        ctx.zone_id,
                        now,
                        ctx.char_id,
                    );
                }
                self.push_log(format!(
                    "Boss {} đã biến mất/chết -> Tự chuyển boss khác.",
                    self.active_boss_name
                ));
                self.reroll_requested = false;
                self.reroll_attempt_count = 0;
            }
        }
        if chosen_entry.is_none() && matches!(self.cfg.multi_acc_role, 2 | 3) {
            let mut best_hint: Option<String> = None;
            let team_pick = top.entries.iter().find(|entry| {
                if !entry.is_alive()
                    || (self.cfg.skip_hao_tai && is_hao_tai_boss_name(&entry.name))
                {
                    return false;
                }
                let norm = normalized(&entry.name);
                if !selected_set.contains(&norm) {
                    return false;
                }
                let skip_key = boss_favorite_key(entry);
                if self
                    .skip_cooldown_until
                    .get(&skip_key)
                    .is_some_and(|&until| until > now)
                {
                    return false;
                }
                let qkey = queue_key(is_vip, &norm);
                let ready = self
                    .tracked_bosses
                    .get(&qkey)
                    .is_some_and(|t| is_ready_to_teleport(t.ready_at_ms, now, lead_ms));
                if !ready {
                    return false;
                }
                if let Some(synced) = self.sync_bus.find_entry(
                    self.cfg.multi_acc_group,
                    &skip_key,
                    now,
                    SYNC_ALIVE_TTL_MS,
                    SYNC_DEAD_TTL_MS,
                ) {
                    if synced.alive {
                        best_hint = Some(format!("Team: M{} K{}", synced.map_id, synced.zone_id));
                        return true;
                    }
                }
                false
            });
            if let Some(entry) = team_pick {
                if let Some(h) = best_hint {
                    self.last_synced_hint = h;
                }
                chosen_entry = Some(entry);
            }
        }
        if chosen_entry.is_none() {
            let scout_bus = if self.cfg.multi_acc_role == 1 {
                Some((&*self.sync_bus, self.cfg.multi_acc_group))
            } else {
                None
            };
            chosen_entry = select_next_ready_boss_for_role(
                &top.entries,
                &selected_set,
                &self.skip_cooldown_until,
                &self.tracked_bosses,
                is_vip,
                self.cfg.skip_hao_tai,
                lead_ms,
                now,
                scout_bus,
            );
        }
        if let Some(entry) = chosen_entry {
            self.active_boss_name = entry.name.clone();
            self.active_boss_key = boss_favorite_key(entry);
            self.active_boss_char_id = 0;
            self.active_boss_initial_hp = -1;
            self.boss_seen_in_map = false;
            self.damage_started_at = None;
            self.reset_fight_trackers();
            self.map_before_teleport = ctx.map_id;
            self.zone_before_teleport = ctx.zone_id;
            self.has_map_changed_since_tp = false;
            self.map_loaded_at = None;
            self.waiting_sync_zone_jump = false;
            self.sync_jump_target_zone = -1;
            self.active_detector_item_id = Some(if is_vip {
                ITEM_ID_BOSS_DETECTOR_VIP
            } else {
                ITEM_ID_BOSS_DETECTOR_NORMAL
            });
            self.reroll_requested = false;
            if !kept_reroll_target {
                self.reroll_attempt_count = 0;
            }
            self.scan_retry_count = 0;

            let pkt = if top.type_top != 0 {
                build_send_top(&top.top_name, entry.index as i8)
            } else {
                build_send_thach_dau(entry.p_id)
            };

            self.state = SanBossState::WaitArriveBoss;
            self.state_entered_at = now;
            let max_attempts = self.cfg.max_reroll_attempts.clamp(1, 100);
            if kept_reroll_target {
                self.status_text = format!(
                    "Dò lại ({}/{max_attempts}): {}",
                    self.reroll_attempt_count, self.active_boss_name
                );
            } else {
                self.status_text = format!("Đang bay tới: {}", self.active_boss_name);
                self.push_log(format!(
                    "Chọn {} [{}] -> Đang bay tới...",
                    self.active_boss_name,
                    if is_vip { "VIP 1728" } else { "Thường 1296" }
                ));
            }
            return self.output(now, vec![pkt]);
        }

        self.reroll_requested = false;
        self.reroll_attempt_count = 0;

        let earliest_wait = self
            .tracked_bosses
            .values()
            .filter(|t| t.alive && !is_ready_to_teleport(t.ready_at_ms, now, lead_ms))
            .min_by_key(|t| t.ready_at_ms)
            .map(|t| (t.name.clone(), t.ready_at_ms.saturating_sub(now).div_ceil(1000)));

        // Không có boss sẵn sàng trên máy dò này -> thử máy tiếp theo hoặc về nhà
        self.scan_queue_index += 1;
        self.scan_retry_count = 0;
        if self.scan_queue_index < self.scan_queue.len() {
            self.state = SanBossState::ScanBoss;
            self.state_entered_at = now;
            self.next_scan_ready_at = now + self.detector_switch_pacing_ms();
            self.status_text = "Máy 1 chưa có boss sẵn sàng -> Quét máy tiếp theo...".to_string();
        } else {
            let boss_soon = self.cfg.fast_hunt_mode
                && self.tracked_bosses.values().any(|t| {
                    t.alive
                        && !(self.cfg.skip_hao_tai && is_hao_tai_boss_name(&t.name))
                        && t.ready_at_ms.saturating_sub(now) <= STAY_IN_MAP_FOR_UPCOMING_BOSS_MS
                });
            if boss_soon {
                self.clear_active_target();
                self.state = SanBossState::WaitAtHome;
                self.state_entered_at = now;
                self.status_text = "Boss sắp ra -> Đợi tại chỗ...".to_string();
            } else {
                self.enter_go_home(now, ctx);
            }
            if let Some((bname, sec)) = earliest_wait {
                self.status_text = format!("Chờ {bname} còn {sec}s (bay khi <={lead_ms}ms)...");
            }
        }
        self.output(now, vec![])
    }

    fn on_capsule_maps(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        maps: &[CapsuleDestination],
    ) -> AutoTickOutput {
        if self.state == SanBossState::PhapTacTravel {
            let step = self.phap_tac_xmap.on_capsule_list(now, ctx.map_id, maps);
            if let Some(log) = step.log {
                self.push_log(log);
            }
            if step.blocked {
                self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
                self.return_to_scan_boss(now, "Xmap Vách núi đen bị chặn -> Quay lại Săn Boss...");
                return self.output(now, vec![]);
            }
            if !step.status_label.is_empty() {
                self.status_text = format!("Pháp Tắc: {}", step.status_label);
            }
            return self.output(now, step.packets);
        }
        if self.state != SanBossState::WaitCapsuleHome || !self.capsule_waiting_list {
            return self.output(now, vec![]);
        }
        self.capsule_waiting_list = false;
        let preferred_home = match ctx.gender {
            0 => "nhà gôhan",
            1 => "nhà moori",
            _ => "nhà broly",
        };
        let home_idx = maps
            .iter()
            .position(|m| m.map_name.to_lowercase().contains(preferred_home))
            .or_else(|| {
                maps.iter()
                    .position(|m| m.map_name.to_lowercase().contains("nhà"))
            });
        if let Some(idx) = home_idx {
            self.status_text = "Đang bay về nhà...".to_string();
            return self.output(now, vec![build_capsule_select(idx as u8)]);
        }
        self.state = SanBossState::WaitAtHome;
        self.state_entered_at = now;
        self.status_text = "Không thấy Nhà trong Capsule -> Đợi quét lại...".to_string();
        self.output(now, vec![])
    }

    fn on_item_removed(
        &mut self,
        now: u64,
        item_map_id: i16,
        by_me: bool,
    ) -> AutoTickOutput {
        self.combat_pick_attempts.remove(&item_map_id);
        self.combat_rejected_loot_ids.remove(&item_map_id);
        self.combat_pick_recent_queue.retain(|&id| id != item_map_id);
        if by_me && matches!(self.state, SanBossState::FightBoss | SanBossState::LootItems) {
            self.picked_item_count = self.picked_item_count.saturating_add(1);
        }
        if by_me && self.state == SanBossState::LootItems {
            self.loot_picked_any_by_me = true;
        }
        if self.state == SanBossState::LootItems
            && self.pending_ack_item.is_some_and(|(id, _)| id == item_map_id)
        {
            self.pending_ack_item = None;
            self.last_pick_at = 0;
        }
        self.output(now, vec![])
    }

    fn trigger_early_attack_penalty(&mut self, now: u64) {
        if !self.cfg.pause_on_early_attack_penalty || self.state != SanBossState::FightBoss {
            return;
        }
        let wait_ms = self.cfg.early_attack_penalty_wait_ms.clamp(500, 30_000) as u64;
        let was_paused = self.early_penalty_until.is_some_and(|u| u > now);
        if !was_paused {
            self.early_penalty_started_at = Some(now);
            self.push_log(format!(
                "Phạt đánh sớm -> Ngừng đánh {}ms (không tính vào timeout dame).",
                wait_ms
            ));
        }
        self.early_penalty_until = Some(now.saturating_add(wait_ms));
    }

    fn record_spawn_announcement(&mut self, now: u64, text: &str) {
        let Some(spawned_name) = extract_spawned_boss_name(text) else {
            return;
        };
        if self.cfg.skip_hao_tai && is_hao_tai_boss_name(&spawned_name) {
            return;
        }
        let norm = normalized(&spawned_name);
        let in_normal = self
            .cfg
            .selected_bosses_normal
            .iter()
            .any(|s| normalized(s) == norm);
        let in_vip = self
            .cfg
            .selected_bosses_vip
            .iter()
            .any(|s| normalized(s) == norm);

        for (is_vip, matched) in [(false, in_normal), (true, in_vip)] {
            if !matched {
                continue;
            }
            let qkey = queue_key(is_vip, &norm);
            self.tracked_bosses.insert(
                qkey,
                TrackedBoss {
                    name: spawned_name.clone(),
                    is_vip,
                    ready_at_ms: now + BOSS_SPAWN_IMMUNITY_MS,
                    announced_at_ms: Some(now),
                    alive: true,
                    info: "Mới xuất hiện (chờ 15s)".to_string(),
                },
            );
            self.push_log(format!(
                "Hàng đợi Boss: {spawned_name} vừa xuất hiện -> đếm ngược 15s."
            ));
        }
    }

    fn on_server_info(&mut self, now: u64, ctx: &AutoContext<'_>, text: &str) -> AutoTickOutput {
        self.record_spawn_announcement(now, text);
        if is_early_attack_penalty_text(text) {
            self.trigger_early_attack_penalty(now);
        }
        if is_boss_kill_reward_text(text) {
            if self.state == SanBossState::FightBoss {
                self.boss_killed_by_me = true;
                self.boss_killed_by_other = false;
            } else if matches!(
                self.state,
                SanBossState::LootItems | SanBossState::DelayNextBoss
            ) && now.saturating_sub(self.last_boss_death_at) <= 2_000
                && !self.boss_killed_by_me
            {
                self.boss_killed_by_me = true;
                if self.boss_killed_by_other {
                    self.boss_killed_by_other = false;
                    self.ks_count = self.ks_count.saturating_sub(1);
                    self.killed_count += 1;
                }
                self.tentative_kill_counted_as_me = false;
            }
        }
        let lower = text.to_lowercase();
        if self.state == SanBossState::WaitArriveBoss && self.waiting_sync_zone_jump {
            let is_zone_deny = lower.contains("không thể đổi")
                || lower.contains("khong the doi")
                || lower.contains("vui lòng đợi")
                || lower.contains("vui long doi")
                || lower.contains("chờ ")
                || lower.contains("cho ")
                || lower.contains("giây")
                || lower.contains("giay")
                || lower.contains("lúc này")
                || lower.contains("luc nay")
                || lower.contains("khu vực đã đầy")
                || lower.contains("khu vuc da day")
                || lower.contains("đã đầy")
                || lower.contains("da day");
            if is_zone_deny {
                let is_full = lower.contains("đã đầy") || lower.contains("da day");
                let cd_ms = if is_full {
                    2_000
                } else {
                    BossSyncBus::parse_zone_cooldown_ms(&lower, ZONE_CHANGE_COOLDOWN_MS)
                };
                if !is_full {
                    self.zone_change_ready_at = now.saturating_add(cd_ms);
                }
                self.waiting_sync_zone_jump = false;
                self.sync_jump_target_zone = -1;
                let max_attempts = self.cfg.max_reroll_attempts.clamp(1, 100) as u32;
                if self.cfg.detector_reroll
                    && self.active_detector_item_id.is_some()
                    && self.reroll_attempt_count < max_attempts
                {
                    self.reroll_attempt_count = self.reroll_attempt_count.saturating_add(1);
                    self.total_reroll_count = self.total_reroll_count.saturating_add(1);
                    self.reroll_requested = true;
                    self.state = SanBossState::ScanBoss;
                    self.state_entered_at = now;
                    self.next_scan_ready_at = 0;
                    self.status_text = if is_full {
                        "Khu đầy -> Dò lại máy dò...".to_string()
                    } else {
                        format!("Khu chờ {}s -> Dò lại máy dò...", cd_ms / 1000)
                    };
                } else if self.cfg.detector_reroll && self.active_detector_item_id.is_none() {
                    self.reroll_requested = false;
                    self.state = SanBossState::ScanBoss;
                    self.state_entered_at = now;
                    self.next_scan_ready_at = 0;
                    self.status_text = if is_full {
                        "Khu đầy -> Mở máy dò...".to_string()
                    } else {
                        format!("Khu chờ {}s -> Mở máy dò...", cd_ms / 1000)
                    };
                } else {
                    self.status_text = if is_full {
                        "Khu đầy -> Chờ...".to_string()
                    } else {
                        format!("Đổi khu cooldown ({}s)...", cd_ms / 1000)
                    };
                }
            }
        } else if self.state == SanBossState::WaitArriveBoss
            && (lower.contains("không thể dịch chuyển")
                || lower.contains("khong the dich chuyen")
                || lower.contains("boss đã chết")
                || lower.contains("boss da chet")
                || lower.contains("không tìm thấy")
                || lower.contains("khu vực đã đầy")
                || lower.contains("khu vuc da day"))
        {
            if (lower.contains("boss đã chết") || lower.contains("boss da chet"))
                && self.cfg.multi_acc_role > 0
                && !self.active_boss_key.is_empty()
            {
                self.sync_bus.publish_dead(
                    self.cfg.multi_acc_group,
                    &self.active_boss_key,
                    &self.active_boss_name,
                    ctx.map_id,
                    ctx.zone_id,
                    now,
                    ctx.char_id,
                );
            }
            if !self.active_boss_key.is_empty() {
                self.skip_cooldown_until
                    .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
            }
            self.reroll_requested = false;
            self.reroll_attempt_count = 0;
            self.push_log(format!("Không thể tới {}: {text}", self.active_boss_name));
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Không thể tới boss -> Đổi boss...".to_string();
        } else if self.state == SanBossState::FightBoss
            && (self.cfg.pick_while_fighting || self.is_mid_fight_priority_loot_active())
            && is_pick_rejected_info(&lower)
        {
            let allow_reject = self.is_mid_fight_priority_loot_active()
                || (!lower.contains("hành trang") && !lower.contains("hanh trang"));
            if allow_reject {
                let target_idx = self
                    .combat_pick_recent_queue
                    .iter()
                    .position(|id| ctx.item_maps.iter().any(|it| it.item_map_id == *id));
                let rejected_id = match target_idx {
                    Some(idx) => self.combat_pick_recent_queue.remove(idx),
                    None => self.combat_pick_recent_queue.pop_front(),
                };
                if let Some(id) = rejected_id {
                    self.combat_rejected_loot_ids.insert(id);
                }
            }
        } else if self.state == SanBossState::LootItems
            && self.cfg.verify_loot_pickup
            && is_pick_rejected_info(&lower)
        {
            if (lower.contains("người khác") || lower.contains("nguoi khac"))
                && !self.loot_other_owner_rejected
            {
                self.loot_other_owner_rejected = true;
                if self.tentative_kill_counted_as_me
                    && !self.boss_killed_by_me
                    && !self.loot_picked_any_by_me
                {
                    self.tentative_kill_counted_as_me = false;
                    self.killed_count = self.killed_count.saturating_sub(1);
                    self.ks_count += 1;
                    self.push_log(format!(
                        "Vật phẩm thuộc người khác -> Chuyển sang Bị KS (Của mình: {}, Bị KS: {}).",
                        self.killed_count, self.ks_count
                    ));
                }
            }
            if let Some((ack_id, _)) = self.pending_ack_item.take() {
                if !lower.contains("hành trang") && !lower.contains("hanh trang") {
                    self.rejected_loot_ids.insert(ack_id);
                }
                self.last_pick_at = 0;
            }
        } else if matches!(
            self.state,
            SanBossState::PhapTacWaitMenu | SanBossState::PhapTacWaitConfirmResult
        ) {
            if let Some(pct) = parse_phap_tac_progress_pct(text) {
                self.phap_tac_progress_pct = Some(pct);
            }
            if phap_tac_text_lacks_ruby(text) {
                self.enter_phap_tac_ruby_box(now, ctx);
            } else if phap_tac_text_lacks_orbs(text) {
                self.push_log(format!(
                    "Auto Lĩnh Hội: Thiếu Thần Châu ({text}) -> Quay lại Săn Boss."
                ));
                self.return_to_scan_boss(now, "Chưa đủ 18 Thần Châu -> Quay lại Săn Boss...");
            } else if self.state == SanBossState::PhapTacWaitConfirmResult {
                let folded = fold_vietnamese_ascii(&strip_color_tags(text));
                if folded.contains("linh hoi")
                    || folded.contains("thanh cong")
                    || folded.contains("phap tac")
                    || folded.contains("tien do")
                {
                    self.mark_phap_tac_confirm_success(now);
                }
            }
        }
        self.output(now, vec![])
    }

    fn is_phap_tac_state(&self) -> bool {
        matches!(
            self.state,
            SanBossState::PhapTacDiscardExcess
                | SanBossState::PhapTacTravel
                | SanBossState::PhapTacOpenNpc
                | SanBossState::PhapTacWaitMenu
                | SanBossState::PhapTacWaitConfirmResult
                | SanBossState::PhapTacUseRubyBox
        )
    }

    fn reset_phap_tac_transient(&mut self) {
        self.phap_tac_xmap.reset(PHAP_TAC_MAP_ID);
        self.phap_tac_discard_targets.clear();
        self.phap_tac_pending_discard = None;
        self.phap_tac_discard_next_at = 0;
        self.phap_tac_discard_failures = 0;
        self.phap_tac_discarded_session = 0;
        self.phap_tac_menu_step = PhapTacMenuStep::WaitRootMenu;
        self.phap_tac_retry_count = 0;
        self.phap_tac_total_orbs_before = 0;
        self.phap_tac_confirm_confirmed = false;
        self.phap_tac_confirm_done_at = 0;
        self.phap_tac_ruby_target = 0;
        self.phap_tac_ruby_left = 0;
        self.phap_tac_ruby_pending = None;
        self.phap_tac_ruby_last_use_at = 0;
        self.phap_tac_ruby_no_progress = 0;
        self.phap_tac_ruby_rounds_since_success = 0;
    }

    fn reset_phap_tac_bag_warning(&mut self, bag: &[Option<BagItem>]) {
        if self.phap_tac_bag_full_warned && !is_bag_full(bag) {
            self.phap_tac_bag_full_warned = false;
        }
    }

    fn phap_tac_state_label(&self, phap_tac_types_owned: u8) -> String {
        if !self.cfg.auto_linh_hoi_phap_tac {
            "Đang tắt".to_string()
        } else if self.phap_tac_suspended {
            format!("Tạm bỏ qua: {}", self.phap_tac_suspend_reason)
        } else {
            match self.state {
                SanBossState::PhapTacDiscardExcess => {
                    format!("Dọn túi thừa ({}/18)", phap_tac_types_owned)
                }
                SanBossState::PhapTacTravel => "Đang bay về Vách núi đen (20)".to_string(),
                SanBossState::PhapTacOpenNpc => "Đang mở NPC Vua Vegeta (15)".to_string(),
                SanBossState::PhapTacWaitMenu => match self.phap_tac_menu_step {
                    PhapTacMenuStep::WaitRootMenu => "Đang chọn Lĩnh hội Pháp Tắc".to_string(),
                    PhapTacMenuStep::WaitConfirmMenu => "Đang xác nhận Đồng ý".to_string(),
                },
                SanBossState::PhapTacWaitConfirmResult => {
                    if self.phap_tac_confirm_confirmed {
                        "Lĩnh hội thành công!".to_string()
                    } else {
                        "Chờ xác nhận lĩnh hội...".to_string()
                    }
                }
                SanBossState::PhapTacUseRubyBox => {
                    format!("Đang mở Hộp Hồng Ngọc (còn {})", self.phap_tac_ruby_left)
                }
                _ => format!("Đang gom ({}/18)", phap_tac_types_owned),
            }
        }
    }

    fn return_to_scan_boss(&mut self, now: u64, status: &str) {
        self.reset_phap_tac_transient();
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = now;
        self.status_text = status.to_string();
    }

    fn suspend_phap_tac(&mut self, now: u64, reason: impl Into<String>) {
        let reason = reason.into();
        self.phap_tac_suspended = true;
        self.phap_tac_suspend_reason = reason.clone();
        self.push_log(format!(
            "Auto Lĩnh Hội tạm bỏ qua ({reason}) -> Quay lại Auto Săn Boss."
        ));
        self.return_to_scan_boss(now, "Tạm bỏ qua Lĩnh Hội -> Quay lại Săn Boss...");
    }

    fn enter_phap_tac_travel_or_npc(&mut self, now: u64, ctx: &AutoContext<'_>) {
        self.clear_active_target();
        self.phap_tac_pending_discard = None;
        self.phap_tac_discard_targets.clear();
        self.phap_tac_xmap.reset(PHAP_TAC_MAP_ID);
        if ctx.map_id == PHAP_TAC_MAP_ID {
            self.state = SanBossState::PhapTacOpenNpc;
            self.state_entered_at = now;
            self.status_text = "Đủ 18/18 Thần Châu -> Mở NPC Vua Vegeta (15)...".to_string();
        } else {
            self.state = SanBossState::PhapTacTravel;
            self.state_entered_at = now;
            self.status_text = "Đủ 18/18 Thần Châu -> Bay về Vách núi đen (20)...".to_string();
        }
    }

    fn maybe_trigger_phap_tac(&mut self, now: u64, ctx: &AutoContext<'_>) -> bool {
        if !self.cfg.auto_linh_hoi_phap_tac || self.phap_tac_suspended {
            return false;
        }
        if has_full_phap_tac_set(ctx.bag) && now >= self.phap_tac_retry_cooldown_until {
            self.phap_tac_retry_count = 0;
            self.phap_tac_ruby_rounds_since_success = 0;
            self.push_log(
                "Auto Lĩnh Hội: Đủ 18/18 Thần Châu -> Về Vách núi đen (20) lĩnh hội Pháp Tắc."
                    .to_string(),
            );
            self.enter_phap_tac_travel_or_npc(now, ctx);
            return true;
        }
        if is_bag_full(ctx.bag) && now >= self.phap_tac_discard_cooldown_until {
            let top_k = self.cfg.linh_hoi_discard_types_count.clamp(1, 18) as usize;
            let min_keep = i64::from(self.cfg.linh_hoi_min_keep_per_item.clamp(1, 99));
            let targets = select_phap_tac_discard_types(ctx.bag, top_k, min_keep);
            if !targets.is_empty() {
                let phap_tac_types_owned = count_phap_tac_types(ctx.bag);
                let ids_str = targets
                    .iter()
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.clear_active_target();
                self.phap_tac_discard_targets = targets;
                self.phap_tac_pending_discard = None;
                self.phap_tac_discard_next_at = now;
                self.phap_tac_discard_failures = 0;
                self.phap_tac_discarded_session = 0;
                self.state = SanBossState::PhapTacDiscardExcess;
                self.state_entered_at = now;
                self.status_text = format!("Đầy túi ({}/18) -> Dọn bớt ID [{ids_str}]...", phap_tac_types_owned);
                self.push_log(format!(
                    "Auto Lĩnh Hội: Hành trang đầy ({}/18 loại) -> Bỏ bớt các ID [{ids_str}], giữ tối thiểu {min_keep}/loại.",
                    phap_tac_types_owned
                ));
                return true;
            }
            if !self.phap_tac_bag_full_warned {
                self.phap_tac_bag_full_warned = true;
                self.push_log(format!(
                    "Auto Lĩnh Hội: Hành trang đầy nhưng không có Thần Châu nào vượt mức giữ tối thiểu ({min_keep}) -> Bỏ qua vứt, tiếp tục săn boss."
                ));
            }
        }
        false
    }

    fn tick_phap_tac_discard_excess(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac {
            self.return_to_scan_boss(now, "Đã tắt Auto Lĩnh Hội -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if has_full_phap_tac_set(ctx.bag) {
            self.phap_tac_retry_count = 0;
            self.phap_tac_ruby_rounds_since_success = 0;
            self.enter_phap_tac_travel_or_npc(now, ctx);
            return self.output(now, std::mem::take(packets));
        }

        if let Some(p) = self.phap_tac_pending_discard.clone() {
            let still_same = ctx
                .bag
                .get(p.slot)
                .and_then(Option::as_ref)
                .is_some_and(|it| it.template_id == p.template_id && it.quantity == p.quantity);
            if !still_same {
                self.phap_tac_pending_discard = None;
                self.phap_tac_discard_failures = 0;
                self.phap_tac_discarded_session =
                    self.phap_tac_discarded_session.saturating_add(1);
                self.phap_tac_discard_next_at = now + PHAP_TAC_DISCARD_PACING_MS;
            } else if now.saturating_sub(p.since) < PHAP_TAC_DISCARD_TIMEOUT_MS {
                self.status_text = format!(
                    "Chờ xác nhận vứt Thần Châu {} (ô {})...",
                    p.template_id, p.slot
                );
                return self.output(now, std::mem::take(packets));
            } else {
                self.phap_tac_pending_discard = None;
                self.phap_tac_discard_failures = self.phap_tac_discard_failures.saturating_add(1);
                if self.phap_tac_discard_failures >= PHAP_TAC_MAX_RETRIES {
                    self.phap_tac_discard_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
                    self.push_log(
                        "Auto Lĩnh Hội: Vứt Thần Châu thừa không có phản hồi -> Tạm quay lại săn boss."
                            .to_string(),
                    );
                    self.return_to_scan_boss(now, "Vứt đồ quá hạn -> Quay lại Săn Boss...");
                    return self.output(now, std::mem::take(packets));
                }
                self.phap_tac_discard_next_at = now + PHAP_TAC_DISCARD_PACING_MS;
            }
        }

        if now < self.phap_tac_discard_next_at {
            return self.output(now, std::mem::take(packets));
        }

        let min_keep = i64::from(self.cfg.linh_hoi_min_keep_per_item.clamp(1, 99));
        if let Some((slot, tid, qty)) =
            find_next_phap_tac_discard_slot(ctx.bag, &self.phap_tac_discard_targets, min_keep)
        {
            self.phap_tac_pending_discard = Some(PendingPhapTacDiscard {
                slot,
                template_id: tid,
                quantity: qty,
                since: now,
                confirmed: false,
            });
            packets.push(build_use_item(1, 1, slot as u8 as i8, -1));
            self.status_text = format!("Đang vứt Thần Châu thừa ID {tid} (ô {slot})...");
            return self.output(now, std::mem::take(packets));
        }

        self.push_log(format!(
            "Auto Lĩnh Hội: Đã dọn xong {} ô Thần Châu thừa (giữ tối thiểu {min_keep}/loại) -> Tiếp tục săn boss.",
            self.phap_tac_discarded_session
        ));
        self.phap_tac_discard_cooldown_until = now + 2_000;
        self.return_to_scan_boss(now, "Đã dọn túi -> Quét lại Boss...");
        self.output(now, std::mem::take(packets))
    }

    fn tick_phap_tac_travel(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac || !has_full_phap_tac_set(ctx.bag) {
            self.return_to_scan_boss(now, "Chưa đủ 18 Thần Châu -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if ctx.map_id == PHAP_TAC_MAP_ID {
            self.state = SanBossState::PhapTacOpenNpc;
            self.state_entered_at = now;
            self.status_text = "Đã tới Vách núi đen (20) -> Mở NPC Vua Vegeta...".to_string();
            return self.output(now, std::mem::take(packets));
        }
        if now.saturating_sub(self.state_entered_at) >= PHAP_TAC_TRAVEL_TIMEOUT_MS {
            self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
            self.push_log(
                "Auto Lĩnh Hội: Quá thời gian di chuyển tới Vách núi đen (20) -> Quay lại săn boss."
                    .to_string(),
            );
            self.return_to_scan_boss(now, "Lỗi bay Vách núi đen -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        let step = self.phap_tac_xmap.tick(
            now,
            ctx.map_id,
            ctx.waypoints,
            ctx.npcs,
            pick_capsule_packet(|id| ctx.use_item(id as i32)),
        );
        if let Some(log) = step.log {
            self.push_log(log);
        }
        if step.arrived {
            self.state = SanBossState::PhapTacOpenNpc;
            self.state_entered_at = now;
            self.status_text = "Đã tới Vách núi đen (20) -> Mở NPC Vua Vegeta...".to_string();
            return self.output(now, std::mem::take(packets));
        }
        if step.blocked {
            self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
            self.return_to_scan_boss(now, "Không thể đi tới Vách núi đen -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if !step.status_label.is_empty() {
            self.status_text = format!("Pháp Tắc: {}", step.status_label);
        }
        packets.extend(step.packets);
        self.output(now, std::mem::take(packets))
    }

    fn tick_phap_tac_open_npc(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac || !has_full_phap_tac_set(ctx.bag) {
            self.return_to_scan_boss(now, "Chưa đủ 18 Thần Châu -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if ctx.map_id != PHAP_TAC_MAP_ID {
            self.phap_tac_xmap.reset(PHAP_TAC_MAP_ID);
            self.state = SanBossState::PhapTacTravel;
            self.state_entered_at = now;
            self.status_text = "Chưa ở Vách núi đen -> Bay lại...".to_string();
            return self.output(now, std::mem::take(packets));
        }
        match ctx.open_npc(PHAP_TAC_NPC_ID) {
            Ok(pkts) => {
                packets.extend(pkts);
                self.phap_tac_menu_step = PhapTacMenuStep::WaitRootMenu;
                self.state = SanBossState::PhapTacWaitMenu;
                self.state_entered_at = now;
                self.status_text = "Đang mở NPC Vua Vegeta (15)...".to_string();
            }
            Err(_) => {
                if now.saturating_sub(self.state_entered_at) >= PHAP_TAC_NPC_LOAD_TIMEOUT_MS {
                    self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
                    self.push_log(
                        "Auto Lĩnh Hội: Không tìm thấy NPC Vua Vegeta (15) tại Vách núi đen -> Tạm quay lại săn boss."
                            .to_string(),
                    );
                    self.return_to_scan_boss(now, "Thiếu NPC 15 -> Quay lại Săn Boss...");
                } else {
                    self.status_text = "Chờ NPC Vua Vegeta (15) tải...".to_string();
                }
            }
        }
        self.output(now, std::mem::take(packets))
    }

    fn tick_phap_tac_wait_menu(
        &mut self,
        now: u64,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac {
            self.return_to_scan_boss(now, "Đã tắt Auto Lĩnh Hội -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if now.saturating_sub(self.state_entered_at) >= PHAP_TAC_MENU_TIMEOUT_MS {
            self.phap_tac_retry_count = self.phap_tac_retry_count.saturating_add(1);
            if self.phap_tac_retry_count >= PHAP_TAC_MAX_RETRIES {
                self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
                self.push_log(
                    "Auto Lĩnh Hội: Quá thời gian chờ menu Vua Vegeta -> Tạm quay lại săn boss."
                        .to_string(),
                );
                self.return_to_scan_boss(now, "Lỗi menu Vua Vegeta -> Quay lại Săn Boss...");
            } else {
                self.state = SanBossState::PhapTacOpenNpc;
                self.state_entered_at = now;
                self.status_text = format!(
                    "Thử mở lại NPC Vua Vegeta ({}/{})...",
                    self.phap_tac_retry_count, PHAP_TAC_MAX_RETRIES
                );
            }
        }
        self.output(now, std::mem::take(packets))
    }

    fn mark_phap_tac_confirm_success(&mut self, now: u64) {
        if !self.phap_tac_confirm_confirmed {
            self.phap_tac_confirm_confirmed = true;
            self.phap_tac_confirm_done_at = now;
            self.phap_tac_done_count = self.phap_tac_done_count.saturating_add(1);
            self.phap_tac_ruby_rounds_since_success = 0;
            self.phap_tac_retry_count = 0;
            let pct_note = self
                .phap_tac_progress_pct
                .map(|p| format!(" (tiến độ gần nhất: {p}%)"))
                .unwrap_or_default();
            self.push_log(format!(
                "Auto Lĩnh Hội: Đã lĩnh hội Pháp Tắc lần #{}{pct_note}.",
                self.phap_tac_done_count
            ));
        }
    }

    fn tick_phap_tac_wait_confirm_result(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac {
            self.return_to_scan_boss(now, "Đã tắt Auto Lĩnh Hội -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        if !self.phap_tac_confirm_confirmed
            && total_phap_tac_orbs(ctx.bag) < self.phap_tac_total_orbs_before
        {
            self.mark_phap_tac_confirm_success(now);
        }
        if self.phap_tac_confirm_confirmed {
            if now.saturating_sub(self.phap_tac_confirm_done_at) >= PHAP_TAC_CONFIRM_SETTLE_MS {
                if has_full_phap_tac_set(ctx.bag) {
                    self.state = SanBossState::PhapTacOpenNpc;
                    self.state_entered_at = now;
                    self.status_text =
                        "Vẫn còn đủ 18/18 Thần Châu -> Tiếp tục lĩnh hội...".to_string();
                } else {
                    self.push_log(
                        "Auto Lĩnh Hội: Đã lĩnh hội hết bộ 18/18 -> Quay lại Auto Săn Boss."
                            .to_string(),
                    );
                    self.return_to_scan_boss(now, "Đã lĩnh hội xong -> Quay lại Săn Boss...");
                }
            }
            return self.output(now, std::mem::take(packets));
        }
        if now.saturating_sub(self.state_entered_at) >= PHAP_TAC_CONFIRM_TIMEOUT_MS {
            self.phap_tac_retry_count = self.phap_tac_retry_count.saturating_add(1);
            if self.phap_tac_retry_count >= PHAP_TAC_MAX_RETRIES {
                self.phap_tac_retry_cooldown_until = now + PHAP_TAC_RETRY_COOLDOWN_MS;
                self.push_log(
                    "Auto Lĩnh Hội: Không thấy phản hồi xác nhận lĩnh hội -> Tạm quay lại săn boss."
                        .to_string(),
                );
                self.return_to_scan_boss(now, "Quá hạn xác nhận -> Quay lại Săn Boss...");
            } else {
                self.state = SanBossState::PhapTacOpenNpc;
                self.state_entered_at = now;
                self.status_text = format!(
                    "Thử lại lĩnh hội ({}/{})...",
                    self.phap_tac_retry_count, PHAP_TAC_MAX_RETRIES
                );
            }
        }
        self.output(now, std::mem::take(packets))
    }

    fn enter_phap_tac_ruby_box(&mut self, now: u64, ctx: &AutoContext<'_>) {
        self.phap_tac_ruby_rounds_since_success =
            self.phap_tac_ruby_rounds_since_success.saturating_add(1);
        if self.phap_tac_ruby_rounds_since_success > PHAP_TAC_MAX_RUBY_ROUNDS {
            self.suspend_phap_tac(now, "Đã mở Hộp 1581 nhiều lần nhưng vẫn thiếu Hồng Ngọc");
            return;
        }
        let avail = ctx.count(ITEM_ID_RUONG_HONG_NGOC as i32);
        if avail <= 0 {
            self.suspend_phap_tac(now, "Hết Hộp Hồng Ngọc SSS (1581)");
            return;
        }
        let target = (self.cfg.linh_hoi_ruby_box_use_qty.clamp(1, 10_000_000) as u64)
            .min(avail as u64);
        self.phap_tac_ruby_target = target;
        self.phap_tac_ruby_left = target;
        self.phap_tac_ruby_pending = None;
        self.phap_tac_ruby_last_use_at = 0;
        self.phap_tac_ruby_no_progress = 0;
        self.state = SanBossState::PhapTacUseRubyBox;
        self.state_entered_at = now;
        self.status_text = format!("Thiếu Hồng Ngọc -> Mở {target} Hộp Hồng Ngọc SSS (1581)...");
        self.push_log(format!(
            "Auto Lĩnh Hội: Thiếu Hồng Ngọc -> Tự động mở {target} Hộp Hồng Ngọc SSS (1581)."
        ));
    }

    fn tick_phap_tac_use_ruby_box(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if !self.cfg.auto_linh_hoi_phap_tac {
            self.return_to_scan_boss(now, "Đã tắt Auto Lĩnh Hội -> Quay lại Săn Boss...");
            return self.output(now, std::mem::take(packets));
        }
        let count = ctx.count(ITEM_ID_RUONG_HONG_NGOC as i32);
        if let Some((before, sent_at)) = self.phap_tac_ruby_pending {
            if count < before {
                let used = (before - count) as u64;
                self.phap_tac_ruby_left = self.phap_tac_ruby_left.saturating_sub(used);
                self.phap_tac_ruby_pending = None;
                self.phap_tac_ruby_no_progress = 0;
            } else if now.saturating_sub(sent_at) < PHAP_TAC_RUBY_ACK_TIMEOUT_MS {
                self.status_text = format!(
                    "Đang mở Hộp Hồng Ngọc 1581 (còn {})...",
                    self.phap_tac_ruby_left
                );
                return self.output(now, std::mem::take(packets));
            } else {
                self.phap_tac_ruby_pending = None;
                self.phap_tac_ruby_no_progress = self.phap_tac_ruby_no_progress.saturating_add(1);
                if self.phap_tac_ruby_no_progress >= PHAP_TAC_MAX_RETRIES {
                    self.suspend_phap_tac(now, "Mở Hộp Hồng Ngọc SSS (1581) không phản hồi");
                    return self.output(now, std::mem::take(packets));
                }
            }
        }

        if self.phap_tac_ruby_left == 0 || count <= 0 {
            let used = self
                .phap_tac_ruby_target
                .saturating_sub(self.phap_tac_ruby_left);
            if used == 0 {
                self.suspend_phap_tac(now, "Hết Hộp Hồng Ngọc SSS (1581)");
                return self.output(now, std::mem::take(packets));
            }
            self.push_log(format!(
                "Auto Lĩnh Hội: Đã mở {used} Hộp Hồng Ngọc SSS (1581) -> Thử lĩnh hội lại."
            ));
            self.enter_phap_tac_travel_or_npc(now, ctx);
            return self.output(now, std::mem::take(packets));
        }

        if now.saturating_sub(self.phap_tac_ruby_last_use_at) < PHAP_TAC_RUBY_PACING_MS {
            return self.output(now, std::mem::take(packets));
        }

        if let Some(pkt) = ctx.use_item(ITEM_ID_RUONG_HONG_NGOC as i32) {
            let batch = 4u64
                .min(count as u64)
                .min(self.phap_tac_ruby_left) as usize;
            self.phap_tac_ruby_pending = Some((count, now));
            self.phap_tac_ruby_last_use_at = now;
            packets.extend(std::iter::repeat(pkt).take(batch));
            self.status_text = format!(
                "Đang mở Hộp Hồng Ngọc 1581 (còn {})...",
                self.phap_tac_ruby_left
            );
            return self.output(now, std::mem::take(packets));
        }

        self.suspend_phap_tac(now, "Hết Hộp Hồng Ngọc SSS (1581)");
        self.output(now, std::mem::take(packets))
    }

    fn on_item_action(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        request: &ItemActionRequest,
    ) -> AutoTickOutput {
        let mut packets = Vec::new();
        if self.state == SanBossState::PhapTacDiscardExcess {
            if let Some(p) = self.phap_tac_pending_discard.as_mut() {
                let valid = self.cfg.auto_linh_hoi_phap_tac
                    && !ctx.is_dead
                    && !p.confirmed
                    && now.saturating_sub(p.since) < PHAP_TAC_DISCARD_TIMEOUT_MS
                    && request.action != 0
                    && request.where_loc == 1
                    && request.slot as u8 as usize == p.slot
                    && ctx
                        .bag
                        .get(p.slot)
                        .and_then(Option::as_ref)
                        .is_some_and(|it| {
                            it.index_ui == p.slot
                                && it.template_id == p.template_id
                                && it.quantity == p.quantity
                                && (PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END)
                                    .contains(&it.template_id)
                        });
                if valid {
                    p.confirmed = true;
                    p.since = now;
                    packets.push(build_use_item(2, 1, request.slot, -1));
                }
            }
        }
        self.output(now, packets)
    }

    fn on_npc_menu(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        menu: &NpcMenuPacket,
    ) -> AutoTickOutput {
        if self.state != SanBossState::PhapTacWaitMenu || menu.npc_id != PHAP_TAC_NPC_ID {
            return self.output(now, vec![]);
        }
        if let Some(pct) = parse_phap_tac_progress_pct(&menu.say) {
            self.phap_tac_progress_pct = Some(pct);
        }
        let first_opt_is_agree = menu
            .options
            .first()
            .is_some_and(|opt| fold_vietnamese_ascii(&strip_color_tags(opt)).contains("dong y"));
        let is_confirm_panel =
            self.phap_tac_menu_step == PhapTacMenuStep::WaitConfirmMenu || first_opt_is_agree;

        if is_confirm_panel {
            if phap_tac_text_lacks_ruby(&menu.say) {
                self.enter_phap_tac_ruby_box(now, ctx);
                return self.output(now, vec![]);
            }
            if phap_tac_text_lacks_orbs(&menu.say) {
                self.push_log(
                    "Auto Lĩnh Hội: Bảng xác nhận báo thiếu Thần Châu -> Quay lại Auto Săn Boss."
                        .to_string(),
                );
                self.return_to_scan_boss(now, "Chưa đủ 18 Thần Châu -> Quay lại Săn Boss...");
                return self.output(now, vec![]);
            }
            if !menu.options.is_empty() {
                self.phap_tac_total_orbs_before = total_phap_tac_orbs(ctx.bag);
                self.phap_tac_confirm_confirmed = false;
                self.phap_tac_confirm_done_at = 0;
                self.state = SanBossState::PhapTacWaitConfirmResult;
                self.state_entered_at = now;
                self.status_text = "Đã ấn Đồng ý -> Chờ xác nhận lĩnh hội...".to_string();
                return self.output(
                    now,
                    vec![build_confirm_menu(PHAP_TAC_NPC_ID, PHAP_TAC_MENU_CONFIRM_INDEX)],
                );
            }
            return self.output(now, vec![]);
        }

        if menu.options.is_empty() {
            return self.output(now, vec![]);
        }
        self.phap_tac_menu_step = PhapTacMenuStep::WaitConfirmMenu;
        self.state_entered_at = now;
        self.status_text = "Đã chọn Lĩnh hội Pháp Tắc -> Chờ bảng xác nhận...".to_string();
        self.output(
            now,
            vec![build_confirm_menu(PHAP_TAC_NPC_ID, PHAP_TAC_MENU_OPEN_INDEX)],
        )
    }

    fn on_npc_say(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        say: &NpcSayPacket,
    ) -> AutoTickOutput {
        if !matches!(
            self.state,
            SanBossState::PhapTacWaitMenu | SanBossState::PhapTacWaitConfirmResult
        ) || say.npc_id != PHAP_TAC_NPC_ID
        {
            return self.output(now, vec![]);
        }
        if let Some(pct) = parse_phap_tac_progress_pct(&say.text) {
            self.phap_tac_progress_pct = Some(pct);
        }
        if phap_tac_text_lacks_ruby(&say.text) {
            self.enter_phap_tac_ruby_box(now, ctx);
        } else if phap_tac_text_lacks_orbs(&say.text) {
            self.push_log(format!(
                "Auto Lĩnh Hội: Vua Vegeta báo thiếu Thần Châu ({}) -> Quay lại Săn Boss.",
                strip_color_tags(&say.text)
            ));
            self.return_to_scan_boss(now, "Chưa đủ 18 Thần Châu -> Quay lại Săn Boss...");
        } else if self.state == SanBossState::PhapTacWaitConfirmResult {
            let folded = fold_vietnamese_ascii(&strip_color_tags(&say.text));
            if folded.contains("linh hoi")
                || folded.contains("thanh cong")
                || folded.contains("tien do")
            {
                self.mark_phap_tac_confirm_success(now);
            }
        }
        self.output(now, vec![])
    }
}

pub fn count_phap_tac_types(bag: &[Option<BagItem>]) -> u8 {
    let mut seen = [false; PHAP_TAC_TOTAL_TYPES];
    for item in bag.iter().flatten() {
        if item.quantity > 0
            && (PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END).contains(&item.template_id)
        {
            seen[(item.template_id - PHAP_TAC_ITEM_START) as usize] = true;
        }
    }
    seen.into_iter().filter(|&v| v).count() as u8
}

pub fn has_full_phap_tac_set(bag: &[Option<BagItem>]) -> bool {
    count_phap_tac_types(bag) as usize == PHAP_TAC_TOTAL_TYPES
}

pub fn total_phap_tac_orbs(bag: &[Option<BagItem>]) -> i64 {
    bag.iter()
        .flatten()
        .filter(|it| {
            it.quantity > 0 && (PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END).contains(&it.template_id)
        })
        .map(|it| i64::from(it.quantity))
        .sum()
}

pub fn is_bag_full(bag: &[Option<BagItem>]) -> bool {
    !bag.is_empty() && bag.iter().all(|slot| slot.is_some())
}

pub fn select_phap_tac_discard_types(
    bag: &[Option<BagItem>],
    top_k: usize,
    min_keep: i64,
) -> Vec<i16> {
    let min_keep = min_keep.max(1);
    let mut stats: HashMap<i16, (i64, usize, i32)> = HashMap::new();
    for (slot, slot_opt) in bag.iter().enumerate() {
        let Some(it) = slot_opt.as_ref() else {
            continue;
        };
        if slot >= 255
            || it.index_ui != slot
            || it.quantity <= 0
            || !(PHAP_TAC_ITEM_START..=PHAP_TAC_ITEM_END).contains(&it.template_id)
        {
            continue;
        }
        let entry = stats.entry(it.template_id).or_insert((0, 0, i32::MAX));
        entry.0 += i64::from(it.quantity);
        entry.1 += 1;
        entry.2 = entry.2.min(it.quantity);
    }
    let mut candidates: Vec<(i16, i64, usize)> = stats
        .into_iter()
        .filter_map(|(tid, (total_qty, slot_count, min_slot_qty))| {
            (total_qty - i64::from(min_slot_qty) >= min_keep).then_some((tid, total_qty, slot_count))
        })
        .collect();
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| a.0.cmp(&b.0)));
    candidates
        .into_iter()
        .take(top_k.clamp(1, PHAP_TAC_TOTAL_TYPES))
        .map(|(tid, _, _)| tid)
        .collect()
}

pub fn find_next_phap_tac_discard_slot(
    bag: &[Option<BagItem>],
    target_ids: &[i16],
    min_keep: i64,
) -> Option<(usize, i16, i32)> {
    let min_keep = min_keep.max(1);
    for &tid in target_ids {
        let mut slots: Vec<(usize, i32)> = bag
            .iter()
            .enumerate()
            .filter_map(|(slot, slot_opt)| {
                let it = slot_opt.as_ref()?;
                (slot < 255
                    && it.index_ui == slot
                    && it.quantity > 0
                    && it.template_id == tid)
                    .then_some((slot, it.quantity))
            })
            .collect();
        if slots.is_empty() {
            continue;
        }
        let total_qty: i64 = slots.iter().map(|&(_, q)| i64::from(q)).sum();
        slots.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
        if let Some((slot, qty)) = slots
            .into_iter()
            .find(|&(_, qty)| total_qty - i64::from(qty) >= min_keep)
        {
            return Some((slot, tid, qty));
        }
    }
    None
}

pub fn parse_phap_tac_progress_pct(raw_text: &str) -> Option<u8> {
    let clean = strip_color_tags(raw_text);
    let folded = fold_vietnamese_ascii(&clean);
    let start = folded
        .find("tien do linh hoi")
        .or_else(|| folded.find("tien do"))?;
    let tail = &folded[start..];
    let pct_idx = tail.find('%')?;
    if pct_idx > 64 {
        return None;
    }
    let before = tail[..pct_idx].trim_end();
    let digits: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        return None;
    }
    let val = digits.parse::<u16>().ok()?;
    (val <= 100).then_some(val as u8)
}

pub fn phap_tac_text_lacks_ruby(raw_text: &str) -> bool {
    let clean = strip_color_tags(raw_text);
    for line in clean.lines() {
        let f = fold_vietnamese_ascii(line);
        if f.contains("hong ngoc")
            && (f.contains("thieu") || f.contains("khong du") || f.contains("het "))
        {
            return true;
        }
    }
    let all = fold_vietnamese_ascii(&clean);
    all.contains("khong du hong ngoc")
        || all.contains("thieu hong ngoc")
        || all.contains("het hong ngoc")
}

pub fn phap_tac_text_lacks_orbs(raw_text: &str) -> bool {
    let clean = strip_color_tags(raw_text);
    for line in clean.lines() {
        let f = fold_vietnamese_ascii(line);
        if (f.contains("than chau") || f.contains("phap tac"))
            && (f.contains("thieu") || f.contains("khong du"))
        {
            return true;
        }
    }
    let all = fold_vietnamese_ascii(&clean);
    all.contains("khong du 18") || all.contains("chua du 18")
}

pub fn is_boss_top_name(top_name: &str) -> bool {
    let trimmed = top_name.trim();
    trimmed.eq_ignore_ascii_case("Boss") || trimmed.eq_ignore_ascii_case("Boss VIP")
}

pub fn fold_vietnamese_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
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
            other => other,
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Nhận diện boss `"Hao Tài"` hoặc `"Hao Tài <số nguyên>"` (vd: `"Hao Tài 1"`, `"Hao Tài 12"`).
pub fn is_hao_tai_boss_name(name: &str) -> bool {
    let f = fold_vietnamese_ascii(name);
    if f == "hao tai" {
        return true;
    }
    f.strip_prefix("hao tai ")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

/// Trích tên boss từ thông báo server kiểu `"BOSS Fide Đại Đế vừa xuất hiện tại Đảo Kamê"`.
pub fn extract_spawned_boss_name(text: &str) -> Option<String> {
    let clean = crate::trich_xuat::strip_color_tags(text);
    let idx = clean
        .char_indices()
        .find(|&(i, _)| {
            let low = clean[i..].to_lowercase();
            low.starts_with("vừa xuất hiện") || low.starts_with("vua xuat hien")
        })
        .map(|(i, _)| i)?;
    let prefix = clean[..idx].trim_start_matches(|c: char| c == '-' || c == ':' || c.is_whitespace());
    let low = prefix.to_lowercase();
    let after_tag = if low.starts_with("[boss]") {
        prefix.get(6..).unwrap_or(prefix)
    } else if low.starts_with("boss:") {
        prefix.get(5..).unwrap_or(prefix)
    } else if low.starts_with("boss ") {
        prefix.get(5..).unwrap_or(prefix)
    } else {
        prefix
    };
    let prefix = after_tag
        .trim_start_matches(|c: char| c == '-' || c == ':' || c.is_whitespace())
        .trim_end_matches(|c: char| c == ':' || c == '-' || c.is_whitespace());
    if prefix.is_empty() {
        None
    } else {
        Some(prefix.to_string())
    }
}

pub fn server_info_mentions_hao_tai_spawn(text: &str) -> bool {
    if extract_spawned_boss_name(text).is_some_and(|name| is_hao_tai_boss_name(&name)) {
        return true;
    }
    let f = fold_vietnamese_ascii(text);
    f.contains("xuat hien") && f.contains("hao tai")
}

fn effective_pos_after_packets(x: i16, y: i16, packets: &[Message]) -> (i16, i16) {
    for pkt in packets.iter().rev() {
        if pkt.cmd == -7 {
            let mut r = pkt.reader();
            if let (Ok(_), Ok(nx), Ok(ny)) = (r.read_i8(), r.read_i16(), r.read_i16()) {
                return (nx, ny);
            }
        }
    }
    (x, y)
}

fn queue_key(is_vip: bool, norm_name: &str) -> String {
    format!("{}:{}", if is_vip { 1 } else { 0 }, norm_name)
}

fn selected_name_set(names: &[String]) -> HashSet<String> {
    names
        .iter()
        .map(|s| normalized(s))
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn boss_favorite_key(entry: &TopBossEntry) -> String {
    format!("{}|{}", normalized(&entry.name), entry.rank)
}

pub fn select_next_favorite_boss<'a>(
    entries: &'a [TopBossEntry],
    selected_names: &HashSet<String>,
    skip_cooldown_until: &HashMap<String, u64>,
    now: u64,
) -> Option<&'a TopBossEntry> {
    if selected_names.is_empty() {
        return None;
    }
    entries.iter().find(|entry| {
        if !entry.is_alive() {
            return false;
        }
        let norm_name = normalized(&entry.name);
        if !selected_names.contains(&norm_name) {
            return false;
        }
        let key = boss_favorite_key(entry);
        !skip_cooldown_until
            .get(&key)
            .is_some_and(|&until| until > now)
    })
}

fn is_ready_to_teleport(ready_at_ms: u64, now: u64, lead_ms: u64) -> bool {
    ready_at_ms.saturating_sub(now) <= lead_ms
}

#[allow(clippy::too_many_arguments)]
fn select_next_ready_boss_for_role<'a>(
    entries: &'a [TopBossEntry],
    selected_names: &HashSet<String>,
    skip_cooldown_until: &HashMap<String, u64>,
    tracked_bosses: &HashMap<String, TrackedBoss>,
    is_vip: bool,
    skip_hao_tai: bool,
    lead_ms: u64,
    now: u64,
    scout_bus: Option<(&BossSyncBus, i32)>,
) -> Option<&'a TopBossEntry> {
    if selected_names.is_empty() {
        return None;
    }
    entries
        .iter()
        .filter(|entry| {
            if !entry.is_alive() {
                return false;
            }
            if skip_hao_tai && is_hao_tai_boss_name(&entry.name) {
                return false;
            }
            let norm_name = normalized(&entry.name);
            if !selected_names.contains(&norm_name) {
                return false;
            }
            let skip_key = boss_favorite_key(entry);
            if skip_cooldown_until
                .get(&skip_key)
                .is_some_and(|&until| until > now)
            {
                return false;
            }
            if let Some((bus, group_id)) = scout_bus {
                if let Some(synced) =
                    bus.find_entry(group_id, &skip_key, now, SCOUT_FRESH_SKIP_MS, SYNC_DEAD_TTL_MS)
                {
                    if synced.alive {
                        return false;
                    }
                }
            }
            let qkey = queue_key(is_vip, &norm_name);
            tracked_bosses
                .get(&qkey)
                .is_some_and(|t| is_ready_to_teleport(t.ready_at_ms, now, lead_ms))
        })
        .min_by_key(|entry| {
            let qkey = queue_key(is_vip, &normalized(&entry.name));
            let ready_at = tracked_bosses
                .get(&qkey)
                .map_or(now, |t| t.ready_at_ms);
            (ready_at, entry.index)
        })
}

fn find_bag_slot(bag: &[Option<BagItem>], template_id: i16) -> Option<usize> {
    bag.iter().position(|slot| {
        slot.as_ref()
            .is_some_and(|it| it.template_id == template_id && it.quantity > 0)
    })
}

fn find_pean_template_id(bag: &[Option<BagItem>]) -> Option<i16> {
    bag.iter().find_map(|slot| {
        slot.as_ref()
            .filter(|it| it.quantity > 0 && is_pean_item_id(it.template_id))
            .map(|it| it.template_id)
    })
}

fn should_eat_pean(hp: i32, hp_full: i32, mp: i32, mp_full: i32, pct: i32) -> bool {
    let threshold = pct.clamp(5, 95) as i64;
    if hp_full > 0 && (hp as i64) * 100 <= (hp_full as i64) * threshold {
        return true;
    }
    if mp_full > 0 && (mp as i64) * 100 <= (mp_full as i64) * threshold {
        return true;
    }
    false
}

fn is_home_map(map_id: u8) -> bool {
    matches!(map_id, 21..=23)
}

fn is_alive_boss_candidate(c: &MapCharEntry, allow_pre_pk: bool, skip_hao_tai: bool) -> bool {
    c.char_id < 0
        && (c.type_pk == 5 || allow_pre_pk)
        && c.hp > 0
        && !c.is_dead
        && !c.name.starts_with("Đệ")
        && !(skip_hao_tai && is_hao_tai_boss_name(&c.name))
}

fn normalize_boss_match_name(s: &str) -> String {
    fold_vietnamese_ascii(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Đối chiếu `AutoSanBoss.IsTargetBossNameMatch` bên Client:
/// - `Some(true)`: khớp chính xác tên boss (sau khi bỏ dấu và chuẩn hóa khoảng trắng)
/// - `Some(false)`: khớp một phần (khi tên mục tiêu >= 3 ký tự)
/// - `None`: không khớp (tuyệt đối KHÔNG fallback sang boss khác trong map)
fn is_target_boss_name_match(candidate_name: &str, target_name: &str) -> Option<bool> {
    let norm_target = normalize_boss_match_name(target_name);
    if norm_target.is_empty() {
        return Some(true);
    }
    let norm_cand = normalize_boss_match_name(candidate_name);
    if norm_cand.is_empty() {
        return None;
    }
    if norm_cand == norm_target {
        return Some(true);
    }
    if norm_target.len() >= 3
        && (norm_cand.contains(&norm_target) || norm_target.contains(&norm_cand))
    {
        return Some(false);
    }
    None
}

fn find_target_boss_in_map<'a>(
    ctx: &'a AutoContext<'_>,
    active_boss_char_id: i32,
    active_boss_name: &str,
    allow_pre_pk: bool,
    skip_hao_tai: bool,
) -> Option<&'a MapCharEntry> {
    let has_target_filter = !normalize_boss_match_name(active_boss_name).is_empty();
    if active_boss_char_id < 0 {
        if let Some(exact) = ctx.map_chars.iter().find(|c| {
            c.char_id == active_boss_char_id
                && is_alive_boss_candidate(c, false, skip_hao_tai)
                && (!has_target_filter
                    || c.name.trim().is_empty()
                    || is_target_boss_name_match(&c.name, active_boss_name).is_some())
        }) {
            return Some(exact);
        }
    }
    let mut by_exact_name: Option<&'a MapCharEntry> = None;
    let mut best_exact_dist = i32::MAX;
    let mut by_partial_name: Option<&'a MapCharEntry> = None;
    let mut best_partial_dist = i32::MAX;
    let mut nearest_any: Option<&'a MapCharEntry> = None;
    let mut best_any_dist = i32::MAX;

    for c in ctx.map_chars {
        if !is_alive_boss_candidate(c, false, skip_hao_tai) {
            continue;
        }
        let dist = (c.x as i32 - ctx.x as i32).abs() + (c.y as i32 - ctx.y as i32).abs();
        if has_target_filter {
            match is_target_boss_name_match(&c.name, active_boss_name) {
                Some(true) => {
                    if dist < best_exact_dist {
                        best_exact_dist = dist;
                        by_exact_name = Some(c);
                    }
                }
                Some(false) => {
                    if dist < best_partial_dist {
                        best_partial_dist = dist;
                        by_partial_name = Some(c);
                    }
                }
                None => {}
            }
            continue;
        }
        if dist < best_any_dist {
            best_any_dist = dist;
            nearest_any = Some(c);
        }
    }
    if has_target_filter {
        if let Some(found) = by_exact_name.or(by_partial_name) {
            return Some(found);
        }
    } else if let Some(found) = nearest_any {
        return Some(found);
    }
    if !allow_pre_pk {
        return None;
    }
    let mut pre_pk_exact: Option<&'a MapCharEntry> = None;
    let mut best_pre_exact_dist = i32::MAX;
    let mut pre_pk_partial: Option<&'a MapCharEntry> = None;
    let mut best_pre_partial_dist = i32::MAX;
    for c in ctx.map_chars {
        if !is_alive_boss_candidate(c, true, skip_hao_tai) {
            continue;
        }
        let name_match = is_target_boss_name_match(&c.name, active_boss_name);
        let id_match = active_boss_char_id < 0
            && c.char_id == active_boss_char_id
            && (!has_target_filter || c.name.trim().is_empty() || name_match.is_some());
        let is_exact = if id_match {
            true
        } else if let Some(exact) = name_match {
            exact
        } else {
            continue;
        };
        let dist = (c.x as i32 - ctx.x as i32).abs() + (c.y as i32 - ctx.y as i32).abs();
        if is_exact {
            if dist < best_pre_exact_dist {
                best_pre_exact_dist = dist;
                pre_pk_exact = Some(c);
            }
        } else if dist < best_pre_partial_dist {
            best_pre_partial_dist = dist;
            pre_pk_partial = Some(c);
        }
    }
    pre_pk_exact.or(pre_pk_partial)
}

fn find_enemy_player_in_map<'a>(
    ctx: &'a AutoContext<'_>,
    max_distance: i32,
) -> Option<&'a MapCharEntry> {
    let mut best: Option<&'a MapCharEntry> = None;
    let mut best_dist = i32::MAX;
    for c in ctx.map_chars {
        if c.char_id <= 0 || c.char_id == ctx.char_id || c.hp <= 0 || c.is_dead {
            continue;
        }
        if c.type_pk != 5 && c.type_pk != 3 {
            continue;
        }
        let dist = (c.x as i32 - ctx.x as i32).abs() + (c.y as i32 - ctx.y as i32).abs();
        if dist <= max_distance && dist < best_dist {
            best_dist = dist;
            best = Some(c);
        }
    }
    best
}

fn effective_skill_range(skill: &SkillInfo, force_close_range: bool) -> (i32, i32) {
    if force_close_range {
        (48, 48)
    } else {
        (
            ((i32::from(skill.dx) * 85) / 100).max(48),
            ((i32::from(skill.dy) * 85) / 100).max(48),
        )
    }
}

fn is_within_range(ctx: &AutoContext<'_>, target: &MapCharEntry, rx: i32, ry: i32) -> bool {
    (i32::from(ctx.x) - i32::from(target.x)).abs() <= rx
        && (i32::from(ctx.y) - i32::from(target.y)).abs() <= ry
}

fn pick_best_skill_classic(skills: &[&SkillInfo]) -> Option<SkillInfo> {
    let mut best: Option<&SkillInfo> = None;
    for &cand in skills {
        match best {
            None => best = Some(cand),
            Some(curr) => {
                let upgrade = (cand.template_id == 17 && curr.template_id == 2)
                    || (cand.template_id == 9 && curr.template_id == 0);
                if curr.cool_down < cand.cool_down || upgrade {
                    best = Some(cand);
                }
            }
        }
    }
    best.cloned()
}

fn pick_best_skill(
    skills: &[&SkillInfo],
    ctx: &AutoContext<'_>,
    target: &MapCharEntry,
    selected_tpl: Option<i8>,
    force_close_range: bool,
) -> Option<SkillInfo> {
    skills
        .iter()
        .copied()
        .min_by_key(|s| {
            let (rx, ry) = effective_skill_range(s, force_close_range);
            let in_range_rank = if is_within_range(ctx, target, rx, ry) {
                0u8
            } else {
                1u8
            };
            let already_selected_rank = if selected_tpl == Some(s.template_id) {
                0u8
            } else {
                1u8
            };
            (
                in_range_rank,
                s.cool_down.max(0),
                already_selected_rank,
                -(rx + ry),
                s.skill_id,
            )
        })
        .cloned()
}

fn is_early_attack_penalty_text(text: &str) -> bool {
    let folded = fold_vietnamese_ascii(&strip_color_tags(text));
    folded.contains("danh boss qua som")
        || (folded.contains("ngung danh") && folded.contains("danh lai"))
}

fn is_boss_kill_reward_text(text: &str) -> bool {
    let folded = fold_vietnamese_ascii(&strip_color_tags(text));
    folded.contains("tieu diet boss")
        || (folded.contains("ban nhan duoc")
            && (folded.contains("noi cong") || folded.contains("tu tien") || folded.contains("exp")))
}

fn is_pick_rejected_info(lower: &str) -> bool {
    lower.contains("không thể nhặt")
        || lower.contains("khong the nhat")
        || lower.contains("vật phẩm của người khác")
        || lower.contains("vat pham cua nguoi khac")
        || lower.contains("hành trang đầy")
        || lower.contains("hanh trang day")
        || lower.contains("hành trang đã đầy")
}
