//! State machine cho `AutoDungNhanh` (đối chiếu từ `DecompiledSource/Game1.Mod/AutoDungNhanh.cs`).

use nro_protocol::{build_use_item, BagItem, Message};

use crate::{
    AutoDungNhanhConfig, AutoKind, AutoRunStatus, DragonWishCompleted, FarmQuaiTelemetry,
    RongThanTelemetry, SanBossTelemetry, TrichXuatTelemetry,
};

#[derive(Debug, Default)]
pub struct AutoTickOutput {
    pub packets: Vec<Message>,
    pub status: AutoRunStatus,
    pub stopped: bool,
    pub log: Option<String>,
    pub logs: Vec<String>,
    pub san_boss_stats: Option<SanBossTelemetry>,
    pub trich_xuat_stats: Option<TrichXuatTelemetry>,
    pub farm_quai_stats: Option<FarmQuaiTelemetry>,
    pub rong_than_stats: Option<RongThanTelemetry>,
    pub dragon_cooldown_secs: Option<u64>,
    pub dragon_sleep_secs: Option<u64>,
    pub dragon_wish_completed: Option<DragonWishCompleted>,
}

#[derive(Debug, Clone)]
pub struct AutoDungNhanhRunner {
    cursor: usize,
    used_count: u64,
    last_use_ms: Option<u64>,
    active_items: Vec<i16>,
}

impl AutoDungNhanhRunner {
    pub fn new(cfg: &AutoDungNhanhConfig) -> Self {
        Self {
            cursor: 0,
            used_count: 0,
            last_use_ms: None,
            active_items: cfg.item_ids.clone(),
        }
    }

    pub fn sync_config(&mut self, cfg: &AutoDungNhanhConfig) {
        self.active_items = cfg.item_ids.clone();
        if self.cursor >= self.active_items.len() {
            self.cursor = 0;
        }
    }

    /// Xử lý thông báo từ server (`InfoMe`) để dừng an toàn khi đầy rương.
    pub fn on_server_info(&self, text: &str, cfg: &AutoDungNhanhConfig) -> Option<AutoRunStatus> {
        if !cfg.stop_on_bag_full {
            return None;
        }
        let lower = text.to_lowercase();
        if lower.contains("hành trang đã đầy")
            || lower.contains("hành trang đầy")
            || lower.contains("không đủ chỗ trống")
            || lower.contains("đầy rương")
        {
            return Some(AutoRunStatus::Stopped {
                kind: AutoKind::AutoDungNhanh,
                reason: format!("Đầy hành trang ({text})"),
            });
        }
        None
    }

    /// Thực hiện 1 nhịp tick theo `now_ms`, trả về gói tin cần gửi & trạng thái mới.
    pub fn tick(
        &mut self,
        now_ms: u64,
        is_dead: bool,
        bag: &[Option<BagItem>],
        cfg: &AutoDungNhanhConfig,
    ) -> AutoTickOutput {
        if is_dead {
            return AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Paused {
                    kind: AutoKind::AutoDungNhanh,
                    reason: "Nhân vật đang chết".to_string(),
                },
                stopped: false,
                log: None,
                ..Default::default()
            };
        }

