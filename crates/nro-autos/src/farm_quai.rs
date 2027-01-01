//! Auto Farm Quái — xoay vòng đa skill theo cooldown riêng (chốt từ farm-probe),
//! gộp Move(-7) + SelectSkill(34) + Attack(54) 0ms gap, Xmap + Capsule theo Map ID,
//! né boss đổi khu (ở lại khu mới), nhặt đồ, ăn đậu thần và Auto Dùng Items có đếm ngược.

use std::{collections::HashMap, fmt::Write};

use nro_protocol::{
    build_attack_mobs, build_char_move, build_open_ui_zone, build_pick_item,
    build_request_change_zone, build_select_skill, build_use_item, is_pean_item_id, MapMobEntry,
    Message, SkillInfo, ZoneInfo,
};

use crate::automation::{AutoContext, AutoEvent};
use crate::trich_xuat::{find_active_server_item_time, RECONNECT_ITEM_CHECK_DELAY_MS};
use crate::xmap::{map_name_by_id, pick_capsule_packet, XmapNavigator};
use crate::{
    AutoFarmQuaiConfig, AutoKind, AutoRunStatus, AutoTickOutput, FarmItemCountdown,
    FarmQuaiTelemetry,
};

const BOSS_DODGE_COOLDOWN_MS: u64 = 2_500;
const ZONE_RETURN_RETRY_MS: u64 = 3_000;
const ZONE_LIST_TIMEOUT_MS: u64 = 1_500;
const PLAYER_DODGE_SCAN_COOLDOWN_MS: u64 = 8_000;
const ZONE_SWITCH_COOLDOWN_MS: u64 = 3_000;
const RECENT_BOSS_ZONE_TTL_MS: u64 = 25_000;
const MAX_ZONE_RETURN_ATTEMPTS: u8 = 5;
const PEAN_COOLDOWN_MS: u64 = 1_500;
const PICK_ITEM_RETRY_MS: u64 = 1_500;
const ITEM_USE_PACING_MS: u64 = 250;
const ITEM_MISSING_RECHECK_MS: u64 = 5_000;
const MAX_ZONE_ID: i8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZoneScanReason {
    BossDodge,
    AvoidPlayers,
    ReturnSavedZone,
}

#[derive(Debug, Clone)]
struct ResolvedSkill {
    template_id: i8,
    server_cd_ms: u64,
    range_dx: i16,
}

pub struct FarmQuaiRunner {
    cfg: AutoFarmQuaiConfig,
    xmap: XmapNavigator,
    started_at_ms: Option<u64>,
    killed_count: u64,
    items_picked: u32,
    items_used: u32,
    boss_dodges: u32,
    state_label: String,

    // Combat state
    target_mob_id: Option<u8>,
    current_skill: Option<i16>,
    skill_cursor: usize,
    skill_next_ready: HashMap<i8, u64>,
    cached_skills: Option<(i8, Vec<SkillInfo>, Vec<ResolvedSkill>)>,
    cached_progress: Option<((u64, u32), String)>,
    last_attack_ms: u64,

    // Boss dodge, empty-zone & saved-zone state
    dodged_boss_in_map: bool,
    settled_zone_in_map: bool,
    last_boss_dodge_ms: u64,
    last_zone_switch_ms: u64,
    last_zone_scan_ms: u64,
    pending_zone_scan: Option<(ZoneScanReason, u64)>,
    recent_boss_zones: HashMap<i8, u64>,
    zone_return_attempts: u8,
    last_zone_return_ms: u64,

    // Pickup & pean
    last_pean_ms: u64,
    pick_attempts: HashMap<i16, u64>,

    // Auto Dùng Nhiều Item (tái sử dụng cơ chế AutoTrichXuat + đếm ngược + kiểm tra cmd 65 sau reconnect)
    item_next_use: HashMap<i16, u64>,
    last_item_use_ms: u64,
    pending_reconnect_item_check: bool,
    reconnect_check_ready_at: Option<u64>,
    reconnect_due_items: Vec<i16>,
}

impl FarmQuaiRunner {
    pub fn new(cfg: AutoFarmQuaiConfig) -> Self {
        let target_map = cfg.saved_map_id;
        let xmap = XmapNavigator::new_with_name(target_map, &cfg.saved_map_name);
        Self {
            cfg,
            xmap,
            started_at_ms: None,
            killed_count: 0,
            items_picked: 0,
            items_used: 0,
            boss_dodges: 0,
            state_label: "Đang khởi động...".into(),
            target_mob_id: None,
            current_skill: None,
            skill_cursor: 0,
            skill_next_ready: HashMap::new(),
            cached_skills: None,
            cached_progress: None,
            last_attack_ms: 0,
            dodged_boss_in_map: false,
            settled_zone_in_map: false,
            last_boss_dodge_ms: 0,
            last_zone_switch_ms: 0,
            last_zone_scan_ms: 0,
            pending_zone_scan: None,
            recent_boss_zones: HashMap::new(),
            zone_return_attempts: 0,
            last_zone_return_ms: 0,
            last_pean_ms: 0,
            pick_attempts: HashMap::new(),
            item_next_use: HashMap::new(),
            last_item_use_ms: 0,
            pending_reconnect_item_check: false,
            reconnect_check_ready_at: None,
            reconnect_due_items: Vec::new(),
        }
    }

    pub fn sync_config(&mut self, cfg: &AutoFarmQuaiConfig) {
        let map_changed = self.cfg.saved_map_id != cfg.saved_map_id
            || self.cfg.saved_map_name != cfg.saved_map_name;
        let zone_changed = self.cfg.saved_zone_id != cfg.saved_zone_id;
        let prefer_changed = self.cfg.prefer_empty_zone != cfg.prefer_empty_zone;
        if self.cfg.selected_skill_ids != cfg.selected_skill_ids {
            self.cached_skills = None;
        }
        self.cfg = cfg.clone();
        if map_changed {
            self.xmap.reset_with_name(cfg.saved_map_id, &cfg.saved_map_name);
            self.dodged_boss_in_map = false;
            self.settled_zone_in_map = false;
            self.pending_zone_scan = None;
            self.recent_boss_zones.clear();
            self.zone_return_attempts = 0;
        }
        if zone_changed || prefer_changed {
            self.dodged_boss_in_map = false;
            self.settled_zone_in_map = false;
            self.pending_zone_scan = None;
            self.zone_return_attempts = 0;
        }
    }

    pub fn reset_stats(&mut self) {
        self.started_at_ms = None;
        self.killed_count = 0;
        self.items_picked = 0;
        self.items_used = 0;
        self.boss_dodges = 0;
    }

    pub fn prepare_reconnect(&mut self) {
        self.target_mob_id = None;
        self.current_skill = None;
        self.pick_attempts.clear();
        self.xmap
            .reset_with_name(self.cfg.saved_map_id, &self.cfg.saved_map_name);
        self.pending_zone_scan = None;
        self.settled_zone_in_map = false;
        self.recent_boss_zones.clear();
        self.zone_return_attempts = 0;
        if self.cfg.item_auto_enabled && self.cfg.item_reuse_on_reconnect {
            self.pending_reconnect_item_check = true;
            self.reconnect_check_ready_at = None;
        }
    }

    pub fn on_map_changed(&mut self, new_map_id: u8) {
        self.on_map_changed_named(new_map_id, "");
    }

    pub fn on_map_changed_named(&mut self, new_map_id: u8, new_map_name: &str) {
        self.target_mob_id = None;
        self.pick_attempts.clear();
        self.pending_zone_scan = None;
        let arrived = self.xmap.is_arrived(new_map_id, new_map_name);
        self.xmap.on_map_changed_named(new_map_id, new_map_name);
        if !arrived {
            self.dodged_boss_in_map = false;
            self.settled_zone_in_map = false;
            self.recent_boss_zones.clear();
            self.zone_return_attempts = 0;
        }
    }

    fn refresh_resolved_skills(&mut self, ctx: &AutoContext<'_>) {
        if self.cached_skills.as_ref().is_some_and(|(gender, skills, _)| {
            *gender == ctx.gender && skills.as_slice() == ctx.skills
        }) {
            return;
        }
        self.cached_skills = Some((ctx.gender, ctx.skills.to_vec(), self.resolve_skills(ctx)));
    }

