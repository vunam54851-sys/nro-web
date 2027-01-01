use crate::{
    buy_many::BuyManyRunner, farm_quai::FarmQuaiRunner, gop::GopRunner,
    npc_exchange::NpcExchangeRunner, rong_than::RongThanRunner, san_boss::SanBossRunner,
    trich_xuat::TrichXuatRunner,
};
use crate::{AutoDungNhanhRunner, AutoKind, AutoRunStatus, AutoTickOutput, ToolSettings};
use nro_protocol::*;

pub struct AutoContext<'a> {
    pub bag: &'a [Option<BagItem>],
    pub npcs: &'a [NpcEntry],
    pub mobs: &'a [MapMobEntry],
    pub waypoints: &'a [MapWaypointEntry],
    pub x: i16,
    pub y: i16,
    pub map_id: u8,
    pub map_name: &'a str,
    pub is_dead: bool,
    pub bulk_buy_enabled: bool,
    pub focused_npc: Option<i16>,
    pub char_id: i32,
    pub gender: i8,
    pub zone_id: i8,
    pub hp: i32,
    pub hp_full: i32,
    pub mp: i32,
    pub mp_full: i32,
    pub map_chars: &'a [MapCharEntry],
    pub item_maps: &'a [MapItemEntry],
    pub active_item_times: &'a [ActiveItemTime],
    pub skills: &'a [SkillInfo],
}

impl AutoContext<'_> {
    pub fn count(&self, id: i32) -> i64 {
        self.bag
            .iter()
            .flatten()
            .filter(|i| i32::from(i.template_id) == id)
            .map(|i| i64::from(i.quantity.max(0)))
            .sum()
    }
    pub fn use_item(&self, id: i32) -> Option<Message> {
        self.bag
            .iter()
            .position(|slot| {
                slot.as_ref()
                    .is_some_and(|i| i32::from(i.template_id) == id && i.quantity > 0)
            })
            .filter(|&slot| slot < u8::MAX as usize)
            .map(|slot| build_use_item(0, 1, slot as u8 as i8, -1))
    }
    pub fn open_npc(&self, id: i16) -> Result<Vec<Message>, String> {
        let npc = self
            .npcs
            .iter()
            .find(|npc| i16::from(npc.template_id) == id)
            .ok_or_else(|| {
                format!(
                    "Không tìm thấy NPC {id} trong map {}. Hãy đến đúng map trước.",
                    self.map_id
                )
            })?;
        let mut packets = Vec::new();
        if (i32::from(npc.x) - i32::from(self.x)).abs() > 40
            || (i32::from(npc.y) - i32::from(self.y)).abs() > 40
        {
            packets.push(build_char_move(npc.x.saturating_add(20), npc.y, false));
        }
        packets.push(build_open_menu(id));
        Ok(packets)
    }
}

