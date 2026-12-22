//! State machine Auto Gọi Rồng Thần (`AutoRongThan`) chạy headless trên Rust worker.

use nro_protocol::{
    build_open_ui_zone, build_request_change_zone, build_confirm_menu, DragonEffectEvent,
    Message, NpcMenuPacket, ZoneInfo, DRAGON_BALL_ITEM_IDS, ITEM_ID_NGOC_RONG_1_SAO,
};

use crate::automation::{running, stopped, AutoContext, AutoEvent};
use crate::travel::map_key;
use crate::trich_xuat::{is_cancel_option, strip_color_tags};
use crate::xmap::{map_name_by_id, pick_capsule_packet, XmapNavigator};
use crate::{AutoKind, AutoRongThanConfig, AutoTickOutput, DragonWishCompleted, RongThanTelemetry};

const BAG_WAIT_TIMEOUT_MS: u64 = 3_000;
const ZONE_SCAN_TIMEOUT_MS: u64 = 3_000;
const ZONE_CHANGE_WAIT_MS: u64 = 2_500;
const PROBE_WAIT_TIMEOUT_MS: u64 = 3_000;
const PROBE_RETRY_INTERVAL_MS: u64 = 2_000;
const MAX_PROBE_RETRIES: u8 = 3;
const WISH_COMPLETE_TIMEOUT_MS: u64 = 4_000;
const MAX_WISH_PAGE_FLIPS: u8 = 3;
const CALIBRATE_WINDOW_START_MS: u64 = 5_500;
const PREOPEN_WINDOW_MS: u64 = 1_800;
const PREOPEN_STOP_MS: u64 = 400;
const CALIBRATE_INTERVAL_MS: u64 = 200;
const SNIPER_LEAD_MS: u64 = 25;
const BURST_CAP_MS: u64 = 35;
const BURST_MIN_SPACING_MS: u64 = 25;
const MAX_IN_FLIGHT_PIPELINE: u8 = 2;
const PIPELINE_DECAY_MS: u64 = 350;
const PREOPEN_TIMEOUT_MS: u64 = 1_000;
const DEFAULT_RTT_MS: u64 = 40;

#[derive(Debug, Clone)]
enum Phase {
    Idle,
    Travel,
    ZoneCheckWait {
        sent_at: u64,
    },
    ZoneChangeWait {
        sent_at: u64,
        target_zone: i8,
    },
    Probe,
    ProbeWait {
        sent_at: u64,
        retries: u8,
    },
    Spamming {
        started_at: u64,
        last_use_at: Option<u64>,
    },
    WaitWishMenu {
        sent_at: u64,
        page_flips: u8,
    },
    WaitConfirmMenu {
        sent_at: u64,
    },
    WaitWishComplete {
        sent_at: u64,
        nr1_before: i64,
    },
    PostWishDelay {
        until: u64,
    },
}

pub struct RongThanRunner {
    cfg: AutoRongThanConfig,
    xmap: XmapNavigator,
    phase: Phase,
    zone_checked: bool,
    resume_into_spam: bool,
    bag_empty_since: Option<u64>,
    spam_started_at: Option<u64>,
    spam_last_use_at: Option<u64>,
    spam_count: u64,
    success_count: u64,
    state_label: String,
    seen_other_summon_during_spam: bool,
    cached_summon_menu: Option<(i16, i8)>,
    ewma_rtt_ms: Option<u64>,
    last_probe_sent_at: Option<u64>,
    last_reported_secs: Option<u64>,
    calibrated_ready_at_ms: Option<u64>,
    edge_locked: bool,
    awaiting_preopen_menu: bool,
    preopen_sent_at: Option<u64>,
    preopened_summon_menu: Option<(i16, i8, u64)>,
    pipelined_confirms_pending: u8,
    last_pipeline_sent_at: Option<u64>,
}

impl RongThanRunner {
    pub fn new(cfg: AutoRongThanConfig) -> Self {
        let target_map = cfg.target_map_id;
        Self {
            cfg,
            xmap: XmapNavigator::new(target_map),
            phase: Phase::Idle,
            zone_checked: false,
            resume_into_spam: false,
            bag_empty_since: None,
            spam_started_at: None,
            spam_last_use_at: None,
            spam_count: 0,
            success_count: 0,
            state_label: "Khởi tạo".to_string(),
            seen_other_summon_during_spam: false,
            cached_summon_menu: None,
            ewma_rtt_ms: None,
            last_probe_sent_at: None,
            last_reported_secs: None,
            calibrated_ready_at_ms: None,
            edge_locked: false,
            awaiting_preopen_menu: false,
            preopen_sent_at: None,
            preopened_summon_menu: None,
            pipelined_confirms_pending: 0,
            last_pipeline_sent_at: None,
        }
    }

    pub fn sync_config(&mut self, cfg: &AutoRongThanConfig) {
        let map_changed = self.cfg.target_map_id != cfg.target_map_id;
        self.cfg = cfg.clone();
        if map_changed {
            self.xmap = XmapNavigator::new(cfg.target_map_id);
            self.zone_checked = false;
            self.cached_summon_menu = None;
            self.reset_cycle_timing();
            if matches!(self.phase, Phase::Travel) {
                self.phase = Phase::Idle;
            }
        }
    }

    pub fn seed_success_count(&mut self, count: u64) {
        self.success_count = count;
    }

    pub fn reset_stats(&mut self) {
        self.success_count = 0;
        self.spam_count = 0;
    }

    fn reset_cycle_timing(&mut self) {
        self.last_probe_sent_at = None;
        self.last_reported_secs = None;
        self.calibrated_ready_at_ms = None;
        self.edge_locked = false;
        self.awaiting_preopen_menu = false;
        self.preopen_sent_at = None;
        self.preopened_summon_menu = None;
        self.pipelined_confirms_pending = 0;
        self.last_pipeline_sent_at = None;
    }

    /// Chuẩn bị trước khi worker ngắt kết nối đi ngủ chờ hồi chiêu Rồng Thần.
    pub fn prepare_dragon_sleep(&mut self) {
        self.xmap = XmapNavigator::new(self.cfg.target_map_id);
        self.phase = Phase::Idle;
        self.zone_checked = false;
        self.bag_empty_since = None;
        self.spam_started_at = None;
        self.spam_last_use_at = None;
        self.spam_count = 0;
        self.resume_into_spam = true;
        self.seen_other_summon_during_spam = false;
        self.reset_cycle_timing();
        self.state_label = "Đang ngủ chờ hết thời gian gọi Rồng".to_string();
    }