    fn resolve_skills(&self, ctx: &AutoContext<'_>) -> Vec<ResolvedSkill> {
        let mut out = Vec::new();
        if !self.cfg.selected_skill_ids.is_empty() {
            for &tpl in &self.cfg.selected_skill_ids {
                if let Some(s) = ctx.skills.iter().find(|sk| sk.template_id == tpl) {
                    let cd = ((s.cool_down.max(200) as f64) * 0.88).round() as u64;
                    out.push(ResolvedSkill {
                        template_id: tpl,
                        server_cd_ms: cd.max(250),
                        range_dx: s.dx.max(18),
                    });
                } else {
                    out.push(ResolvedSkill {
                        template_id: tpl,
                        server_cd_ms: 290,
                        range_dx: 24,
                    });
                }
            }
            return out;
        }

        // Mặc định: tự chọn tối đa 2 skill tấn công có cooldown thấp nhất (VD: Liên hoàn + Đấm Demon)
        let mut attacks: Vec<&SkillInfo> = ctx
            .skills
            .iter()
            .filter(|s| s.is_attack_skill())
            .collect();
        attacks.sort_by_key(|s| (s.cool_down, s.mana_use, s.template_id));
        for s in attacks.into_iter().take(2) {
            let cd = ((s.cool_down.max(200) as f64) * 0.88).round() as u64;
            out.push(ResolvedSkill {
                template_id: s.template_id,
                server_cd_ms: cd.max(250),
                range_dx: s.dx.max(18),
            });
        }
        if out.is_empty() {
            let fallback_tpl = match ctx.gender {
                1 => 2, // Namek: Đấm Demon
                2 => 4, // Xayda: Đấm Galick
                _ => 0, // Trái Đất: Đấm Dragon
            };
            out.push(ResolvedSkill {
                template_id: fallback_tpl,
                server_cd_ms: 340,
                range_dx: 24,
            });
        }
        out
    }

    fn is_player_accessory(name: &str) -> bool {
        // The server marks player accessories with '$' in their raw names.
        name.contains('$')
    }

    fn has_boss_in_zone(ctx: &AutoContext<'_>) -> Option<String> {
        for ch in ctx.map_chars {
            if Self::is_player_accessory(&ch.name) {
                continue;
            }
            if ch.char_id != ctx.char_id && !ch.is_dead && (ch.type_pk == 5 || ch.char_id < 0) {
                if crate::san_boss::is_hao_tai_boss_name(&ch.name) {
                    continue;
                }
                let name = if ch.name.trim().is_empty() {
                    format!("Boss #{}", ch.char_id)
                } else {
                    ch.name.clone()
                };
                return Some(name);
            }
        }
        for mob in ctx.mobs {
            if mob.is_boss && mob.is_alive() {
                return Some(format!("Siêu quái/Boss (tpl={})", mob.template_id));
            }
        }
        None
    }

    /// Đếm số người chơi thật khác trong khu hiện tại (bỏ qua bản thân, đệ tử có char_id < 0 và Boss).
    fn other_players_in_zone(ctx: &AutoContext<'_>) -> usize {
        ctx.map_chars
            .iter()
            .filter(|ch| {
                ch.char_id > 0
                    && ch.char_id != ctx.char_id
                    && ch.type_pk != 5
                    && !Self::is_player_accessory(&ch.name)
            })
            .count()
    }

    /// Chọn khu trống hoặc ít người nhất từ danh sách khu (cmd 29).
    /// - `BossDodge`: bắt buộc rời khu hiện tại, ưu tiên khu chưa có boss gần đây, chưa đầy, ít người nhất.
    /// - `AvoidPlayers`: so sánh số người chơi KHÁC (`candidate.num_players` vs `current.num_players - 1`);
    ///   chỉ đổi nếu tìm được khu ít người hơn hẳn để tránh đổi khu vòng lặp.
    /// - `ReturnSavedZone`: ưu tiên `saved_zone_id` nếu khu đó đang trống (0 người); ngược lại chọn khu trống/ít người nhất.
    fn pick_best_zone(
        zones: &[ZoneInfo],
        current_zone_id: i8,
        reason: ZoneScanReason,
        saved_zone_id: i8,
        recent_boss_zones: &HashMap<i8, u64>,
        now: u64,
    ) -> Option<ZoneInfo> {
        let is_available = |z: &ZoneInfo| z.max_players == 0 || z.num_players < z.max_players;
        let is_recent_boss = |z: &ZoneInfo| {
            recent_boss_zones
                .get(&z.zone_id)
                .is_some_and(|&t| now.saturating_sub(t) < RECENT_BOSS_ZONE_TTL_MS)
        };

        let current_other_players = zones
            .iter()
            .find(|z| z.zone_id == current_zone_id)
            .map(|z| z.num_players.saturating_sub(1))
            .unwrap_or(u8::MAX);

        match reason {
            ZoneScanReason::BossDodge => zones
                .iter()
                .filter(|z| z.zone_id != current_zone_id && is_available(z))
                .min_by_key(|z| (is_recent_boss(z), z.num_players, z.zone_id))
                .cloned(),
            ZoneScanReason::ReturnSavedZone => {
                if saved_zone_id >= 0 {
                    if saved_zone_id == current_zone_id && current_other_players == 0 {
                        return None;
                    }
                    if let Some(saved) = zones.iter().find(|z| {
                        z.zone_id == saved_zone_id
                            && is_available(z)
                            && !is_recent_boss(z)
                            && z.num_players == 0
                    }) {
                        return Some(saved.clone());
                    }
                }
                if current_other_players == 0 {
                    return None;
                }
                zones
                    .iter()
                    .filter(|z| {
                        z.zone_id != current_zone_id
                            && is_available(z)
                            && !is_recent_boss(z)
                            && z.num_players < current_other_players
                    })
                    .min_by_key(|z| (z.num_players, z.zone_id))
                    .cloned()
            }
            ZoneScanReason::AvoidPlayers => {
                if current_other_players == 0 {
                    return None;
                }
                zones
                    .iter()
                    .filter(|z| {
                        z.zone_id != current_zone_id
                            && is_available(z)
                            && !is_recent_boss(z)
                            && z.num_players < current_other_players
                    })
                    .min_by_key(|z| (z.num_players, z.zone_id))
                    .cloned()
            }
        }
    }

    fn pick_target_mob<'a>(&self, ctx: &'a AutoContext<'a>) -> Option<&'a MapMobEntry> {
        let is_eligible = |m: &&MapMobEntry| -> bool {
            m.is_alive()
                && !m.is_boss
                && (self.cfg.mob_template_filter.is_empty()
                    || self.cfg.mob_template_filter.contains(&m.template_id))
        };

        // Ưu tiên đánh dứt điểm quái đang target (giảm 50% gói -7 teleport)
        if let Some(tid) = self.target_mob_id {
            if let Some(m) = ctx.mobs.iter().find(|m| m.mob_id == tid && is_eligible(m)) {
                return Some(m);
            }
        }

        // Chọn quái gần nhất còn sống
        ctx.mobs.iter().filter(is_eligible).min_by_key(|m| {
            let dx = i64::from(m.x) - i64::from(ctx.x);
            let dy = i64::from(m.y) - i64::from(ctx.y);
            dx * dx + dy * dy
        })
    }