        if self.active_items.is_empty() {
            return AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Stopped {
                    kind: AutoKind::AutoDungNhanh,
                    reason: "Danh sách vật phẩm trống".to_string(),
                },
                stopped: true,
                log: Some("Auto Dùng Nhanh dừng: chưa cấu hình ID vật phẩm.".to_string()),
                ..Default::default()
            };
        }

        let delay = cfg.delay_ms.clamp(5, 60_000);
        let batch = cfg.batch_size.clamp(1, 4) as usize;
        if self
            .last_use_ms
            .is_some_and(|last| now_ms.saturating_sub(last) < delay)
        {
            return AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Running {
                    kind: AutoKind::AutoDungNhanh,
                    step: "Đang chờ nhịp delay".to_string(),
                    progress: format!("Đã dùng: {}", self.used_count),
                },
                stopped: false,
                log: None,
                ..Default::default()
            };
        }

        // Xoay vòng round-robin tìm item đang có trong hành trang
        let len = self.active_items.len();
        let mut chosen: Option<(usize, i16, usize)> = None;
        let mut to_remove = Vec::new();

        for offset in 0..len {
            let idx = (self.cursor + offset) % len;
            let item_id = self.active_items[idx];
            if let Some(slot) = find_bag_slot(bag, item_id) {
                chosen = Some((idx, item_id, slot));
                break;
            } else if cfg.auto_remove_when_empty && !cfg.continuous_run {
                to_remove.push(item_id);
            }
        }

        if !to_remove.is_empty() {
            self.active_items.retain(|id| !to_remove.contains(id));
            if self.cursor >= self.active_items.len() {
                self.cursor = 0;
            }
        }

        if let Some((idx, item_id, slot)) = chosen {
            let slot_qty = bag
                .get(slot)
                .and_then(|s| s.as_ref())
                .map_or(0, |it| it.quantity)
                .max(0) as usize;
            let send_count = batch.min(slot_qty).max(1);
            self.cursor = (idx + 1) % self.active_items.len().max(1);
            self.last_use_ms = Some(now_ms);
            self.used_count += send_count as u64;
            let pkt = build_use_item(0, 1, slot as i8, -1);
            let step = if send_count > 1 {
                format!("Dùng ID {item_id} ×{send_count} (ô {slot})")
            } else {
                format!("Dùng ID {item_id} (ô {slot})")
            };
            return AutoTickOutput {
                packets: vec![pkt; send_count],
                status: AutoRunStatus::Running {
                    kind: AutoKind::AutoDungNhanh,
                    step,
                    progress: format!("Đã dùng: {}", self.used_count),
                },
                stopped: false,
                log: None,
                ..Default::default()
            };
        }

        if cfg.continuous_run {
            AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Paused {
                    kind: AutoKind::AutoDungNhanh,
                    reason: "Hết vật phẩm — đang chờ có đồ mới".to_string(),
                },
                stopped: false,
                log: None,
                ..Default::default()
            }
        } else {
            AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Stopped {
                    kind: AutoKind::AutoDungNhanh,
                    reason: "Đã dùng hết vật phẩm trong danh sách".to_string(),
                },
                stopped: true,
                log: Some(format!(
                    "Auto Dùng Nhanh hoàn tất (tổng đã dùng: {}).",
                    self.used_count
                )),
                ..Default::default()
            }
        }
    }
}

