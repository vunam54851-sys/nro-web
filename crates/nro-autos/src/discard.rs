use crate::{
    automation::{running, AutoContext},
    AutoDiscardConfig, AutoKind, AutoTickOutput,
};
use nro_protocol::{build_use_item, ItemActionRequest};

#[derive(Clone)]
struct Pending {
    slot: usize,
    id: i16,
    quantity: i32,
    since: u64,
    confirmed: bool,
}

#[derive(Default)]
pub(crate) struct Discard {
    pending: Option<Pending>,
    next_at: u64,
    failures: u8,
}

impl Discard {
    pub fn reset(&mut self) {
        self.pending = None;
    }
    pub fn active(&self) -> bool {
        self.pending.is_some()
    }
    pub fn tick(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        cfg: &AutoDiscardConfig,
        kind: AutoKind,
    ) -> Option<AutoTickOutput> {
        if !cfg.enabled || ctx.is_dead {
            self.reset();
            return None;
        }
        if let Some(p) = self.pending.clone() {
            let same = ctx
                .bag
                .get(p.slot)
                .and_then(Option::as_ref)
                .is_some_and(|i| {
                    i.template_id == p.id
                        && i.quantity == p.quantity
                        && cfg.item_ids.contains(&i.template_id)
                });
            if !same {
                self.pending = None;
                self.failures = 0;
                self.next_at = now + cfg.delay_ms.clamp(100, 60000) as u64;
                return None;
            }
            if now.saturating_sub(p.since) < 2500 {
                return Some(running(
                    kind,
                    "Chờ server xác nhận vứt đồ/cập nhật túi",
                    format!("ID {} · ô {}", p.id, p.slot),
                    vec![],
                ));
            }
            self.pending = None;
            self.failures = self.failures.saturating_add(1);
            self.next_at = now
                + if self.failures >= 3 {
                    30000
                } else {
                    cfg.delay_ms.clamp(100, 60000) as u64
                };
            let mut out = running(
                kind,
                "Bỏ qua lần vứt đồ chưa được server xác nhận",
                "",
                vec![],
            );
            out.log = Some("Vứt đồ hết thời gian chờ; không xác nhận lại gói cũ, tiếp tục Auto. Sau 3 lỗi nghỉ 30s.".into());
            return Some(out);
        }
        if now < self.next_at {
            return None;
        }
        let (slot, item) = ctx.bag.iter().enumerate().find_map(|(slot, item)| {
            item.as_ref()
                .filter(|i| {
                    slot < 255
                        && i.index_ui == slot
                        && i.quantity > 0
                        && cfg.item_ids.contains(&i.template_id)
                })
                .map(|i| (slot, i))
        })?;
        self.pending = Some(Pending {
            slot,
            id: item.template_id,
            quantity: item.quantity,
            since: now,
            confirmed: false,
        });
        Some(running(
            kind,
            "Yêu cầu vứt vật phẩm trong danh sách",
            format!("ID {} · số lượng {}", item.template_id, item.quantity),
            vec![build_use_item(1, 1, slot as u8 as i8, -1)],
        ))
    }

    pub fn confirm(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        cfg: &AutoDiscardConfig,
        request: &ItemActionRequest,
        kind: AutoKind,
    ) -> AutoTickOutput {
        let mut packets = vec![];
        if let Some(p) = self.pending.as_mut() {
            let valid = cfg.enabled
                && !ctx.is_dead
                && !p.confirmed
                && now.saturating_sub(p.since) < 2500
                && request.action != 0
                && request.where_loc == 1
                && request.slot as u8 as usize == p.slot
                && ctx
                    .bag
                    .get(p.slot)
                    .and_then(Option::as_ref)
                    .is_some_and(|i| {
                        i.index_ui == p.slot
                            && i.template_id == p.id
                            && i.quantity == p.quantity
                            && cfg.item_ids.contains(&i.template_id)
                    });
            if valid {
                p.confirmed = true;
                p.since = now;
                packets.push(build_use_item(2, 1, request.slot, -1));
            }
        }
        running(kind, "Chờ xác nhận vứt đồ hợp lệ từ server", "", packets)
    }
}
