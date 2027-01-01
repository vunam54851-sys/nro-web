use crate::*;
use crate::{coupon_refill::CouponRefill, discard::Discard};
use nro_protocol::*;

#[test]
fn coupon_bulk_disable_during_purchase_waits_for_bag_before_reenabling() {
    let mut w = World::new();
    let mut r = CouponRefill::default();
    buy(&mut r, &w, 0);
    assert!(r
        .on_event(1, &w.ctx(), AutoEvent::Info("Đã tắt auto mua"))
        .packets
        .is_empty());
    assert!(r
        .on_event(2, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(r.tick(3, &w.ctx(), &cfg()).unwrap().packets.is_empty());
    w.item(459, 1000);
    r.tick(4, &w.ctx(), &cfg());
    r.tick(604, &w.ctx(), &cfg());
    assert_eq!(
        r.tick(605, &w.ctx(), &cfg()).unwrap().packets,
        [build_chat("muanhieu")]
    );
    let empty = World::new();
    let mut uncertain = CouponRefill::default();
    buy(&mut uncertain, &empty, 0);
    uncertain.disconnected();
    uncertain.disconnected();
    assert!(uncertain
        .on_event(1, &empty.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(uncertain
        .tick(2, &empty.ctx(), &cfg())
        .unwrap()
        .packets
        .is_empty());
    assert!(uncertain.take_finished());
    let w = World::new();
    let mut r = CouponRefill::default();
    buy(&mut r, &w, 0);
    r.on_event(1, &w.ctx(), AutoEvent::Info("Đã tắt auto mua"));
    assert!(r.tick(2500, &w.ctx(), &cfg()).unwrap().packets.is_empty());
    assert!(r.take_finished());
}

#[test]
fn refill_yields_to_discard_between_batches_and_preserves_remaining_target() {
    let mut w = World::new();
    w.item(1436, 99);
    let mut settings = ToolSettings::default();
    settings.auto_discard.enabled = true;
    settings.auto_gop = cfg();
    let mut runner = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    assert_eq!(
        runner.tick(0, &w.ctx(), &settings).packets,
        [build_use_item(1, 1, 0, -1)]
    );
    let req = ItemActionRequest {
        action: 1,
        where_loc: 1,
        slot: 0,
        info: String::new(),
    };
    assert_eq!(
        runner
            .on_event(1, &w.ctx(), AutoEvent::ItemAction(&req), &settings)
            .packets,
        [build_use_item(2, 1, 0, -1)]
    );
    w.bag.clear();
    assert_eq!(
        runner.tick(2, &w.ctx(), &settings).packets,
        [build_open_menu(39)]
    );
    runner.on_event(2, &w.ctx(), AutoEvent::Menu(&menu()), &settings);
    runner.on_event(2, &w.ctx(), AutoEvent::Shop(&shop()), &settings);
    assert_eq!(
        runner
            .on_event(2, &w.ctx(), AutoEvent::Input(&input()), &settings)
            .packets,
        [build_client_input(&["1000"])]
    );
    w.item(459, 1000);
    runner.tick(3, &w.ctx(), &settings);
    w.bag.push(Some(BagItem {
        index_ui: 1,
        template_id: 1436,
        quantity: 3,
        info: String::new(),
        content: String::new(),
        options: vec![],
    }));
    runner.tick(603, &w.ctx(), &settings);
    assert_eq!(
        runner.tick(604, &w.ctx(), &settings).packets,
        [build_use_item(1, 1, 1, -1)]
    );
    assert!(runner
        .on_event(604, &w.ctx(), AutoEvent::Input(&input()), &settings)
        .packets
        .is_empty());
    let req = ItemActionRequest { slot: 1, ..req };
    assert_eq!(
        runner
            .on_event(605, &w.ctx(), AutoEvent::ItemAction(&req), &settings)
            .packets,
        [build_use_item(2, 1, 1, -1)]
    );
    w.bag[1] = None;
    assert_eq!(
        runner.tick(606, &w.ctx(), &settings).packets,
        [build_open_menu(39)]
    );
    runner.on_event(606, &w.ctx(), AutoEvent::Menu(&menu()), &settings);
    runner.on_event(606, &w.ctx(), AutoEvent::Shop(&shop()), &settings);
    assert_eq!(
        runner
            .on_event(606, &w.ctx(), AutoEvent::Input(&input()), &settings)
            .packets,
        [build_client_input(&["500"])]
    );
}

#[test]
fn fresh_login_filters_bag_before_primary_auto_and_high_slot_does_not_use_template_sentinel() {
    let mut w = World::new();
    w.item(1436, 1);
    let mut settings = ToolSettings::default();
    settings.auto_discard.enabled = true;
    let mut r = AutoRunner::new(AutoKind::AutoDungNhanh, &settings).unwrap();
    r.prepare_reconnect(&w.ctx());
    assert!(r.tick(0, &w.ctx(), &settings).packets.is_empty());
    assert_eq!(
        r.tick(1500, &w.ctx(), &settings).packets,
        [build_use_item(1, 1, 0, -1)]
    );
    w.bag = vec![None; 256];
    w.bag[254] = Some(BagItem {
        index_ui: 254,
        template_id: 1436,
        quantity: 1,
        info: String::new(),
        content: String::new(),
        options: vec![],
    });
    let mut d = Discard::default();
    assert_eq!(
        d.tick(0, &w.ctx(), &settings.auto_discard, AutoKind::AutoGop)
            .unwrap()
            .packets,
        [build_use_item(1, 1, -2, -1)]
    );
    w.bag[255] = w.bag[254].take();
    w.bag[255].as_mut().unwrap().index_ui = 255;
    assert!(Discard::default()
        .tick(0, &w.ctx(), &settings.auto_discard, AutoKind::AutoGop)
        .is_none());
}

struct World {
    bag: Vec<Option<BagItem>>,
    npcs: Vec<NpcEntry>,
}
impl World {
    fn new() -> Self {
        Self {
            bag: vec![],
            npcs: [39, 92, 56, 66, 18]
                .into_iter()
                .enumerate()
                .map(|(index, template_id)| NpcEntry {
                    index,
                    template_id,
                    status: 0,
                    x: 100,
                    y: 200,
                    avatar: 0,
                })
                .collect(),
        }
    }
    fn item(&mut self, id: i16, quantity: i32) {
        self.bag = vec![Some(BagItem {
            index_ui: 0,
            template_id: id,
            quantity,
            info: String::new(),
            content: String::new(),
            options: vec![],
        })];
    }
    fn ctx(&self) -> AutoContext<'_> {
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
            focused_npc: Some(39),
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
}
fn cfg() -> AutoGopConfig {
    AutoGopConfig {
        coupon_refill_enabled: true,
        coupon_target: 1500,
        ..Default::default()
    }
}
fn menu() -> NpcMenuPacket {
    NpcMenuPacket {
        npc_id: 39,
        say: String::new(),
        options: vec!["Khác".into(), "Tiệm\nhồng ngọc".into()],
    }
}
fn shop() -> ShopPacket {
    ShopPacket {
        shop_type: 3,
        tabs: vec![ShopTab {
            name: "Quy đổi".into(),
            max_pages: None,
            items: vec![Some(ShopItem {
                template_id: 459,
                item_id: None,
                coin: 0,
                gold: 0,
                special_currency: Some(1581),
                special_price: 1,
                quantity: 0,
                buy_type: 3,
                reason: String::new(),
                power_required: 0,
                options: vec![],
            })],
        }],
    }
}
fn input() -> ClientInputPacket {
    ClientInputPacket {
        title: "Mua phiếu".into(),
        field_names: vec!["Số lượng".into()],
    }
}
fn buy(r: &mut CouponRefill, w: &World, now: u64) -> AutoTickOutput {
    assert_eq!(
        r.tick(now, &w.ctx(), &cfg()).unwrap().packets.last(),
        Some(&build_open_menu(39))
    );
    assert_eq!(
        r.on_event(now, &w.ctx(), AutoEvent::Menu(&menu())).packets,
        [build_confirm_menu(39, 1)]
    );
    assert_eq!(
        r.on_event(now, &w.ctx(), AutoEvent::Shop(&shop())).packets,
        [build_buy_item(3, 459, 0)]
    );
    r.on_event(now, &w.ctx(), AutoEvent::Input(&input()))
}

#[test]
fn coupon_counts_only_server_bag_and_last_batch_never_exceeds_target() {
    let mut w = World::new();
    let mut r = CouponRefill::default();
    assert_eq!(buy(&mut r, &w, 0).packets, [build_client_input(&["1000"])]);
    assert_eq!(w.ctx().count(459), 0);
    assert!(r
        .on_event(1, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert!(r.tick(2, &w.ctx(), &cfg()).unwrap().packets.is_empty());
    w.item(459, 1000);
    r.tick(3, &w.ctx(), &cfg());
    r.tick(603, &w.ctx(), &cfg());
    assert_eq!(
        r.tick(604, &w.ctx(), &cfg()).unwrap().packets,
        [build_buy_item(3, 459, 0)]
    );
    assert_eq!(
        r.on_event(604, &w.ctx(), AutoEvent::Input(&input()))
            .packets,
        [build_client_input(&["500"])]
    );
    w.item(459, 1500);
    let out = r.tick(605, &w.ctx(), &cfg()).unwrap();
    assert!(!out.stopped);
    assert!(r.take_finished());
    assert!(!r.active());
    assert!(r.tick(606, &w.ctx(), &cfg()).is_none());
}

#[test]
fn coupon_missing_santa_resource_error_and_timeout_skip_with_bounded_retry() {
    let mut w = World::new();
    w.npcs.retain(|n| n.template_id != 39);
    let mut r = CouponRefill::default();
    let out = r.tick(0, &w.ctx(), &cfg()).unwrap();
    assert!(!out.stopped);
    assert!(r.take_finished());
    assert!(r.tick(59999, &w.ctx(), &cfg()).is_none());
    w.npcs = World::new().npcs;
    assert!(!r.tick(60000, &w.ctx(), &cfg()).unwrap().packets.is_empty());
    let out = r.on_event(60001, &w.ctx(), AutoEvent::Info("Không đủ hồng ngọc"));
    assert!(!out.stopped);
    assert!(r.take_finished());
    let mut r = CouponRefill::default();
    for t in [0, 2501, 5002] {
        assert_eq!(
            r.tick(t, &w.ctx(), &cfg()).unwrap().packets.last(),
            Some(&build_open_menu(39))
        );
        assert!(r
            .tick(t + 2500, &w.ctx(), &cfg())
            .unwrap()
            .packets
            .is_empty());
    }
    assert!(!r.active());
    assert!(r.take_finished());
}

#[test]
fn coupon_validates_menu_shop_quantity_form_and_never_replays_unconfirmed_buy() {
    let w = World::new();
    for wrong in 0..3 {
        let mut r = CouponRefill::default();
        r.tick(0, &w.ctx(), &cfg());
        let mut m = menu();
        if wrong == 0 {
            m.options.swap(0, 1);
        }
        let out = r.on_event(1, &w.ctx(), AutoEvent::Menu(&m));
        if wrong == 0 {
            assert!(out.packets.is_empty());
            assert!(r.take_finished());
            continue;
        }
        let mut s = shop();
        if wrong == 1 {
            s.tabs[0].name = "Shop khác".into();
        }
        let out = r.on_event(2, &w.ctx(), AutoEvent::Shop(&s));
        if wrong == 1 {
            assert!(out.packets.is_empty());
            assert!(r.take_finished());
            continue;
        }
        let mut form = input();
        form.field_names = vec!["Mật khẩu".into()];
        assert!(r
            .on_event(3, &w.ctx(), AutoEvent::Input(&form))
            .packets
            .is_empty());
        assert!(r.take_finished());
    }
    let mut r = CouponRefill::default();
    buy(&mut r, &w, 0);
    assert!(r.tick(2500, &w.ctx(), &cfg()).unwrap().packets.is_empty());
    assert!(r.take_finished());
    assert!(r
        .on_event(2501, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
}

#[test]
fn coupon_reconnect_uses_fresh_stock_and_bulk_enable_does_not_toggle_repeatedly() {
    let mut w = World::new();
    let mut r = CouponRefill::default();
    buy(&mut r, &w, 0);
    r.disconnected();
    w.item(459, 1000);
    assert!(r
        .on_event(1, &w.ctx(), AutoEvent::Input(&input()))
        .packets
        .is_empty());
    assert_eq!(buy(&mut r, &w, 2).packets, [build_client_input(&["500"])]);
    let w = World::new();
    let mut ctx = w.ctx();
    ctx.bulk_buy_enabled = false;
    let mut r = CouponRefill::default();
    assert_eq!(
        r.tick(0, &ctx, &cfg()).unwrap().packets,
        [build_chat("muanhieu")]
    );
    r.tick(350, &ctx, &cfg());
    assert_eq!(
        r.tick(351, &ctx, &cfg()).unwrap().packets,
        [build_open_menu(39)]
    );
    for t in 352..355 {
        r.on_event(t, &ctx, AutoEvent::Info("Đã tắt auto mua"));
    }
    assert!(r.take_finished());
    assert!(!r.active());
}

#[test]
fn coupon_only_runs_for_enabled_gop_and_failure_starts_a_new_gop_run() {
    let w = World::new();
    let mut settings = ToolSettings::default();
    settings.auto_gop = cfg();
    settings.auto_gop.run_tab = 1;
    for kind in [
        AutoKind::AutoDungNhanh,
        AutoKind::AutoMuaNhieu,
        AutoKind::NpcMenuHelper,
    ] {
        let out = AutoRunner::new(kind, &settings)
            .unwrap()
            .tick(0, &w.ctx(), &settings);
        assert!(!out.packets.contains(&build_open_menu(39)));
    }
    let mut r = AutoRunner::new(AutoKind::AutoGop, &settings).unwrap();
    assert_eq!(
        r.tick(0, &w.ctx(), &settings).packets,
        [build_open_menu(39)]
    );
    assert!(
        !r.on_event(
            1,
            &w.ctx(),
            AutoEvent::Info("Không đủ tài nguyên"),
            &settings
        )
        .stopped
    );
    let mut opened = false;
    for t in 2..20 {
        let out = r.tick(t, &w.ctx(), &settings);
        assert!(!out.stopped);
        assert!(!out.packets.contains(&build_open_menu(39)));
        opened |= out.packets.contains(&build_open_menu(92));
    }
    assert!(opened);
}

#[test]
fn discard_requests_whole_stack_and_only_confirms_matching_bag_identity_once() {
    let mut w = World::new();
    w.item(1436, 99);
    let cfg = AutoDiscardConfig {
        enabled: true,
        ..Default::default()
    };
    let mut d = Discard::default();
    assert_eq!(
        d.tick(0, &w.ctx(), &cfg, AutoKind::AutoGop)
            .unwrap()
            .packets,
        [build_use_item(1, 1, 0, -1)]
    );
    let mut req = ItemActionRequest {
        action: 1,
        where_loc: 1,
        slot: 0,
        info: "Vứt Hộp thánh tôn".into(),
    };
    req.action = 0;
    assert!(d
        .confirm(1, &w.ctx(), &cfg, &req, AutoKind::AutoGop)
        .packets
        .is_empty());
    req.action = 1;
    req.where_loc = 0;
    assert!(d
        .confirm(1, &w.ctx(), &cfg, &req, AutoKind::AutoGop)
        .packets
        .is_empty());
    req.where_loc = 1;
    req.slot = 1;
    assert!(d
        .confirm(1, &w.ctx(), &cfg, &req, AutoKind::AutoGop)
        .packets
        .is_empty());
    req.slot = 0;
    assert_eq!(
        d.confirm(2, &w.ctx(), &cfg, &req, AutoKind::AutoGop)
            .packets,
        [build_use_item(2, 1, 0, -1)]
    );
    assert!(d
        .confirm(3, &w.ctx(), &cfg, &req, AutoKind::AutoGop)
        .packets
        .is_empty());
    assert_eq!(w.ctx().count(1436), 99);
    w.bag.clear();
    assert!(d.tick(4, &w.ctx(), &cfg, AutoKind::AutoGop).is_none());
    assert!(!d.active());
}

#[test]
fn discard_slot_replacement_disabled_death_disconnect_and_timeout_cannot_confirm() {
    let mut w = World::new();
    w.item(1436, 5);
    let cfg = AutoDiscardConfig {
        enabled: true,
        ..Default::default()
    };
    let req = ItemActionRequest {
        action: 1,
        where_loc: 1,
        slot: 0,
        info: String::new(),
    };
    for mode in 0..5 {
        w.item(1436, 5);
        let mut d = Discard::default();
        d.tick(0, &w.ctx(), &cfg, AutoKind::AutoGop);
        let mut changed = cfg.clone();
        if mode == 0 {
            w.item(1581, 5);
        }
        if mode == 1 {
            changed.enabled = false;
        }
        if mode == 2 {
            d.reset();
        }
        let mut ctx = w.ctx();
        ctx.is_dead = mode == 3;
        assert!(d
            .confirm(
                if mode == 4 { 2500 } else { 1 },
                &ctx,
                &changed,
                &req,
                AutoKind::AutoGop
            )
            .packets
            .is_empty());
    }
    let mut d = Discard::default();
    for t in [0, 3100, 6200] {
        d.tick(t, &w.ctx(), &cfg, AutoKind::AutoGop);
        assert!(d
            .tick(t + 2500, &w.ctx(), &cfg, AutoKind::AutoGop)
            .unwrap()
            .packets
            .is_empty());
    }
    assert!(d.tick(8701, &w.ctx(), &cfg, AutoKind::AutoGop).is_none());
}

#[test]
fn legacy_defaults_and_nested_settings_roundtrip() {
    let mut settings: ToolSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.auto_discard.item_ids, [1436]);
    assert!(!settings.auto_discard.enabled);
    assert_eq!(settings.auto_gop.coupon_target, 100000);
    assert_eq!(settings.auto_gop.coupon_batch, 1000);
    settings.auto_gop.coupon_refill_enabled = true;
    settings.auto_discard.enabled = true;
    assert_eq!(
        serde_json::from_str::<ToolSettings>(&serde_json::to_string(&settings).unwrap()).unwrap(),
        settings
    );
}