    /// Chuẩn bị khi mất kết nối mạng bất ngờ để chạy lại an toàn sau khi reconnect.
    pub fn prepare_reconnect(&mut self) {
        self.xmap = XmapNavigator::new(self.cfg.target_map_id);
        self.phase = Phase::Idle;
        self.zone_checked = false;
        self.bag_empty_since = None;
        self.spam_started_at = None;
        self.spam_last_use_at = None;
        self.spam_count = 0;
        self.seen_other_summon_during_spam = false;
        self.reset_cycle_timing();
        self.state_label = "Đang kết nối lại...".to_string();
    }

    pub fn on_map_changed(&mut self, new_map_id: u8) {
        self.xmap.on_map_changed(new_map_id);
        if new_map_id == self.cfg.target_map_id {
            self.zone_checked = false;
        }
    }

    pub(crate) fn telemetry(&self) -> RongThanTelemetry {
        RongThanTelemetry {
            success_count: self.success_count,
            spam_count: self.spam_count,
            state_label: self.state_label.clone(),
            ..Default::default()
        }
    }

    fn running_output(
        &self,
        step: impl Into<String>,
        packets: Vec<Message>,
        log: Option<String>,
    ) -> AutoTickOutput {
        let mut out = running(
            AutoKind::AutoRongThan,
            step,
            format!("Thành công: {}", self.success_count),
            packets,
        );
        out.log = log;
        out
    }

    fn stopped_output(&mut self, reason: impl Into<String>) -> AutoTickOutput {
        let reason = reason.into();
        self.state_label = reason.clone();
        let mut out = stopped(AutoKind::AutoRongThan, reason);
        out.rong_than_stats = Some(self.telemetry());
        out
    }

    fn resolved_map_name(&self) -> String {
        let trimmed = self.cfg.target_map_name.trim();
        if trimmed.is_empty() {
            map_name_by_id(self.cfg.target_map_id).to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn check_dragon_balls(&mut self, now: u64, ctx: &AutoContext<'_>) -> Result<(), AutoTickOutput> {
        if ctx.bag.is_empty() {
            let since = *self.bag_empty_since.get_or_insert(now);
            if now.saturating_sub(since) < BAG_WAIT_TIMEOUT_MS {
                self.state_label = "Đang chờ tải hành trang...".to_string();
                return Err(self.running_output(
                    "Chờ hành trang",
                    vec![],
                    None,
                ));
            }
        } else {
            self.bag_empty_since = None;
        }

        let missing: Vec<String> = DRAGON_BALL_ITEM_IDS
            .iter()
            .filter(|&&id| ctx.count(i32::from(id)) == 0)
            .map(|&id| format!("{}s (#{id})", id - 13))
            .collect();
        if !missing.is_empty() {
            return Err(self.stopped_output(format!(
                "Thiếu bộ 7 Ngọc Rồng trong hành trang: {}",
                missing.join(", ")
            )));
        }
        Ok(())
    }

    fn pre_login_secs(&self) -> u64 {
        u64::from(self.cfg.pre_login_secs.clamp(3, 120))
    }

    fn spam_delay_ms(&self) -> u64 {
        u64::from(self.cfg.spam_delay_ms.clamp(20, 5_000))
    }

    fn post_wish_delay_ms(&self) -> u64 {
        u64::from(self.cfg.post_wish_delay_ms.clamp(1_000, 30_000))
    }

    fn spam_timeout_ms(&self) -> u64 {
        u64::from(self.cfg.spam_timeout_secs.clamp(10, 180)) * 1_000
    }

    fn menu_timeout_ms(&self) -> u64 {
        u64::from(self.cfg.menu_timeout_secs.clamp(2, 60)) * 1_000
    }

    fn start_post_arrival_phase(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if self.cfg.switch_to_empty_zone && !self.zone_checked {
            let has_other_players = ctx
                .map_chars
                .iter()
                .any(|c| c.char_id > 0 && c.char_id != ctx.char_id);
            if has_other_players {
                self.phase = Phase::ZoneCheckWait { sent_at: now };
                self.state_label = "Đang quét khu vắng...".to_string();
                return self.running_output(
                    "Đổi khu vắng",
                    vec![build_open_ui_zone()],
                    Some("Phát hiện có người trong khu, đang tìm khu vắng...".into()),
                );
            }
            self.zone_checked = true;
        }

        if let Err(wait_or_stop) = self.check_dragon_balls(now, ctx) {
            return wait_or_stop;
        }

        if self.resume_into_spam {
            self.resume_into_spam = false;
            self.seen_other_summon_during_spam = false;
            self.spam_started_at = Some(now);
            self.spam_last_use_at = None;
            self.spam_count = 0;
            self.phase = Phase::Spamming {
                started_at: now,
                last_use_at: None,
            };
            self.state_label = format!(
                "Đang spam dùng NR 1s ({}ms)...",
                self.spam_delay_ms()
            );
            return self.tick_spam(now, ctx);
        }

        self.spam_started_at = None;
        self.spam_last_use_at = None;
        self.phase = Phase::Probe;
        self.tick_probe(now, ctx)
    }

    fn estimated_one_way_ms(&self) -> u64 {
        (self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS) / 2).max(2)
    }

    fn record_rtt_sample(&mut self, now: u64) {
        let Some(sent) = self.last_probe_sent_at else {
            return;
        };
        let sample = now.saturating_sub(sent);
        if (4..=2_000).contains(&sample) {
            let clamped = sample.clamp(4, 600);
            self.ewma_rtt_ms = Some(match self.ewma_rtt_ms {
                Some(prev) => ((prev * 3) + clamped) / 4,
                None => clamped,
            });
        }
    }

    fn golden_fire_at_ms(&self) -> Option<u64> {
        self.calibrated_ready_at_ms
            .map(|t0| t0.saturating_sub(self.estimated_one_way_ms() + SNIPER_LEAD_MS))
    }

    fn in_golden_window(&self, now: u64) -> bool {
        self.golden_fire_at_ms().is_some_and(|fire_at| now >= fire_at)
    }

    fn decay_stale_in_flight(&mut self, now: u64) {
        if self.pipelined_confirms_pending > 0
            && self
                .last_pipeline_sent_at
                .is_some_and(|t| now.saturating_sub(t) >= PIPELINE_DECAY_MS)
        {
            self.pipelined_confirms_pending = 0;
        }
        if self.awaiting_preopen_menu
            && self
                .preopen_sent_at
                .is_some_and(|t| now.saturating_sub(t) >= PREOPEN_TIMEOUT_MS)
        {
            self.awaiting_preopen_menu = false;
            self.preopen_sent_at = None;
        }
    }

    fn build_summon_packets(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        allow_pipeline: bool,
    ) -> Result<Vec<Message>, AutoTickOutput> {
        let Some(use_pkt) = ctx.use_item(i32::from(ITEM_ID_NGOC_RONG_1_SAO)) else {
            return Err(self.stopped_output("Hết Ngọc Rồng 1 sao (ID 14) khi đang spam"));
        };
        if allow_pipeline {
            if let Some((npc_id, idx)) = self.cached_summon_menu {
                self.pipelined_confirms_pending = self.pipelined_confirms_pending.saturating_add(1);
                self.last_pipeline_sent_at = Some(now);
                return Ok(vec![use_pkt, build_confirm_menu(npc_id, idx)]);
            }
        }
        Ok(vec![use_pkt])
    }

    fn fire_burst_shot(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        min_spacing_ms: u64,
    ) -> Option<AutoTickOutput> {
        self.decay_stale_in_flight(now);
        if self
            .spam_last_use_at
            .is_some_and(|last| now.saturating_sub(last) < min_spacing_ms)
        {
            return None;
        }
        let started_at = self.spam_started_at.unwrap_or(now);

        if let Some((npc_id, idx, _)) = self.preopened_summon_menu.take() {
            self.last_probe_sent_at = Some(now);
            self.spam_last_use_at = Some(now);
            self.spam_count += 1;
            self.phase = Phase::Spamming {
                started_at,
                last_use_at: Some(now),
            };
            self.state_label = format!(
                "Bắn tỉa Rồng (0.5 RTT, RTT ~{}ms · #{})...",
                self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS),
                self.spam_count
            );
            return Some(self.running_output(
                &self.state_label,
                vec![build_confirm_menu(npc_id, idx)],
                None,
            ));
        }

        if self.pipelined_confirms_pending >= MAX_IN_FLIGHT_PIPELINE {
            return None;
        }

        let pkts = match self.build_summon_packets(now, ctx, true) {
            Ok(p) => p,
            Err(stop_out) => return Some(stop_out),
        };
        let is_pipelined = pkts.len() > 1;
        self.last_probe_sent_at = Some(now);
        self.spam_last_use_at = Some(now);
        self.spam_count += 1;
        self.phase = Phase::Spamming {
            started_at,
            last_use_at: Some(now),
        };
        self.state_label = if is_pipelined {
            format!("Burst pipeline NR 1s (lần #{})...", self.spam_count)
        } else {
            format!("Đang spam NR 1s (lần #{})...", self.spam_count)
        };
        Some(self.running_output(&self.state_label, pkts, None))
    }

