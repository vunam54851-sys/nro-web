//! Toàn bộ struct cấu hình cho TẤT CẢ các tool Auto và đủ các Tab con
//! (đối chiếu trực tiếp từng trường `[AutoSetting]` từ `DecompiledSource/Game1.Mod/`).

use nro_protocol::{DEFAULT_CLIENT_VERSION, ITEM_ID_PHIEU_GIAM_GIA, ITEM_ID_RUONG_HONG_NGOC};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSettings {
    // --- Chung & Bảo vệ ---
    pub client_version: String,
    pub auto_reconnect: bool,
    pub max_reconnect_retries: u32,
    pub reconnect_wait_minutes: u32,
    pub auto_recover_stuck_dead: bool,
    pub auto_revive_on_dead: bool,
    pub auto_return_town_on_dead: bool,
    pub auto_disconnect_hours_enabled: bool,
    pub auto_disconnect_minutes: u32,
    pub disconnect_on_hao_tai: bool,
    pub watched_item_ids: Vec<i16>,
    pub auto_discard: AutoDiscardConfig,

    // --- Từng module Auto (đủ 11 tool) ---
    pub auto_gop: AutoGopConfig,
    pub auto_mua_nhieu: AutoMuaNhieuConfig,
    pub auto_dung_nhanh: AutoDungNhanhConfig,
    pub auto_giao_dich: AutoGiaoDichConfig,
    pub auto_pha_le: AutoPhaLeConfig,
    pub auto_pha_le_vip: AutoPhaLeVipConfig,
    pub auto_phan_ra: AutoPhanRaConfig,
    pub auto_do_kiep: AutoDoKiepConfig,
    pub auto_san_boss: AutoSanBossConfig,
    pub auto_san_qua_noel: AutoSanBossConfig,
    pub auto_san_van_khi: AutoSanBossConfig,
    pub auto_trich_xuat: AutoTrichXuatConfig,
    pub auto_farm_quai: AutoFarmQuaiConfig,
    pub auto_rong_than: AutoRongThanConfig,
    pub auto_doanh_trai: AutoDoanhTraiConfig,
    pub npc_menu_helper: NpcMenuHelperConfig,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            client_version: DEFAULT_CLIENT_VERSION.to_string(),
            auto_reconnect: true,
            max_reconnect_retries: 20,
            reconnect_wait_minutes: 5,
            auto_recover_stuck_dead: true,
            auto_revive_on_dead: false,
            auto_return_town_on_dead: false,
            auto_disconnect_hours_enabled: false,
            auto_disconnect_minutes: 300,
            disconnect_on_hao_tai: false,
            watched_item_ids: vec![ITEM_ID_RUONG_HONG_NGOC, ITEM_ID_PHIEU_GIAM_GIA],
            auto_discard: AutoDiscardConfig::default(),
            auto_gop: AutoGopConfig::default(),
            auto_mua_nhieu: AutoMuaNhieuConfig::default(),
            auto_dung_nhanh: AutoDungNhanhConfig::default(),
            auto_giao_dich: AutoGiaoDichConfig::default(),
            auto_pha_le: AutoPhaLeConfig::default(),
            auto_pha_le_vip: AutoPhaLeVipConfig::default(),
            auto_phan_ra: AutoPhanRaConfig::default(),
            auto_do_kiep: AutoDoKiepConfig::default(),
            auto_san_boss: AutoSanBossConfig::default(),
            auto_san_qua_noel: AutoSanBossConfig::default_noel(),
            auto_san_van_khi: AutoSanBossConfig::default_van_khi(),
            auto_trich_xuat: AutoTrichXuatConfig::default(),
            auto_farm_quai: AutoFarmQuaiConfig::default(),
            auto_rong_than: AutoRongThanConfig::default(),
            auto_doanh_trai: AutoDoanhTraiConfig::default(),
            npc_menu_helper: NpcMenuHelperConfig::default(),
        }
    }
}

impl ToolSettings {
    pub fn san_boss_config_for(&self, kind: crate::AutoKind) -> &AutoSanBossConfig {
        match kind {
            crate::AutoKind::AutoSanQuaNoel => &self.auto_san_qua_noel,
            crate::AutoKind::AutoSanVanKhi => &self.auto_san_van_khi,
            _ => &self.auto_san_boss,
        }
    }