    fn tick_auto_items(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
        logs: &mut Vec<String>,
    ) {
        if !self.cfg.item_auto_enabled || self.cfg.items.is_empty() {
            return;
        }
        if !self.cfg.item_use_by_timer && !self.cfg.item_reuse_on_reconnect {
            return;
        }

        // Đồng bộ thời gian hiệu lực thật từ server (cmd 65)
        for entry in &self.cfg.items {
            if !entry.enabled || entry.item_id <= 0 {
                continue;
            }
            if let Some(rem_secs) =
                find_active_server_item_time(entry, ctx.active_item_times, now)
            {
                if rem_secs > 0 {
                    self.item_next_use
                        .insert(entry.item_id, now.saturating_add(u64::from(rem_secs) * 1_000));
                    self.reconnect_due_items.retain(|&id| id != entry.item_id);
                }
            }
        }

        // Sau reconnect: chờ 2.5s cho server gửi đủ cmd 65; item nào mất hiệu lực sẽ dùng lại ngay
        if self.pending_reconnect_item_check && self.cfg.item_reuse_on_reconnect {
            let ready_at = *self
                .reconnect_check_ready_at
                .get_or_insert_with(|| now.saturating_add(RECONNECT_ITEM_CHECK_DELAY_MS));
            if now < ready_at {
                return;
            }
            self.pending_reconnect_item_check = false;
            self.reconnect_check_ready_at = None;
            for entry in &self.cfg.items {
                if !entry.enabled || entry.item_id <= 0 {
                    continue;
                }
                let still_active =
                    find_active_server_item_time(entry, ctx.active_item_times, now).is_some();
                if !still_active && !self.reconnect_due_items.contains(&entry.item_id) {
                    self.reconnect_due_items.push(entry.item_id);
                }
            }
        }

        let effective_pacing_ms = self
            .cfg
            .items
            .iter()
            .filter(|e| e.enabled && e.item_id > 0)
            .map(crate::TrichXuatItemEntry::effective_delay_ms)
            .min()
            .map_or(ITEM_USE_PACING_MS, |min_d| min_d.min(ITEM_USE_PACING_MS));
        if now.saturating_sub(self.last_item_use_ms) < effective_pacing_ms {
            return;
        }
        for entry in &self.cfg.items {
            if !entry.enabled || entry.item_id <= 0 {
                continue;
            }
            let is_reconnect_due = self.reconnect_due_items.contains(&entry.item_id);
            let due = self.item_next_use.get(&entry.item_id).copied().unwrap_or(0);
            let is_timer_due = self.cfg.item_use_by_timer && now >= due;
            if !is_reconnect_due && !is_timer_due {
                continue;
            }
            let delay_ms = entry.effective_delay_ms();
            if let Some(pkt) = ctx.use_item(i32::from(entry.item_id)) {
                packets.push(pkt);
                self.item_next_use.insert(entry.item_id, now + delay_ms);
                self.reconnect_due_items.retain(|&id| id != entry.item_id);
                self.last_item_use_ms = now;
                self.items_used += 1;
                let label = if entry.item_name.trim().is_empty() {
                    format!("ID {}", entry.item_id)
                } else {
                    format!("{} (ID {})", entry.item_name, entry.item_id)
                };
                if is_reconnect_due {
                    logs.push(format!(
                        "Auto Dùng Item: dùng lại {label} sau reconnect (hết hiệu lực)"
                    ));
                } else if delay_ms >= 5_000 {
                    let dur_text = if delay_ms % 1_000 == 0 {
                        format!("{}s", delay_ms / 1_000)
                    } else {
                        format!("{delay_ms}ms")
                    };
                    logs.push(format!(
                        "Auto Dùng Item: đã dùng {label} (lặp lại sau {dur_text})"
                    ));
                }
                break; // 1 item mỗi nhịp pacing
            } else {
                self.reconnect_due_items.retain(|&id| id != entry.item_id);
                self.item_next_use
                    .insert(entry.item_id, now + delay_ms.min(ITEM_MISSING_RECHECK_MS));
            }
        }
    }

