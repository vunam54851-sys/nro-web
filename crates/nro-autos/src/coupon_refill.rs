use crate::{automation::*, AutoGopConfig, AutoKind, AutoTickOutput};
use nro_protocol::*;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Open,
    Enable,
    Menu,
    Shop,
    Input,
    Confirm,
    Reconcile,
    Cooldown,
    Ready,
}

#[derive(Default)]
pub(crate) struct CouponRefill {
    phase: Phase,
    cfg: AutoGopConfig,
    at: u64,
    deadline: u64,
    next_at: u64,
    retries: u8,
    enable_attempts: u8,
    before: i64,
    buy_type: i8,
    finished: bool,
    need_enable: bool,
}

impl CouponRefill {
    pub fn retry_after(&self) -> u64 {
        self.next_at
    }
    pub fn defer_until(&mut self, at: u64) {
        self.next_at = self.next_at.max(at);
    }
    pub fn active(&self) -> bool {
        self.phase != Phase::Idle
    }
    pub fn can_yield(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Open | Phase::Ready)
    }
    pub fn take_finished(&mut self) -> bool {
        std::mem::take(&mut self.finished)
    }
    pub fn disconnected(&mut self) {
        self.phase = match self.phase {
            Phase::Idle => Phase::Idle,
            Phase::Confirm | Phase::Reconcile => Phase::Reconcile,
            _ => Phase::Open,
        };
        self.at = 0;
    }
    fn output(&self, ctx: &AutoContext<'_>, packets: Vec<Message>) -> AutoTickOutput {
        running(
            AutoKind::AutoGop,
            "Bổ sung phiếu giảm giá 459 tại Santa",
            format!("Trong túi: {} / {}", ctx.count(459), self.cfg.coupon_target),
            packets,
        )
    }
    fn finish(&mut self, now: u64, ctx: &AutoContext<'_>, reason: &str) -> AutoTickOutput {
        self.phase = Phase::Idle;
        self.next_at =
            now.saturating_add(self.cfg.coupon_retry_seconds.clamp(10, 3600) as u64 * 1000);
        self.finished = true;
        let mut out = self.output(ctx, vec![]);
        out.log = Some(format!(
            "Phiếu 459: {reason}. Tiếp tục bằng lượt Gộp mới; không tự dừng Auto."
        ));
        out
    }
    pub fn tick(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        cfg: &AutoGopConfig,
    ) -> Option<AutoTickOutput> {
        if !self.active() {
            if !cfg.coupon_refill_enabled || ctx.count(459) != 0 || now < self.next_at {
                return None;
            }
            self.cfg = cfg.clone();
            self.cfg.coupon_target = self.cfg.coupon_target.clamp(1, 1000000);
            self.cfg.coupon_batch = self.cfg.coupon_batch.clamp(1, 1000);
            self.cfg.coupon_delay_ms = self.cfg.coupon_delay_ms.clamp(50, 60000);
            self.retries = 0;
            self.enable_attempts = 0;
            self.need_enable = false;
            let batches = (self.cfg.coupon_target as u64).div_ceil(self.cfg.coupon_batch as u64);
            self.deadline = now.saturating_add(
                (batches * (self.cfg.coupon_delay_ms as u64 + 2500) + 10000).clamp(30000, 3600000),
            );
            self.phase = Phase::Open;
        }
        if ctx.count(459) >= i64::from(self.cfg.coupon_target) {
            return Some(self.finish(now, ctx, "đã nhận đủ số phiếu mục tiêu từ server"));
        }
        if now >= self.deadline {
            return Some(self.finish(now, ctx, "hết thời gian mua, bỏ qua bước bổ sung"));
        }
        if ctx.is_dead {
            return Some(self.output(ctx, vec![]));
        }
        if self.phase == Phase::Reconcile {
            if ctx.count(459) > self.before {
                self.phase = Phase::Open;
            } else {
                return Some(self.finish(
                    now,
                    ctx,
                    "Mất kết nối trước xác nhận mua, không phát lại lệnh cũ",
                ));
            }
        }
        match self.phase {
            Phase::Open => {
                if !ctx.npcs.iter().any(|n| n.template_id == 39) {
                    return Some(self.finish(now, ctx, "map không có Santa 39, bỏ qua mua phiếu"));
                }
                if self.need_enable && self.enable_attempts >= 3 {
                    return Some(self.finish(
                        now,
                        ctx,
                        "Server liên tục tắt mua nhanh, bỏ qua mua phiếu",
                    ));
                }
                if self.need_enable || (!ctx.bulk_buy_enabled && self.enable_attempts == 0) {
                    self.need_enable = false;
                    self.enable_attempts += 1;
                    self.phase = Phase::Enable;
                    self.at = now;
                    return Some(self.output(ctx, vec![build_chat("muanhieu")]));
                }
                match ctx.open_npc(39) {
                    Ok(packets) => {
                        self.phase = Phase::Menu;
                        self.at = now;
                        return Some(self.output(ctx, packets));
                    }
                    Err(_) => {
                        return Some(self.finish(now, ctx, "không mở được Santa, bỏ qua mua phiếu"))
                    }
                }
            }
            Phase::Ready => {
                if !ctx.npcs.iter().any(|n| n.template_id == 39) {
                    return Some(self.finish(
                        now,
                        ctx,
                        "Santa không còn trong map, bỏ qua mua phiếu",
                    ));
                }
                self.phase = Phase::Input;
                self.at = now;
                return Some(self.output(ctx, vec![build_buy_item(self.buy_type, 459, 0)]));
            }
            Phase::Enable if now.saturating_sub(self.at) >= 350 => {
                self.phase = Phase::Open;
            }
            Phase::Confirm if ctx.count(459) > self.before => {
                self.phase = Phase::Cooldown;
                self.at = now;
                self.retries = 0;
            }
            Phase::Cooldown if now.saturating_sub(self.at) >= self.cfg.coupon_delay_ms as u64 => {
                self.phase = if self.need_enable {
                    Phase::Open
                } else {
                    Phase::Ready
                };
            }
            Phase::Menu | Phase::Shop | Phase::Input | Phase::Confirm
                if now.saturating_sub(self.at) >= 2500 =>
            {
                // A submitted quantity may still be processed late. Never replay
                // an unconfirmed purchase; hand control back to Gop instead.
                if self.phase == Phase::Confirm {
                    return Some(self.finish(
                        now,
                        ctx,
                        "chưa nhận phiếu sau lệnh mua, không gửi trùng",
                    ));
                }
                self.retries += 1;
                if self.retries > 2 {
                    return Some(self.finish(
                        now,
                        ctx,
                        "menu/shop không phản hồi sau 2 lần thử, bỏ qua",
                    ));
                }
                self.phase = Phase::Open;
            }
            _ => {}
        }
        Some(self.output(ctx, vec![]))
    }
    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        if !self.active() || ctx.is_dead {
            return self.output(ctx, vec![]);
        }
        match event {
            AutoEvent::Menu(menu) if self.phase == Phase::Menu && menu.npc_id == 39 => {
                let valid = menu
                    .options
                    .get(1)
                    .is_some_and(|s| crate::travel::map_key(s).contains("tiem hong ngoc"));
                if !valid {
                    return self.finish(
                        now,
                        ctx,
                        "lựa chọn thứ hai của Santa không phải Tiệm hồng ngọc",
                    );
                }
                self.phase = Phase::Shop;
                self.at = now;
                return self.output(ctx, vec![build_confirm_menu(39, 1)]);
            }
            AutoEvent::Shop(shop) if self.phase == Phase::Shop => {
                let item = shop
                    .tabs
                    .iter()
                    .filter(|t| crate::travel::map_key(&t.name).contains("quy doi"))
                    .flat_map(|t| t.items.iter().flatten())
                    .find(|i| i.template_id == 459);
                let Some(item) = item.filter(|i| {
                    matches!(shop.shop_type, 0 | 3 | 8) && matches!(i.buy_type, 0 | 1 | 3)
                }) else {
                    return self.finish(now, ctx, "tab Quy đổi không có phiếu 459 hợp lệ");
                };
                self.buy_type = item.buy_type;
                self.phase = Phase::Input;
                self.at = now;
                return self.output(ctx, vec![build_buy_item(self.buy_type, 459, 0)]);
            }
            AutoEvent::Input(input) if self.phase == Phase::Input => {
                if !is_quantity_input(input) {
                    return self.finish(now, ctx, "biểu mẫu không phải số lượng, bỏ qua");
                }
                self.before = ctx.count(459);
                let quantity = (i64::from(self.cfg.coupon_target) - self.before)
                    .min(i64::from(self.cfg.coupon_batch));
                if quantity <= 0 {
                    return self.finish(now, ctx, "túi đã đủ phiếu");
                }
                self.phase = Phase::Confirm;
                self.at = now;
                return self.output(ctx, vec![build_client_input(&[&quantity.to_string()])]);
            }
            AutoEvent::Info(text) if resource_error(text) => {
                return self.finish(now, ctx, "thiếu tài nguyên/đầy túi, bỏ qua mua phiếu")
            }
            AutoEvent::Info(text) if normalized(text).contains("tắt auto mua") => {
                self.need_enable = true;
                if self.phase == Phase::Confirm {
                    return self.output(ctx, vec![]);
                }
                if self.enable_attempts >= 3 {
                    return self.finish(now, ctx, "server liên tục tắt mua nhanh, bỏ qua");
                }
                self.enable_attempts += 1;
                self.need_enable = false;
                self.phase = Phase::Enable;
                self.at = now;
                return self.output(ctx, vec![build_chat("muanhieu")]);
            }
            _ => {}
        }
        self.output(ctx, vec![])
    }
}