    /// Edit only pacing, leaving quantities, budgets, routes and stop conditions
    /// intact. Existing valid settings that are faster already stay faster.
    pub fn apply_fast_auto_delays(&mut self) {
        self.auto_mua_nhieu.delay_ms = self.auto_mua_nhieu.delay_ms.clamp(50, 100);
        self.auto_dung_nhanh.delay_ms = self.auto_dung_nhanh.delay_ms.clamp(5, 100);
        let cfg = &mut self.auto_gop;
        cfg.delay_buy_banh_ms = cfg.delay_buy_banh_ms.clamp(50, 200);
        cfg.delay_buy_hn_ms = cfg.delay_buy_hn_ms.clamp(50, 200);
        cfg.delay_use_banh_ms = cfg.delay_use_banh_ms.clamp(5, 100);
        cfg.delay_diem_ms = cfg.delay_diem_ms.clamp(50, 150);
        cfg.delay_zeno_ms = cfg.delay_zeno_ms.clamp(50, 150);
        cfg.delay_between_tabs_ms = cfg.delay_between_tabs_ms.clamp(50, 150);
        cfg.route_delay_hn_ms = cfg.route_delay_hn_ms.clamp(0, 150);
        cfg.route_delay_zeno_ms = cfg.route_delay_zeno_ms.clamp(0, 150);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDiscardConfig {
    pub enabled: bool,
    pub item_ids: Vec<i16>,
    pub delay_ms: i32,
}
impl Default for AutoDiscardConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            item_ids: vec![1436],
            delay_ms: 600,
        }
    }
}

/// Auto Gộp — đủ 5 Tab con (Tab 0: Chung, Tab 1: Bánh, Tab 2: HN, Tab 3: Điểm, Tab 4: Zeno)
/// Đối chiếu `DecompiledSource/Game1.Mod/AutoGop.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoGopConfig {
    pub coupon_refill_enabled: bool,
    pub coupon_target: i32,
    pub coupon_batch: i32,
    pub coupon_delay_ms: i32,
    pub coupon_retry_seconds: i32,
    pub run_tab: i32, // 0: workflow; 1..4: standalone tab
    // Tab 0: Chung
    pub hide_ui: bool,
    pub auto_chat_mua_nhieu: bool,
    pub pipeline_buy_banh_hn: bool,
    pub enable_banh: bool,
    pub order_banh: i32,
    pub enable_diem: bool,
    pub order_diem: i32,
    pub enable_zeno: bool,
    pub order_zeno: i32,
    pub enable_hn: bool,
    pub order_hn: i32,
    pub delay_between_tabs_ms: i32,
    pub target_workflow_loops: i32, // 0 = vô hạn

    // Tab 1: Bánh (NPC 92, Item 1337)
    pub target_item_id_banh: i32,
    pub batch_qty_banh: i32,
    pub target_batches_banh: i32, // 0 = vô hạn
    pub delay_buy_banh_ms: i32,
    pub stop_condition_banh: i32, // 1: Đủ số lần/hết tài nguyên; 2: Đạt mốc bánh trong túi
    pub target_item_count_banh: i32,
    pub delay_use_banh_ms: i32,
    pub use_banh_batch_size: u32,
    pub auto_use_ruby_box_banh: bool,
    pub ruby_box_use_quantity_banh: i32,
    pub parallel_ruby_box_banh: bool,

    // Tab 2: HN (NPC 56, Item 1581)
    pub target_item_id_hn: i32,
    pub batch_qty_hn: i32,
    pub target_batches_hn: i32, // 0 = vô hạn
    pub delay_buy_hn_ms: i32,
    pub auto_use_hn: bool,
    pub stop_condition_hn: i32, // 1: Đủ số lượt; 2: Hết tài nguyên / đầy túi
    pub enable_routing_hn: bool,
    pub route_when_condition_hn: i32, // 1 hoặc 2
    pub route_target_tab_hn: i32,     // 1:Bánh, 2:HN, 3:Điểm, 4:Zeno
    pub route_delay_hn_ms: i32,

    // Tab 3: Điểm (NPC 66)
    pub point_index: i32, // 0:10Tr, 1:5K, 2:3K, 3:200, 4:50
    pub target_batches_diem: i32,
    pub delay_diem_ms: i32,
    pub stop_condition_diem: i32, // 1: Đủ số lượt; 2: Điểm hiện có < tối thiểu

    // Tab 4: Zeno (NPC 18, Vé 1583)
    pub batch_qty_zeno: i32,
    pub target_batches_zeno: i32,
    pub delay_zeno_ms: i32,
    pub route_target_when_done_zeno: i32, // 0:Không, 1:Bánh, 2:HN, 3:Điểm, 4:Zeno
    pub route_target_when_lack_zeno: i32, // 0:Không, 1:Bánh, 2:HN, 3:Điểm, 4:Zeno
    pub route_delay_zeno_ms: i32,
}

