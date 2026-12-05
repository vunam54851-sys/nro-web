//! State machine Auto Săn Boss (đối chiếu `DecompiledSource/Game1.Mod/AutoSanBoss.cs`).
//! Hỗ trợ 2 danh sách boss riêng biệt cho máy dò thường (1296) và máy dò VIP (1728),
//! chọn skill thủ công hoặc tự động, ăn đậu, nhặt đồ có xác minh, tàn sát người,
//! tự về nhà khi hết boss, phát hiện kẹt để `AutoRecovery` reconnect.

use std::collections::{HashMap, HashSet};

use nro_protocol::{
    build_attack_players, build_capsule_select, build_char_move, build_magic_tree, build_pick_item,
    build_select_skill, build_send_thach_dau, build_send_top, build_use_item, is_pean_item_id,
    BagItem, CapsuleDestination, MapCharEntry, MapItemEntry, Message, SkillInfo, TopBossEntry,
    TopListPacket, ITEM_ID_BOSS_DETECTOR_NORMAL, ITEM_ID_BOSS_DETECTOR_VIP,
    ITEM_ID_CAPSULE_NORMAL, ITEM_ID_CAPSULE_VIP,
};

use crate::{
    automation::{normalized, stopped, AutoContext, AutoEvent},
    AutoKind, AutoRunStatus, AutoSanBossConfig, AutoTickOutput, BossQueueEntry, SanBossTelemetry,
};

pub const BOSS_SPAWN_IMMUNITY_MS: u64 = 15_000;
pub const BOSS_TELEPORT_LEAD_MS: u64 = 1_000;
const WAIT_BOSS_LIST_TIMEOUT_MS: u64 = 3000;
const WAIT_ARRIVE_TIMEOUT_MS: u64 = 4500;
const FIGHT_NO_DAMAGE_EXTRA_MS: u64 = 8000;
const LOOT_DROP_GRACE_MS: u64 = 500;
const LOOT_MOVE_SETTLE_MS: u64 = 70;
const LOOT_ACK_TIMEOUT_MS: u64 = 400;
const LOOT_FINAL_VERIFY_MS: u64 = 250;
const LOOT_TOTAL_TIMEOUT_MS: u64 = 15_000;
const MAX_PICK_ATTEMPTS: u8 = 8;
const SKIP_BOSS_COOLDOWN_MS: u64 = 45_000;
const ARRIVE_SKIP_COOLDOWN_MS: u64 = 15_000;
const MAX_CAPSULE_RETRIES: u8 = 3;
const MAX_SCAN_RETRIES: u8 = 3;
const MAX_STUCK_SCAN_CYCLES: u8 = 3;
const EAT_PEAN_COOLDOWN_MS: u64 = 500;
const HARVEST_PEA_COOLDOWN_MS: u64 = 3000;
const ATTACK_PACING_MS: u64 = 120;
const MOVE_PACING_MS: u64 = 150;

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
    cfg: AutoSanBossConfig,
    state: SanBossState,
    state_entered_at: u64,
    next_scan_ready_at: u64,
    killed_count: u32,
    skipped_count: u32,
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
    map_before_teleport: u8,
    zone_before_teleport: i8,
    has_map_changed_since_tp: bool,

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

    status_text: String,
    pending_logs: Vec<String>,
}

impl SanBossRunner {
    pub fn new(cfg: AutoSanBossConfig) -> Self {
        Self {
            cfg,
            state: SanBossState::ScanBoss,
            state_entered_at: 0,
            next_scan_ready_at: 0,
            killed_count: 0,
            skipped_count: 0,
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
            map_before_teleport: 0,
            zone_before_teleport: -1,
            has_map_changed_since_tp: false,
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
            status_text: "Khởi động Auto Săn Boss...".to_string(),
            pending_logs: vec!["Bắt đầu Auto Săn Boss.".to_string()],
        }
    }