    fn tick_probe(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if let Err(wait_or_stop) = self.check_dragon_balls(now, ctx) {
            return wait_or_stop;
        }
        let Some(pkt) = ctx.use_item(i32::from(ITEM_ID_NGOC_RONG_1_SAO)) else {
            return self.stopped_output("Không tìm thấy Ngọc Rồng 1 sao (ID 14) trong hành trang");
        };
        self.last_probe_sent_at = Some(now);
        self.phase = Phase::ProbeWait {
            sent_at: now,
            retries: 0,
        };
        self.state_label = "Đang dùng thử NR 1s kiểm tra hồi chiêu...".to_string();
        self.running_output(
            "Dùng thử NR 1s",
            vec![pkt],
            Some(format!(
                "Dùng thử NR 1 sao tại {} (K{}) để kiểm tra trạng thái gọi Rồng.",
                self.resolved_map_name(),
                ctx.zone_id
            )),
        )
    }

    fn tick_spam(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if let Err(wait_or_stop) = self.check_dragon_balls(now, ctx) {
            return wait_or_stop;
        }
        let Phase::Spamming {
            started_at,
            last_use_at,
        } = self.phase
        else {
            return self.running_output(&self.state_label, vec![], None);
        };

        if now.saturating_sub(started_at) >= self.spam_timeout_ms() {
            self.spam_started_at = None;
            self.spam_last_use_at = None;
            self.reset_cycle_timing();
            self.phase = Phase::Probe;
            self.state_label = "Hết thời gian spam, đang kiểm tra lại hồi chiêu...".to_string();
            return self.running_output(
                "Kiểm tra lại hồi chiêu",
                vec![],
                Some(format!(
                    "Spam NR 1s quá {}s chưa mở được bảng điều ước -> kiểm tra lại hồi chiêu.",
                    self.cfg.spam_timeout_secs.clamp(10, 180)
                )),
            );
        }

        self.decay_stale_in_flight(now);

        let Some(t_zero) = self.calibrated_ready_at_ms else {
            let delay = self.spam_delay_ms();
            if last_use_at.is_some_and(|last| now.saturating_sub(last) < delay) {
                return self.running_output(&self.state_label, vec![], None);
            }
            if last_use_at.is_some() && self.pipelined_confirms_pending >= MAX_IN_FLIGHT_PIPELINE {
                return self.running_output(&self.state_label, vec![], None);
            }
            let allow_pipeline = last_use_at.is_some();
            let pkts = match self.build_summon_packets(now, ctx, allow_pipeline) {
                Ok(p) => p,
                Err(stop_out) => return stop_out,
            };
            self.last_probe_sent_at = Some(now);
            self.spam_last_use_at = Some(now);
            self.spam_count += 1;
            self.phase = Phase::Spamming {
                started_at,
                last_use_at: Some(now),
            };
            self.state_label = format!(
                "Đang spam NR 1s ({delay}ms · lần #{})...",
                self.spam_count
            );
            return self.running_output(&self.state_label, pkts, None);
        };

        let fire_at = self.golden_fire_at_ms().unwrap_or(t_zero);
        if now >= fire_at {
            let burst_delay = self
                .spam_delay_ms()
                .min(BURST_CAP_MS)
                .max(BURST_MIN_SPACING_MS);
            if let Some(out) = self.fire_burst_shot(now, ctx, burst_delay) {
                return out;
            }
            return self.running_output(&self.state_label, vec![], None);
        }

        let rem_to_zero = t_zero.saturating_sub(now);
        if rem_to_zero > PREOPEN_STOP_MS && rem_to_zero <= PREOPEN_WINDOW_MS {
            if self.cached_summon_menu.is_some()
                && self.preopened_summon_menu.is_none()
                && !self.awaiting_preopen_menu
            {
                let Some(use_pkt) = ctx.use_item(i32::from(ITEM_ID_NGOC_RONG_1_SAO)) else {
                    return self.stopped_output("Hết Ngọc Rồng 1 sao (ID 14) khi chuẩn bị mở menu");
                };
                self.awaiting_preopen_menu = true;
                self.preopen_sent_at = Some(now);
                self.last_probe_sent_at = Some(now);
                self.spam_last_use_at = Some(now);
                self.spam_count += 1;
                self.phase = Phase::Spamming {
                    started_at,
                    last_use_at: Some(now),
                };
                self.state_label = "Mở sẵn menu Rồng chuẩn bị bắn tỉa...".to_string();
                return self.running_output(&self.state_label, vec![use_pkt], None);
            }
            if self.preopened_summon_menu.is_some() {
                self.state_label = format!(
                    "Đã mở sẵn menu Rồng -> chờ bắn tỉa (RTT ~{}ms)...",
                    self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS)
                );
            }
            return self.running_output(&self.state_label, vec![], None);
        }