impl Default for AutoGopConfig {
    fn default() -> Self {
        Self {
            coupon_refill_enabled: false,
            coupon_target: 100000,
            coupon_batch: 1000,
            coupon_delay_ms: 600,
            coupon_retry_seconds: 60,
            run_tab: 0,
            hide_ui: true,
            auto_chat_mua_nhieu: true,
            pipeline_buy_banh_hn: false,
            enable_banh: true,
            order_banh: 1,
            enable_diem: true,
            order_diem: 2,
            enable_zeno: true,
            order_zeno: 3,
            enable_hn: true,
            order_hn: 4,
            delay_between_tabs_ms: 500,
            target_workflow_loops: 0,

            target_item_id_banh: 1337,
            batch_qty_banh: 1000,
            target_batches_banh: 50,
            delay_buy_banh_ms: 600,
            stop_condition_banh: 2,
            target_item_count_banh: 2_000_000,
            delay_use_banh_ms: 200,
            use_banh_batch_size: 1,
            auto_use_ruby_box_banh: false,
            ruby_box_use_quantity_banh: 400_000,
            parallel_ruby_box_banh: false,

            target_item_id_hn: 1581,
            batch_qty_hn: 1000,
            target_batches_hn: 0,
            delay_buy_hn_ms: 600,
            auto_use_hn: true,
            stop_condition_hn: 1,
            enable_routing_hn: true,
            route_when_condition_hn: 2,
            route_target_tab_hn: 4,
            route_delay_hn_ms: 500,

            point_index: 0,
            target_batches_diem: 1,
            delay_diem_ms: 350,
            stop_condition_diem: 1,

            batch_qty_zeno: 19_800,
            target_batches_zeno: 1,
            delay_zeno_ms: 350,
            route_target_when_done_zeno: 2,
            route_target_when_lack_zeno: 1,
            route_delay_zeno_ms: 500,
        }
    }
}

/// ID confirms arrival; name selects the destination from the Capsule list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MapDestination {
    pub map_id: u8,
    pub map_name: String,
}

impl Default for MapDestination {
    fn default() -> Self {
        Self {
            map_id: 5,
            map_name: "Đảo Kamê".into(),
        }
    }
}

/// Auto Mua Nhiều — đối chiếu `DecompiledSource/Game1.Mod/AutoMuaNhieu.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoMuaNhieuConfig {
    pub destination: MapDestination,
    pub target_npc_id: Option<i16>,
    pub target_item_id: i32,
    pub target_item_name: String,
    pub target_buy_type: i8, // 0: Vàng, 1: Ngọc, 3: Đặc biệt
    pub batch_quantity: i32,
    pub target_batches: i32,
    pub delay_ms: i32,
    pub hide_client_input: bool,
    pub auto_stop_on_error: bool,
}

impl Default for AutoMuaNhieuConfig {
    fn default() -> Self {
        Self {
            destination: MapDestination::default(),
            target_npc_id: None,
            target_item_id: -1,
            target_item_name: String::new(),
            target_buy_type: 3,
            batch_quantity: 1000,
            target_batches: 160,
            delay_ms: 150,
            hide_client_input: true,
            auto_stop_on_error: true,
        }
    }
}

/// Auto Dùng Nhanh — đối chiếu `DecompiledSource/Game1.Mod/AutoDungNhanh.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDungNhanhConfig {
    pub delay_ms: u64,
    pub batch_size: u32,
    pub continuous_run: bool,
    pub stop_on_bag_full: bool,
    pub auto_remove_when_empty: bool,
    pub follow_banh: bool,
    pub item_ids: Vec<i16>,
}