    pub fn sync_config(&mut self, cfg: &AutoSanBossConfig) {
        self.cfg = cfg.clone();
        self.warned_empty_normal = false;
        self.warned_empty_vip = false;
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

    pub fn reset_stats(&mut self) {
        self.killed_count = 0;
        self.skipped_count = 0;
        self.skip_cooldown_until.clear();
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
    }

    pub fn on_map_changed(&mut self) {
        self.has_map_changed_since_tp = true;
        self.selected_skill_template = None;
    }

    pub fn state(&self) -> SanBossState {
        self.state
    }

    fn clear_active_target(&mut self) {
        self.active_boss_name.clear();
        self.active_boss_key.clear();
        self.active_boss_char_id = 0;
        self.active_boss_initial_hp = -1;
        self.boss_seen_in_map = false;
        self.damage_started_at = None;
        self.has_map_changed_since_tp = false;
    }

    fn reset_loot_trackers(&mut self) {
        self.current_pick_item_id = None;
        self.pick_attempts.clear();
        self.pending_ack_item = None;
        self.loot_move_settle_until = 0;
        self.loot_clear_verified_since = None;
        self.last_pick_at = 0;
        self.rejected_loot_ids.clear();
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        self.pending_logs.push(msg.into());
    }

    fn teleport_lead_ms(&self) -> u64 {
        self.cfg.boss_teleport_lead_ms.clamp(0, 15_000) as u64
    }

    fn telemetry(&self, now: u64) -> SanBossTelemetry {
        let active_skip_count = self
            .skip_cooldown_until
            .values()
            .filter(|&&until| until > now)
            .count();
        let damage_elapsed_ms = if self.state == SanBossState::FightBoss {
            self.damage_started_at
                .map_or(0, |s| now.saturating_sub(s))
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
            skipped_count: self.skipped_count,
            active_skip_count,
            active_boss_name: self.active_boss_name.clone(),
            damage_elapsed_ms,
            damage_timeout_sec: self.cfg.boss_damage_timeout_sec.clamp(1, 120),
            state_label: self.status_text.clone(),
            boss_queue: boss_queue.into_iter().map(|(_, e)| e).collect(),
        }
    }

    fn output(&mut self, now: u64, packets: Vec<Message>) -> AutoTickOutput {
        let logs = std::mem::take(&mut self.pending_logs);
        let progress = format!(
            "Hạ: {} | Bỏ qua: {}",
            self.killed_count, self.skipped_count
        );
        AutoTickOutput {
            packets,
            status: AutoRunStatus::Running {
                kind: AutoKind::AutoSanBoss,
                step: self.status_text.clone(),
                progress,
            },
            stopped: false,
            log: None,
            logs,
            san_boss_stats: Some(self.telemetry(now)),
            ..Default::default()
        }
    }

    fn stop_with_stats(&mut self, now: u64, reason: impl Into<String>) -> AutoTickOutput {
        let mut out = stopped(AutoKind::AutoSanBoss, reason);
        out.logs = std::mem::take(&mut self.pending_logs);
        out.san_boss_stats = Some(self.telemetry(now));
        out
    }

    fn build_scan_queue(&mut self, bag: &[Option<BagItem>]) -> bool {
        self.scan_queue.clear();
        self.scan_queue_index = 0;
        if self.cfg.use_detector_normal && find_bag_slot(bag, ITEM_ID_BOSS_DETECTOR_NORMAL).is_some()
        {
            self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_NORMAL);
        }
        if self.cfg.use_detector_vip && find_bag_slot(bag, ITEM_ID_BOSS_DETECTOR_VIP).is_some() {
            self.scan_queue.push(ITEM_ID_BOSS_DETECTOR_VIP);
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
        let mut packets = Vec::new();
        self.maybe_eat_pean_and_harvest(now, ctx, &mut packets);

        if self.state_entered_at == 0 {
            self.state_entered_at = now;
        }

        match self.state {
            SanBossState::ScanBoss => self.tick_scan_boss(now, ctx, &mut packets),
            SanBossState::WaitBossList => self.tick_wait_boss_list(now, ctx, &mut packets),
            SanBossState::WaitArriveBoss => self.tick_wait_arrive_boss(now, ctx),
            SanBossState::FightBoss => self.tick_fight_boss(now, ctx, &mut packets),
            SanBossState::LootItems => self.tick_loot_items(now, ctx, &mut packets),
            SanBossState::DelayNextBoss => self.tick_delay_next_boss(now, ctx),
            SanBossState::GoHomeCapsule => self.tick_go_home_capsule(now, ctx, &mut packets),
            SanBossState::WaitCapsuleHome => self.tick_wait_capsule_home(now, ctx),
            SanBossState::WaitAtHome => self.tick_wait_at_home(now, ctx),
        }
    }

    fn tick_scan_boss(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if self.next_scan_ready_at > 0 && now < self.next_scan_ready_at {
            return self.output(now, packets.drain(..).collect());
        }
        if !self.cfg.use_detector_normal && !self.cfg.use_detector_vip {
            return self.stop_with_stats(now, "Chưa bật máy dò Boss nào (1296 hoặc 1728)");
        }
        if self.scan_queue.is_empty() || self.scan_queue_index >= self.scan_queue.len() {
            if !self.build_scan_queue(ctx.bag) {
                return self.stop_with_stats(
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
            return self.stop_with_stats(now, "Hết máy dò Boss trong hành trang");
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
                    return self.stop_with_stats(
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

    fn tick_wait_arrive_boss(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        let changed = self.has_map_changed_since_tp
            || ctx.map_id != self.map_before_teleport
            || ctx.zone_id != self.zone_before_teleport;
        if let Some(boss) = find_target_boss_in_map(
            ctx,
            self.active_boss_char_id,
            &self.active_boss_name,
            self.cfg.auto_attack_ak,
            self.cfg.skip_hao_tai,
        )
        .cloned()
        {
            let settle_ms = if self.cfg.auto_attack_ak { 300 } else { 500 };
            if changed || now.saturating_sub(self.state_entered_at) >= settle_ms {
                self.active_boss_char_id = boss.char_id;
                self.active_boss_initial_hp = boss.hp;
                self.boss_seen_in_map = true;
                self.damage_started_at = None;
                self.reset_loot_trackers();
                self.state = SanBossState::FightBoss;
                self.state_entered_at = now;
                let name = if boss.name.is_empty() {
                    self.active_boss_name.clone()
                } else {
                    boss.name.clone()
                };
                let mut packets = Vec::new();
                if self.cfg.auto_attack_ak && boss.type_pk != 5 {
                    self.attack_char(now, ctx, &boss, true, &mut packets);
                    self.status_text = format!("AK chờ nhận dame: {name}...");
                } else {
                    self.status_text = format!("Đang đánh: {name}");
                }
                self.push_log(format!("Đã tới map {} khu {} — đánh {name}.", ctx.map_id, ctx.zone_id));
                return self.output(now, packets);
            }
        }
        if now.saturating_sub(self.state_entered_at) >= WAIT_ARRIVE_TIMEOUT_MS {
            if !self.active_boss_key.is_empty() {
                self.skip_cooldown_until
                    .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
            }
            self.push_log(format!(
                "Không thấy boss {} tại map -> Đổi boss khác.",
                self.active_boss_name
            ));
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Không thấy boss tại map -> Đổi boss...".to_string();
        }
        self.output(now, vec![])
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
            self.cfg.auto_attack_ak,
            self.cfg.skip_hao_tai,
        )
        .cloned()
        {
            self.boss_seen_in_map = true;
            if self.active_boss_char_id != boss.char_id {
                self.active_boss_char_id = boss.char_id;
                self.active_boss_initial_hp = boss.hp;
                self.damage_started_at = None;
            }
            if self.damage_started_at.is_none()
                && self.active_boss_initial_hp > 0
                && boss.hp < self.active_boss_initial_hp
            {
                self.damage_started_at = Some(now);
            }

            let timeout_ms = (self.cfg.boss_damage_timeout_sec.clamp(1, 120) as u64) * 1000;
            if let Some(started) = self.damage_started_at {
                if now.saturating_sub(started) >= timeout_ms {
                    self.skipped_count += 1;
                    if !self.active_boss_key.is_empty() {
                        self.skip_cooldown_until
                            .insert(self.active_boss_key.clone(), now + SKIP_BOSS_COOLDOWN_MS);
                    }
                    let label = if boss.name.is_empty() {
                        self.active_boss_name.clone()
                    } else {
                        boss.name.clone()
                    };
                    self.push_log(format!(
                        "Bỏ qua {label} (quá {}s chưa hạ, Tổng bỏ qua: {}).",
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

            let attacked = self.attack_char(now, ctx, &boss, true, packets);
            if attacked && boss.type_pk == 5 && self.damage_started_at.is_none() {
                self.damage_started_at = Some(now);
            }
            if !attacked && self.cfg.tan_sat_nguoi {
                if let Some(enemy) = find_enemy_player_in_map(ctx, 120).cloned() {
                    self.attack_char(now, ctx, &enemy, false, packets);
                }
            }
            let bname = if boss.name.is_empty() {
                self.active_boss_name.as_str()
            } else {
                boss.name.as_str()
            };
            if let Some(started) = self.damage_started_at {
                let sec = now.saturating_sub(started) as f64 / 1000.0;
                self.status_text = format!(
                    "Đánh {bname} ({sec:.1}/{}s)",
                    self.cfg.boss_damage_timeout_sec
                );
            } else if boss.type_pk != 5 {
                self.status_text = format!("AK đánh sớm {bname} (chờ nhận dame)...");
            } else {
                self.status_text = format!("Áp sát {bname}...");
            }
            return self.output(now, std::mem::take(packets));
        }

        // Boss đã chết hoặc rời map
        if self.boss_seen_in_map {
            self.killed_count += 1;
            self.boss_seen_in_map = false;
            self.damage_started_at = None;
            if !self.active_boss_name.is_empty() {
                let norm = normalized(&self.active_boss_name);
                self.tracked_bosses.retain(|_, t| normalized(&t.name) != norm);
                self.last_alive_normal.remove(&norm);
                self.last_alive_vip.remove(&norm);
            }
            self.push_log(format!(
                "Đã hạ boss {} (Tổng hạ: {}).",
                self.active_boss_name, self.killed_count
            ));
        }
        if self.cfg.auto_pick {
            self.reset_loot_trackers();
            self.state = SanBossState::LootItems;
            self.state_entered_at = now;
            self.status_text = "Boss đã hạ -> Chờ & nhặt đồ rơi...".to_string();
        } else {
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Boss đã hạ -> Chuẩn bị chuyển boss...".to_string();
        }
        self.output(now, std::mem::take(packets))
    }

    fn attack_char(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        target: &MapCharEntry,
        is_boss_target: bool,
        packets: &mut Vec<Message>,
    ) -> bool {
        if (ctx.x as i32 - target.x as i32).abs() > 48 || (ctx.y as i32 - target.y as i32).abs() > 48
        {
            if now.saturating_sub(self.last_move_at) >= MOVE_PACING_MS {
                packets.push(build_char_move(target.x, target.y, false));
                self.last_move_at = now;
            }
            return false;
        }
        if now.saturating_sub(self.last_attack_at) < ATTACK_PACING_MS {
            return false;
        }
        let Some(skill) = self.select_attack_skill(now, ctx) else {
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

    fn select_attack_skill(&self, now: u64, ctx: &AutoContext<'_>) -> Option<SkillInfo> {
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
            if let Some(best) = pick_best_skill(&preferred) {
                return Some(best);
            }
        }
        pick_best_skill(&ready_skills)
    }

    fn is_skill_ready(&self, skill: &SkillInfo, now: u64, mp: i32, mp_full: i32) -> bool {
        if mp < skill.mana_needed(mp_full) {
            return false;
        }
        match self.skill_last_used_at.get(&skill.skill_id) {
            Some(&last) => now.saturating_sub(last) > (skill.cool_down.max(0) as u64) + 25,
            None => true,
        }
    }

    fn tick_loot_items(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
    ) -> AutoTickOutput {
        if now.saturating_sub(self.state_entered_at) < LOOT_DROP_GRACE_MS {
            return self.output(now, std::mem::take(packets));
        }
        if now.saturating_sub(self.state_entered_at) >= LOOT_TOTAL_TIMEOUT_MS {
            self.reset_loot_trackers();
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Hết thời gian nhặt đồ -> Chuyển boss...".to_string();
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

        let next_item = self.find_next_loot_item(ctx).cloned();
        if let Some(item) = next_item {
            self.loot_clear_verified_since = None;
            if (ctx.x as i32 - item.x as i32).abs() > 24 || (ctx.y as i32 - item.y as i32).abs() > 24
            {
                if now.saturating_sub(self.last_move_at) >= MOVE_PACING_MS {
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

        if self.cfg.verify_loot_pickup {
            let since = *self.loot_clear_verified_since.get_or_insert(now);
            if now.saturating_sub(since) < LOOT_FINAL_VERIFY_MS {
                self.status_text = "Xác minh đã nhặt sạch đồ...".to_string();
                return self.output(now, std::mem::take(packets));
            }
        }
        self.reset_loot_trackers();
        self.state = SanBossState::DelayNextBoss;
        self.state_entered_at = now;
        self.status_text = "Đã nhặt xong đồ -> Chuyển boss...".to_string();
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
        if !self.build_scan_queue(ctx.bag) {
            return self.stop_with_stats(now, "Không tìm thấy máy dò Boss trong hành trang");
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

    fn tick_wait_at_home(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        let delay = self.cfg.home_rescan_delay_ms.clamp(200, 60_000) as u64;
        let lead_ms = self.teleport_lead_ms();
        let ready_boss_waiting = now.saturating_sub(self.state_entered_at) >= 500
            && self
                .tracked_bosses
                .values()
                .any(|t| {
                    t.alive
                        && is_ready_to_teleport(t.ready_at_ms, now, lead_ms)
                        && !(self.cfg.skip_hao_tai && is_hao_tai_boss_name(&t.name))
                });
        if !ready_boss_waiting && now.saturating_sub(self.state_entered_at) < delay {
            return self.output(now, vec![]);
        }
        if !self.build_scan_queue(ctx.bag) {
            return self.stop_with_stats(now, "Không tìm thấy máy dò Boss trong hành trang");
        }
        self.state = SanBossState::ScanBoss;
        self.state_entered_at = now;
        self.status_text = "Đang quét lại Boss...".to_string();
        self.output(now, vec![])
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        match event {
            AutoEvent::TopList(top) => self.on_top_list(now, ctx, top),
            AutoEvent::CapsuleMaps(maps) => self.on_capsule_maps(now, ctx, maps),
            AutoEvent::ItemRemoved { item_map_id, by_me } => {
                self.on_item_removed(now, item_map_id, by_me)
            }
            AutoEvent::Info(text) => self.on_server_info(now, text),
            _ => self.output(now, vec![]),
        }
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
        if let Some(entry) = select_next_ready_boss(
            &top.entries,
            &selected_set,
            &self.skip_cooldown_until,
            &self.tracked_bosses,
            is_vip,
            self.cfg.skip_hao_tai,
            lead_ms,
            now,
        ) {
            self.active_boss_name = entry.name.clone();
            self.active_boss_key = boss_favorite_key(entry);
            self.active_boss_char_id = 0;
            self.active_boss_initial_hp = -1;
            self.boss_seen_in_map = false;
            self.damage_started_at = None;
            self.map_before_teleport = ctx.map_id;
            self.zone_before_teleport = ctx.zone_id;
            self.has_map_changed_since_tp = false;
            self.scan_retry_count = 0;

            let pkt = if top.type_top != 0 {
                build_send_top(&top.top_name, entry.index as i8)
            } else {
                build_send_thach_dau(entry.p_id)
            };

            self.state = SanBossState::WaitArriveBoss;
            self.state_entered_at = now;
            self.status_text = format!("Đang bay tới: {}", self.active_boss_name);
            self.push_log(format!(
                "Chọn {} [{}] -> Đang bay tới...",
                self.active_boss_name,
                if is_vip { "VIP 1728" } else { "Thường 1296" }
            ));
            return self.output(now, vec![pkt]);
        }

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
            self.next_scan_ready_at = now + 350;
            self.status_text = "Máy 1 chưa có boss sẵn sàng -> Quét máy tiếp theo...".to_string();
        } else {
            self.enter_go_home(now, ctx);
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
        _by_me: bool,
    ) -> AutoTickOutput {
        if self.state == SanBossState::LootItems
            && self.pending_ack_item.is_some_and(|(id, _)| id == item_map_id)
        {
            self.pending_ack_item = None;
            self.last_pick_at = 0;
        }
        self.output(now, vec![])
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

    fn on_server_info(&mut self, now: u64, text: &str) -> AutoTickOutput {
        self.record_spawn_announcement(now, text);
        let lower = text.to_lowercase();
        if self.state == SanBossState::WaitArriveBoss
            && (lower.contains("không thể dịch chuyển")
                || lower.contains("khong the dich chuyen")
                || lower.contains("boss đã chết")
                || lower.contains("boss da chet")
                || lower.contains("không tìm thấy")
                || lower.contains("khu vực đã đầy")
                || lower.contains("khu vuc da day"))
        {
            if !self.active_boss_key.is_empty() {
                self.skip_cooldown_until
                    .insert(self.active_boss_key.clone(), now + ARRIVE_SKIP_COOLDOWN_MS);
            }
            self.push_log(format!("Không thể tới {}: {text}", self.active_boss_name));
            self.state = SanBossState::DelayNextBoss;
            self.state_entered_at = now;
            self.status_text = "Không thể tới boss -> Đổi boss...".to_string();
        } else if self.state == SanBossState::LootItems
            && self.cfg.verify_loot_pickup
            && is_pick_rejected_info(&lower)
        {
            if let Some((ack_id, _)) = self.pending_ack_item.take() {
                if !lower.contains("hành trang") && !lower.contains("hanh trang") {
                    self.rejected_loot_ids.insert(ack_id);
                }
                self.last_pick_at = 0;
            }
        }
        self.output(now, vec![])
    }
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

fn select_next_ready_boss<'a>(
    entries: &'a [TopBossEntry],
    selected_names: &HashSet<String>,
    skip_cooldown_until: &HashMap<String, u64>,
    tracked_bosses: &HashMap<String, TrackedBoss>,
    is_vip: bool,
    skip_hao_tai: bool,
    lead_ms: u64,
    now: u64,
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

fn find_target_boss_in_map<'a>(
    ctx: &'a AutoContext<'_>,
    active_boss_char_id: i32,
    active_boss_name: &str,
    allow_pre_pk: bool,
    skip_hao_tai: bool,
) -> Option<&'a MapCharEntry> {
    if active_boss_char_id < 0 {
        if let Some(exact) = ctx.map_chars.iter().find(|c| {
            c.char_id == active_boss_char_id && is_alive_boss_candidate(c, false, skip_hao_tai)
        }) {
            return Some(exact);
        }
    }
    let norm_target = normalized(active_boss_name);
    let mut by_name: Option<&'a MapCharEntry> = None;
    let mut best_name_dist = i32::MAX;
    let mut nearest_any: Option<&'a MapCharEntry> = None;
    let mut best_any_dist = i32::MAX;

    for c in ctx.map_chars {
        if !is_alive_boss_candidate(c, false, skip_hao_tai) {
            continue;
        }
        let dist = (c.x as i32 - ctx.x as i32).abs() + (c.y as i32 - ctx.y as i32).abs();
        if !norm_target.is_empty() {
            let norm_c = normalized(&c.name);
            if norm_c == norm_target || norm_c.contains(&norm_target) || norm_target.contains(&norm_c)
            {
                if dist < best_name_dist {
                    best_name_dist = dist;
                    by_name = Some(c);
                }
                continue;
            }
        }
        if dist < best_any_dist {
            best_any_dist = dist;
            nearest_any = Some(c);
        }
    }
    if let Some(found) = by_name.or(nearest_any) {
        return Some(found);
    }
    if !allow_pre_pk {
        return None;
    }
    let mut pre_pk_match: Option<&'a MapCharEntry> = None;
    let mut best_pre_dist = i32::MAX;
    for c in ctx.map_chars {
        if !is_alive_boss_candidate(c, true, skip_hao_tai) {
            continue;
        }
        let id_match = active_boss_char_id < 0 && c.char_id == active_boss_char_id;
        let name_match = !norm_target.is_empty() && {
            let norm_c = normalized(&c.name);
            norm_c == norm_target || norm_c.contains(&norm_target) || norm_target.contains(&norm_c)
        };
        if !id_match && !name_match {
            continue;
        }
        let dist = (c.x as i32 - ctx.x as i32).abs() + (c.y as i32 - ctx.y as i32).abs();
        if dist < best_pre_dist {
            best_pre_dist = dist;
            pre_pk_match = Some(c);
        }
    }
    pre_pk_match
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

fn pick_best_skill(skills: &[&SkillInfo]) -> Option<SkillInfo> {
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

fn is_pick_rejected_info(lower: &str) -> bool {
    lower.contains("không thể nhặt")
        || lower.contains("khong the nhat")
        || lower.contains("vật phẩm của người khác")
        || lower.contains("vat pham cua nguoi khac")
        || lower.contains("hành trang đầy")
        || lower.contains("hanh trang day")
        || lower.contains("hành trang đã đầy")
}