pub enum AutoEvent<'a> {
    ItemAction(&'a ItemActionRequest),
    CapsuleMaps(&'a [CapsuleDestination]),
    ZoneList(&'a [ZoneInfo]),
    TopList(&'a TopListPacket),
    MobDied { mob_id: u8 },
    ItemRemoved { item_map_id: i16, by_me: bool },
    MapCharAdded { char_id: i32 },
    CharTypePkChanged { char_id: i32, type_pk: i8 },
    MapCharGone { char_id: i32 },
    CharDamaged {
        attacker_id: i32,
        target_char_id: i32,
        damage: i64,
        is_die: bool,
    },
    ChatMap { char_id: i32, text: &'a str },
    MapItemAdded { item_map_id: i16 },
    DragonEffect(&'a DragonEffectEvent),
    Menu(&'a NpcMenuPacket),
    NpcSay(&'a NpcSayPacket),
    Shop(&'a ShopPacket),
    Input(&'a ClientInputPacket),
    Info(&'a str),
}

pub fn normalized(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn resource_error(text: &str) -> bool {
    let lower = normalized(text);
    [
        "hành trang đã đầy",
        "hành trang đầy",
        "chỗ trống",
        "không đủ",
        "còn thiếu",
        "hết điểm",
        "hết vé",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

pub fn running(
    kind: AutoKind,
    step: impl Into<String>,
    progress: impl Into<String>,
    packets: Vec<Message>,
) -> AutoTickOutput {
    AutoTickOutput {
        packets,
        status: AutoRunStatus::Running {
            kind,
            step: step.into(),
            progress: progress.into(),
        },
        ..Default::default()
    }
}

pub fn stopped(kind: AutoKind, reason: impl Into<String>) -> AutoTickOutput {
    let reason = reason.into();
    AutoTickOutput {
        status: AutoRunStatus::Stopped {
            kind,
            reason: reason.clone(),
        },
        stopped: true,
        log: Some(reason),
        ..Default::default()
    }
}

enum AutoEngine {
    DungNhanh(AutoDungNhanhRunner),
    MuaNhieu(BuyManyRunner),
    Npc(NpcExchangeRunner),
    Gop(GopRunner),
    SanBoss(SanBossRunner),
    TrichXuat(TrichXuatRunner),
    FarmQuai(FarmQuaiRunner),
    RongThan(RongThanRunner),
}

pub struct AutoRunner {
    engine: AutoEngine,
    reconnecting: bool,
    ready_since: Option<u64>,
    wait_for_recovery_npc: bool,
    travel: Option<crate::travel::Travel>,
    discard: crate::discard::Discard,
    coupons: crate::coupon_refill::CouponRefill,
}

const AUTO_RESUME_DELAY_MS: u64 = 1500;

/// Display-only data requested at snapshot cadence, not on every action tick.
pub enum AutoDisplayTelemetry {
    SanBoss(crate::SanBossTelemetry),
    FarmQuai(crate::FarmQuaiTelemetry),
    RongThan(crate::RongThanTelemetry),
}

impl AutoRunner {
    pub fn new(kind: AutoKind, settings: &ToolSettings) -> Option<Self> {
        let destination = match kind {
            AutoKind::AutoGop => Some(crate::MapDestination::default()),
            AutoKind::AutoMuaNhieu => Some(settings.auto_mua_nhieu.destination.clone()),
            AutoKind::NpcMenuHelper => Some(settings.npc_menu_helper.destination.clone()),
            AutoKind::AutoTrichXuat => {
                let cfg = &settings.auto_trich_xuat;
                (cfg.use_saved_location && !cfg.saved_map_name.trim().is_empty()).then(|| {
                    crate::MapDestination {
                        map_id: cfg.saved_map_id,
                        map_name: cfg.saved_map_name.clone(),
                    }
                })
            }
            _ => None,
        };
        let engine = match kind {
            AutoKind::AutoDungNhanh => {
                AutoEngine::DungNhanh(AutoDungNhanhRunner::new(&settings.auto_dung_nhanh))
            }
            AutoKind::AutoMuaNhieu => {
                AutoEngine::MuaNhieu(BuyManyRunner::new(settings.auto_mua_nhieu.clone()))
            }
            AutoKind::NpcMenuHelper => {
                AutoEngine::Npc(NpcExchangeRunner::new(settings.npc_menu_helper.clone()))
            }
            AutoKind::AutoGop => AutoEngine::Gop(GopRunner::new(
                settings.auto_gop.clone(),
                settings.auto_dung_nhanh.follow_banh,
            )),
            AutoKind::AutoSanBoss | AutoKind::AutoSanQuaNoel | AutoKind::AutoSanVanKhi => {
                AutoEngine::SanBoss(SanBossRunner::new_with_kind(
                    kind,
                    settings.san_boss_config_for(kind).clone(),
                ))
            }
            AutoKind::AutoTrichXuat => {
                AutoEngine::TrichXuat(TrichXuatRunner::new(settings.auto_trich_xuat.clone()))
            }
            AutoKind::AutoFarmQuai => {
                AutoEngine::FarmQuai(FarmQuaiRunner::new(settings.auto_farm_quai.clone()))
            }
            AutoKind::AutoRongThan => {
                AutoEngine::RongThan(RongThanRunner::new(settings.auto_rong_than.clone()))
            }
            _ => return None,
        };
        Some(Self {
            engine,
            discard: Default::default(),
            coupons: Default::default(),
            reconnecting: false,
            ready_since: None,
            wait_for_recovery_npc: false,
            travel: destination.map(crate::travel::Travel::new),
        })
    }

    /// Preserve refill backoff when the worker's stop watchdog creates a new run.
    pub fn coupon_retry_after(&self) -> u64 {
        self.coupons.retry_after()
    }
    pub fn defer_coupon_until(&mut self, at: u64) {
        self.coupons.defer_until(at);
    }

    pub fn sync_config(&mut self, settings: &ToolSettings) {
        // Event-driven runs retain their validated settings until the next start,
        // so an edit cannot redirect an already pending purchase/input.
        match &mut self.engine {
            AutoEngine::DungNhanh(runner) => runner.sync_config(&settings.auto_dung_nhanh),
            AutoEngine::SanBoss(runner) => {
                runner.sync_config(settings.san_boss_config_for(runner.kind()))
            }
            AutoEngine::TrichXuat(runner) => {
                runner.sync_config(&settings.auto_trich_xuat);
                if !self.travel.as_ref().is_some_and(|t| t.active()) {
                    let cfg = &settings.auto_trich_xuat;
                    self.travel =
                        (cfg.use_saved_location && !cfg.saved_map_name.trim().is_empty()).then(
                            || {
                                crate::travel::Travel::new(crate::MapDestination {
                                    map_id: cfg.saved_map_id,
                                    map_name: cfg.saved_map_name.clone(),
                                })
                            },
                        );
                }
            }
            AutoEngine::FarmQuai(runner) => runner.sync_config(&settings.auto_farm_quai),
            AutoEngine::RongThan(runner) => runner.sync_config(&settings.auto_rong_than),
            _ => {}
        }
    }

    pub fn display_telemetry(&self, now: u64, ctx: &AutoContext<'_>) -> Option<AutoDisplayTelemetry> {
        match &self.engine {
            AutoEngine::SanBoss(r) => Some(AutoDisplayTelemetry::SanBoss(r.telemetry(now, ctx.bag))),
            AutoEngine::FarmQuai(r) => Some(AutoDisplayTelemetry::FarmQuai(r.telemetry(now, ctx))),
            AutoEngine::RongThan(r) => Some(AutoDisplayTelemetry::RongThan(r.telemetry())),
            _ => None,
        }
    }

    pub fn reset_san_boss_stats(&mut self) {
        if let AutoEngine::SanBoss(runner) = &mut self.engine {
            runner.reset_stats();
        }
    }

    pub fn reset_trich_xuat_stats(&mut self) {
        if let AutoEngine::TrichXuat(runner) = &mut self.engine {
            runner.reset_stats();
        }
    }

    pub fn reset_farm_quai_stats(&mut self) {
        if let AutoEngine::FarmQuai(runner) = &mut self.engine {
            runner.reset_stats();
        }
    }

    pub fn reset_rong_than_stats(&mut self) {
        if let AutoEngine::RongThan(runner) = &mut self.engine {
            runner.reset_stats();
        }
    }

    pub fn seed_rong_than_count(&mut self, count: u64) {
        if let AutoEngine::RongThan(runner) = &mut self.engine {
            runner.seed_success_count(count);
        }
    }

    pub fn set_boss_sync_bus(&mut self, bus: std::sync::Arc<crate::BossSyncBus>) {
        if let AutoEngine::SanBoss(runner) = &mut self.engine {
            runner.set_sync_bus(bus);
        }
    }

    pub fn prepare_dragon_sleep(&mut self) {
        if let AutoEngine::RongThan(runner) = &mut self.engine {
            runner.prepare_dragon_sleep();
        }
        self.reconnecting = false;
        self.ready_since = None;
    }

    pub fn prepare_reconnect(&mut self, ctx: &AutoContext<'_>) {
        self.discard.reset();
        self.coupons.disconnected();
        if let Some(travel) = &mut self.travel {
            travel.disconnected();
        }
        if !self.reconnecting {
            match &mut self.engine {
                AutoEngine::MuaNhieu(r) => r.prepare_reconnect(ctx),
                AutoEngine::Npc(r) => r.prepare_reconnect(),
                AutoEngine::Gop(r) => r.prepare_reconnect(),
                AutoEngine::SanBoss(r) => r.prepare_reconnect(),
                AutoEngine::TrichXuat(r) => r.prepare_reconnect(),
                AutoEngine::FarmQuai(r) => r.prepare_reconnect(),
                AutoEngine::RongThan(r) => r.prepare_reconnect(),
                AutoEngine::DungNhanh(_) => {}
            }
        }
        self.reconnecting = true;
        self.ready_since = None;
    }

    pub fn prepare_death_recovery(&mut self, ctx: &AutoContext<'_>) {
        self.prepare_reconnect(ctx);
        self.wait_for_recovery_npc = true;
    }

    pub fn notify_farm_map_changed(&mut self, new_map_id: u8) {
        self.notify_farm_map_changed_named(new_map_id, "");
    }

    pub fn notify_farm_map_changed_named(&mut self, new_map_id: u8, new_map_name: &str) {
        if let AutoEngine::SanBoss(r) = &mut self.engine {
            r.on_map_id_changed(new_map_id);
        }
        if let AutoEngine::FarmQuai(r) = &mut self.engine {
            r.on_map_changed_named(new_map_id, new_map_name);
        }
        if let AutoEngine::RongThan(r) = &mut self.engine {
            r.on_map_changed(new_map_id);
        }
    }

    pub fn prepare_map_change(&mut self, ctx: &AutoContext<'_>) {
        if let AutoEngine::SanBoss(r) = &mut self.engine {
            r.on_map_changed();
            return;
        }
        if let AutoEngine::FarmQuai(_) | AutoEngine::RongThan(_) = &mut self.engine {
            return;
        }
        if !self.reconnecting {
            self.prepare_reconnect(ctx);
        }
    }

    pub fn travel_retry_available(&self) -> bool {
        self.travel
            .as_ref()
            .is_some_and(|travel| travel.retry_available())
    }

    /// Explicit retry keeps the existing runner, tab, counters and run config.
    pub fn retry_travel(&mut self) -> bool {
        self.travel.as_mut().is_some_and(|travel| travel.retry())
    }

    fn travel_gate(&mut self, now: u64, ctx: &AutoContext<'_>) -> Option<AutoTickOutput> {
        let travel = self.travel.as_ref()?;
        if ctx.map_id != travel.destination.map_id {
            if !self.reconnecting {
                self.prepare_reconnect(ctx);
            }
            self.ready_since = None;
            let kind = self.kind();
            return Some(self.travel.as_mut().unwrap().tick(now, kind, ctx));
        }
        if travel.active() {
            self.ready_since = None;
        }
        self.travel.as_mut().unwrap().arrived();
        None
    }

    fn waiting_to_resume(&self) -> AutoTickOutput {
        AutoTickOutput {
            status: AutoRunStatus::Paused {
                kind: self.kind(),
                reason:
                    "Chờ đăng nhập, dữ liệu nhân vật/bản đồ và ổn định trước khi tự tiếp tục Auto"
                        .into(),
            },
            ..Default::default()
        }
    }

    fn prepare_reconnect_engine(&mut self, ctx: &AutoContext<'_>) {
        match &mut self.engine {
            AutoEngine::MuaNhieu(r) => r.prepare_reconnect(ctx),
            AutoEngine::Gop(r) => r.prepare_reconnect(),
            AutoEngine::Npc(r) => r.prepare_reconnect(),
            AutoEngine::SanBoss(r) => r.prepare_reconnect(),
            AutoEngine::TrichXuat(r) => r.prepare_reconnect(),
            AutoEngine::FarmQuai(r) => r.prepare_reconnect(),
            AutoEngine::RongThan(r) => r.prepare_reconnect(),
            AutoEngine::DungNhanh(_) => {}
        }
    }

    fn discard_gate(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        settings: &ToolSettings,
    ) -> Option<AutoTickOutput> {
        if !self.coupons.can_yield() && !self.discard.active() {
            return None;
        }
        let was_active = self.discard.active();
        let kind = self.kind();
        let out = self.discard.tick(now, ctx, &settings.auto_discard, kind)?;
        if !was_active && self.discard.active() {
            self.prepare_reconnect_engine(ctx);
            self.coupons.disconnected();
        }
        Some(out)
    }

    fn coupon_output(&mut self, out: AutoTickOutput, settings: &ToolSettings) -> AutoTickOutput {
        if self.coupons.take_finished() {
            self.engine = AutoEngine::Gop(GopRunner::new(
                settings.auto_gop.clone(),
                settings.auto_dung_nhanh.follow_banh,
            ));
        }
        out
    }

    fn coupon_gate(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        settings: &ToolSettings,
    ) -> Option<AutoTickOutput> {
        if self.kind() != AutoKind::AutoGop {
            return None;
        }
        let out = self.coupons.tick(now, ctx, &settings.auto_gop)?;
        Some(self.coupon_output(out, settings))
    }

    pub fn tick(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        settings: &ToolSettings,
    ) -> AutoTickOutput {
        if ctx.is_dead {
            self.discard.reset();
            self.coupons.disconnected();
            self.ready_since = None;
            return AutoTickOutput {
                status: AutoRunStatus::Paused {
                    kind: self.kind(),
                    reason: "Nhân vật đang chết".into(),
                },
                ..Default::default()
            };
        }
        if let Some(out) = self.travel_gate(now, ctx) {
            return out;
        }
        if self.reconnecting {
            let required_npc = if self.coupons.active() {
                None
            } else {
                match &self.engine {
                    AutoEngine::MuaNhieu(r) => r.resume_npc(),
                    AutoEngine::Gop(r) => r.resume_npc(),
                    AutoEngine::Npc(r) => Some(r.resume_npc()),
                    AutoEngine::TrichXuat(r) => r.resume_npc(),
                    AutoEngine::DungNhanh(_)
                    | AutoEngine::SanBoss(_)
                    | AutoEngine::FarmQuai(_)
                    | AutoEngine::RongThan(_) => None,
                }
            };
            if let Some(id) = required_npc.filter(|_| self.wait_for_recovery_npc) {
                if !ctx.npcs.iter().any(|npc| i16::from(npc.template_id) == id) {
                    self.ready_since = None;
                    return AutoTickOutput {
                        status: AutoRunStatus::Paused {
                            kind: self.kind(),
                            reason: format!(
                                "Giữ tiến độ; chờ map đích có NPC {id} để tiếp tục Auto"
                            ),
                        },
                        ..Default::default()
                    };
                }
            }
            let since = *self.ready_since.get_or_insert(now);
            if now.saturating_sub(since) < AUTO_RESUME_DELAY_MS {
                return self.waiting_to_resume();
            }
            self.reconnecting = false;
            self.ready_since = None;
            self.wait_for_recovery_npc = false;
            if let Some(out) = self.discard_gate(now, ctx, settings) {
                return out;
            }
            if let Some(out) = self.coupon_gate(now, ctx, settings) {
                return out;
            }
            let mut out = match &mut self.engine {
                AutoEngine::DungNhanh(r) => r.tick(now, false, ctx.bag, &settings.auto_dung_nhanh),
                AutoEngine::MuaNhieu(r) => r.resume(now, ctx),
                AutoEngine::Npc(r) => r.resume(now, ctx),
                AutoEngine::Gop(r) => r.resume(now, ctx),
                AutoEngine::SanBoss(r) => r.tick(now, ctx),
                AutoEngine::TrichXuat(r) => r.resume(now, ctx),
                AutoEngine::FarmQuai(r) => r.tick(now, ctx),
                AutoEngine::RongThan(r) => r.tick(now, ctx),
            };
            if !out.stopped {
                out.log =
                    Some("Đã tự tiếp tục Auto sau khôi phục, giữ tiến độ lần chạy trước.".into());
            }
            return out;
        }
        if let Some(out) = self.discard_gate(now, ctx, settings) {
            return out;
        }
        if let Some(out) = self.coupon_gate(now, ctx, settings) {
            return out;
        }
        match &mut self.engine {
            AutoEngine::DungNhanh(r) => r.tick(now, false, ctx.bag, &settings.auto_dung_nhanh),
            AutoEngine::MuaNhieu(r) => r.tick(now, ctx),
            AutoEngine::Npc(r) => r.tick(now, ctx),
            AutoEngine::Gop(r) => r.tick(now, ctx),
            AutoEngine::SanBoss(r) => r.tick(now, ctx),
            AutoEngine::TrichXuat(r) => r.tick(now, ctx),
            AutoEngine::FarmQuai(r) => r.tick(now, ctx),
            AutoEngine::RongThan(r) => r.tick(now, ctx),
        }
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
        settings: &ToolSettings,
    ) -> AutoTickOutput {
        if ctx.is_dead {
            return self.tick(now, ctx, settings);
        }
        if self
            .travel
            .as_ref()
            .is_some_and(|t| ctx.map_id != t.destination.map_id || t.active())
        {
            if let AutoEvent::CapsuleMaps(maps) = event {
                if self.reconnecting
                    && self
                        .travel
                        .as_ref()
                        .is_some_and(|t| ctx.map_id != t.destination.map_id && t.active())
                {
                    let kind = self.kind();
                    return self.travel.as_mut().unwrap().on_list(now, kind, maps);
                }
            }
            // Discard NPC/input/info from the previous map, including the
            // event that first reveals that the character has been moved.
            return self.tick(now, ctx, settings);
        }
        if self.reconnecting {
            return self.waiting_to_resume();
        }
        if let AutoEvent::ItemAction(request) = event {
            if !self.discard.active() {
                if let AutoEngine::SanBoss(r) = &mut self.engine {
                    return r.on_event(now, ctx, AutoEvent::ItemAction(request));
                }
            }
            let kind = self.kind();
            return self
                .discard
                .confirm(now, ctx, &settings.auto_discard, request, kind);
        }
        if self.discard.active() {
            return running(self.kind(), "Chờ vứt đồ xong rồi tiếp tục Auto", "", vec![]);
        }
        if self.coupons.active() {
            let out = self.coupons.on_event(now, ctx, event);
            return self.coupon_output(out, settings);
        }
        if let Some(out) = self.coupon_gate(now, ctx, settings) {
            return out;
        }
        match &mut self.engine {
            AutoEngine::DungNhanh(r) => {
                if let AutoEvent::Info(text) = event {
                    if let Some(status) = r.on_server_info(text, &settings.auto_dung_nhanh) {
                        return AutoTickOutput {
                            status,
                            stopped: true,
                            ..Default::default()
                        };
                    }
                }
                running(AutoKind::AutoDungNhanh, "Chờ nhịp dùng", "", vec![])
            }
            AutoEngine::MuaNhieu(r) => r.on_event(now, ctx, event),
            AutoEngine::Npc(r) => r.on_event(now, ctx, event),
            AutoEngine::Gop(r) => r.on_event(now, ctx, event),
            AutoEngine::SanBoss(r) => r.on_event(now, ctx, event),
            AutoEngine::TrichXuat(r) => r.on_event(now, ctx, event),
            AutoEngine::FarmQuai(r) => r.on_event(now, ctx, event),
            AutoEngine::RongThan(r) => r.on_event(now, ctx, event),
        }
    }

    pub fn kind(&self) -> AutoKind {
        match &self.engine {
            AutoEngine::DungNhanh(_) => AutoKind::AutoDungNhanh,
            AutoEngine::MuaNhieu(_) => AutoKind::AutoMuaNhieu,
            AutoEngine::Npc(_) => AutoKind::NpcMenuHelper,
            AutoEngine::Gop(_) => AutoKind::AutoGop,
            AutoEngine::SanBoss(r) => r.kind(),
            AutoEngine::TrichXuat(_) => AutoKind::AutoTrichXuat,
            AutoEngine::FarmQuai(_) => AutoKind::AutoFarmQuai,
            AutoEngine::RongThan(_) => AutoKind::AutoRongThan,
        }
    }
}
