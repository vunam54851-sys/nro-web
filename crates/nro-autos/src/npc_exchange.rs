use crate::automation::*;
use crate::{AutoKind, AutoTickOutput, NpcMenuHelperConfig};
use nro_protocol::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    Root,
    Choices,
    Input,
    Cooldown,
    Done,
}

pub struct NpcExchangeRunner {
    cfg: NpcMenuHelperConfig,
    phase: Phase,
    at: u64,
    retries: u8,
    pub batches: u64,
}

impl NpcExchangeRunner {
    pub fn resume_npc(&self) -> i16 {
        self.npc_id()
    }

    pub fn new(cfg: NpcMenuHelperConfig) -> Self {
        Self {
            cfg,
            phase: Phase::Start,
            at: 0,
            retries: 0,
            batches: 0,
        }
    }
    pub fn prepare_reconnect(&mut self) {
        if self.phase != Phase::Done {
            self.phase = Phase::Start;
        }
    }
    pub fn resume(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.at = now;
        self.retries = 0;
        self.tick(now, ctx)
    }
    fn npc_id(&self) -> i16 {
        if self.cfg.selected_tab == 0 {
            66
        } else {
            18
        }
    }
    fn output(&self, packets: Vec<Message>) -> AutoTickOutput {
        let step = match self.phase {
            Phase::Start => "Chuẩn bị",
            Phase::Root => "Chờ menu NPC",
            Phase::Choices => "Chờ menu đổi",
            Phase::Input => "Chờ ô nhập số lượng",
            Phase::Cooldown => "Chờ đợt tiếp theo",
            Phase::Done => "Đã dừng",
        };
        running(
            AutoKind::NpcMenuHelper,
            format!("NPC {} / {step}", self.npc_id()),
            format!("Đã gửi {} đợt", self.batches),
            packets,
        )
    }
    fn stop(&mut self, text: impl Into<String>) -> AutoTickOutput {
        self.phase = Phase::Done;
        stopped(AutoKind::NpcMenuHelper, text)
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
    fn complete_batch(&mut self, now: u64, packets: Vec<Message>) -> AutoTickOutput {
        self.batches += 1;
        self.retries = 0;
        self.at = now;
        self.phase = Phase::Cooldown;
        let limit = if self.cfg.selected_tab == 0 {
            self.cfg.target_batches_banh
        } else {
            self.cfg.target_batches_zeno
        };
        if limit > 0 && self.batches >= limit as u64 {
            let mut out = self.stop(format!(
                "Đã gửi đủ {} đợt đổi; kết quả thực tế theo server.",
                self.batches
            ));
            out.packets = packets;
            out
        } else {
            self.output(packets)
        }
    }
    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        match self.phase {
            Phase::Start => {
                if !matches!(self.cfg.selected_tab, 0 | 1)
                    || !(0..=4).contains(&self.cfg.point_index)
                    || self.cfg.input_quantity <= 0
                    || self.cfg.target_batches_banh < 0
                    || self.cfg.target_batches_zeno < 0
                {
                    return self.stop("Cấu hình NPC Menu không hợp lệ");
                }
                return self.open(now, ctx);
            }
            Phase::Cooldown => {
                let delay = if self.cfg.selected_tab == 0 {
                    self.cfg.delay_banh_ms
                } else {
                    self.cfg.delay_zeno_ms
                }
                .clamp(50, 60_000) as u64;
                if now.saturating_sub(self.at) >= delay {
                    return self.open(now, ctx);
                }
            }
            Phase::Root | Phase::Choices | Phase::Input if now.saturating_sub(self.at) >= 2500 => {
                self.retries += 1;
                if self.retries > 2 {
                    return self.stop("NPC không trả lời sau 2 lần thử lại");
                }
                return self.open(now, ctx);
            }
            Phase::Done => return self.stop("Đã dừng NPC Menu Helper"),
            _ => {}
        }
        self.output(vec![])
    }
    pub fn on_event(
        &mut self,
        now: u64,
        _ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        match event {
            AutoEvent::Info(text) if resource_error(text) => {
                return self.stop(format!("Dừng đổi NPC: {text}"))
            }
            AutoEvent::Menu(menu) if menu.npc_id == self.npc_id() => {
                if self.phase == Phase::Root {
                    let needle = if self.cfg.selected_tab == 0 {
                        "đổi điểm"
                    } else {
                        "đổi tiên phù"
                    };
                    if let Some(index) = menu
                        .options
                        .iter()
                        .position(|s| normalized(s).contains(needle))
                    {
                        self.phase = Phase::Choices;
                        self.at = now;
                        return self
                            .output(vec![build_confirm_menu(menu.npc_id, index as u8 as i8)]);
                    }
                    return self.stop(format!("Menu NPC {} không có mục {needle}", menu.npc_id));
                }
                if self.phase == Phase::Choices {
                    // Duplicate root responses must not be treated as the submenu.
                    if menu.options.iter().any(|s| {
                        normalized(s).contains(if self.cfg.selected_tab == 0 {
                            "đổi điểm"
                        } else {
                            "đổi tiên phù"
                        })
                    }) {
                        return self.output(vec![]);
                    }
                    if self.cfg.selected_tab == 0 {
                        let index = self.cfg.point_index as usize;
                        if index >= menu.options.len() {
                            return self.stop("Menu đổi điểm thiếu mốc đã chọn");
                        }
                        return self.complete_batch(now, vec![build_confirm_menu(66, index as i8)]);
                    }
                    let Some(index) = menu.options.iter().position(|s| {
                        let lower = normalized(s);
                        lower.contains("zeno") || lower.contains("tiên phù")
                    }) else {
                        return self.stop("Menu Karin thiếu lựa chọn Tiên Phù Zeno");
                    };
                    self.phase = Phase::Input;
                    self.at = now;
                    return self.output(vec![build_confirm_menu(18, index as u8 as i8)]);
                }
            }
            AutoEvent::Input(input) if self.phase == Phase::Input && self.cfg.selected_tab == 1 => {
                if !is_quantity_input(input) {
                    return self.stop("NPC trả ô nhập không phải số lượng");
                }
                return self.complete_batch(
                    now,
                    vec![build_client_input(&[&self.cfg.input_quantity.to_string()])],
                );
            }
            _ => {}
        }
        self.output(vec![])
    }
}

pub fn parse_points(menu: &NpcMenuPacket) -> Option<i64> {
    if menu.npc_id != 66
        || !menu
            .options
            .iter()
            .any(|s| normalized(s).contains("đổi điểm"))
    {
        return None;
    }
    let text = normalized(&menu.say);
    for prefix in [
        "đang có",
        "hiện có",
        "hiện tại",
        "bạn có",
        "số điểm",
        "điểm của bạn",
        "điểm sự kiện",
        "điểm tích lũy",
        "điểm bánh",
        "điểm hiện có",
    ] {
        if let Some((_, after)) = text.split_once(prefix) {
            let after = after.trim_start_matches(|c: char| c.is_whitespace() || c == ':');
            let after = after.strip_prefix("là ").unwrap_or(after);
            let digits: String = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
                .filter(|c| c.is_ascii_digit())
                .collect();
            if let Ok(points) = digits.parse::<i64>() {
                return Some(points);
            }
        }
    }
    None
}
