use crate::automation::*;
use crate::{AutoKind, AutoMuaNhieuConfig, AutoTickOutput};
use nro_protocol::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    Enabling,
    Ready,
    Input,
    Menu,
    Shop,
    Cooldown,
    Done,
}

pub struct BuyManyRunner {
    cfg: AutoMuaNhieuConfig,
    phase: Phase,
    at: u64,
    retries: u8,
    batches: u64,
    total: u64,
    enable_attempts: u8,
    shop_npc: Option<i16>,
    reopen_shop: bool,
}

impl BuyManyRunner {
    pub fn resume_npc(&self) -> Option<i16> {
        self.shop_npc
    }

    pub fn new(mut cfg: AutoMuaNhieuConfig) -> Self {
        cfg.batch_quantity = cfg.batch_quantity.clamp(1, 1000);
        cfg.delay_ms = cfg.delay_ms.clamp(20, 60_000);
        let shop_npc = cfg.target_npc_id;
        Self {
            cfg,
            phase: Phase::Start,
            at: 0,
            retries: 0,
            batches: 0,
            total: 0,
            enable_attempts: 0,
            shop_npc,
            reopen_shop: false,
        }
    }
    fn output(&self, packets: Vec<Message>) -> AutoTickOutput {
        let step = match self.phase {
            Phase::Start => "Chuẩn bị",
            Phase::Enabling => "Chờ bật mua nhiều",
            Phase::Ready => "Chuẩn bị mua",
            Phase::Input => "Chờ ô nhập số lượng",
            Phase::Menu => "Mở lại menu NPC sau reconnect",
            Phase::Shop => "Mở lại cửa hàng sau reconnect",
            Phase::Cooldown => "Chờ đợt tiếp theo",
            Phase::Done => "Đã dừng",
        };
        running(
            AutoKind::AutoMuaNhieu,
            step,
            format!("Đã gửi {} đợt / {} vật phẩm", self.batches, self.total),
            packets,
        )
    }
    pub fn prepare_reconnect(&mut self, ctx: &AutoContext<'_>) {
        if self.shop_npc.is_none() {
            self.shop_npc = ctx.focused_npc;
        }
        // Legacy presets do not store the shop NPC. These two item/NPC pairs
        // are verified by the existing Gop shop routes; other items require
        // selecting their shop in the UI or configuring the NPC explicitly.
        if self.shop_npc.is_none() {
            self.shop_npc = match self.cfg.target_item_id {
                1581 => Some(56),
                1337 => Some(92),
                _ => None,
            };
        }
        self.reopen_shop = true;
        if self.phase != Phase::Done {
            self.phase = Phase::Start;
        }
    }
    pub fn resume(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.at = now;
        self.retries = 0;
        self.enable_attempts = 0;
        self.tick(now, ctx)
    }
    fn stop(&mut self, reason: impl Into<String>) -> AutoTickOutput {
        self.phase = Phase::Done;
        stopped(AutoKind::AutoMuaNhieu, reason)
    }
    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if self.shop_npc.is_none() {
            self.shop_npc = ctx.focused_npc;
        }
        let mut packets = vec![];
        match self.phase {
            Phase::Start => {
                if self.cfg.target_item_id < 0
                    || self.cfg.target_item_id > i16::MAX as i32
                    || !matches!(self.cfg.target_buy_type, 0 | 1 | 3)
                    || self.cfg.target_batches < 0
                {
                    return self.stop("ID vật phẩm, loại mua hoặc số đợt không hợp lệ");
                }
                self.at = now;
                if ctx.bulk_buy_enabled {
                    self.phase = Phase::Ready;
                } else {
                    self.enable_attempts += 1;
                    packets.push(build_chat("muanhieu"));
                    self.phase = Phase::Enabling;
                }
            }
            Phase::Enabling if now.saturating_sub(self.at) >= 350 => self.phase = Phase::Ready,
            Phase::Cooldown if now.saturating_sub(self.at) >= self.cfg.delay_ms as u64 => {
                self.phase = Phase::Ready
            }
            Phase::Input | Phase::Menu | Phase::Shop if now.saturating_sub(self.at) >= 2500 => {
                self.retries += 1;
                if self.retries > 2 {
                    return self.stop("Quá thời gian chờ ô nhập số lượng (-125) sau 2 lần thử lại. Hãy mở lại shop.");
                }
                self.phase = Phase::Ready;
            }
            Phase::Done => return self.stop("Đã dừng Auto Mua Nhiều"),
            _ => {}
        }
        if self.phase == Phase::Ready {
            if self.reopen_shop {
                let Some(id) = self.shop_npc else {
                    return self.stop("Không xác định được NPC cửa hàng trước khi mất kết nối. Hãy mở shop và Bắt đầu lại.");
                };
                return match ctx.open_npc(id) {
                    Ok(out) => {
                        self.phase = Phase::Menu;
                        self.at = now;
                        self.output(out)
                    }
                    Err(e) => self.stop(e),
                };
            }
            packets.push(build_buy_item(
                self.cfg.target_buy_type,
                self.cfg.target_item_id as i16,
                0,
            ));
            self.phase = Phase::Input;
            self.at = now;
        }
        self.output(packets)
    }
    pub fn on_event(
        &mut self,
        now: u64,
        _ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        match event {
            AutoEvent::Menu(menu)
                if self.phase == Phase::Menu && Some(menu.npc_id) == self.shop_npc =>
            {
                let Some(option) = menu.options.iter().position(|s| {
                    let s = normalized(s);
                    s.contains("cửa hàng") || s.contains("shop")
                }) else {
                    return self.stop("Menu sau reconnect không có lựa chọn cửa hàng");
                };
                self.phase = Phase::Shop;
                self.at = now;
                return self.output(vec![build_confirm_menu(menu.npc_id, option as u8 as i8)]);
            }
            AutoEvent::Shop(shop) if self.phase == Phase::Shop => {
                let Some(item) = shop.find(self.cfg.target_item_id) else {
                    return self.stop("Cửa hàng sau reconnect không có vật phẩm đang mua");
                };
                if !matches!(shop.shop_type, 0 | 3 | 8) || item.buy_type != self.cfg.target_buy_type
                {
                    return self.stop("Loại tiền/cửa hàng đã thay đổi sau reconnect; hãy kiểm tra lại cấu hình mua");
                }
                self.reopen_shop = false;
                self.phase = Phase::Input;
                self.at = now;
                return self.output(vec![build_buy_item(
                    self.cfg.target_buy_type,
                    self.cfg.target_item_id as i16,
                    0,
                )]);
            }
            AutoEvent::Input(input) if self.phase == Phase::Input => {
                if !is_quantity_input(input) {
                    return self
                        .stop("Ô nhập không phải số lượng; dừng để tránh trả lời nhầm biểu mẫu.");
                }
                let value = self.cfg.batch_quantity.to_string();
                let packets = vec![build_client_input(&[&value])];
                self.batches += 1;
                self.total += self.cfg.batch_quantity as u64;
                self.retries = 0;
                self.at = now;
                self.phase = Phase::Cooldown;
                if self.cfg.target_batches > 0 && self.batches >= self.cfg.target_batches as u64 {
                    let mut out = self.stop(format!(
                        "Đã gửi đủ {} đợt ({} vật phẩm); số nhận thực tế theo hành trang server.",
                        self.batches, self.total
                    ));
                    out.packets = packets;
                    return out;
                }
                return self.output(packets);
            }
            AutoEvent::Info(text) => {
                if self.cfg.auto_stop_on_error && resource_error(text) {
                    return self.stop(format!("Dừng Auto Mua: {text}"));
                }
                let lower = normalized(text);
                if lower.contains("tắt auto mua") || lower.contains("đã tắt auto mua") {
                    self.enable_attempts += 1;
                    if self.enable_attempts > 3 {
                        return self.stop("Server liên tục tắt mua nhiều; dừng sau 3 lần bật lại.");
                    }
                    self.phase = Phase::Enabling;
                    self.at = now;
                    return self.output(vec![build_chat("muanhieu")]);
                }
            }
            _ => {}
        }
        self.output(vec![])
    }
}