impl Default for AutoDungNhanhConfig {
    fn default() -> Self {
        Self {
            delay_ms: 200,
            batch_size: 1,
            continuous_run: false,
            stop_on_bag_full: true,
            auto_remove_when_empty: true,
            follow_banh: false,
            item_ids: vec![ITEM_ID_RUONG_HONG_NGOC],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TradeRole {
    #[default]
    Sender,
    Receiver,
}

/// Auto Giao Dịch 2 chiều — đối chiếu `DecompiledSource/Game1.Mod/AutoGiaoDich.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoGiaoDichConfig {
    pub role: TradeRole,
    pub partner_char_id: i32,
    pub partner_name: String,
    pub target_item_id: i16,
    pub qty_per_trade: i32,
    pub target_loops: u32,
    pub delay_between_trades_ms: u64,
    pub delay_lock_ms: u64,
    pub delay_accept_ms: u64,
    pub hide_panel_during_trade: bool,
}

impl Default for AutoGiaoDichConfig {
    fn default() -> Self {
        Self {
            role: TradeRole::Sender,
            partner_char_id: -1,
            partner_name: String::new(),
            target_item_id: ITEM_ID_RUONG_HONG_NGOC,
            qty_per_trade: 10_000,
            target_loops: 0,
            delay_between_trades_ms: 1000,
            delay_lock_ms: 300,
            delay_accept_ms: 300,
            hide_panel_during_trade: true,
        }
    }
}

/// Auto Bà Hạt Mít — đủ 2 Tab (Tab 0: Pha Lê Hóa, Tab 1: Nâng Cấp Chung)
/// Đối chiếu `DecompiledSource/Game1.Mod/AutoPhaLe.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPhaLeConfig {
    pub selected_tab: i32, // 0: Pha Lê Hóa, 1: Nâng Cấp Chung
    // Tab 0: Pha Lê Hóa
    pub default_target_star: i32,
    pub upgrade_batch_mode: i32, // 1, 10, 100
    pub upgrade_delay_ms: i32,
    pub menu_retry_delay_ms: i32,
    pub sell_gold_delay_ms: i32,
    pub min_gold_billion: i32,
    pub max_gold_billion: i32,
    // Tab 1: Nâng Cấp Chung
    pub general_batch_mode: i32, // 1, 10, 100
    pub general_upgrade_delay_ms: i32,
    pub general_menu_delay_ms: i32,
    pub companion_material_id: i32,
    pub companion_material_name: String,
    // Chung
    pub allow_add_from_bag: bool,
    pub hide_ui: bool,
    pub show_old_hud: bool,
}

impl Default for AutoPhaLeConfig {
    fn default() -> Self {
        Self {
            selected_tab: 0,
            default_target_star: 7,
            upgrade_batch_mode: 100,
            upgrade_delay_ms: 150,
            menu_retry_delay_ms: 200,
            sell_gold_delay_ms: 120,
            min_gold_billion: 10,
            max_gold_billion: 60,
            general_batch_mode: 100,
            general_upgrade_delay_ms: 150,
            general_menu_delay_ms: 200,
            companion_material_id: -1,
            companion_material_name: String::new(),
            allow_add_from_bag: true,
            hide_ui: true,
            show_old_hud: false,
        }
    }
}

/// Auto Pha Lê VIP — đối chiếu `DecompiledSource/Game1.Mod/AutoPhaLeVip.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPhaLeVipConfig {
    pub target_rounds: i32, // 0 = tới tối đa
    pub action_delay_ms: i32,
    pub hide_ui: bool,
    pub allow_quick_add_from_combine: bool,
    pub allow_add_from_bag: bool,
    pub material_item_id: i32,
    pub material_item_name: String,
}

impl Default for AutoPhaLeVipConfig {
    fn default() -> Self {
        Self {
            target_rounds: 0,
            action_delay_ms: 300,
            hide_ui: true,
            allow_quick_add_from_combine: true,
            allow_add_from_bag: true,
            material_item_id: -1,
            material_item_name: String::new(),
        }
    }
}

/// Auto Phân Rã — đối chiếu `DecompiledSource/Game1.Mod/AutoPhanRa.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPhanRaConfig {
    pub enable_luyen_khi: bool,
    pub enable_truc_co: bool,
    pub enable_kim_dan: bool,
    pub combine_delay_ms: i32,
    pub menu_retry_delay_ms: i32,
    pub min_batch_items: i32,
    pub continuous_run: bool,
    pub hide_ui: bool,
}

impl Default for AutoPhanRaConfig {
    fn default() -> Self {
        Self {
            enable_luyen_khi: true,
            enable_truc_co: true,
            enable_kim_dan: true,
            combine_delay_ms: 250,
            menu_retry_delay_ms: 300,
            min_batch_items: 3,
            continuous_run: false,
            hide_ui: true,
        }
    }
}

/// Auto Độ Kiếp — đối chiếu `DecompiledSource/Game1.Mod/AutoDoKiep.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDoKiepConfig {
    pub use_target_count: bool,
    pub target_count: i32,
    pub stop_on_out_of_resources: bool,
    pub delay_seconds: i32,
    pub hide_ui: bool,
    pub saved_map_id: i32,
    pub saved_map_name: String,
    pub saved_zone_id: i32,
    pub saved_x: i32,
    pub saved_y: i32,
}

