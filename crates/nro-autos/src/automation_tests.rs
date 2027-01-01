use crate::buy_many::BuyManyRunner;
use crate::gop::GopRunner;
use crate::npc_exchange::{parse_points, NpcExchangeRunner};
use crate::*;
use nro_protocol::*;

pub(super) struct World {
    bag: Vec<Option<BagItem>>,
    pub(super) npcs: Vec<NpcEntry>,
}
impl World {
    pub(super) fn new() -> Self {
        Self {
            bag: vec![],
            npcs: [92, 56, 66, 18]
                .into_iter()
                .enumerate()
                .map(|(index, template_id)| NpcEntry {
                    index,
                    status: 0,
                    x: 100,
                    y: 200,
                    template_id,
                    avatar: 0,
                })
                .collect(),
        }
    }
    pub(super) fn ctx(&self) -> AutoContext<'_> {
        AutoContext {
            bag: &self.bag,
            npcs: &self.npcs,
            mobs: &[],
            waypoints: &[],
            x: 100,
            y: 200,
            map_id: 5,
            map_name: "",
            is_dead: false,
            bulk_buy_enabled: true,
            focused_npc: Some(56),
            char_id: 1,
            gender: 0,
            zone_id: 0,
            hp: 1000,
            hp_full: 1000,
            mp: 1000,
            mp_full: 1000,
            map_chars: &[],
            item_maps: &[],
            active_item_times: &[],
            skills: &[],
        }
    }
    pub(super) fn item(&mut self, id: i16, quantity: i32) {
        self.bag = vec![Some(BagItem {
            template_id: id,
            index_ui: 0,
            quantity,
            info: "".into(),
            content: "".into(),
            options: vec![],
        })];
    }
}
pub(super) fn input() -> ClientInputPacket {
    ClientInputPacket {
        title: "Nhập số lượng".into(),
        field_names: vec!["Số lượng".into()],
    }
}
pub(super) fn menu(id: i16, options: &[&str]) -> NpcMenuPacket {
    NpcMenuPacket {
        npc_id: id,
        say: "Bạn hiện có 5.000 điểm".into(),
        options: options.iter().map(|s| (*s).into()).collect(),
    }
}
pub(super) fn shop() -> ShopPacket {
    ShopPacket {
        shop_type: 3,
        tabs: vec![ShopTab {
            name: "Shop".into(),
            max_pages: None,
            items: vec![Some(ShopItem {
                template_id: 1581,
                item_id: None,
                coin: 0,
                gold: 0,
                special_currency: Some(459),
                special_price: 1,
                quantity: 0,
                buy_type: 3,
                reason: "".into(),
                power_required: 0,
                options: vec![],
            })],
        }],
    }
}
pub(super) fn stopped_reason(out: &AutoTickOutput) -> &str {
    assert!(out.stopped);
    match &out.status {
        AutoRunStatus::Stopped { reason, .. } => reason,
        _ => panic!("expected stopped status"),
    }
}