        if !self.edge_locked
            && rem_to_zero <= CALIBRATE_WINDOW_START_MS
            && rem_to_zero > PREOPEN_WINDOW_MS
        {
            if self.pipelined_confirms_pending < 1
                && self
                    .spam_last_use_at
                    .is_none_or(|last| now.saturating_sub(last) >= CALIBRATE_INTERVAL_MS)
            {
                let pkts = match self.build_summon_packets(now, ctx, true) {
                    Ok(p) => p,
                    Err(stop_out) => return stop_out,
                };
                self.last_probe_sent_at = Some(now);
                self.spam_last_use_at = Some(now);
                self.spam_count += 1;
                self.phase = Phase::Spamming {
                    started_at,
                    last_use_at: Some(now),
                };
                self.state_label = format!(
                    "Hiệu chỉnh đồng hồ Rồng (còn ~{}s, RTT ~{}ms)...",
                    rem_to_zero.div_ceil(1000),
                    self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS)
                );
                return self.running_output(&self.state_label, pkts, None);
            }
            return self.running_output(&self.state_label, vec![], None);
        }

        self.state_label = if self.edge_locked {
            format!(
                "Đã khóa mốc giờ Rồng (còn ~{}s) -> chờ mở sẵn menu...",
                rem_to_zero.div_ceil(1000)
            )
        } else {
            format!(
                "Chờ hiệu chỉnh đồng hồ Rồng (còn ~{}s)...",
                rem_to_zero.div_ceil(1000)
            )
        };
        self.running_output(&self.state_label, vec![], None)
    }

    fn complete_wish(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        reason_log: String,
    ) -> AutoTickOutput {
        self.success_count += 1;
        let wish_label = self.cfg.wish.display_name().to_string();
        let map_name = self.resolved_map_name();
        let completed = DragonWishCompleted {
            wish_label: wish_label.clone(),
            map_id: ctx.map_id,
            map_name: map_name.clone(),
            zone_id: ctx.zone_id,
            success_count: self.success_count,
        };

        if self.cfg.target_wishes > 0 && self.success_count >= u64::from(self.cfg.target_wishes) {
            let mut out = self.stopped_output(format!(
                "Hoàn thành mục tiêu {}/{} lần gọi Rồng Thần ({wish_label})",
                self.success_count, self.cfg.target_wishes
            ));
            out.dragon_wish_completed = Some(completed);
            out.logs.push(reason_log);
            return out;
        }

        self.reset_cycle_timing();
        let delay = self.post_wish_delay_ms();
        self.phase = Phase::PostWishDelay {
            until: now.saturating_add(delay),
        };
        self.state_label = format!(
            "Ước thành công ({wish_label}), chờ {}s để kiểm tra chu kỳ mới...",
            delay / 1000
        );
        let mut out = self.running_output(
            "Chờ sau ước",
            vec![],
            Some(format!(
                "{reason_log} · Đợi {}s rồi kiểm tra tiếp.",
                delay / 1000
            )),
        );
        out.dragon_wish_completed = Some(completed);
        // Persisted before the worker publishes the next display sample.
        out.rong_than_stats = Some(self.telemetry());
        out
    }

    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if ctx.map_id != self.cfg.target_map_id {
            self.phase = Phase::Travel;
            let step = self.xmap.tick(
                now,
                ctx.map_id,
                ctx.waypoints,
                ctx.npcs,
                pick_capsule_packet(|id| ctx.use_item(i32::from(id))),
            );
            if step.blocked {
                return self.stopped_output(step.status_label);
            }
            if !step.arrived {
                self.state_label = step.status_label.clone();
                return self.running_output(step.status_label, step.packets, step.log);
            }
        }

        match self.phase.clone() {
            Phase::Idle | Phase::Travel => self.start_post_arrival_phase(now, ctx),
            Phase::ZoneCheckWait { sent_at } => {
                if now.saturating_sub(sent_at) >= ZONE_SCAN_TIMEOUT_MS {
                    self.zone_checked = true;
                    return self.start_post_arrival_phase(now, ctx);
                }
                self.running_output("Đang quét khu vắng...", vec![], None)
            }
            Phase::ZoneChangeWait {
                sent_at,
                target_zone,
            } => {
                if ctx.zone_id == target_zone || now.saturating_sub(sent_at) >= ZONE_CHANGE_WAIT_MS {
                    self.zone_checked = true;
                    return self.start_post_arrival_phase(now, ctx);
                }
                self.running_output(format!("Đang chuyển sang khu {target_zone}..."), vec![], None)
            }
            Phase::Probe => self.tick_probe(now, ctx),
            Phase::ProbeWait { sent_at, retries } => {
                if now.saturating_sub(sent_at) < PROBE_WAIT_TIMEOUT_MS {
                    return self.running_output(&self.state_label, vec![], None);
                }
                if retries >= MAX_PROBE_RETRIES {
                    self.phase = Phase::Probe;
                    self.state_label = "Không nhận phản hồi NR 1s, thử lại...".to_string();
                    return self.tick_probe(now, ctx);
                }
                if now.saturating_sub(sent_at) >= PROBE_WAIT_TIMEOUT_MS + PROBE_RETRY_INTERVAL_MS
                    || retries < MAX_PROBE_RETRIES
                {
                    let Some(pkt) = ctx.use_item(i32::from(ITEM_ID_NGOC_RONG_1_SAO)) else {
                        return self.stopped_output("Thiếu Ngọc Rồng 1 sao (ID 14)");
                    };
                    self.last_probe_sent_at = Some(now);
                    self.phase = Phase::ProbeWait {
                        sent_at: now,
                        retries: retries + 1,
                    };
                    self.state_label = format!(
                        "Thử dùng lại NR 1s ({}/{})...",
                        retries + 1,
                        MAX_PROBE_RETRIES
                    );
                    return self.running_output(&self.state_label, vec![pkt], None);
                }
                self.running_output(&self.state_label, vec![], None)
            }
            Phase::Spamming { .. } => self.tick_spam(now, ctx),
            Phase::WaitWishMenu { sent_at, .. } | Phase::WaitConfirmMenu { sent_at } => {
                if now.saturating_sub(sent_at) >= self.menu_timeout_ms() {
                    self.phase = Phase::Probe;
                    self.state_label = "Timeout menu Rồng Thần -> kiểm tra lại".to_string();
                    return self.running_output(
                        "Timeout menu",
                        vec![],
                        Some(format!(
                            "Menu Rồng Thần quá thời gian chờ ({}s), kiểm tra lại NR 1s.",
                            self.cfg.menu_timeout_secs.clamp(2, 60)
                        )),
                    );
                }
                self.running_output(&self.state_label, vec![], None)
            }
            Phase::WaitWishComplete {
                sent_at,
                nr1_before,
            } => {
                let nr1_now = ctx.count(i32::from(ITEM_ID_NGOC_RONG_1_SAO));
                if nr1_now < nr1_before {
                    return self.complete_wish(
                        now,
                        ctx,
                        format!(
                            "Đã ước thành công '{}' (tiêu hao NR 1s: {} -> {}).",
                            self.cfg.wish.display_name(),
                            nr1_before,
                            nr1_now
                        ),
                    );
                }
                if now.saturating_sub(sent_at) >= WISH_COMPLETE_TIMEOUT_MS {
                    self.reset_cycle_timing();
                    let delay = self.post_wish_delay_ms();
                    self.phase = Phase::PostWishDelay {
                        until: now.saturating_add(delay),
                    };
                    self.state_label = "Chưa rõ kết quả ước, chờ kiểm tra lại...".to_string();
                    return self.running_output(
                        "Chờ kiểm tra lại",
                        vec![],
                        Some("Quá 4s sau xác nhận ước chưa thấy trừ NR 1s; đợi kiểm tra lại.".into()),
                    );
                }
                self.running_output(&self.state_label, vec![], None)
            }
            Phase::PostWishDelay { until } => {
                if now >= until {
                    self.phase = Phase::Probe;
                    return self.tick_probe(now, ctx);
                }
                let rem = (until - now).div_ceil(1000);
                self.state_label = format!("Đợi {rem}s trước khi dùng tiếp NR 1s...");
                self.running_output(&self.state_label, vec![], None)
            }
        }
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        let mut out = match event {
            AutoEvent::CapsuleMaps(maps) => {
                if ctx.map_id != self.cfg.target_map_id {
                    let step = self.xmap.on_capsule_list(now, ctx.map_id, maps);
                    if step.blocked {
                        return self.stopped_output(step.status_label);
                    }
                    self.state_label = step.status_label.clone();
                    self.running_output(step.status_label, step.packets, step.log)
                } else {
                    self.running_output(&self.state_label, vec![], None)
                }
            }
            AutoEvent::ZoneList(zones) => self.handle_zone_list(now, ctx, zones),
            AutoEvent::Menu(menu) => self.handle_menu(now, ctx, menu),
            AutoEvent::DragonEffect(eff) => self.handle_dragon_effect(now, ctx, eff),
            AutoEvent::Info(text) => self.handle_server_text(now, ctx, text),
            AutoEvent::NpcSay(say) => self.handle_server_text(now, ctx, &say.text),
            _ => self.running_output(&self.state_label, vec![], None),
        };
        if out.rong_than_stats.is_none() {
            out.rong_than_stats = Some(self.telemetry());
        }
        out
    }

    fn handle_zone_list(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        zones: &[ZoneInfo],
    ) -> AutoTickOutput {
        if !matches!(self.phase, Phase::ZoneCheckWait { .. }) {
            return self.running_output(&self.state_label, vec![], None);
        }
        let current_players = zones
            .iter()
            .find(|z| z.zone_id == ctx.zone_id)
            .map(|z| z.num_players)
            .unwrap_or(u8::MAX);
        let best = zones
            .iter()
            .filter(|z| z.zone_id != ctx.zone_id && z.num_players < z.max_players)
            .min_by_key(|z| (z.num_players, z.zone_id));
        if let Some(z) = best.filter(|z| z.num_players == 0 || z.num_players < current_players) {
            self.phase = Phase::ZoneChangeWait {
                sent_at: now,
                target_zone: z.zone_id,
            };
            self.state_label = format!("Đổi sang khu {} ({}/{} người)...", z.zone_id, z.num_players, z.max_players);
            return self.running_output(
                &self.state_label,
                vec![build_request_change_zone(z.zone_id, -1)],
                Some(format!(
                    "Chuyển sang khu {} ({}/{} người) để gọi Rồng Thần.",
                    z.zone_id, z.num_players, z.max_players
                )),
            );
        }
        self.zone_checked = true;
        self.start_post_arrival_phase(now, ctx)
    }

    fn handle_menu(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        menu: &NpcMenuPacket,
    ) -> AutoTickOutput {
        if menu.options.is_empty() {
            return self.running_output(&self.state_label, vec![], None);
        }
        let say_key = map_key(&strip_color_tags(&menu.say));
        let opt_keys: Vec<String> = menu
            .options
            .iter()
            .map(|o| map_key(&strip_color_tags(o)))
            .collect();

        // 1. Panel gọi rồng: "Bạn muốn gọi rồng thần ?" -> chọn "Gọi Rồng Thần 1 Sao" (index 1)
        let is_summon_menu = say_key.contains("goi rong")
            || opt_keys
                .iter()
                .any(|k| k.contains("goi rong than 1 sao") || (k.contains("goi") && k.contains("1 sao")));
        if is_summon_menu {
            let chosen = opt_keys
                .iter()
                .position(|k| !is_dragon_cancel_option(k) && k.contains("goi rong than 1 sao"))
                .or_else(|| {
                    opt_keys.iter().position(|k| {
                        !is_dragon_cancel_option(k) && k.contains("goi") && k.contains("1 sao")
                    })
                })
                .or_else(|| {
                    (opt_keys.len() >= 2
                        && !is_dragon_cancel_option(&opt_keys[1])
                        && !opt_keys[1].contains("huong dan"))
                    .then_some(1)
                });
            if let Some(idx) = chosen {
                self.cached_summon_menu = Some((menu.npc_id, idx as i8));
                self.record_rtt_sample(now);

                if self.pipelined_confirms_pending > 0 {
                    self.pipelined_confirms_pending -= 1;
                    return self.running_output(&self.state_label, vec![], None);
                }

                if self.awaiting_preopen_menu {
                    self.awaiting_preopen_menu = false;
                    self.preopen_sent_at = None;
                    if !self.in_golden_window(now) {
                        self.preopened_summon_menu = Some((menu.npc_id, idx as i8, now));
                        self.state_label = format!(
                            "Đã mở sẵn menu Rồng -> chờ bắn tỉa (RTT ~{}ms)...",
                            self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS)
                        );
                        return self.running_output(&self.state_label, vec![], None);
                    }
                }

                let is_spamming = matches!(self.phase, Phase::Spamming { .. })
                    || self.spam_started_at.is_some();
                self.last_probe_sent_at = Some(now);
                if is_spamming {
                    let started_at = self.spam_started_at.unwrap_or(now);
                    self.phase = Phase::Spamming {
                        started_at,
                        last_use_at: self.spam_last_use_at,
                    };
                    self.state_label = format!(
                        "Đang spam NR 1s ({}ms · lần #{})...",
                        self.spam_delay_ms(),
                        self.spam_count
                    );
                    return self.running_output(
                        "Spam Gọi Rồng Thần 1 Sao",
                        vec![build_confirm_menu(menu.npc_id, idx as i8)],
                        None,
                    );
                }
                self.phase = Phase::WaitWishMenu {
                    sent_at: now,
                    page_flips: 0,
                };
                self.state_label = "Đã gọi Rồng Thần 1 sao -> chờ phản hồi server...".to_string();
                return self.running_output(
                    "Chọn Gọi Rồng Thần 1 Sao",
                    vec![build_confirm_menu(menu.npc_id, idx as i8)],
                    Some(format!(
                        "Mở menu Rồng Thần (NPC {}): chọn '{}' (#{idx}).",
                        menu.npc_id, menu.options[idx]
                    )),
                );
            }
        }

        let has_other_wish_opt = opt_keys.iter().any(|k| k.contains("dieu uoc khac"));
        let is_confirm_menu = say_key.contains("chac muon uoc")
            || say_key.contains("chac chan")
            || (matches!(self.phase, Phase::WaitConfirmMenu { .. }) && !has_other_wish_opt);

        // 3. Panel xác nhận cuối: kiểm tra khớp đúng điều ước đã cấu hình; nếu sai thì bấm Từ chối
        if is_confirm_menu {
            let chosen = opt_keys
                .iter()
                .position(|k| !is_dragon_cancel_option(k) && self.cfg.wish.matches_option(k))
                .or_else(|| {
                    (matches!(self.phase, Phase::WaitConfirmMenu { .. })
                        && !is_dragon_cancel_option(&opt_keys[0])
                        && (opt_keys[0].contains("dong y") || opt_keys[0].contains("xac nhan")))
                    .then_some(0)
                });
            if let Some(idx) = chosen {
                self.reset_cycle_timing();
                let nr1_before = ctx.count(i32::from(ITEM_ID_NGOC_RONG_1_SAO));
                self.phase = Phase::WaitWishComplete {
                    sent_at: now,
                    nr1_before,
                };
                self.state_label = format!("Xác nhận ước '{}'...", self.cfg.wish.display_name());
                return self.running_output(
                    "Xác nhận điều ước",
                    vec![build_confirm_menu(menu.npc_id, idx as i8)],
                    Some(format!(
                        "Xác nhận điều ước '{}' (#{idx}, NPC {}).",
                        menu.options[idx], menu.npc_id
                    )),
                );
            }
            self.phase = Phase::WaitWishMenu {
                sent_at: now,
                page_flips: 0,
            };
            self.state_label = "Phát hiện bảng xác nhận sai điều ước -> hủy...".to_string();
            if let Some(cancel_idx) = opt_keys.iter().position(|k| is_dragon_cancel_option(k)) {
                return self.running_output(
                    "Từ chối điều ước sai",
                    vec![build_confirm_menu(menu.npc_id, cancel_idx as i8)],
                    Some("Phát hiện bảng xác nhận sai điều ước -> tự bấm Từ chối để tránh ước nhầm.".into()),
                );
            }
            return self.running_output(
                "Bỏ qua xác nhận sai điều ước",
                vec![],
                Some("Phát hiện bảng xác nhận sai điều ước và không thấy nút Từ chối -> bỏ qua.".into()),
            );
        }

        // 2. Panel A / Panel B chọn điều ước hoặc bấm "Điều ước khác"
        let is_wish_panel = say_key.contains("dieu uoc")
            || say_key.contains("ban cho nguoi")
            || has_other_wish_opt
            || opt_keys.iter().any(|k| self.cfg.wish.matches_option(k))
            || matches!(self.phase, Phase::WaitWishMenu { .. });
        if is_wish_panel {
            self.spam_started_at = None;
            self.spam_last_use_at = None;
            self.reset_cycle_timing();
            if let Some(idx) = opt_keys
                .iter()
                .position(|k| !is_dragon_cancel_option(k) && self.cfg.wish.matches_option(k))
            {
                self.phase = Phase::WaitConfirmMenu { sent_at: now };
                self.state_label = format!("Đã chọn '{}' -> chờ xác nhận...", menu.options[idx]);
                return self.running_output(
                    "Chọn điều ước",
                    vec![build_confirm_menu(menu.npc_id, idx as i8)],
                    Some(format!(
                        "Chọn điều ước '{}' (#{idx}, NPC {}).",
                        menu.options[idx], menu.npc_id
                    )),
                );
            }
            if let Some(next_idx) = opt_keys.iter().position(|k| k.contains("dieu uoc khac")) {
                let flips = match self.phase {
                    Phase::WaitWishMenu { page_flips, .. } => page_flips,
                    _ => 0,
                };
                if flips < MAX_WISH_PAGE_FLIPS {
                    self.phase = Phase::WaitWishMenu {
                        sent_at: now,
                        page_flips: flips + 1,
                    };
                    self.state_label = "Chuyển sang trang điều ước tiếp theo...".to_string();
                    return self.running_output(
                        "Mở Điều ước khác",
                        vec![build_confirm_menu(menu.npc_id, next_idx as i8)],
                        Some(format!(
                            "Chuyển trang điều ước '{}' (#{next_idx}, NPC {}).",
                            menu.options[next_idx], menu.npc_id
                        )),
                    );
                }
                return self.stopped_output(format!(
                    "Không tìm thấy điều ước '{}' sau {MAX_WISH_PAGE_FLIPS} lần chuyển trang.",
                    self.cfg.wish.display_name()
                ));
            }
        }

        self.running_output(&self.state_label, vec![], None)
    }

    fn handle_dragon_effect(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        eff: &DragonEffectEvent,
    ) -> AutoTickOutput {
        match eff {
            DragonEffectEvent::Summoned {
                char_id,
                ..
            } if *char_id == ctx.char_id => {
                if matches!(self.phase, Phase::Spamming { .. }) || self.spam_started_at.is_some() {
                    self.spam_started_at = None;
                    self.spam_last_use_at = None;
                    self.reset_cycle_timing();
                    self.phase = Phase::WaitWishMenu {
                        sent_at: now,
                        page_flips: 0,
                    };
                    self.state_label =
                        "Đã gọi thành công Rồng Thần -> chờ bảng điều ước...".to_string();
                    return self.running_output(
                        "Rồng Thần đã xuất hiện",
                        vec![],
                        Some("Gọi Rồng Thần thành công -> chờ bảng điều ước.".into()),
                    );
                }
            }
            DragonEffectEvent::Summoned {
                char_id,
                map_id,
                zone_id,
                ..
            } if *char_id != ctx.char_id => {
                if matches!(self.phase, Phase::Spamming { .. }) {
                    self.seen_other_summon_during_spam = true;
                    let can_probe = self.pipelined_confirms_pending == 0
                        && (self.calibrated_ready_at_ms.is_some()
                            || self
                                .spam_last_use_at
                                .is_none_or(|t| now.saturating_sub(t) >= BURST_MIN_SPACING_MS));
                    self.reset_cycle_timing();
                    let mut pkts = Vec::new();
                    if can_probe {
                        if let Ok(p) = self.build_summon_packets(now, ctx, true) {
                            self.last_probe_sent_at = Some(now);
                            self.spam_last_use_at = Some(now);
                            self.spam_count += 1;
                            pkts = p;
                        }
                    }
                    return self.running_output(
                        &self.state_label,
                        pkts,
                        Some(format!(
                            "Người chơi khác (#{char_id}) vừa gọi Rồng tại M{map_id} K{zone_id}; chờ kiểm tra hồi chiêu mới."
                        )),
                    );
                }
            }
            DragonEffectEvent::Hidden => {
                if matches!(self.phase, Phase::WaitWishComplete { .. }) {
                    return self.complete_wish(
                        now,
                        ctx,
                        format!(
                            "Đã ước thành công '{}' (Rồng Thần đã ẩn).",
                            self.cfg.wish.display_name()
                        ),
                    );
                }
            }
            _ => {}
        }
        self.running_output(&self.state_label, vec![], None)
    }

    fn handle_server_text(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        raw_text: &str,
    ) -> AutoTickOutput {
        let key = map_key(&strip_color_tags(raw_text));
        if key.is_empty() {
            return self.running_output(&self.state_label, vec![], None);
        }

        if let Some(secs) = parse_dragon_cooldown_secs(raw_text) {
            self.record_rtt_sample(now);
            if self.pipelined_confirms_pending > 0 {
                self.pipelined_confirms_pending -= 1;
            }
            let pre_login = self.pre_login_secs();
            let in_spam = matches!(self.phase, Phase::Spamming { .. })
                || (matches!(self.phase, Phase::WaitWishMenu { page_flips: 0, .. })
                    && self.spam_started_at.is_some());
            let in_probe_or_summon = matches!(
                self.phase,
                Phase::Probe | Phase::ProbeWait { .. } | Phase::WaitWishMenu { page_flips: 0, .. }
            );

            if in_spam {
                if secs > pre_login + 5 {
                    self.spam_started_at = None;
                    self.spam_last_use_at = None;
                    self.resume_into_spam = true;
                    self.reset_cycle_timing();
                    self.phase = Phase::Idle;
                    let sleep_secs = secs.saturating_sub(pre_login);
                    let reason = if self.seen_other_summon_during_spam {
                        format!("Bị người khác gọi mất Rồng (còn {secs}s) -> ngắt kết nối chờ {sleep_secs}s.")
                    } else {
                        format!("Hồi chiêu còn {secs}s (> {pre_login}s) -> ngắt kết nối chờ {sleep_secs}s.")
                    };
                    self.state_label = reason.clone();
                    let mut out = self.running_output(&self.state_label, vec![], Some(reason));
                    out.dragon_cooldown_secs = Some(secs);
                    out.dragon_sleep_secs = Some(secs);
                    return out;
                }

                let one_way = self.estimated_one_way_ms();
                let est_zero = now
                    .saturating_sub(one_way)
                    .saturating_add(secs.saturating_mul(1_000));
                if self.last_reported_secs == Some(secs + 1) {
                    self.edge_locked = true;
                    self.calibrated_ready_at_ms = Some(est_zero);
                } else if !self.edge_locked {
                    self.calibrated_ready_at_ms = Some(
                        self.calibrated_ready_at_ms
                            .map_or(est_zero, |prev| prev.min(est_zero)),
                    );
                }
                self.last_reported_secs = Some(secs);
                self.awaiting_preopen_menu = false;
                self.preopen_sent_at = None;

                let started_at = self.spam_started_at.unwrap_or(now);
                let last_use_at = self.spam_last_use_at.or(Some(now));
                self.phase = Phase::Spamming {
                    started_at,
                    last_use_at,
                };

                if secs <= 1 && self.in_golden_window(now) {
                    if let Some(mut burst_out) =
                        self.fire_burst_shot(now, ctx, BURST_MIN_SPACING_MS)
                    {
                        burst_out.dragon_cooldown_secs = Some(secs);
                        return burst_out;
                    }
                }

                self.state_label = if self.edge_locked {
                    format!(
                        "Đã khóa đồng hồ (còn {secs}s, RTT ~{}ms)...",
                        self.ewma_rtt_ms.unwrap_or(DEFAULT_RTT_MS)
                    )
                } else {
                    format!("Còn {secs}s (<= {pre_login}s) -> canh hiệu chỉnh...")
                };
                let mut out = self.running_output(&self.state_label, vec![], None);
                out.dragon_cooldown_secs = Some(secs);
                return out;
            }

            if in_probe_or_summon {
                if secs > pre_login {
                    self.spam_started_at = None;
                    self.spam_last_use_at = None;
                    self.resume_into_spam = true;
                    self.reset_cycle_timing();
                    self.phase = Phase::Idle;
                    let sleep_secs = secs.saturating_sub(pre_login);
                    self.state_label = format!(
                        "Còn {secs}s -> ngắt kết nối, login lại sau {sleep_secs}s"
                    );
                    let mut out = self.running_output(
                        &self.state_label,
                        vec![],
                        Some(format!(
                            "Server báo còn {secs}s mới gọi được -> ngắt kết nối, tự đăng nhập trước {pre_login}s (còn {sleep_secs}s)."
                        )),
                    );
                    out.dragon_cooldown_secs = Some(secs);
                    out.dragon_sleep_secs = Some(secs);
                    return out;
                }
                let one_way = self.estimated_one_way_ms();
                let est_zero = now
                    .saturating_sub(one_way)
                    .saturating_add(secs.saturating_mul(1_000));
                self.reset_cycle_timing();
                self.last_reported_secs = Some(secs);
                self.calibrated_ready_at_ms = Some(est_zero);
                self.spam_started_at = Some(now);
                self.spam_last_use_at = None;
                self.spam_count = 0;
                self.phase = Phase::Spamming {
                    started_at: now,
                    last_use_at: None,
                };
                self.seen_other_summon_during_spam = false;
                self.state_label =
                    format!("Còn {secs}s (<= {pre_login}s) -> bắt đầu canh bắn Rồng");
                let mut out = self.tick_spam(now, ctx);
                out.dragon_cooldown_secs = Some(secs);
                out.logs.push(format!(
                    "Server báo còn {secs}s (<= ngưỡng {pre_login}s) -> giữ kết nối và canh bắn tỉa NR 1s."
                ));
                return out;
            }

            let mut out = self.running_output(&self.state_label, vec![], None);
            out.dragon_cooldown_secs = Some(secs);
            return out;
        }

        if is_imminent_zero_sec_dragon_msg(&key)
            && matches!(self.phase, Phase::Spamming { .. })
            && (self.in_golden_window(now)
                || self.last_reported_secs.is_some_and(|s| s <= 2))
        {
            self.record_rtt_sample(now);
            if self.pipelined_confirms_pending > 0 {
                self.pipelined_confirms_pending -= 1;
            }
            if let Some(burst_out) = self.fire_burst_shot(now, ctx, BURST_MIN_SPACING_MS) {
                return burst_out;
            }
        }

        // Lỗi điều kiện gọi Rồng Thần
        if matches!(
            self.phase,
            Phase::ProbeWait { .. }
                | Phase::Spamming { .. }
                | Phase::WaitWishMenu { page_flips: 0, .. }
        ) && (key.contains("khong du 7")
            || key.contains("chua du 7")
            || key.contains("khong the goi rong o day")
            || key.contains("chi co the goi rong o lang"))
        {
            return self.stopped_output(format!("Server từ chối gọi Rồng Thần: {raw_text}"));
        }

        // Xác nhận hoàn thành điều ước qua thông báo server
        if matches!(self.phase, Phase::WaitWishComplete { .. }) {
            let is_error = key.contains("khong the")
                || key.contains("that bai")
                || key.contains("khong du")
                || key.contains("da day")
                || key.contains("toi da");
            if is_error {
                self.reset_cycle_timing();
        let delay = self.post_wish_delay_ms();
                self.phase = Phase::PostWishDelay {
                    until: now.saturating_add(delay),
                };
                self.state_label = format!("Lỗi khi ước: {raw_text}");
                return self.running_output(
                    &self.state_label,
                    vec![],
                    Some(format!("Server báo lỗi khi ước: {raw_text}")),
                );
            }
            if key.contains("uoc")
                || key.contains("khi van")
                || key.contains("thanh cong")
                || key.contains("ban cho")
                || key.contains("chuc mung")
                || key.contains("vang")
                || key.contains("suc manh")
                || key.contains("chi mang")
                || key.contains("gang")
                || key.contains("de tu")
            {
                return self.complete_wish(
                    now,
                    ctx,
                    format!(
                        "Ước thành công '{}' ({raw_text}).",
                        self.cfg.wish.display_name()
                    ),
                );
            }
        }

        self.running_output(&self.state_label, vec![], None)
    }
}