impl Default for AutoDoKiepConfig {
    fn default() -> Self {
        Self {
            use_target_count: false,
            target_count: 10,
            stop_on_out_of_resources: true,
            delay_seconds: 32,
            hide_ui: true,
            saved_map_id: -1,
            saved_map_name: String::new(),
            saved_zone_id: -1,
            saved_x: -1,
            saved_y: -1,
        }
    }
}

/// Auto Săn Boss — đối chiếu `DecompiledSource/Game1.Mod/AutoSanBoss.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSanBossConfig {
    pub use_detector_normal: bool, // 1296
    pub use_detector_vip: bool,    // 1728
    pub delay_switch_boss_ms: i32,
    pub boss_damage_timeout_sec: i32,
    pub fight_until_boss_dead: bool,
    pub boss_teleport_lead_ms: i32,
    pub home_rescan_delay_ms: i32,
    pub eat_pean_percent: i32,
    pub auto_pick: bool,
    pub pick_while_fighting: bool,
    pub verify_loot_pickup: bool,
    pub auto_eat_pean: bool,
    pub tan_sat_nguoi: bool,
    pub hide_detector_ui: bool,
    pub return_home_on_dead: bool,
    pub revive_in_place_on_dead: bool,
    pub go_home_when_empty: bool,
    pub skip_hao_tai: bool,
    pub auto_attack_ak: bool,
    pub attack_after_pk_delay_ms: i32,
    pub pause_on_early_attack_penalty: bool,
    pub early_attack_penalty_wait_ms: i32,
    pub fast_hunt_mode: bool,
    pub auto_linh_hoi_phap_tac: bool,
    pub linh_hoi_discard_types_count: i32,
    pub linh_hoi_min_keep_per_item: i32,
    pub linh_hoi_ruby_box_use_qty: i32,
    pub selected_bosses_normal: Vec<String>,
    pub selected_bosses_vip: Vec<String>,
    pub selected_skill_ids: Vec<i8>,
    pub noel_auto_pick_all: bool,
    pub noel_item_ids: Vec<i16>,
    pub follow_only_no_attack: bool,
    pub detector_reroll: bool,
    pub reroll_check_delay_ms: i32,
    pub max_reroll_attempts: i32,
    pub multi_acc_role: i32,
    pub multi_acc_group: i32,
}

impl Default for AutoSanBossConfig {
    fn default() -> Self {
        Self {
            use_detector_normal: true,
            use_detector_vip: false,
            delay_switch_boss_ms: 1000,
            boss_damage_timeout_sec: 5,
            fight_until_boss_dead: false,
            boss_teleport_lead_ms: 1000,
            home_rescan_delay_ms: 1000,
            eat_pean_percent: 50,
            auto_pick: true,
            pick_while_fighting: false,
            verify_loot_pickup: true,
            auto_eat_pean: true,
            tan_sat_nguoi: false,
            hide_detector_ui: true,
            return_home_on_dead: true,
            revive_in_place_on_dead: false,
            go_home_when_empty: true,
            skip_hao_tai: false,
            auto_attack_ak: false,
            attack_after_pk_delay_ms: 0,
            pause_on_early_attack_penalty: true,
            early_attack_penalty_wait_ms: 5100,
            fast_hunt_mode: true,
            auto_linh_hoi_phap_tac: false,
            linh_hoi_discard_types_count: 3,
            linh_hoi_min_keep_per_item: 2,
            linh_hoi_ruby_box_use_qty: 25_000,
            selected_bosses_normal: Vec::new(),
            selected_bosses_vip: Vec::new(),
            selected_skill_ids: Vec::new(),
            noel_auto_pick_all: true,
            noel_item_ids: Vec::new(),
            follow_only_no_attack: false,
            detector_reroll: true,
            reroll_check_delay_ms: 400,
            max_reroll_attempts: 25,
            multi_acc_role: 0,
            multi_acc_group: 1,
        }
    }
}

impl AutoSanBossConfig {
    pub fn default_noel() -> Self {
        Self {
            fight_until_boss_dead: true,
            auto_pick: true,
            pick_while_fighting: true,
            noel_auto_pick_all: true,
            noel_item_ids: Vec::new(),
            follow_only_no_attack: false,
            ..Self::default()
        }
    }

