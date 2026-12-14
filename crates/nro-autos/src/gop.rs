//! Four event-driven tabs and the common workflow from AutoGop.cs.
use crate::automation::*;
use crate::npc_exchange::parse_points;
use crate::{AutoGopConfig, AutoKind, AutoTickOutput};
use nro_protocol::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    Open,
    Root,
    Choices,
    Shop,
    Input,
    HnUse,
    Cooldown,
    Drain,
    Refill,
    Transition,
    Done,
}

pub struct GopRunner {
    cfg: AutoGopConfig,
    follow_banh: bool,
    phase: Phase,
    queue: Vec<u8>,
    queue_index: usize,
    tab: u8,
    next_tab: u8,
    at: u64,
    wait_ms: u64,
    retries: u8,
    batches: u64,
    loops: u64,
    progress: bool,
    hops: u8,
    buy_type: i8,
    points: Option<i64>,
    refill_left: u64,
    in_flight: u64,
    refill_at: u64,
    buy_backoff_until: u64,
    pending_use: Option<(i32, i64, u64)>,
    enable_attempts: u8,
    resume_bulk_until: Option<u64>,
}

impl GopRunner {
    pub fn resume_npc(&self) -> Option<i16> {
        let tab = match self.phase {
            Phase::Start => *self.queue.first()?,
            Phase::Transition => self.next_tab,
            Phase::Done => return None,
            _ => self.tab,
        };
        Some(match tab {
            1 => 92,
            2 => 56,
            3 => 66,
            _ => 18,
        })
    }