fn is_dragon_cancel_option(key: &str) -> bool {
    is_cancel_option(key)
        || key.contains("tu choi")
        || key == "dong"
        || key.contains("huy")
        || key.contains("quay lai")
        || key.contains("thoat")
}

fn is_imminent_zero_sec_dragon_msg(key: &str) -> bool {
    let boss_markers = [
        "boss",
        "vua xuat hien",
        "tieu diet",
        "ma thu",
        "co ma",
        "dai hoi",
    ];
    if boss_markers.iter().any(|m| key.contains(m)) {
        return false;
    }
    let context_markers = ["rong", "doi", "cho", "con", "sau", "thoi gian", "goi", "uoc"];
    if !context_markers.iter().any(|m| key.contains(m)) {
        return false;
    }
    let tokens: Vec<&str> = key
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '(' | ')' | '[' | ']'))
        .filter(|t| !t.is_empty())
        .collect();
    tokens.iter().enumerate().any(|(i, &tok)| {
        tok == "0s"
            || (tok == "0"
                && tokens
                    .get(i + 1)
                    .is_some_and(|next| matches!(*next, "giay" | "s" | "sec" | "secs" | "second" | "seconds")))
    })
}

/// Phân tích thông báo cooldown Rồng Thần từ server (`X phút Y giây`, `X giây`, `Xp Ys`, `Xs`, ...).
/// Lọc bỏ thông báo Boss (thường chứa `boss`, `vua xuat hien`, `ma thu`, ...).
pub fn parse_dragon_cooldown_secs(raw: &str) -> Option<u64> {
    let clean = strip_color_tags(raw);
    let key = map_key(&clean);
    if key.is_empty() {
        return None;
    }

    let boss_markers = [
        "boss",
        "vua xuat hien",
        "tieu diet",
        "ma thu",
        "co ma",
        "dai hoi",
    ];
    if boss_markers.iter().any(|m| key.contains(m)) {
        return None;
    }

    let context_markers = [
        "rong",
        "doi",
        "cho",
        "con",
        "sau",
        "thoi gian",
        "goi",
        "uoc",
    ];
    if !context_markers.iter().any(|m| key.contains(m)) {
        return None;
    }

    let tokens: Vec<&str> = key
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '(' | ')' | '[' | ']'))
        .filter(|t| !t.is_empty())
        .collect();

    let mut total_secs: u64 = 0;
    let mut matched_any = false;
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if let Ok(num) = tok.parse::<u64>() {
            if let Some(next) = tokens.get(i + 1) {
                if let Some(mult) = unit_multiplier(next) {
                    total_secs = total_secs.saturating_add(num.saturating_mul(mult));
                    matched_any = true;
                    i += 2;
                    continue;
                }
            }
        } else if let Some((num, mult)) = split_num_and_unit(tok) {
            total_secs = total_secs.saturating_add(num.saturating_mul(mult));
            matched_any = true;
        }
        i += 1;
    }

    if matched_any && total_secs > 0 && total_secs <= 7_200 {
        Some(total_secs)
    } else {
        None
    }
}

fn unit_multiplier(unit: &str) -> Option<u64> {
    match unit {
        "gio" | "tieng" | "h" | "hr" | "hrs" | "hour" | "hours" => Some(3_600),
        "phut" | "p" | "min" | "mins" | "minute" | "minutes" | "m" => Some(60),
        "giay" | "s" | "sec" | "secs" | "second" | "seconds" => Some(1),
        _ => None,
    }
}

fn split_num_and_unit(token: &str) -> Option<(u64, u64)> {
    let digit_end = token.find(|c: char| !c.is_ascii_digit())?;
    if digit_end == 0 {
        return None;
    }
    let num = token[..digit_end].parse::<u64>().ok()?;
    let unit = &token[digit_end..];
    let mult = unit_multiplier(unit)?;
    Some((num, mult))
}