    pub fn default_van_khi() -> Self {
        Self {
            follow_only_no_attack: true,
            auto_pick: true,
            pick_while_fighting: true,
            noel_auto_pick_all: true,
            noel_item_ids: Vec::new(),
            ..Self::default()
        }
    }
}

/// Một boss đang theo dõi trong hàng đợi 15 giây miễn thương.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BossQueueEntry {
    pub name: String,
    pub is_vip: bool,
    pub remaining_secs: u32,
    pub ready: bool,
    pub alive: bool,
    pub info: String,
}

/// Thống kê trực tiếp của Auto Săn Boss để hiển thị trên UI Desktop/Web.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SanBossTelemetry {
    pub killed_count: u32,
    pub ks_count: u32,
    pub skipped_count: u32,
    pub active_skip_count: usize,
    pub active_boss_name: String,
    pub damage_elapsed_ms: u64,
    pub damage_timeout_sec: i32,
    pub state_label: String,
    pub boss_queue: Vec<BossQueueEntry>,
    pub phap_tac_types_owned: u8,
    pub phap_tac_progress_pct: Option<u8>,
    pub phap_tac_done_count: u32,
    pub phap_tac_state_label: String,
    pub picked_item_count: u32,
    pub reroll_attempt_count: u32,
    pub total_reroll_count: u32,
    pub reported_boss_count: u32,
    pub last_synced_hint: String,
}

/// Một dòng vật phẩm trong Auto Dùng Nhiều Item của `AutoTrichXuat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrichXuatItemEntry {
    pub item_id: i16,
    pub item_name: String,
    pub delay_seconds: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<i32>,
    pub enabled: bool,
}

impl Default for TrichXuatItemEntry {
    fn default() -> Self {
        Self {
            item_id: 0,
            item_name: String::new(),
            delay_seconds: 3600,
            delay_ms: None,
            enabled: true,
        }
    }
}

impl TrichXuatItemEntry {
    /// Effective delay in milliseconds. Prefers explicit `delay_ms` when set (> 0),
    /// otherwise falls back to `delay_seconds * 1000`.
    pub fn effective_delay_ms(&self) -> u64 {
        if let Some(ms) = self.delay_ms {
            if ms > 0 {
                return ms as u64;
            }
        }
        (self.delay_seconds.max(1) as u64) * 1_000
    }
}

/// Auto Trích Xuất Tiên Thiên + Auto Dùng Nhiều Item — đối chiếu `DecompiledSource/Game1.Mod/AutoTrichXuat.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoTrichXuatConfig {
    pub extract_enabled: bool,
    pub extract_delay_seconds: i32,
    pub menu_retry_delay_ms: i32,
    pub hide_ui: bool,
    pub item_auto_enabled: bool,
    pub item_use_by_timer: bool,
    pub item_reuse_on_reconnect: bool,
    pub items: Vec<TrichXuatItemEntry>,
    pub use_saved_location: bool,
    pub saved_map_id: u8,
    pub saved_map_name: String,
    pub saved_zone_id: i8,
    pub saved_x: i16,
    pub saved_y: i16,
}

impl Default for AutoTrichXuatConfig {
    fn default() -> Self {
        Self {
            extract_enabled: true,
            extract_delay_seconds: 60,
            menu_retry_delay_ms: 300,
            hide_ui: true,
            item_auto_enabled: false,
            item_use_by_timer: true,
            item_reuse_on_reconnect: false,
            items: Vec::new(),
            use_saved_location: false,
            saved_map_id: 5,
            saved_map_name: String::new(),
            saved_zone_id: -1,
            saved_x: -1,
            saved_y: -1,
        }
    }
}

/// Thống kê trực tiếp của Auto Trích Xuất Tiên Thiên để hiển thị cố định trên UI Web.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrichXuatTelemetry {
    pub extracts_done: u32,
    pub items_used: u32,
    pub state_label: String,
    pub item_status_label: String,
    pub next_extract_in_secs: u32,
    pub last_linh_khi: Option<i64>,
    pub last_req_linh_khi: Option<i64>,
    pub last_binh_count: Option<i64>,
}