    pub fn new(cfg: AutoGopConfig, follow_banh: bool) -> Self {
        let mut queue = vec![];
        for (enabled, order, tab) in [
            (cfg.enable_banh, cfg.order_banh, 1),
            (cfg.enable_hn, cfg.order_hn, 2),
            (cfg.enable_diem, cfg.order_diem, 3),
            (cfg.enable_zeno, cfg.order_zeno, 4),
        ] {
            if enabled {
                queue.push((order, tab));
            }
        }
        queue.sort();
        if (1..=4).contains(&cfg.run_tab) {
            queue = vec![(0, cfg.run_tab as u8)];
        }
        Self {
            cfg,
            follow_banh,
            phase: Phase::Start,
            queue: queue.into_iter().map(|(_, tab)| tab).collect(),
            queue_index: 0,
            tab: 0,
            next_tab: 0,
            at: 0,
            wait_ms: 0,
            retries: 0,
            batches: 0,
            loops: 0,
            progress: false,
            hops: 0,
            buy_type: 3,
            points: None,
            refill_left: 0,
            in_flight: 0,
            refill_at: 0,
            buy_backoff_until: 0,
            pending_use: None,
            enable_attempts: 0,
            resume_bulk_until: None,
        }
    }
    pub fn prepare_reconnect(&mut self) {
        // Keep quotas, workflow position, routes and use-item receipts. A menu
        // or quantity form belongs to the old socket and must be opened afresh.
        if matches!(
            self.phase,
            Phase::Open
                | Phase::Root
                | Phase::Choices
                | Phase::Shop
                | Phase::Input
                | Phase::Cooldown
        ) {
            self.phase = Phase::Open;
        }
        self.resume_bulk_until = None;
        self.buy_backoff_until = 0;
        self.points = None;
    }
    pub fn resume(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.at = now;
        self.refill_at = now;
        self.buy_backoff_until = 0;
        self.retries = 0;
        self.enable_attempts = 0;
        self.in_flight = 0;
        if let Some((id, before, _)) = self.pending_use {
            // Compare with the fresh full bag from login. Do not subtract the
            // same acknowledged use twice, or carry an old timeout forward.
            self.pending_use = if ctx.count(id) < before {
                Some((id, before, now))
            } else {
                None
            };
        }
        if self.phase != Phase::Start
            && self.phase != Phase::Done
            && self.cfg.auto_chat_mua_nhieu
            && !ctx.bulk_buy_enabled
            && (self.tab <= 2 || (self.phase == Phase::Transition && self.next_tab <= 2))
        {
            self.enable_attempts = 1;
            self.resume_bulk_until = Some(now.saturating_add(350));
            return self.output(vec![build_chat("muanhieu")]);
        }
        self.tick(now, ctx)
    }
    fn npc_id(&self) -> i16 {
        match self.tab {
            1 => 92,
            2 => 56,
            3 => 66,
            _ => 18,
        }
    }
    fn item_id(&self) -> i32 {
        if self.tab == 1 {
            self.cfg.target_item_id_banh
        } else {
            self.cfg.target_item_id_hn
        }
    }
    fn quantity(&self) -> i32 {
        match self.tab {
            1 => self.cfg.batch_qty_banh.clamp(1, 1000),
            2 => self.cfg.batch_qty_hn.clamp(1, 1000),
            _ => self.cfg.batch_qty_zeno,
        }
    }
    fn delay(&self) -> u64 {
        match self.tab {
            1 => self.cfg.delay_buy_banh_ms,
            2 => self.cfg.delay_buy_hn_ms,
            3 => self.cfg.delay_diem_ms,
            _ => self.cfg.delay_zeno_ms,
        }
        .clamp(50, 60_000) as u64
    }
    fn is_parallel_refill_active(&self) -> bool {
        self.tab == 1
            && self.cfg.parallel_ruby_box_banh
            && self.refill_left > 0
            && !matches!(
                self.phase,
                Phase::Refill | Phase::Drain | Phase::Transition | Phase::Done
            )
    }
    fn cancel_refill(&mut self) {
        self.refill_left = 0;
        self.in_flight = 0;
        self.buy_backoff_until = 0;
        if matches!(self.pending_use, Some((1581, _, _))) {
            self.pending_use = None;
        }
    }
    fn output(&self, packets: Vec<Message>) -> AutoTickOutput {
        let parallel = self.is_parallel_refill_active();
        let phase = match self.phase {
            Phase::Start | Phase::Open => "Chuẩn bị",
            Phase::Root => "Chờ menu NPC",
            Phase::Choices => "Chờ menu đổi",
            Phase::Shop => "Chờ cửa hàng",
            Phase::Input if parallel => "Chờ ô nhập + Dùng Rương HN song song",
            Phase::Input => "Chờ ô nhập số lượng",
            Phase::HnUse => "Chờ HN vào túi để dùng",
            Phase::Cooldown if parallel => "Mua Bánh + Dùng Rương HN song song",
            Phase::Cooldown => "Chờ đợt tiếp theo",
            Phase::Drain => "Dùng bánh đạt mốc",
            Phase::Refill => "Dùng Rương HN tiếp tài nguyên",
            Phase::Transition => "Chờ chuyển tab",
            Phase::Done => "Đã dừng",
        };
        let progress = if self.refill_left > 0 {
            format!(
                "Vòng {} | Đã gửi {} đợt ở tab này | Còn {} Rương HN",
                self.loops, self.batches, self.refill_left
            )
        } else {
            format!(
                "Vòng {} | Đã gửi {} đợt ở tab này",
                self.loops, self.batches
            )
        };
        running(
            AutoKind::AutoGop,
            format!("Tab {} / {phase}", self.tab),
            progress,
            packets,
        )
    }
    fn stop(&mut self, reason: impl Into<String>) -> AutoTickOutput {
        self.cancel_refill();
        self.phase = Phase::Done;
        stopped(AutoKind::AutoGop, reason)
    }
    fn schedule(&mut self, now: u64, tab: u8, delay: i32) -> AutoTickOutput {
        self.cancel_refill();
        self.next_tab = tab;
        self.wait_ms = delay.clamp(50, 60_000) as u64;
        self.phase = Phase::Transition;
        self.at = now;
        self.output(vec![])
    }
    fn finish_loop(&mut self, now: u64) -> AutoTickOutput {
        self.loops += 1;
        if !self.progress {
            return self.stop("Cả vòng không gửi được giao dịch nào; dừng để tránh lặp rẽ nhánh.");
        }
        if self.cfg.target_workflow_loops > 0 && self.loops >= self.cfg.target_workflow_loops as u64
        {
            return self.stop(format!("Đã hoàn tất {} vòng Auto Gộp", self.loops));
        }
        self.progress = false;
        self.hops = 0;
        self.queue_index = 0;
        self.schedule(now, self.queue[0], self.cfg.delay_between_tabs_ms)
    }
    fn complete(&mut self, now: u64) -> AutoTickOutput {
        self.cancel_refill();
        if self.cfg.run_tab != 0 {
            return self.stop(format!("Đã hoàn tất Tab {}", self.tab));
        }
        self.queue_index = self
            .queue
            .iter()
            .position(|&tab| tab == self.tab)
            .map_or(self.queue_index + 1, |i| i + 1);
        if self.queue_index >= self.queue.len() {
            self.finish_loop(now)
        } else {
            self.schedule(
                now,
                self.queue[self.queue_index],
                self.cfg.delay_between_tabs_ms,
            )
        }
    }
    fn route(&mut self, now: u64, target: i32) -> AutoTickOutput {
        if target == 0 || target == i32::from(self.tab) {
            return self.complete(now);
        }
        if !(1..=4).contains(&target) {
            return self.stop("Đích rẽ nhánh không hợp lệ");
        }
        if self.cfg.run_tab == 0
            && self.queue.len() > 1
            && target as u8 == self.queue[0]
            && self.tab != self.queue[0]
        {
            return self.finish_loop(now);
        }
        self.hops += 1;
        if self.hops > 8 {
            if self.progress && self.cfg.run_tab == 0 {
                return self.finish_loop(now);
            }
            return self.stop("Rẽ nhánh quá 8 lần không có giao dịch");
        }
        if let Some(index) = self.queue.iter().position(|&tab| tab == target as u8) {
            self.queue_index = index;
        }
        let delay = if self.tab == 2 {
            self.cfg.route_delay_hn_ms
        } else {
            self.cfg.route_delay_zeno_ms
        };
        self.schedule(now, target as u8, delay)
    }
    fn start_tab(&mut self, now: u64, tab: u8, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.cancel_refill();
        self.tab = tab;
        self.batches = 0;
        self.retries = 0;
        self.points = None;
        self.buy_type = 3;
        if tab == 1
            && self.cfg.stop_condition_banh == 2
            && ctx.count(self.cfg.target_item_id_banh)
                >= i64::from(self.cfg.target_item_count_banh.max(1))
        {
            self.phase = Phase::Drain;
            self.at = now;
            return self.output(vec![]);
        }
        if tab == 4 && ctx.count(1583) < i64::from(self.cfg.batch_qty_zeno) {
            return self.route(now, self.cfg.route_target_when_lack_zeno);
        }
        self.phase = Phase::Open;
        self.open(now, ctx)
    }
    fn open(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        match ctx.open_npc(self.npc_id()) {
            Ok(packets) => {
                self.phase = Phase::Root;
                self.at = now;
                self.output(packets)
            }
            Err(e) => self.stop(e),
        }
    }
    fn buy(&mut self, now: u64) -> AutoTickOutput {
        let buy_pkt = build_buy_item(self.buy_type, self.item_id() as i16, 0);
        if self.cfg.pipeline_buy_banh_hn && self.tab <= 2 {
            let input_pkt = build_client_input(&[&self.quantity().to_string()]);
            return self.batch_done(now, vec![buy_pkt, input_pkt]);
        }
        self.phase = Phase::Input;
        self.at = now;
        self.output(vec![buy_pkt])
    }
    fn batch_done(&mut self, now: u64, packets: Vec<Message>) -> AutoTickOutput {
        self.batches += 1;
        self.progress = true;
        self.hops = 0;
        self.retries = 0;
        if self.tab == 2 && self.cfg.auto_use_hn {
            self.phase = Phase::HnUse;
            self.at = now;
            return self.output(packets);
        }
        self.finish_counted_batch(now, packets)
    }
    fn finish_counted_batch(&mut self, now: u64, mut packets: Vec<Message>) -> AutoTickOutput {
        self.phase = Phase::Cooldown;
        self.at = now;
        let mut out = match self.tab {
            1 if self.cfg.stop_condition_banh == 1
                && self.cfg.target_batches_banh > 0
                && self.batches >= self.cfg.target_batches_banh as u64 =>
            {
                self.complete(now)
            }
            2 if self.cfg.stop_condition_hn == 1
                && self.cfg.target_batches_hn > 0
                && self.batches >= self.cfg.target_batches_hn as u64 =>
            {
                if self.cfg.enable_routing_hn && self.cfg.route_when_condition_hn == 1 {
                    self.route(now, self.cfg.route_target_tab_hn)
                } else {
                    self.complete(now)
                }
            }
            3 if self.cfg.stop_condition_diem == 1
                && self.cfg.target_batches_diem > 0
                && self.batches >= self.cfg.target_batches_diem as u64 =>
            {
                self.complete(now)
            }
            4 if self.cfg.target_batches_zeno > 0
                && self.batches >= self.cfg.target_batches_zeno as u64 =>
            {
                self.route(now, self.cfg.route_target_when_done_zeno)
            }
            _ => self.output(vec![]),
        };
        packets.append(&mut out.packets);
        out.packets = packets;
        out
    }
    fn pipelined_use_mode(&self) -> bool {
        self.cfg.delay_use_banh_ms < 50 || self.cfg.use_banh_batch_size > 1
    }
    fn step_parallel_refill(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        pipelined: bool,
    ) -> Vec<Message> {
        if !self.is_parallel_refill_active() || !matches!(self.phase, Phase::Cooldown | Phase::Input)
        {
            return vec![];
        }
        if self.cfg.stop_condition_banh == 2
            && ctx.count(self.cfg.target_item_id_banh)
                >= i64::from(self.cfg.target_item_count_banh.max(1))
        {
            self.cancel_refill();
            return vec![];
        }
        if now.saturating_sub(self.refill_at) < self.cfg.delay_use_banh_ms.clamp(5, 60_000) as u64
        {
            return vec![];
        }
        if !pipelined && self.pending_use.is_some() {
            return vec![];
        }
        self.refill_at = now;
        let count = ctx.count(1581);
        if count <= 0 {
            self.cancel_refill();
            return vec![];
        }
        let budget = if pipelined {
            self.refill_left.saturating_sub(self.in_flight)
        } else {
            self.refill_left
        };
        if budget == 0 {
            return vec![];
        }
        if let Some(packet) = ctx.use_item(1581) {
            let batch = (self.cfg.use_banh_batch_size.clamp(1, 4) as u64)
                .min(count as u64)
                .min(budget) as usize;
            if self.pending_use.is_none() {
                self.pending_use = Some((1581, count, now));
            }
            if pipelined {
                self.in_flight = self.in_flight.saturating_add(batch as u64);
            }
            return vec![packet; batch];
        }
        self.cancel_refill();
        vec![]
    }

    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if let Some(until) = self.resume_bulk_until {
            if now < until {
                return self.output(vec![]);
            }
            self.resume_bulk_until = None;
        }
        let pipelined = self.pipelined_use_mode();
        if let Some((id, before, at)) = self.pending_use {
            let current = ctx.count(id);
            let is_refill_use =
                self.phase == Phase::Refill || (self.is_parallel_refill_active() && id == 1581);
            if current < before {
                if is_refill_use {
                    let used = (before - current) as u64;
                    self.refill_left = self.refill_left.saturating_sub(used);
                    self.in_flight = self.in_flight.saturating_sub(used);
                }
                self.progress = true;
                if pipelined
                    && current > 0
                    && (self.phase == Phase::Drain || (is_refill_use && self.refill_left > 0))
                {
                    self.pending_use = Some((id, current, now));
                } else {
                    self.pending_use = None;
                    self.in_flight = 0;
                }
            } else if now.saturating_sub(at) >= 3500 {
                if matches!(self.phase, Phase::Drain | Phase::Refill) {
                    return self.stop("Không nhận được cập nhật hành trang sau khi dùng vật phẩm; dừng để tránh gửi lặp.");
                }
                self.cancel_refill();
            } else if !pipelined && matches!(self.phase, Phase::Drain | Phase::Refill) {
                return self.output(vec![]);
            }
        }
        match self.phase {
            Phase::Start => {
                if self.queue.is_empty() {
                    return self.stop("Chưa bật tab nào trong cấu hình Chung");
                }
                if !(0..=4).contains(&self.cfg.run_tab)
                    || !(0..=4).contains(&self.cfg.point_index)
                    || self.cfg.batch_qty_zeno <= 0
                    || self.cfg.target_workflow_loops < 0
                    || self.cfg.target_batches_banh < 0
                    || self.cfg.target_batches_hn < 0
                    || self.cfg.target_batches_diem < 0
                    || self.cfg.target_batches_zeno < 0
                    || !(1..=2).contains(&self.cfg.stop_condition_banh)
                    || !(1..=2).contains(&self.cfg.stop_condition_hn)
                    || !(1..=2).contains(&self.cfg.stop_condition_diem)
                    || !(1..=2).contains(&self.cfg.route_when_condition_hn)
                    || !(0..=4).contains(&self.cfg.route_target_tab_hn)
                    || !(0..=4).contains(&self.cfg.route_target_when_done_zeno)
                    || !(0..=4).contains(&self.cfg.route_target_when_lack_zeno)
                    || !(0..=i16::MAX as i32).contains(&self.cfg.target_item_id_banh)
                    || !(0..=i16::MAX as i32).contains(&self.cfg.target_item_id_hn)
                {
                    return self.stop("Cấu hình Auto Gộp không hợp lệ");
                }
                self.tab = self.queue[0];
                self.next_tab = self.tab;
                self.at = now;
                self.wait_ms = if self.cfg.auto_chat_mua_nhieu
                    && !ctx.bulk_buy_enabled
                    && self.queue.iter().any(|t| *t == 1 || *t == 2)
                {
                    350
                } else {
                    0
                };
                self.phase = Phase::Transition;
                if self.wait_ms > 0 {
                    self.enable_attempts += 1;
                }
                return self.output(if self.wait_ms > 0 {
                    vec![build_chat("muanhieu")]
                } else {
                    vec![]
                });
            }
            Phase::Transition if now.saturating_sub(self.at) >= self.wait_ms => {
                return self.start_tab(now, self.next_tab, ctx)
            }
            Phase::Open if now.saturating_sub(self.at) >= 350 => return self.open(now, ctx),
            Phase::Drain
                if now.saturating_sub(self.at)
                    >= self.cfg.delay_use_banh_ms.clamp(5, 60_000) as u64 =>
            {
                self.at = now;
                let count = ctx.count(self.cfg.target_item_id_banh);
                if count > 0 {
                    if let Some(packet) = ctx.use_item(self.cfg.target_item_id_banh) {
                        let batch =
                            (self.cfg.use_banh_batch_size.clamp(1, 4) as i64).min(count) as usize;
                        if self.pending_use.is_none() {
                            self.pending_use = Some((self.cfg.target_item_id_banh, count, now));
                        }
                        return self.output(vec![packet; batch]);
                    }
                }
                self.pending_use = None;
                return self.complete(now);
            }
            Phase::Refill
                if now.saturating_sub(self.at)
                    >= self.cfg.delay_use_banh_ms.clamp(5, 60_000) as u64 =>
            {
                self.at = now;
                if self.refill_left == 0 {
                    self.pending_use = None;
                    self.in_flight = 0;
                    return self.buy(now);
                }
                let count = ctx.count(1581);
                if count <= 0 {
                    self.pending_use = None;
                    self.in_flight = 0;
                    return self.stop("Hết Rương Hồng Ngọc khi tiếp tài nguyên Tab Bánh");
                }
                let budget = if pipelined {
                    self.refill_left.saturating_sub(self.in_flight)
                } else {
                    self.refill_left
                };
                if budget == 0 {
                    return self.output(vec![]);
                }
                if let Some(packet) = ctx.use_item(1581) {
                    let batch = (self.cfg.use_banh_batch_size.clamp(1, 4) as u64)
                        .min(count as u64)
                        .min(budget) as usize;
                    if self.pending_use.is_none() {
                        self.pending_use = Some((1581, count, now));
                    }
                    if pipelined {
                        self.in_flight = self.in_flight.saturating_add(batch as u64);
                    }
                    return self.output(vec![packet; batch]);
                }
                return self.stop("Hết Rương Hồng Ngọc khi tiếp tài nguyên Tab Bánh");
            }
            Phase::HnUse if now.saturating_sub(self.at) >= self.delay() => {
                if let Some(packet) = ctx.use_item(self.cfg.target_item_id_hn) {
                    return self.finish_counted_batch(now, vec![packet]);
                }
                if now.saturating_sub(self.at) >= 3500 {
                    return self.stop("Chưa nhận được HN trong túi sau yêu cầu mua");
                }
            }
            Phase::Cooldown if now.saturating_sub(self.at) >= self.delay() => {
                if self.tab == 1
                    && self.cfg.stop_condition_banh == 2
                    && ctx.count(self.cfg.target_item_id_banh)
                        >= i64::from(self.cfg.target_item_count_banh.max(1))
                {
                    self.cancel_refill();
                    self.phase = Phase::Drain;
                    self.at = now;
                    return self.output(vec![]);
                }
                if self.tab == 4 && ctx.count(1583) < i64::from(self.cfg.batch_qty_zeno) {
                    return self.route(now, self.cfg.route_target_when_lack_zeno);
                }
                if self.tab == 1 {
                    if now >= self.buy_backoff_until {
                        let mut out = self.buy(now);
                        if !out.stopped {
                            let mut extra = self.step_parallel_refill(now, ctx, pipelined);
                            out.packets.append(&mut extra);
                        }
                        return out;
                    }
                } else if self.tab == 2 {
                    return self.buy(now);
                } else {
                    return self.open(now, ctx);
                }
            }
            Phase::Root | Phase::Choices | Phase::Shop | Phase::Input
                if now.saturating_sub(self.at) >= 3500 =>
            {
                self.retries += 1;
                if self.retries > 2 {
                    return self.stop(format!(
                        "Tab {} không nhận được phản hồi sau 2 lần thử lại",
                        self.tab
                    ));
                }
                return self.open(now, ctx);
            }
            Phase::Done => return self.stop("Đã dừng Auto Gộp"),
            _ => {}
        }
        let packets = self.step_parallel_refill(now, ctx, pipelined);
        self.output(packets)
    }
    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        match event {
            AutoEvent::Menu(menu) if menu.npc_id == self.npc_id() => {
                if self.phase == Phase::Root {
                    let choice = match self.tab {
                        1 | 2 => menu.options.iter().position(|s| {
                            let text = normalized(s);
                            text.contains("cửa hàng")
                                || text.contains("shop")
                                || (self.tab == 2 && text.contains("mua"))
                        }),
                        3 => menu
                            .options
                            .iter()
                            .position(|s| normalized(s).contains("đổi điểm")),
                        _ => menu
                            .options
                            .iter()
                            .position(|s| normalized(s).contains("đổi tiên phù")),
                    };
                    let Some(choice) = choice else {
                        return self.stop(format!(
                            "Menu NPC {} không có lựa chọn phù hợp Tab {}",
                            menu.npc_id, self.tab
                        ));
                    };
                    if self.tab == 3 {
                        self.points = parse_points(menu);
                    }
                    self.phase = if self.tab <= 2 {
                        Phase::Shop
                    } else {
                        Phase::Choices
                    };
                    self.at = now;
                    return self.output(vec![build_confirm_menu(menu.npc_id, choice as u8 as i8)]);
                }
                if self.phase == Phase::Choices && self.tab >= 3 {
                    if menu.options.iter().any(|s| {
                        normalized(s).contains(if self.tab == 3 {
                            "đổi điểm"
                        } else {
                            "đổi tiên phù"
                        })
                    }) {
                        return self.output(vec![]);
                    }
                    if self.tab == 3 {
                        if self.cfg.stop_condition_diem == 2 {
                            let Some(points) = self.points else {
                                return self.stop("Chưa đọc được số dư điểm từ lời thoại NPC 66");
                            };
                            if points
                                < [10_000_000, 5000, 3000, 200, 50][self.cfg.point_index as usize]
                            {
                                return self.complete(now);
                            }
                        }
                        let choice = self.cfg.point_index as usize;
                        if choice >= menu.options.len() {
                            return self.stop("Menu đổi điểm thiếu mốc đã chọn");
                        }
                        return self.batch_done(now, vec![build_confirm_menu(66, choice as i8)]);
                    }
                    let Some(choice) = menu.options.iter().position(|s| {
                        let s = normalized(s);
                        s.contains("zeno") || s.contains("tiên phù")
                    }) else {
                        return self.stop("Menu Karin thiếu Tiên Phù Zeno");
                    };
                    self.phase = Phase::Input;
                    self.at = now;
                    return self.output(vec![build_confirm_menu(18, choice as u8 as i8)]);
                }
            }
            AutoEvent::Shop(shop) if self.phase == Phase::Shop && self.tab <= 2 => {
                let Some(item) = shop.find(self.item_id()) else {
                    return self.stop(format!("Shop không có vật phẩm ID {}", self.item_id()));
                };
                if !matches!(shop.shop_type, 0 | 3 | 8) {
                    return self.stop("Loại shop này không hỗ trợ mua số lượng lớn");
                }
                self.buy_type = item.buy_type;
                return self.buy(now);
            }
            AutoEvent::Input(input) if self.phase == Phase::Input => {
                if !is_quantity_input(input) {
                    return self.stop("Ô nhập không phải số lượng; dừng Tab Gộp");
                }
                return self.batch_done(
                    now,
                    vec![build_client_input(&[&self.quantity().to_string()])],
                );
            }
            AutoEvent::Info(text) => {
                if self.cfg.auto_chat_mua_nhieu && normalized(text).contains("tắt auto mua") {
                    self.enable_attempts += 1;
                    if self.enable_attempts > 3 {
                        return self.stop("Server liên tục tắt mua nhiều; dừng Auto Gộp.");
                    }
                    if matches!(self.phase, Phase::Root | Phase::Shop | Phase::Input)
                        && self.tab <= 2
                    {
                        self.phase = Phase::Open;
                        self.at = now;
                    }
                    return self.output(vec![build_chat("muanhieu")]);
                }
                if self.is_parallel_refill_active() {
                    let lower = normalized(text);
                    if lower.contains("đạt giới hạn")
                        || lower.contains("vượt quá giới hạn")
                        || lower.contains("tối đa")
                    {
                        self.cancel_refill();
                        return self.output(vec![]);
                    }
                }
                if resource_error(text)
                    && !matches!(self.phase, Phase::Transition | Phase::Start | Phase::Done)
                {
                    if self.tab == 1
                        && normalized(text).contains("không đủ hồng ngọc")
                        && self.cfg.auto_use_ruby_box_banh
                        && self.follow_banh
                    {
                        if self.cfg.parallel_ruby_box_banh {
                            if self.phase == Phase::Drain {
                                return self.output(vec![]);
                            }
                            if self.refill_left == 0 {
                                if ctx.count(1581) <= 0 {
                                    return self.stop("Hết Rương Hồng Ngọc khi tiếp tài nguyên Tab Bánh");
                                }
                                self.refill_left =
                                    self.cfg.ruby_box_use_quantity_banh.max(1) as u64;
                                self.in_flight = 0;
                                self.pending_use = None;
                                self.refill_at = now;
                            }
                            self.buy_backoff_until = now.saturating_add(1000);
                            if self.phase == Phase::Input {
                                self.phase = Phase::Cooldown;
                                self.at = now;
                            }
                            return self.output(vec![]);
                        }
                        if self.phase != Phase::Refill {
                            self.refill_left = self.cfg.ruby_box_use_quantity_banh.max(1) as u64;
                            self.in_flight = 0;
                            self.phase = Phase::Refill;
                            self.at = now;
                            return self.output(vec![]);
                        }
                    }
                    return match self.tab {
                        2 if self.cfg.enable_routing_hn
                            && self.cfg.route_when_condition_hn == 2 =>
                        {
                            self.route(now, self.cfg.route_target_tab_hn)
                        }
                        4 => self.route(now, self.cfg.route_target_when_lack_zeno),
                        1 | 3 => self.complete(now),
                        2 if self.cfg.stop_condition_hn == 2 => self.complete(now),
                        _ => self.stop(format!("Server dừng Auto Gộp: {text}")),
                    };
                }
            }
            _ => {}
        }
        self.output(vec![])
    }
}