    fn maybe_eat_pean(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
        logs: &mut Vec<String>,
    ) {
        if !self.cfg.auto_eat_pean || now.saturating_sub(self.last_pean_ms) < PEAN_COOLDOWN_MS {
            return;
        }
        let pct = self.cfg.eat_pean_percent.clamp(5, 95) as i64;
        let low_hp = ctx.hp_full > 0 && (i64::from(ctx.hp) * 100) < (i64::from(ctx.hp_full) * pct);
        let low_mp = ctx.mp_full > 0 && (i64::from(ctx.mp) * 100) < (i64::from(ctx.mp_full) * pct);
        if !low_hp && !low_mp {
            return;
        }
        if let Some(slot) = ctx.bag.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|it| it.quantity > 0 && is_pean_item_id(it.template_id))
        }) {
            if slot < u8::MAX as usize {
                self.last_pean_ms = now;
                packets.push(build_use_item(0, 1, slot as u8 as i8, -1));
                logs.push(format!(
                    "Ăn đậu thần (HP {}/{}, MP {}/{})",
                    ctx.hp, ctx.hp_full, ctx.mp, ctx.mp_full
                ));
            }
        }
    }

    fn kills_per_min_x10(&self, now: u64) -> u32 {
        let elapsed_ms = self
            .started_at_ms
            .map(|s| now.saturating_sub(s))
            .unwrap_or(0);
        if elapsed_ms >= 3_000 {
            ((self.killed_count as f64) * 600_000.0 / (elapsed_ms as f64)).round() as u32
        } else {
            0
        }
    }

    pub(crate) fn telemetry(&self, now: u64, ctx: &AutoContext<'_>) -> FarmQuaiTelemetry {
        let item_timers = self
            .cfg
            .items
            .iter()
            .map(|entry| {
                let remaining_ms = if entry.enabled {
                    self.item_next_use
                        .get(&entry.item_id)
                        .map(|&due| due.saturating_sub(now))
                        .unwrap_or(0)
                } else {
                    0
                };
                let remaining_secs = (remaining_ms / 1_000) as u32;
                FarmItemCountdown {
                    item_id: entry.item_id,
                    item_name: entry.item_name.clone(),
                    delay_seconds: entry.delay_seconds,
                    delay_ms: entry.delay_ms,
                    remaining_secs,
                    remaining_ms,
                    enabled: entry.enabled,
                    in_bag: ctx.count(i32::from(entry.item_id)),
                }
            })
            .collect();

        FarmQuaiTelemetry {
            killed_count: self.killed_count,
            kills_per_min_x10: self.kills_per_min_x10(now),
            items_picked: self.items_picked,
            items_used: self.items_used,
            boss_dodges: self.boss_dodges,
            state_label: self.state_label.clone(),
            item_timers,
        }
    }

    fn make_output(
        &mut self,
        now: u64,
        packets: Vec<Message>,
        logs: Vec<String>,
    ) -> AutoTickOutput {
        let rate = self.kills_per_min_x10(now);
        let key = (self.killed_count, rate);
        if !self.cached_progress.as_ref().is_some_and(|(previous, _)| *previous == key) {
            self.cached_progress = Some((key, format!(
                "Diệt: {} quái ({:.1}/phút)", self.killed_count, rate as f64 / 10.0
            )));
        }
        let progress = self.cached_progress.as_ref().unwrap().1.clone();
        let mut logs = logs.into_iter();
        let first_log = logs.next();
        let rest_logs = logs.collect();
        AutoTickOutput {
            packets,
            status: AutoRunStatus::Running {
                kind: AutoKind::AutoFarmQuai,
                step: self.state_label.clone(),
                progress,
            },
            log: first_log,
            logs: rest_logs,
            ..Default::default()
        }
    }

    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if self.started_at_ms.is_none() {
            self.started_at_ms = Some(now);
        }
        let mut packets = Vec::new();
        let mut logs = Vec::new();

        // 1. Ăn đậu thần nếu HP/MP thấp
        self.maybe_eat_pean(now, ctx, &mut packets, &mut logs);

        // 2. Auto Dùng Nhiều Item chạy nền song song
        self.tick_auto_items(now, ctx, &mut packets, &mut logs);

        // 3. Tự quay lại map đã lưu (Capsule + Xmap theo Map ID / tên map)
        if self.cfg.return_to_saved_map && !self.xmap.is_arrived(ctx.map_id, ctx.map_name) {
            let cap_pkt = pick_capsule_packet(|id| ctx.use_item(i32::from(id)));
            let step = self.xmap.tick_named(
                now,
                ctx.map_id,
                ctx.map_name,
                ctx.waypoints,
                ctx.npcs,
                cap_pkt,
            );
            if !step.status_label.is_empty() {
                self.state_label = step.status_label;
            }
            if let Some(l) = step.log {
                logs.push(l);
            }
            packets.extend(step.packets);
            return self.make_output(now, packets, logs);
        }

        // Dọn cache khu có boss đã hết hạn
        self.recent_boss_zones
            .retain(|_, &mut t| now.saturating_sub(t) < RECENT_BOSS_ZONE_TTL_MS);

        // 4. Tự chuyển khu khi có Boss (ưu tiên khu trống / ít người nhất nếu bật)
        if self.cfg.switch_zone_on_boss {
            if let Some(boss_name) = Self::has_boss_in_zone(ctx) {
                self.recent_boss_zones.insert(ctx.zone_id, now);
                self.state_label = format!("Phát hiện {boss_name} -> né sang khu khác");
                if self.cfg.prefer_empty_zone {
                    if let Some((ZoneScanReason::BossDodge, req_at)) = self.pending_zone_scan {
                        if now.saturating_sub(req_at) >= ZONE_LIST_TIMEOUT_MS {
                            // Server không phản hồi danh sách khu -> fallback đổi khu +1
                            self.pending_zone_scan = None;
                            let next_zone = (ctx.zone_id.max(0) + 1) % MAX_ZONE_ID;
                            self.last_boss_dodge_ms = now;
                            self.last_zone_switch_ms = now;
                            self.dodged_boss_in_map = true;
                            self.settled_zone_in_map = true;
                            self.boss_dodges += 1;
                            self.target_mob_id = None;
                            packets.push(build_request_change_zone(next_zone, -1));
                            logs.push(format!(
                                "Né Boss ({boss_name}) tại khu {} -> chuyển sang khu {next_zone} (timeout ds khu)",
                                ctx.zone_id
                            ));
                        }
                    } else if self.last_boss_dodge_ms == 0
                        || now.saturating_sub(self.last_boss_dodge_ms) >= BOSS_DODGE_COOLDOWN_MS
                    {
                        self.pending_zone_scan = Some((ZoneScanReason::BossDodge, now));
                        packets.push(build_open_ui_zone());
                        self.state_label =
                            format!("Phát hiện {boss_name} -> tìm khu trống / ít người...");
                    }
                } else if now.saturating_sub(self.last_boss_dodge_ms) >= BOSS_DODGE_COOLDOWN_MS {
                    let next_zone = (ctx.zone_id.max(0) + 1) % MAX_ZONE_ID;
                    self.last_boss_dodge_ms = now;
                    self.last_zone_switch_ms = now;
                    self.dodged_boss_in_map = true;
                    self.settled_zone_in_map = true;
                    self.boss_dodges += 1;
                    self.target_mob_id = None;
                    packets.push(build_request_change_zone(next_zone, -1));
                    logs.push(format!(
                        "Né Boss ({boss_name}) tại khu {} -> chuyển sang khu {next_zone} (ở lại farm tiếp)",
                        ctx.zone_id
                    ));
                }
                return self.make_output(now, packets, logs);
            }
        }

        // 5. Nếu đã về đúng map đã lưu và chưa chọn khu ổn định ở map này -> về khu đã lưu (hoặc khu trống/ít người nhất)
        if self.cfg.return_to_saved_map
            && !self.dodged_boss_in_map
            && !self.settled_zone_in_map
            && self.cfg.saved_zone_id >= 0
            && ctx.zone_id != self.cfg.saved_zone_id
            && self.zone_return_attempts < MAX_ZONE_RETURN_ATTEMPTS
        {
            if self.cfg.prefer_empty_zone {
                if let Some((ZoneScanReason::ReturnSavedZone, req_at)) = self.pending_zone_scan {
                    if now.saturating_sub(req_at) >= ZONE_LIST_TIMEOUT_MS {
                        self.pending_zone_scan = None;
                    }
                } else if self.last_zone_return_ms == 0
                    || now.saturating_sub(self.last_zone_return_ms) >= ZONE_RETURN_RETRY_MS
                {
                    self.last_zone_return_ms = now;
                    self.zone_return_attempts += 1;
                    self.pending_zone_scan = Some((ZoneScanReason::ReturnSavedZone, now));
                    packets.push(build_open_ui_zone());
                }
                self.state_label = "Đang tìm khu trống / ít người...".into();
                return self.make_output(now, packets, logs);
            }
            self.state_label = format!("Đang về khu {} đã lưu...", self.cfg.saved_zone_id);
            if now.saturating_sub(self.last_zone_return_ms) >= ZONE_RETURN_RETRY_MS {
                self.last_zone_return_ms = now;
                self.last_zone_switch_ms = now;
                self.zone_return_attempts += 1;
                packets.push(build_request_change_zone(self.cfg.saved_zone_id, -1));
                logs.push(format!(
                    "Chuyển về khu {} tại {} (lần {}/{})",
                    self.cfg.saved_zone_id,
                    map_name_by_id(ctx.map_id),
                    self.zone_return_attempts,
                    MAX_ZONE_RETURN_ATTEMPTS
                ));
            }
            return self.make_output(now, packets, logs);
        }

        // 5.5. Chủ động quét khu trống / ít người nhất khi khu hiện tại có người chơi khác (chạy nền, không gián đoạn đánh quái)
        if self.cfg.prefer_empty_zone {
            if let Some((_, req_at)) = self.pending_zone_scan {
                if now.saturating_sub(req_at) >= ZONE_LIST_TIMEOUT_MS {
                    self.pending_zone_scan = None;
                }
            }
            let other_players = Self::other_players_in_zone(ctx);
            if other_players > 0
                && self.pending_zone_scan.is_none()
                && (self.last_zone_switch_ms == 0
                    || now.saturating_sub(self.last_zone_switch_ms) >= ZONE_SWITCH_COOLDOWN_MS)
                && (self.last_zone_scan_ms == 0
                    || now.saturating_sub(self.last_zone_scan_ms) >= PLAYER_DODGE_SCAN_COOLDOWN_MS)
            {
                self.pending_zone_scan = Some((ZoneScanReason::AvoidPlayers, now));
                self.last_zone_scan_ms = now;
                packets.push(build_open_ui_zone());
            }
        }

        // 6. Tự nhặt đồ (đồ của mình + đồ tự do)
        if self.cfg.auto_pick {
            self.pick_attempts
                .retain(|_, &mut t| now.saturating_sub(t) < PICK_ITEM_RETRY_MS);
            if let Some(item) = ctx.item_maps.iter().find(|it| {
                (it.player_id == ctx.char_id || it.player_id == -1)
                    && !self.pick_attempts.contains_key(&it.item_map_id)
            }) {
                self.pick_attempts.insert(item.item_map_id, now);
                if (i32::from(item.x) - i32::from(ctx.x)).abs() > 40
                    || (i32::from(item.y) - i32::from(ctx.y)).abs() > 40
                {
                    packets.push(build_char_move(item.x, item.y, item.y < ctx.y - 24));
                }
                packets.push(build_pick_item(item.item_map_id));
                self.state_label = format!("Đang nhặt đồ (ID {})", item.template_id);
                return self.make_output(now, packets, logs);
            }
        }

        // 7. Chọn quái mục tiêu & đánh xoay vòng đa skill (Move + SelectSkill + Attack 0ms gap)
        let Some(mob) = self.pick_target_mob(ctx) else {
            self.target_mob_id = None;
            self.state_label = "Chờ quái hồi sinh...".into();
            return self.make_output(now, packets, logs);
        };
        self.target_mob_id = Some(mob.mob_id);

        let floor_ms = self.cfg.attack_delay_ms.clamp(20, 5_000) as u64;
        if now.saturating_sub(self.last_attack_ms) < floor_ms {
            self.state_label.clear();
            let _ = write!(self.state_label, "Đang farm quái #{} (chờ nhịp)", mob.mob_id);
            return self.make_output(now, packets, logs);
        }

        self.refresh_resolved_skills(ctx);
        let skills = &self.cached_skills.as_ref().unwrap().2;

        // Tìm skill sẵn sàng tiếp theo bắt đầu từ `skill_cursor`
        let mut chosen: Option<(usize, &ResolvedSkill)> = None;
        for offset in 0..skills.len() {
            let idx = (self.skill_cursor + offset) % skills.len();
            let sk = &skills[idx];
            let ready_at = self
                .skill_next_ready
                .get(&sk.template_id)
                .copied()
                .unwrap_or(0);
            if now >= ready_at {
                chosen = Some((idx, sk));
                break;
            }
        }

        let Some((idx, sk)) = chosen else {
            self.state_label.clear();
            let _ = write!(self.state_label, "Đang farm quái #{} (chờ hồi chiêu)", mob.mob_id);
            return self.make_output(now, packets, logs);
        };

        let dx = (i32::from(mob.x) - i32::from(ctx.x)).abs();
        let dy = (i32::from(mob.y) - i32::from(ctx.y)).abs();
        let move_range = i32::from(sk.range_dx.min(40));
        if dx > move_range || dy > move_range {
            packets.push(build_char_move(mob.x, mob.y, mob.y < ctx.y - 24));
        }

        let sk_tpl_i16 = i16::from(sk.template_id);
        if self.current_skill != Some(sk_tpl_i16) {
            packets.push(build_select_skill(sk_tpl_i16));
            self.current_skill = Some(sk_tpl_i16);
        }

        let cdir: i8 = if mob.x >= ctx.x { 1 } else { -1 };
        packets.push(build_attack_mobs(&[mob.mob_id], cdir));

        self.last_attack_ms = now;
        self.skill_next_ready
            .insert(sk.template_id, now + sk.server_cd_ms);
        self.skill_cursor = (idx + 1) % skills.len();
        self.state_label = format!(
            "Đánh quái #{} (HP {}) • Skill {}",
            mob.mob_id, mob.hp, sk.template_id
        );

        self.make_output(now, packets, logs)
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        let mut packets = Vec::new();
        let mut logs = Vec::new();
        match event {
            AutoEvent::CapsuleMaps(maps) if self.cfg.return_to_saved_map => {
                let step = self
                    .xmap
                    .on_capsule_list_named(now, ctx.map_id, ctx.map_name, maps);
                if !step.status_label.is_empty() {
                    self.state_label = step.status_label;
                }
                if let Some(l) = step.log {
                    logs.push(l);
                }
                packets.extend(step.packets);
            }
            AutoEvent::ZoneList(zones) => {
                if let Some((reason, _)) = self.pending_zone_scan.take() {
                    let best = Self::pick_best_zone(
                        zones,
                        ctx.zone_id,
                        reason,
                        self.cfg.saved_zone_id,
                        &self.recent_boss_zones,
                        now,
                    );
                    match (reason, best) {
                        (ZoneScanReason::BossDodge, Some(z)) => {
                            self.last_boss_dodge_ms = now;
                            self.last_zone_switch_ms = now;
                            self.last_zone_scan_ms = 0;
                            self.dodged_boss_in_map = true;
                            self.settled_zone_in_map = true;
                            self.boss_dodges += 1;
                            self.target_mob_id = None;
                            packets.push(build_request_change_zone(z.zone_id, -1));
                            self.state_label = format!(
                                "Né Boss -> sang khu {} ({}/{} người)",
                                z.zone_id, z.num_players, z.max_players
                            );
                            logs.push(format!(
                                "Né Boss tại khu {} -> chuyển sang khu {} ({}/{} người)",
                                ctx.zone_id, z.zone_id, z.num_players, z.max_players
                            ));
                        }
                        (ZoneScanReason::BossDodge, None) => {
                            if zones.len() != 1 {
                                let next_zone = (ctx.zone_id.max(0) + 1) % MAX_ZONE_ID;
                                self.last_boss_dodge_ms = now;
                                self.last_zone_switch_ms = now;
                                self.last_zone_scan_ms = 0;
                                self.dodged_boss_in_map = true;
                                self.settled_zone_in_map = true;
                                self.boss_dodges += 1;
                                self.target_mob_id = None;
                                packets.push(build_request_change_zone(next_zone, -1));
                                logs.push(format!(
                                    "Né Boss tại khu {} -> không còn khu trống, chuyển sang khu {next_zone}",
                                    ctx.zone_id
                                ));
                            }
                        }
                        (ZoneScanReason::AvoidPlayers, Some(z)) => {
                            self.last_zone_switch_ms = now;
                            self.last_zone_scan_ms = 0;
                            self.settled_zone_in_map = true;
                            self.target_mob_id = None;
                            packets.push(build_request_change_zone(z.zone_id, -1));
                            self.state_label = format!(
                                "Khu có người -> sang khu {} ({}/{} người)",
                                z.zone_id, z.num_players, z.max_players
                            );
                            logs.push(format!(
                                "Khu {} có người -> chuyển sang khu {} ({}/{} người)",
                                ctx.zone_id, z.zone_id, z.num_players, z.max_players
                            ));
                        }
                        (ZoneScanReason::AvoidPlayers, None) => {
                            self.last_zone_scan_ms = now;
                            self.settled_zone_in_map = true;
                        }
                        (ZoneScanReason::ReturnSavedZone, Some(z)) => {
                            self.last_zone_switch_ms = now;
                            self.last_zone_scan_ms = 0;
                            self.settled_zone_in_map = true;
                            self.target_mob_id = None;
                            packets.push(build_request_change_zone(z.zone_id, -1));
                            self.state_label = format!(
                                "Chọn khu {} ({}/{} người)",
                                z.zone_id, z.num_players, z.max_players
                            );
                            logs.push(format!(
                                "Chuyển sang khu {} ({}/{} người) tại {}",
                                z.zone_id,
                                z.num_players,
                                z.max_players,
                                map_name_by_id(ctx.map_id)
                            ));
                        }
                        (ZoneScanReason::ReturnSavedZone, None) => {
                            self.settled_zone_in_map = true;
                        }
                    }
                }
            }
            AutoEvent::MobDied { mob_id } => {
                self.killed_count += 1;
                if self.target_mob_id == Some(mob_id) {
                    self.target_mob_id = None;
                }
            }
            AutoEvent::ItemRemoved { item_map_id, by_me } => {
                self.pick_attempts.remove(&item_map_id);
                if by_me {
                    self.items_picked += 1;
                }
            }
            _ => {}
        }
        let mut out = self.make_output(now, packets, logs);
        out.farm_quai_stats = Some(self.telemetry(now, ctx));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TrichXuatItemEntry;
    use nro_protocol::{BagItem, MapCharEntry, MapItemEntry};

    fn base_ctx<'a>(
        bag: &'a [Option<BagItem>],
        mobs: &'a [MapMobEntry],
        chars: &'a [MapCharEntry],
        items: &'a [MapItemEntry],
        skills: &'a [SkillInfo],
    ) -> AutoContext<'a> {
        AutoContext {
            bag,
            npcs: &[],
            mobs,
            waypoints: &[],
            x: 324,
            y: 336,
            map_id: 81,
            map_name: "",
            is_dead: false,
            bulk_buy_enabled: false,
            focused_npc: None,
            char_id: 1841,
            gender: 1,
            zone_id: 5,
            hp: 1000,
            hp_full: 1000,
            mp: 1000,
            mp_full: 1000,
            map_chars: chars,
            item_maps: items,
            active_item_times: &[],
            skills,
        }
    }

    fn skill(tpl: i8, name: &str, cd: i32, dx: i16) -> SkillInfo {
        SkillInfo {
            skill_id: i16::from(tpl) + 100,
            template_id: tpl,
            name: name.into(),
            point: 7,
            skill_type: 1,
            mana_use_type: 0,
            mana_use: 10,
            cool_down: cd,
            dx,
            dy: dx,
        }
    }

    fn mob(id: u8, tpl: u8, x: i16, y: i16, hp: i64, is_boss: bool) -> MapMobEntry {
        MapMobEntry {
            mob_id: id,
            template_id: tpl,
            sys: 0,
            hp,
            max_hp: hp,
            level: 12,
            x,
            y,
            x_first: x,
            y_first: y,
            status: 5,
            level_boss: 0,
            is_boss,
        }
    }

    #[test]
    fn skill_cache_tracks_metadata_config_and_fallback_gender() {
        let mut runner = FarmQuaiRunner::new(AutoFarmQuaiConfig::default());
        let skills = [skill(17, "attack", 330, 60)];
        let ctx = base_ctx(&[], &[], &[], &[], &skills);
        runner.refresh_resolved_skills(&ctx);
        let (_, _, resolved) = runner.cached_skills.as_ref().unwrap();
        assert_eq!((resolved[0].template_id, resolved[0].range_dx), (17, 60));
        let cached = resolved.as_ptr();
        runner.refresh_resolved_skills(&ctx);
        assert_eq!(runner.cached_skills.as_ref().unwrap().2.as_ptr(), cached);

        let updated = [skill(17, "attack", 500, 25)];
        let updated_ctx = base_ctx(&[], &[], &[], &[], &updated);
        runner.refresh_resolved_skills(&updated_ctx);
        let sk = &runner.cached_skills.as_ref().unwrap().2[0];
        assert_eq!((sk.server_cd_ms, sk.range_dx), (440, 25));

        let mut cfg = AutoFarmQuaiConfig { selected_skill_ids: vec![4], ..Default::default() };
        runner.sync_config(&cfg);
        runner.refresh_resolved_skills(&updated_ctx);
        assert_eq!(runner.cached_skills.as_ref().unwrap().2[0].template_id, 4);

        cfg.selected_skill_ids.clear();
        runner.sync_config(&cfg);
        let mut no_skills = base_ctx(&[], &[], &[], &[], &[]);
        runner.refresh_resolved_skills(&no_skills);
        assert_eq!(runner.cached_skills.as_ref().unwrap().2[0].template_id, 2);
        no_skills.gender = 2;
        runner.refresh_resolved_skills(&no_skills);
        assert_eq!(runner.cached_skills.as_ref().unwrap().2[0].template_id, 4);
    }

    #[test]
    fn rotates_two_skills_at_180ms_with_pipelined_move_select_attack() {
        let skills = vec![
            skill(17, "Liên hoàn", 330, 60),
            skill(2, "Đấm Demon", 400, 24),
        ];
        let mobs = vec![mob(0, 50, 500, 336, 180_000, false)];
        let ctx = base_ctx(&[], &mobs, &[], &[], &skills);
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.selected_skill_ids = vec![17, 2];
        cfg.attack_delay_ms = 180;
        let mut runner = FarmQuaiRunner::new(cfg);

        // Tick 1 at t=1000: move(-7) + selectSkill(17) + attack(54)
        let out1 = runner.tick(1000, &ctx);
        assert_eq!(out1.packets.len(), 3);
        assert_eq!(out1.packets[0].cmd, -7);
        assert_eq!(out1.packets[1].cmd, 34);
        assert_eq!(out1.packets[2].cmd, 54);

        // Tick 2 at t=1100 (< 180ms): waits
        let out_wait = runner.tick(1100, &ctx);
        assert!(out_wait.packets.is_empty());

        // Tick 3 at t=1180 (>= 180ms): switches to skill 2 (Demon) immediately!
        let mut ctx2 = base_ctx(&[], &mobs, &[], &[], &skills);
        ctx2.x = 500;
        let out2 = runner.tick(1180, &ctx2);
        assert_eq!(out2.packets.len(), 2); // already at mob x=500 -> selectSkill(2) + attack(54)
        assert_eq!(out2.packets[0].cmd, 34);
        assert_eq!(out2.packets[0].reader().read_i16().unwrap(), 2);
        assert_eq!(out2.packets[1].cmd, 54);
    }

    #[test]
    fn boss_in_zone_legacy_mode_switches_to_next_zone_and_stays() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let boss = vec![MapCharEntry {
            char_id: -999,
            clan_id: -1,
            name: "Broly".into(),
            hp: 1_000_000,
            hp_full: 1_000_000,
            x: 400,
            y: 336,
            type_pk: 5,
            is_dead: false,
            is_invisible: false,
        }];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.switch_zone_on_boss = true;
        cfg.prefer_empty_zone = false;
        cfg.return_to_saved_map = true;
        cfg.saved_map_id = 81;
        cfg.saved_zone_id = 5;
        let mut runner = FarmQuaiRunner::new(cfg);

        // Boss present in zone 5 -> switch to zone 6
        let ctx_boss = base_ctx(&[], &mobs, &boss, &[], &skills);
        let out = runner.tick(5000, &ctx_boss);
        assert_eq!(out.packets.len(), 1);
        assert_eq!(out.packets[0].cmd, 21);
        assert_eq!(out.packets[0].reader().read_i8().unwrap(), 6);

        // Now in zone 6 with no boss -> must STAY in zone 6 and farm (NOT switch back to zone 5)
        let mut ctx_safe = base_ctx(&[], &mobs, &[], &[], &skills);
        ctx_safe.zone_id = 6;
        let out2 = runner.tick(6000, &ctx_safe);
        assert!(out2.packets.iter().any(|p| p.cmd == 54));
        assert!(!out2.packets.iter().any(|p| p.cmd == 21));
    }

    fn zone(zone_id: i8, num_players: u8, max_players: u8) -> ZoneInfo {
        ZoneInfo {
            zone_id,
            pts: 0,
            num_players,
            max_players,
        }
    }

    fn player(char_id: i32, name: &str) -> MapCharEntry {
        MapCharEntry {
            char_id,
            clan_id: -1,
            name: name.into(),
            hp: 50_000,
            hp_full: 50_000,
            x: 350,
            y: 336,
            type_pk: 0,
            is_dead: false,
            is_invisible: false,
        }
    }

    #[test]
    fn boss_in_zone_prefers_empty_or_least_crowded_zone_from_zone_list() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let boss = vec![MapCharEntry {
            char_id: -999,
            clan_id: -1,
            name: "Broly".into(),
            hp: 1_000_000,
            hp_full: 1_000_000,
            x: 400,
            y: 336,
            type_pk: 5,
            is_dead: false,
            is_invisible: false,
        }];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.switch_zone_on_boss = true;
        cfg.prefer_empty_zone = true;
        cfg.return_to_saved_map = true;
        cfg.saved_map_id = 81;
        cfg.saved_zone_id = 5;
        let mut runner = FarmQuaiRunner::new(cfg);

        // Boss in zone 5 -> requests zone list (cmd 29)
        let ctx_boss = base_ctx(&[], &mobs, &boss, &[], &skills);
        let out = runner.tick(5_000, &ctx_boss);
        assert_eq!(out.packets.len(), 1);
        assert_eq!(out.packets[0].cmd, 29);

        // Server returns zone list: zone 6 has 3 players, zone 7 is full (15/15), zone 9 is empty (0/15)
        let zones = vec![
            zone(5, 1, 15),
            zone(6, 3, 15),
            zone(7, 15, 15),
            zone(8, 1, 15),
            zone(9, 0, 15),
        ];
        let out_switch = runner.on_event(5_100, &ctx_boss, AutoEvent::ZoneList(&zones));
        assert_eq!(out_switch.packets.len(), 1);
        assert_eq!(out_switch.packets[0].cmd, 21);
        assert_eq!(out_switch.packets[0].reader().read_i8().unwrap(), 9);

        // Now in zone 9 with no boss & no other players -> stays in zone 9 and farms
        let mut ctx_safe = base_ctx(&[], &mobs, &[], &[], &skills);
        ctx_safe.zone_id = 9;
        let out2 = runner.tick(6_000, &ctx_safe);
        assert!(out2.packets.iter().any(|p| p.cmd == 54));
        assert!(!out2.packets.iter().any(|p| p.cmd == 21));
    }

    #[test]
    fn boss_dodge_falls_back_to_next_zone_on_zone_list_timeout() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let boss = vec![MapCharEntry {
            char_id: -999,
            clan_id: -1,
            name: "Broly".into(),
            hp: 1_000_000,
            hp_full: 1_000_000,
            x: 400,
            y: 336,
            type_pk: 5,
            is_dead: false,
            is_invisible: false,
        }];
        let mut runner = FarmQuaiRunner::new(AutoFarmQuaiConfig::default());
        let ctx_boss = base_ctx(&[], &mobs, &boss, &[], &skills);

        let out1 = runner.tick(5_000, &ctx_boss);
        assert_eq!(out1.packets[0].cmd, 29);

        // Before timeout -> waits
        let out_wait = runner.tick(6_000, &ctx_boss);
        assert!(out_wait.packets.is_empty());

        // After 1.5s timeout -> falls back to zone 6
        let out_fb = runner.tick(6_600, &ctx_boss);
        assert_eq!(out_fb.packets.len(), 1);
        assert_eq!(out_fb.packets[0].cmd, 21);
        assert_eq!(out_fb.packets[0].reader().read_i8().unwrap(), 6);
    }

    #[test]
    fn avoids_other_players_and_ignores_own_pet_without_ping_pong() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let mut runner = FarmQuaiRunner::new(AutoFarmQuaiConfig::default());

        // Own pet (char_id < 0) should NOT trigger player avoidance (Wait: char_id < 0 is boss if not dead, so test with no other real player)
        let own_char = vec![player(1841, "Me")];
        let ctx_alone = base_ctx(&[], &mobs, &own_char, &[], &skills);
        let out_alone = runner.tick(5_000, &ctx_alone);
        assert!(!out_alone.packets.iter().any(|p| p.cmd == 29));
        assert!(out_alone.packets.iter().any(|p| p.cmd == 54));

        // Another real player enters zone 5 -> triggers background cmd 29 while still attacking
        let other = vec![player(9001, "Stranger")];
        let ctx_crowded = base_ctx(&[], &mobs, &other, &[], &skills);
        let out_scan = runner.tick(5_500, &ctx_crowded);
        assert!(out_scan.packets.iter().any(|p| p.cmd == 29));
        assert!(out_scan.packets.iter().any(|p| p.cmd == 54));

        // Case 1: All other zones also have >= 1 player (zone 5 has 2 = us + 1 other -> other_in_current = 1)
        // Must STAY in zone 5 (no cmd 21) to avoid ping-pong!
        let tied_zones = vec![zone(5, 2, 15), zone(6, 1, 15), zone(7, 2, 15)];
        let out_stay = runner.on_event(5_600, &ctx_crowded, AutoEvent::ZoneList(&tied_zones));
        assert!(!out_stay.packets.iter().any(|p| p.cmd == 21));

        // Cooldown prevents immediate re-scan
        let out_cd = runner.tick(8_000, &ctx_crowded);
        assert!(!out_cd.packets.iter().any(|p| p.cmd == 29));

        // After 8s cooldown, scan again -> zone 3 is now empty (0/15) -> switches to zone 3!
        let out_scan2 = runner.tick(14_000, &ctx_crowded);
        assert!(out_scan2.packets.iter().any(|p| p.cmd == 29));
        let better_zones = vec![zone(3, 0, 15), zone(5, 2, 15), zone(6, 1, 15)];
        let out_switch = runner.on_event(14_100, &ctx_crowded, AutoEvent::ZoneList(&better_zones));
        assert_eq!(out_switch.packets.len(), 1);
        assert_eq!(out_switch.packets[0].cmd, 21);
        assert_eq!(out_switch.packets[0].reader().read_i8().unwrap(), 3);
    }

    #[test]
    fn return_to_saved_map_prefers_empty_zone_when_saved_zone_has_players() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.return_to_saved_map = true;
        cfg.prefer_empty_zone = true;
        cfg.saved_map_id = 81;
        cfg.saved_zone_id = 5;
        let mut runner = FarmQuaiRunner::new(cfg);

        // Arrived in map 81, currently in zone 0 (with 1 other player)
        let other = vec![player(9001, "Stranger")];
        let mut ctx = base_ctx(&[], &mobs, &other, &[], &skills);
        ctx.zone_id = 0;

        let out = runner.tick(5_000, &ctx);
        assert_eq!(out.packets.len(), 1);
        assert_eq!(out.packets[0].cmd, 29);

        // Saved zone 5 has 2 players, zone 8 is empty -> should choose zone 8!
        let zones = vec![zone(0, 2, 15), zone(5, 2, 15), zone(8, 0, 15)];
        let out_pick = runner.on_event(5_100, &ctx, AutoEvent::ZoneList(&zones));
        assert_eq!(out_pick.packets.len(), 1);
        assert_eq!(out_pick.packets[0].cmd, 21);
        assert_eq!(out_pick.packets[0].reader().read_i8().unwrap(), 8);
    }

    #[test]
    fn picks_own_and_free_items_only_and_counts_kills_and_item_timers() {
        let bag = vec![Some(BagItem {
            index_ui: 0,
            template_id: 1581,
            quantity: 10,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })];
        let items = vec![
            MapItemEntry {
                item_map_id: 10,
                template_id: 557,
                x: 330,
                y: 336,
                player_id: 9999, // của người khác -> bỏ qua
            },
            MapItemEntry {
                item_map_id: 11,
                template_id: 558,
                x: 330,
                y: 336,
                player_id: 1841, // của mình -> nhặt
            },
        ];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.auto_pick = true;
        cfg.item_auto_enabled = true;
        cfg.items = vec![TrichXuatItemEntry {
            item_id: 1581,
            item_name: "Rương HN".into(),
            delay_seconds: 60,
            delay_ms: None,
            enabled: true,
        }];
        let mut runner = FarmQuaiRunner::new(cfg);
        let ctx = base_ctx(&bag, &[], &[], &items, &[]);

        let out = runner.tick(10_000, &ctx);
        // Should use item 1581 (-43) AND pick item_map_id 11 (-20)
        assert!(out.packets.iter().any(|p| p.cmd == -43));
        let pick_pkt = out.packets.iter().find(|p| p.cmd == -20).unwrap();
        assert_eq!(pick_pkt.reader().read_i16().unwrap(), 11);

        assert!(out.farm_quai_stats.is_none());
        let tel = runner.telemetry(10_000, &ctx);
        assert_eq!(tel.items_used, 1);
        assert_eq!(tel.item_timers.len(), 1);
        assert_eq!(tel.item_timers[0].remaining_secs, 60);

        let out_die = runner.on_event(15_000, &ctx, AutoEvent::MobDied { mob_id: 0 });
        assert_eq!(out_die.farm_quai_stats.unwrap().killed_count, 1);
    }

    #[test]
    fn reconnect_reuses_expired_item_and_skips_active_server_buff() {
        let bag = vec![
            Some(BagItem {
                index_ui: 0,
                template_id: 381,
                quantity: 5,
                info: String::new(),
                content: String::new(),
                options: Vec::new(),
            }),
            Some(BagItem {
                index_ui: 1,
                template_id: 382,
                quantity: 5,
                info: String::new(),
                content: String::new(),
                options: Vec::new(),
            }),
        ];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.item_auto_enabled = true;
        cfg.item_use_by_timer = false; // chỉ dùng lại khi reconnect mất hiệu lực
        cfg.item_reuse_on_reconnect = true;
        cfg.items = vec![
            TrichXuatItemEntry {
                item_id: 381,
                item_name: "Cuồng nộ".into(),
                delay_seconds: 600,
                delay_ms: None,
                enabled: true,
            },
            TrichXuatItemEntry {
                item_id: 382,
                item_name: "Bổ huyết".into(),
                delay_seconds: 600,
                delay_ms: None,
                enabled: true,
            },
        ];
        let mut runner = FarmQuaiRunner::new(cfg);
        runner.prepare_reconnect();

        // Server gửi cmd 65 chỉ còn "Cuồng nộ" (300s), không còn "Bổ huyết"
        let active_times = vec![nro_protocol::ActiveItemTime {
            id: 1,
            text: "Cuồng nộ".into(),
            expires_at_ms: 10_000 + 300_000,
        }];
        let mut ctx = base_ctx(&bag, &[], &[], &[], &[]);
        ctx.active_item_times = &active_times;

        // Tick đầu sau reconnect (t=10_000): chờ 2.5s cho server gửi đủ cmd 65
        let out_wait = runner.tick(10_000, &ctx);
        assert!(out_wait.packets.is_empty());

        // Sau 2.5s (t=12_600): "Bổ huyết" (slot 1) không có trong cmd 65 -> dùng lại ngay; "Cuồng nộ" giữ nguyên!
        let out_use = runner.tick(12_600, &ctx);
        let use_pkt = out_use.packets.iter().find(|p| p.cmd == -43).unwrap();
        let mut r = use_pkt.reader();
        assert_eq!(r.read_i8().unwrap(), 0);
        assert_eq!(r.read_i8().unwrap(), 1);
        assert_eq!(r.read_i8().unwrap(), 1); // slot 1 = Bổ huyết

        // Tick kế tiếp: không dùng "Cuồng nộ" vì server vẫn báo còn hiệu lực
        let out_next = runner.tick(13_000, &ctx);
        assert!(!out_next.packets.iter().any(|p| p.cmd == -43));
    }

    #[test]
    fn dollar_accessories_do_not_trigger_boss_or_player_avoidance() {
        let mobs = [mob(0, 50, 324, 336, 180_000, false)];
        let mut pk_accessory = player(9002, "Dragon$Accessory");
        pk_accessory.type_pk = 5;
        let accessories = [
            player(-999, "$TH\u{1ea6}N LONG T\u{1ef6} T\u{1ef6}"),
            pk_accessory,
            player(9003, "Aura$"),
        ];
        let ctx = base_ctx(&[], &mobs, &accessories, &[], &[]);
        assert_eq!(FarmQuaiRunner::other_players_in_zone(&ctx), 0);
        for prefer_empty_zone in [true, false] {
            let cfg = AutoFarmQuaiConfig {
                prefer_empty_zone,
                ..Default::default()
            };
            let mut runner = FarmQuaiRunner::new(cfg);
            let out = runner.tick(5_000, &ctx);
            assert!(out.packets.iter().any(|p| p.cmd == 54));
            assert!(!out.packets.iter().any(|p| matches!(p.cmd, 21 | 29)));
        }
    }

    #[test]
    fn accessory_does_not_hide_real_boss_or_exclude_real_player() {
        let chars = [
            player(-999, "$Accessory"),
            player(-998, "Broly"),
            player(9001, "Real Player"),
        ];
        let ctx = base_ctx(&[], &[], &chars, &[], &[]);
        assert_eq!(
            FarmQuaiRunner::has_boss_in_zone(&ctx).as_deref(),
            Some("Broly")
        );
        assert_eq!(FarmQuaiRunner::other_players_in_zone(&ctx), 1);
        let mut runner = FarmQuaiRunner::new(AutoFarmQuaiConfig::default());
        let out = runner.tick(5_000, &ctx);
        assert!(out.packets.iter().any(|p| p.cmd == 29));
    }

    #[test]
    fn hao_tai_alone_does_not_trigger_boss_zone_switch() {
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let hao_tai = vec![MapCharEntry {
            char_id: -777,
            clan_id: -1,
            name: "Hao Tài 16".into(),
            hp: 1_000_000,
            hp_full: 1_000_000,
            x: 400,
            y: 336,
            type_pk: 5,
            is_dead: false,
            is_invisible: false,
        }];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.switch_zone_on_boss = true;
        let mut runner = FarmQuaiRunner::new(cfg);

        let ctx = base_ctx(&[], &mobs, &hao_tai, &[], &skills);
        let out = runner.tick(5000, &ctx);
        // Phải đánh quái bình thường (54), KHÔNG gửi đổi khu (21)
        assert!(out.packets.iter().any(|p| p.cmd == 54));
        assert!(!out.packets.iter().any(|p| p.cmd == 21));
    }

    #[test]
    fn sub_five_second_item_delay_runs_and_rechecks_without_five_second_throttle() {
        let bag_with_item = vec![Some(BagItem {
            index_ui: 0,
            template_id: 2075,
            quantity: 5,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.item_auto_enabled = true;
        cfg.item_use_by_timer = true;
        cfg.items = vec![TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: 1,
            delay_ms: None,
            enabled: true,
        }];
        let mut runner = FarmQuaiRunner::new(cfg.clone());
        let ctx = base_ctx(&bag_with_item, &[], &[], &[], &[]);

        // Uses at t=10_000, waits at t=10_900, uses again at t=11_000
        let out1 = runner.tick(10_000, &ctx);
        assert!(out1.packets.iter().any(|p| p.cmd == -43));
        let out_wait = runner.tick(10_900, &ctx);
        assert!(!out_wait.packets.iter().any(|p| p.cmd == -43));
        let out2 = runner.tick(11_000, &ctx);
        assert!(out2.packets.iter().any(|p| p.cmd == -43));

        // When missing from bag at t=10_000, rechecks in 1s (not 5s)
        let mut runner_missing = FarmQuaiRunner::new(cfg);
        let empty_ctx = base_ctx(&[], &[], &[], &[], &[]);
        let out_miss = runner_missing.tick(10_000, &empty_ctx);
        assert!(!out_miss.packets.iter().any(|p| p.cmd == -43));
        let tel = runner_missing.telemetry(10_000, &empty_ctx);
        assert!(tel.item_timers[0].remaining_secs <= 1);
        let out_found = runner_missing.tick(11_000, &ctx);
        assert!(out_found.packets.iter().any(|p| p.cmd == -43));
    }

    #[test]
    fn millisecond_item_delay_runs_at_sub_250ms_and_reports_remaining_ms() {
        let bag_with_item = vec![Some(BagItem {
            index_ui: 0,
            template_id: 2075,
            quantity: 5,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.item_auto_enabled = true;
        cfg.item_use_by_timer = true;
        cfg.items = vec![TrichXuatItemEntry {
            item_id: 2075,
            item_name: "ID 2075".into(),
            delay_seconds: 1,
            delay_ms: Some(100),
            enabled: true,
        }];
        let mut runner = FarmQuaiRunner::new(cfg.clone());
        let ctx = base_ctx(&bag_with_item, &[], &[], &[], &[]);

        // Fires at t=10_000 without spamming logs
        let out1 = runner.tick(10_000, &ctx);
        assert!(out1.packets.iter().any(|p| p.cmd == -43));
        assert!(out1.log.is_none());

        // Waits at t=10_050 and reports remaining_ms == 50
        let out_wait = runner.tick(10_050, &ctx);
        assert!(!out_wait.packets.iter().any(|p| p.cmd == -43));
        assert_eq!(runner.telemetry(10_050, &ctx).item_timers[0].remaining_ms, 50);

        // Fires again at t=10_100 (not throttled to ITEM_USE_PACING_MS = 250ms)
        let out2 = runner.tick(10_100, &ctx);
        assert!(out2.packets.iter().any(|p| p.cmd == -43));

        // When missing from bag at t=10_000, rechecks in 100ms
        let mut runner_missing = FarmQuaiRunner::new(cfg);
        let empty_ctx = base_ctx(&[], &[], &[], &[], &[]);
        let out_miss = runner_missing.tick(10_000, &empty_ctx);
        assert!(!out_miss.packets.iter().any(|p| p.cmd == -43));
        assert_eq!(
            runner_missing.telemetry(10_000, &empty_ctx).item_timers[0].remaining_ms,
            100
        );
        let out_found = runner_missing.tick(10_100, &ctx);
        assert!(out_found.packets.iter().any(|p| p.cmd == -43));
    }

    #[test]
    fn return_to_saved_map_without_zone_navigates_to_co_mo_1_and_farms() {
        let bag = vec![Some(BagItem {
            index_ui: 0,
            template_id: 194, // Capsule VIP
            quantity: 1,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })];
        let skills = vec![skill(17, "Liên hoàn", 330, 60)];
        let mobs = vec![mob(0, 50, 324, 336, 180_000, false)];
        let mut cfg = AutoFarmQuaiConfig::default();
        cfg.return_to_saved_map = true;
        cfg.saved_map_id = 255;
        cfg.saved_map_name = "Cổ Mộ 1".into();
        cfg.saved_zone_id = -1; // không lưu khu
        cfg.prefer_empty_zone = false;
        let mut runner = FarmQuaiRunner::new(cfg);

        // At Home (21) -> opens Capsule
        let mut home_ctx = base_ctx(&bag, &[], &[], &[], &skills);
        home_ctx.map_id = 21;
        home_ctx.map_name = "Nhà Gôhan";
        let out_cap = runner.tick(1_000, &home_ctx);
        assert!(out_cap.packets.iter().any(|p| p.cmd == -43));

        // Arrived at Cổ Mộ 1 (custom server ID 190) with no saved zone -> farms immediately without switching zone
        runner.on_map_changed_named(190, "Cổ Mộ 1");
        let mut farm_ctx = base_ctx(&bag, &mobs, &[], &[], &skills);
        farm_ctx.map_id = 190;
        farm_ctx.map_name = "Cổ Mộ 1";
        farm_ctx.zone_id = 4;
        let out_farm = runner.tick(2_000, &farm_ctx);
        assert!(out_farm.packets.iter().any(|p| p.cmd == 54));
        assert!(!out_farm.packets.iter().any(|p| matches!(p.cmd, 21 | 29)));
    }
}