/// Auto Farm Quái — xoay vòng đa skill theo cooldown riêng, Xmap + Capsule theo Map ID,
/// né boss đổi khu, nhặt đồ, ăn đậu, hồi sinh tại chỗ và Auto Dùng Items có đếm ngược.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoFarmQuaiConfig {
    pub selected_skill_ids: Vec<i8>,
    pub attack_delay_ms: i32,
    pub mob_template_filter: Vec<u8>,
    pub switch_zone_on_boss: bool,
    pub prefer_empty_zone: bool,
    pub return_to_saved_map: bool,
    pub saved_map_id: u8,
    pub saved_map_name: String,
    pub saved_zone_id: i8,
    pub saved_x: i16,
    pub saved_y: i16,
    pub revive_in_place_on_dead: bool,
    pub auto_pick: bool,
    pub auto_eat_pean: bool,
    pub eat_pean_percent: i32,
    pub item_auto_enabled: bool,
    pub item_use_by_timer: bool,
    pub item_reuse_on_reconnect: bool,
    pub items: Vec<TrichXuatItemEntry>,
}

impl Default for AutoFarmQuaiConfig {
    fn default() -> Self {
        Self {
            selected_skill_ids: Vec::new(),
            attack_delay_ms: 180,
            mob_template_filter: Vec::new(),
            switch_zone_on_boss: true,
            prefer_empty_zone: true,
            return_to_saved_map: false,
            saved_map_id: 5,
            saved_map_name: String::new(),
            saved_zone_id: -1,
            saved_x: -1,
            saved_y: -1,
            revive_in_place_on_dead: true,
            auto_pick: true,
            auto_eat_pean: true,
            eat_pean_percent: 30,
            item_auto_enabled: false,
            item_use_by_timer: true,
            item_reuse_on_reconnect: false,
            items: Vec::new(),
        }
    }
}

/// Đếm ngược của 1 item trong Auto Dùng Items trên tab Auto Farm Quái.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FarmItemCountdown {
    pub item_id: i16,
    pub item_name: String,
    pub delay_seconds: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<i32>,
    pub remaining_secs: u32,
    #[serde(default)]
    pub remaining_ms: u64,
    pub enabled: bool,
    pub in_bag: i64,
}

/// Thống kê trực tiếp của Auto Farm Quái để hiển thị cố định trên UI Web.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FarmQuaiTelemetry {
    pub killed_count: u64,
    pub kills_per_min_x10: u32,
    pub items_picked: u32,
    pub items_used: u32,
    pub boss_dodges: u32,
    pub state_label: String,
    pub item_timers: Vec<FarmItemCountdown>,
}

/// Auto Doanh Trại — đối chiếu `DecompiledSource/Game1.Mod/AutoDoanhTrai.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDoanhTraiConfig {
    pub clan_name: String,
    pub flag_id: i32,
    pub run_limit: i32, // 0 = liên tục
    pub gate_room_id: i32,
    pub default_skill_id: i32,
    pub gate_boss_skill_id: i32,
    pub delay_travel_ms: i32,
    pub delay_menu_ms: i32,
    pub delay_fight_ms: i32,
    pub delay_room_ms: i32,
    pub delay_clan_ms: i32,
    pub delay_next_run_ms: i32,
}

impl Default for AutoDoanhTraiConfig {
    fn default() -> Self {
        Self {
            clan_name: String::new(),
            flag_id: 0,
            run_limit: 1,
            gate_room_id: 59,
            default_skill_id: -1,
            gate_boss_skill_id: -1,
            delay_travel_ms: 700,
            delay_menu_ms: 500,
            delay_fight_ms: 400,
            delay_room_ms: 1500,
            delay_clan_ms: 1200,
            delay_next_run_ms: 2000,
        }
    }
}

/// NPC Menu Helper — đủ 2 Tab (Tab 0: Đổi Điểm NPC 66, Tab 1: Đổi Zeno NPC 18)
/// Đối chiếu `DecompiledSource/Game1.Mod/NpcMenuHelper.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NpcMenuHelperConfig {
    pub destination: MapDestination,
    pub selected_tab: i32, // 0: Đổi Điểm (NPC 66), 1: Đổi Zeno (NPC 18)
    pub hide_ui: bool,
    pub is_spy_enabled: bool,
    pub is_log_to_file: bool,
    // Tab 0: Đổi Điểm (NPC 66)
    pub point_index: i32, // 0:10Tr, 1:5K, 2:3K, 3:200, 4:50
    pub target_batches_banh: i32,
    pub delay_banh_ms: i32,
    // Tab 1: Đổi Zeno (NPC 18)
    pub input_quantity: i32,
    pub target_batches_zeno: i32,
    pub delay_zeno_ms: i32,
}