#[test]
fn buy_many_enables_once_validates_quantity_and_ignores_duplicate_or_unexpected_input() {
    let w = World::new();
    let mut ctx = w.ctx();
    ctx.bulk_buy_enabled = false;
    let mut cfg = AutoMuaNhieuConfig::default();
    cfg.target_item_id = 1581;
    cfg.batch_quantity = 99999;
    cfg.target_batches = 2;
    let mut r = BuyManyRunner::new(cfg);
    assert!(r
        .on_event(0, &ctx, AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert_eq!(r.tick(0, &ctx).packets, [build_chat("muanhieu")]);
    assert!(r.tick(349, &ctx).packets.is_empty());
    assert_eq!(r.tick(350, &ctx).packets, [build_buy_item(3, 1581, 0)]);
    let out = r.on_event(351, &ctx, AutoEvent::Input(&input()));
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
    assert!(!out.stopped);
    assert!(r
        .on_event(352, &ctx, AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(r.tick(400, &ctx).packets.is_empty());
    assert_eq!(r.tick(501, &ctx).packets[0].cmd, 6);
    let out = r.on_event(502, &ctx, AutoEvent::Input(&input()));
    assert!(stopped_reason(&out).contains("2 đợt"));
    assert_eq!(out.packets, [build_client_input(&["1000"])]);
}

#[test]
fn buy_many_limits_retries_stops_on_resource_error_and_rejects_unrelated_forms() {
    let w = World::new();
    let mut cfg = AutoMuaNhieuConfig::default();
    cfg.target_item_id = 1581;
    let mut r = BuyManyRunner::new(cfg.clone());
    assert_eq!(r.tick(0, &w.ctx()).packets.len(), 1);
    assert_eq!(r.tick(2500, &w.ctx()).packets.len(), 1);
    assert_eq!(r.tick(5000, &w.ctx()).packets.len(), 1);
    assert!(r.tick(7500, &w.ctx()).stopped);
    let mut r = BuyManyRunner::new(cfg.clone());
    r.tick(1, &w.ctx());
    let unsafe_input = ClientInputPacket {
        title: "Mật khẩu".into(),
        field_names: vec!["Mật khẩu".into()],
    };
    assert!(
        r.on_event(2, &w.ctx(), AutoEvent::Input(&unsafe_input))
            .stopped
    );
    let mut r = BuyManyRunner::new(cfg);
    r.tick(1, &w.ctx());
    assert!(
        r.on_event(2, &w.ctx(), AutoEvent::Info("Bạn không đủ vàng"))
            .stopped
    );
    assert!(
        BuyManyRunner::new(AutoMuaNhieuConfig::default())
            .tick(1, &w.ctx())
            .stopped
    );
}

#[test]
fn npc_points_uses_server_menu_index_not_hardcoded_root_and_bounds_check() {
    let w = World::new();
    let mut cfg = NpcMenuHelperConfig::default();
    cfg.target_batches_banh = 1;
    cfg.point_index = 1;
    let mut r = NpcExchangeRunner::new(cfg);
    assert_eq!(r.tick(1, &w.ctx()).packets, [build_open_menu(66)]);
    assert!(r
        .on_event(2, &w.ctx(), AutoEvent::Menu(&menu(18, &["Đổi điểm"])))
        .packets
        .is_empty());
    let root = menu(66, &["Đổi\nđiểm", "Shop"]);
    assert_eq!(
        r.on_event(3, &w.ctx(), AutoEvent::Menu(&root)).packets,
        [build_confirm_menu(66, 0)]
    );
    assert!(r
        .on_event(4, &w.ctx(), AutoEvent::Menu(&root))
        .packets
        .is_empty());
    let out = r.on_event(
        5,
        &w.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5.000", "3.000"])),
    );
    assert!(out.stopped);
    assert_eq!(out.packets, [build_confirm_menu(66, 1)]);
    assert!(r
        .on_event(6, &w.ctx(), AutoEvent::Menu(&root))
        .packets
        .is_empty());
}

#[test]
fn npc_zeno_requires_menu_chain_quantity_form_and_respects_cooldown() {
    let w = World::new();
    let mut cfg = NpcMenuHelperConfig::default();
    cfg.selected_tab = 1;
    cfg.target_batches_zeno = 2;
    cfg.delay_zeno_ms = 50;
    let mut r = NpcExchangeRunner::new(cfg);
    r.tick(1, &w.ctx());
    assert!(r
        .on_event(2, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert_eq!(
        r.on_event(
            3,
            &w.ctx(),
            AutoEvent::Menu(&menu(18, &["Khác", "Đổi Tiên Phù"]))
        )
        .packets,
        [build_confirm_menu(18, 1)]
    );
    assert_eq!(
        r.on_event(4, &w.ctx(), AutoEvent::Menu(&menu(18, &["Tiên Phù Zeno"])))
            .packets,
        [build_confirm_menu(18, 0)]
    );
    assert_eq!(
        r.on_event(5, &w.ctx(), AutoEvent::Input(&input())).packets,
        [build_client_input(&["1000"])]
    );
    assert!(r
        .on_event(6, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(r.tick(54, &w.ctx()).packets.is_empty());
    assert_eq!(r.tick(55, &w.ctx()).packets, [build_open_menu(18)]);
}

#[test]
fn npc_missing_or_menu_mismatch_stops_and_timeout_retries_are_bounded() {
    let mut w = World::new();
    w.npcs.clear();
    assert!(
        NpcExchangeRunner::new(NpcMenuHelperConfig::default())
            .tick(0, &w.ctx())
            .stopped
    );
    let w = World::new();
    let mut r = NpcExchangeRunner::new(NpcMenuHelperConfig::default());
    r.tick(0, &w.ctx());
    r.tick(2500, &w.ctx());
    r.tick(5000, &w.ctx());
    assert!(r.tick(7500, &w.ctx()).stopped);
    let mut r = NpcExchangeRunner::new(NpcMenuHelperConfig::default());
    r.tick(0, &w.ctx());
    assert!(
        r.on_event(1, &w.ctx(), AutoEvent::Menu(&menu(66, &["Đóng"])))
            .stopped
    );
}

#[test]
fn gop_workflow_order_delay_points_threshold_and_finite_loop() {
    let w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.enable_banh = false;
    cfg.enable_hn = false;
    cfg.enable_zeno = false;
    cfg.target_workflow_loops = 1;
    cfg.target_batches_diem = 1;
    cfg.point_index = 1;
    let mut r = GopRunner::new(cfg, false);
    assert!(r.tick(0, &w.ctx()).packets.is_empty());
    assert_eq!(r.tick(1, &w.ctx()).packets, [build_open_menu(66)]);
    assert_eq!(
        r.on_event(2, &w.ctx(), AutoEvent::Menu(&menu(66, &["Đổi điểm"])))
            .packets,
        [build_confirm_menu(66, 0)]
    );
    let out = r.on_event(3, &w.ctx(), AutoEvent::Menu(&menu(66, &["10Tr", "5.000"])));
    assert_eq!(out.packets, [build_confirm_menu(66, 1)]);
    assert!(stopped_reason(&out).contains("1 vòng"));
}

#[test]
fn points_parser_never_confuses_exchange_thresholds_with_player_balance() {
    assert_eq!(parse_points(&menu(66, &["Đổi điểm"])), Some(5000));
    assert_eq!(parse_points(&menu(66, &["10.000.000", "5.000"])), None);
    let mut root = menu(66, &["Đổi điểm"]);
    root.say = "Mốc đổi 10.000.000 và 5.000 điểm".into();
    assert_eq!(parse_points(&root), None);
}

#[test]
fn gop_hn_shop_input_and_route_to_zeno_lack_route_are_bounded() {
    let w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.run_tab = 2;
    cfg.target_batches_hn = 1;
    cfg.route_when_condition_hn = 1;
    cfg.route_target_tab_hn = 4;
    cfg.auto_use_hn = false;
    cfg.route_target_when_lack_zeno = 2;
    cfg.route_delay_hn_ms = 50;
    cfg.route_delay_zeno_ms = 50;
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    assert_eq!(r.tick(1, &w.ctx()).packets, [build_open_menu(56)]);
    r.on_event(2, &w.ctx(), AutoEvent::Menu(&menu(56, &["Cửa hàng"])));
    assert_eq!(
        r.on_event(3, &w.ctx(), AutoEvent::Shop(&shop())).packets,
        [build_buy_item(3, 1581, 0)]
    );
    assert_eq!(
        r.on_event(4, &w.ctx(), AutoEvent::Input(&input())).packets,
        [build_client_input(&["1000"])]
    );
    assert!(r
        .on_event(5, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(r.tick(53, &w.ctx()).packets.is_empty());
    // No tickets: route back to HN after the configured delays.
    assert!(r.tick(54, &w.ctx()).packets.is_empty());
    assert_eq!(r.tick(104, &w.ctx()).packets, [build_open_menu(56)]);
}

#[test]
fn gop_no_progress_workflow_terminates_and_no_fabricated_resource_debit() {
    let w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.enable_banh = false;
    cfg.enable_diem = false;
    cfg.enable_hn = false;
    cfg.route_target_when_lack_zeno = 0;
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    assert!(stopped_reason(&r.tick(1, &w.ctx())).contains("không gửi được"));
    assert_eq!(w.ctx().count(1583), 0);
}

#[test]
fn engine_pauses_on_death_and_existing_item_use_works_without_packet_replay() {
    let mut w = World::new();
    w.item(1581, 5);
    let settings = ToolSettings::default();
    let mut r = AutoRunner::new(AutoKind::AutoDungNhanh, &settings).unwrap();
    let mut ctx = w.ctx();
    ctx.is_dead = true;
    assert!(r.tick(1000, &ctx, &settings).packets.is_empty());
    ctx.is_dead = false;
    assert_eq!(
        r.tick(1100, &ctx, &settings).packets,
        [build_use_item(0, 1, 0, -1)]
    );
}

#[test]
fn gop_drains_existing_banh_only_after_server_quantity_changes_and_stops_without_ack() {
    let mut w = World::new();
    w.item(1337, 2);
    let mut cfg = AutoGopConfig::default();
    cfg.run_tab = 1;
    cfg.target_item_count_banh = 2;
    cfg.delay_use_banh_ms = 50;
    cfg.auto_chat_mua_nhieu = false;
    let mut r = GopRunner::new(cfg.clone(), false);
    r.tick(0, &w.ctx());
    r.tick(1, &w.ctx());
    assert_eq!(r.tick(51, &w.ctx()).packets, [build_use_item(0, 1, 0, -1)]);
    assert!(r.tick(101, &w.ctx()).packets.is_empty());
    w.item(1337, 1);
    assert_eq!(r.tick(102, &w.ctx()).packets, [build_use_item(0, 1, 0, -1)]);
    w.item(1337, 0);
    assert!(r.tick(152, &w.ctx()).stopped);
    w.item(1337, 2);
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    r.tick(1, &w.ctx());
    r.tick(51, &w.ctx());
    let out = r.tick(3551, &w.ctx());
    assert!(stopped_reason(&out).contains("cập nhật hành trang"));
    assert!(out.packets.is_empty());
}

#[test]
fn gop_hn_last_batch_waits_for_bag_then_uses_item_before_finishing() {
    let mut w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.run_tab = 2;
    cfg.target_batches_hn = 1;
    cfg.delay_buy_hn_ms = 50;
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    r.tick(1, &w.ctx());
    r.on_event(2, &w.ctx(), AutoEvent::Menu(&menu(56, &["Shop"])));
    r.on_event(3, &w.ctx(), AutoEvent::Shop(&shop()));
    assert_eq!(
        r.on_event(4, &w.ctx(), AutoEvent::Input(&input())).packets,
        [build_client_input(&["1000"])]
    );
    assert!(r.tick(54, &w.ctx()).packets.is_empty());
    w.item(1581, 1);
    let out = r.tick(55, &w.ctx());
    assert!(out.stopped);
    assert_eq!(out.packets, [build_use_item(0, 1, 0, -1)]);
}

#[test]
fn gop_workflow_honors_order_tab_delay_and_zero_route_means_next_enabled_tab() {
    let mut w = World::new();
    w.item(1583, 100);
    let mut cfg = AutoGopConfig::default();
    cfg.enable_banh = false;
    cfg.enable_hn = false;
    cfg.order_zeno = 1;
    cfg.order_diem = 2;
    cfg.batch_qty_zeno = 10;
    cfg.route_target_when_done_zeno = 0;
    cfg.delay_between_tabs_ms = 50;
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    assert_eq!(r.tick(1, &w.ctx()).packets, [build_open_menu(18)]);
    r.on_event(2, &w.ctx(), AutoEvent::Menu(&menu(18, &["Đổi Tiên Phù"])));
    r.on_event(3, &w.ctx(), AutoEvent::Menu(&menu(18, &["Tiên Phù Zeno"])));
    assert_eq!(
        r.on_event(4, &w.ctx(), AutoEvent::Input(&input())).packets,
        [build_client_input(&["10"])]
    );
    assert!(r.tick(53, &w.ctx()).packets.is_empty());
    assert_eq!(r.tick(54, &w.ctx()).packets, [build_open_menu(66)]);
}

#[test]
fn gop_refill_counts_only_confirmed_item_use_and_then_retries_banh_purchase() {
    let mut w = World::new();
    w.item(1581, 2);
    let mut cfg = AutoGopConfig::default();
    cfg.run_tab = 1;
    cfg.auto_use_ruby_box_banh = true;
    cfg.ruby_box_use_quantity_banh = 1;
    cfg.delay_use_banh_ms = 50;
    let mut r = GopRunner::new(cfg, true);
    r.tick(0, &w.ctx());
    r.tick(1, &w.ctx());
    r.on_event(2, &w.ctx(), AutoEvent::Menu(&menu(92, &["Shop"])));
    let mut banh_shop = shop();
    banh_shop.tabs[0].items[0].as_mut().unwrap().template_id = 1337;
    r.on_event(3, &w.ctx(), AutoEvent::Shop(&banh_shop));
    r.on_event(4, &w.ctx(), AutoEvent::Info("Bạn không đủ hồng ngọc"));
    assert_eq!(r.tick(54, &w.ctx()).packets, [build_use_item(0, 1, 0, -1)]);
    assert!(r.tick(104, &w.ctx()).packets.is_empty());
    w.item(1581, 1);
    assert_eq!(r.tick(105, &w.ctx()).packets, [build_buy_item(3, 1337, 0)]);
}

#[test]
fn repeated_server_disabling_of_bulk_mode_cannot_create_endless_chat_loop() {
    let w = World::new();
    let mut cfg = AutoMuaNhieuConfig::default();
    cfg.target_item_id = 1581;
    let mut r = BuyManyRunner::new(cfg);
    r.tick(0, &w.ctx());
    for now in 1..=3 {
        assert_eq!(
            r.on_event(
                now,
                &w.ctx(),
                AutoEvent::Info("Đã tắt auto mua số lượng lớn")
            )
            .packets,
            [build_chat("muanhieu")]
        );
    }
    let out = r.on_event(4, &w.ctx(), AutoEvent::Info("Đã tắt auto mua số lượng lớn"));
    assert!(out.stopped);
    assert!(out.packets.is_empty());
}

#[test]
fn gop_invalid_conditions_stop_before_any_outbound_packet() {
    let w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.stop_condition_diem = 9;
    let out = GopRunner::new(cfg, false).tick(0, &w.ctx());
    assert!(out.stopped);
    assert!(out.packets.is_empty());
}

#[test]
fn gop_points_balance_is_extracted_from_real_style_materials_and_color_markup() {
    let w = World::new();
    let mut cfg = AutoGopConfig::default();
    cfg.run_tab = 3;
    cfg.stop_condition_diem = 2;
    cfg.point_index = 1;
    let mut r = GopRunner::new(cfg, false);
    r.tick(0, &w.ctx());
    r.tick(1, &w.ctx());
    let mut root = menu(
        66,
        &["Thể lệ", "Làm bánh\nCắm trại", "Đổi điểm\nHè sôi động"],
    );
    root.say = "|2|Nguyên liệu: 99 Hạt sen + 99 Bột nếp\n|7|Phí 2Ty Vàng/lần\n|1|Điểm sự kiện : 3.000 Điểm".into();
    assert_eq!(parse_points(&root), Some(3000));
    r.on_event(2, &w.ctx(), AutoEvent::Menu(&root));
    let out = r.on_event(
        3,
        &w.ctx(),
        AutoEvent::Menu(&menu(66, &["10Tr", "5.000", "3.000"])),
    );
    assert!(out.stopped);
    assert!(out.packets.is_empty());
}