fn find_bag_slot(bag: &[Option<BagItem>], template_id: i16) -> Option<usize> {
    bag.iter().enumerate().find_map(|(i, slot)| {
        slot.as_ref()
            .filter(|it| it.template_id == template_id && it.quantity > 0)
            .map(|_| i)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nro_protocol::ITEM_ID_RUONG_HONG_NGOC;

    fn make_item(slot: usize, id: i16, qty: i32) -> Option<BagItem> {
        Some(BagItem {
            index_ui: slot,
            template_id: id,
            quantity: qty,
            info: String::new(),
            content: String::new(),
            options: Vec::new(),
        })
    }

    #[test]
    fn uses_1581_respecting_delay_and_stops_when_empty() {
        let cfg = AutoDungNhanhConfig {
            delay_ms: 200,
            batch_size: 1,
            continuous_run: false,
            stop_on_bag_full: true,
            auto_remove_when_empty: false,
            follow_banh: false,
            item_ids: vec![ITEM_ID_RUONG_HONG_NGOC],
        };
        let mut runner = AutoDungNhanhRunner::new(&cfg);
        let bag = vec![None, make_item(1, ITEM_ID_RUONG_HONG_NGOC, 5)];

        // Nhịp 1: gửi gói useItem(-43) đúng ô 1
        let out1 = runner.tick(1000, false, &bag, &cfg);
        assert_eq!(out1.packets.len(), 1);
        assert_eq!(out1.packets[0].cmd, -43);
        assert!(!out1.stopped);

        // Quá sớm (chưa đủ 200ms) -> không gửi gói
        let out2 = runner.tick(1100, false, &bag, &cfg);
        assert!(out2.packets.is_empty());

        // Đủ 200ms, nhưng nhân vật đang chết -> Paused
        let out3 = runner.tick(1250, true, &bag, &cfg);
        assert!(out3.packets.is_empty());
        assert!(matches!(out3.status, AutoRunStatus::Paused { .. }));

        // Hết đồ và continuous_run=false -> Stopped
        let empty_bag: Vec<Option<BagItem>> = vec![None, None];
        let out4 = runner.tick(1500, false, &empty_bag, &cfg);
        assert!(out4.stopped);
        assert!(matches!(out4.status, AutoRunStatus::Stopped { .. }));
    }

    #[test]
    fn stops_on_bag_full_server_info() {
        let cfg = AutoDungNhanhConfig::default();
        let runner = AutoDungNhanhRunner::new(&cfg);
        let status = runner.on_server_info("Hành trang đã đầy, không thể nhận thêm", &cfg);
        assert!(matches!(status, Some(AutoRunStatus::Stopped { .. })));
    }

    #[test]
    fn supports_five_ms_delay_and_batch_size_capped_by_bag_qty_and_clamped() {
        let legacy: AutoDungNhanhConfig = serde_json::from_str(r#"{"delay_ms":200}"#).unwrap();
        assert_eq!(legacy.batch_size, 1);

        let mut cfg = AutoDungNhanhConfig {
            delay_ms: 0, // clamps to 5ms
            batch_size: 2,
            continuous_run: false,
            stop_on_bag_full: true,
            auto_remove_when_empty: false,
            follow_banh: false,
            item_ids: vec![ITEM_ID_RUONG_HONG_NGOC],
        };
        let mut runner = AutoDungNhanhRunner::new(&cfg);
        let bag = vec![None, make_item(1, ITEM_ID_RUONG_HONG_NGOC, 10)];

        let out1 = runner.tick(1000, false, &bag, &cfg);
        assert_eq!(out1.packets.len(), 2);
        assert!(out1.packets.iter().all(|p| p.cmd == -43));
        assert_eq!(runner.used_count, 2);

        // Chưa đủ 5ms -> không gửi
        let out_early = runner.tick(1004, false, &bag, &cfg);
        assert!(out_early.packets.is_empty());

        // Đủ 5ms -> gửi tiếp 2 gói
        let out2 = runner.tick(1005, false, &bag, &cfg);
        assert_eq!(out2.packets.len(), 2);
        assert_eq!(runner.used_count, 4);

        // batch_size > 4 bị clamp về 4, nhưng túi chỉ còn 2 -> chỉ gửi 2
        cfg.batch_size = 99;
        let small_bag = vec![None, make_item(1, ITEM_ID_RUONG_HONG_NGOC, 2)];
        let out3 = runner.tick(1010, false, &small_bag, &cfg);
        assert_eq!(out3.packets.len(), 2);
        assert_eq!(runner.used_count, 6);

        // batch_size = 0 bị clamp về 1
        cfg.batch_size = 0;
        let out4 = runner.tick(1015, false, &bag, &cfg);
        assert_eq!(out4.packets.len(), 1);
        assert_eq!(runner.used_count, 7);
    }

    #[test]
    fn all_11_auto_settings_defaults_are_valid() {
        let s = crate::ToolSettings::default();
        assert_eq!(s.client_version, "2.4.8");
        assert_eq!(s.auto_gop.target_item_id_banh, 1337);
        assert_eq!(s.auto_gop.target_item_id_hn, 1581);
        assert_eq!(s.auto_gop.batch_qty_zeno, 19_800);
        assert_eq!(s.auto_pha_le.default_target_star, 7);
        assert_eq!(s.auto_phan_ra.min_batch_items, 3);
        assert_eq!(s.auto_do_kiep.delay_seconds, 32);
        assert_eq!(s.auto_san_boss.boss_damage_timeout_sec, 5);
        assert_eq!(s.auto_doanh_trai.gate_room_id, 59);
        assert_eq!(s.npc_menu_helper.input_quantity, 1000);
    }
}