impl Default for NpcMenuHelperConfig {
    fn default() -> Self {
        Self {
            destination: MapDestination::default(),
            selected_tab: 0,
            hide_ui: true,
            is_spy_enabled: false,
            is_log_to_file: false,
            point_index: 1,
            target_batches_banh: 50,
            delay_banh_ms: 350,
            input_quantity: 1000,
            target_batches_zeno: 50,
            delay_zeno_ms: 350,
        }
    }
}

/// Điều ước Rồng Thần 1 sao (Panel A & Panel B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DragonWishKind {
    // Panel A
    GiauCo2TyVang,
    GangTayLen1Cap,
    ChiMangGoc2Pct,
    ThayChieu23DeTu,
    // Panel B
    DepTraiNhatVuTru,
    ThayChieu4DeTu,
    SucManhTiemNang2Ty,
    GangTayDeLen1Cap,
    #[default]
    KhiVan20,
}

impl DragonWishKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::GiauCo2TyVang => "Giàu có +2 Tỷ Vàng",
            Self::GangTayLen1Cap => "Găng tay đang mang lên 1 cấp",
            Self::ChiMangGoc2Pct => "Chí mạng Gốc +2%",
            Self::ThayChieu23DeTu => "Thay Chiêu 2-3 Đệ tử",
            Self::DepTraiNhatVuTru => "Đẹp trai nhất Vũ trụ",
            Self::ThayChieu4DeTu => "Thay Chiêu 4 Đệ tử",
            Self::SucManhTiemNang2Ty => "+2 Tỷ Sức mạnh và tiềm năng",
            Self::GangTayDeLen1Cap => "Găng tay đệ đang mang lên 1 cấp",
            Self::KhiVan20 => "+20 Khí Vận",
        }
    }

    pub fn matches_option(self, folded_opt: &str) -> bool {
        match self {
            Self::GiauCo2TyVang => {
                folded_opt.contains("giau co")
                    || (folded_opt.contains("2 ty") && folded_opt.contains("vang"))
            }
            Self::GangTayLen1Cap => {
                folded_opt.contains("gang tay")
                    && folded_opt.contains("dang mang")
                    && !folded_opt.contains("de")
            }
            Self::ChiMangGoc2Pct => {
                folded_opt.contains("chi mang") && folded_opt.contains("2%")
            }
            Self::ThayChieu23DeTu => {
                folded_opt.contains("thay chieu") && folded_opt.contains("2-3")
            }
            Self::DepTraiNhatVuTru => {
                folded_opt.contains("dep trai") && folded_opt.contains("vu tru")
            }
            Self::ThayChieu4DeTu => {
                folded_opt.contains("thay chieu") && folded_opt.contains("chieu 4")
            }
            Self::SucManhTiemNang2Ty => {
                folded_opt.contains("suc manh") && folded_opt.contains("tiem nang")
            }
            Self::GangTayDeLen1Cap => {
                folded_opt.contains("gang tay") && folded_opt.contains("de")
            }
            Self::KhiVan20 => folded_opt.contains("khi van"),
        }
    }
}

/// Cấu hình Auto Gọi Rồng Thần (headless worker).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoRongThanConfig {
    pub target_map_id: u8,
    pub target_map_name: String,
    pub switch_to_empty_zone: bool,
    pub wish: DragonWishKind,
    pub pre_login_secs: u32,
    pub spam_delay_ms: u32,
    pub post_wish_delay_ms: u32,
    pub spam_timeout_secs: u32,
    pub menu_timeout_secs: u32,
    pub target_wishes: u32,
}

impl Default for AutoRongThanConfig {
    fn default() -> Self {
        Self {
            target_map_id: 7,
            target_map_name: "Làng Mori".into(),
            switch_to_empty_zone: false,
            wish: DragonWishKind::KhiVan20,
            pre_login_secs: 12,
            spam_delay_ms: 100,
            post_wish_delay_ms: 5000,
            spam_timeout_secs: 30,
            menu_timeout_secs: 8,
            target_wishes: 0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RongThanHistoryEntry {
    pub timestamp: String,
    pub wish_label: String,
    pub map_name: String,
    pub zone_id: i8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RongThanTelemetry {
    pub success_count: u64,
    pub spam_count: u64,
    pub cooldown_remaining_secs: Option<u64>,
    pub login_in_secs: Option<u64>,
    pub state_label: String,
    pub last_wish_at: String,
    pub last_wish_name: String,
    pub last_map_name: String,
    pub recent_history: Vec<RongThanHistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragonWishCompleted {
    pub wish_label: String,
    pub map_id: u8,
    pub map_name: String,
    pub zone_id: i8,
    pub success_count: u64,
}
