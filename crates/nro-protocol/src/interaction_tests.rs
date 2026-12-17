use crate::*;

#[test]
fn item_discard_confirmation_fields_and_truncation_match_client_protocol() {
    let mut w = MsgWriter::new();
    w.write_i8(1)
        .write_i8(1)
        .write_i8(-2)
        .write_utf("Vứt toàn bộ vật phẩm?");
    let msg = Message::from_writer(-43, w);
    let parsed = parse_item_action(&msg).unwrap();
    assert_eq!((parsed.action, parsed.where_loc, parsed.slot), (1, 1, -2));
    assert_eq!(
        build_use_item(1, 1, -2, -1),
        Message::new(-43, vec![1, 1, 254])
    );
    assert_eq!(
        build_use_item(2, 1, -2, -1),
        Message::new(-43, vec![2, 1, 254])
    );
    for length in 0..msg.data.len() {
        assert!(parse_item_action(&Message::new(-43, msg.data[..length].to_vec())).is_err());
    }
}

#[test]
fn capsule_list_pairs_names_planets_and_selects_index_not_map_id() {
    let mut w = MsgWriter::new();
    w.write_i8(2)
        .write_utf("Nhà")
        .write_utf("Trái Đất")
        .write_utf("Đảo Kamê")
        .write_utf("Trái Đất");
    let msg = Message::from_writer(-91, w);
    let maps = parse_capsule_destinations(&msg).unwrap();
    assert_eq!(maps.len(), 2);
    assert_eq!(maps[1].map_name, "Đảo Kamê");
    assert_eq!(maps[1].planet_name, "Trái Đất");
    assert_eq!(build_capsule_select(1), Message::new(-91, vec![1]));
    for len in 0..msg.data.len() {
        assert!(parse_capsule_destinations(&Message::new(-91, msg.data[..len].to_vec())).is_err());
    }
    assert!(parse_capsule_destinations(&Message::new(-91, vec![255])).is_err());
    // Server thực tế gửi thêm metadata cuối gói -91; phải bỏ qua phần dư giống Controller.cs.
    let mut extended = msg.clone();
    extended.data.extend([1, 0, 5, 21]);
    assert_eq!(parse_capsule_destinations(&extended).unwrap(), maps);
    assert!(parse_capsule_destinations(&Message::new(-91, vec![0, 1]))
        .unwrap()
        .is_empty());
    assert!(parse_capsule_destinations(&Message::new(-91, vec![0]))
        .unwrap()
        .is_empty());
}

#[test]
fn npc_menu_optional_avatar_and_truncation() {
    let mut w = MsgWriter::new();
    w.write_i16(66)
        .write_utf("Bạn có 5.000 điểm")
        .write_u8(2)
        .write_utf("Shop")
        .write_utf("Đổi điểm");
    let msg = Message::from_writer(32, w);
    let menu = parse_npc_menu(&msg).unwrap();
    assert_eq!(menu.npc_id, 66);
    assert_eq!(menu.options, ["Shop", "Đổi điểm"]);
    for len in 0..msg.data.len() {
        assert!(parse_npc_menu(&Message::new(32, msg.data[..len].to_vec())).is_err());
    }
    let mut extended = msg.clone();
    extended.data.extend([0, 42]);
    assert_eq!(parse_npc_menu(&extended).unwrap(), menu);
}

#[test]
fn npc_say_optional_avatar_and_truncation() {
    let mut w = MsgWriter::new();
    w.write_i16(21)
        .write_utf("Trích xuất thành công 1 viên Tiên Thiên Chi Khí");
    let msg = Message::from_writer(38, w);
    let say = parse_npc_say(&msg).unwrap();
    assert_eq!(say.npc_id, 21);
    assert_eq!(
        say.text,
        "Trích xuất thành công 1 viên Tiên Thiên Chi Khí"
    );
    for len in 0..msg.data.len() {
        assert!(parse_npc_say(&Message::new(38, msg.data[..len].to_vec())).is_err());
    }
    let mut with_avatar = msg.clone();
    with_avatar.data.extend([0, 99]);
    assert_eq!(parse_npc_say(&with_avatar).unwrap(), say);
}

#[test]
fn ui_menu_uses_explicit_focused_npc_and_rejects_truncated_utf() {
    let mut w = MsgWriter::new();
    w.write_utf("Đổi điểm").write_utf("Cửa hàng");
    let msg = Message::from_writer(33, w);
    let menu = parse_ui_menu(&msg, 66).unwrap();
    assert_eq!(menu.npc_id, 66);
    assert_eq!(menu.options, ["Đổi điểm", "Cửa hàng"]);
    assert!(parse_ui_menu(
        &Message::new(33, msg.data[..msg.data.len() - 1].to_vec()),
        66
    )
    .is_err());
}

#[test]
fn all_supported_shop_layouts_options_parts_and_empty_slots() {
    for kind in [0, 1, 2, 3, 4, 8] {
        let mut w = MsgWriter::new();
        w.write_i8(kind).write_u8(1).write_utf("Sự kiện\nĐặc biệt");
        if kind == 2 {
            w.write_u8(4);
        }
        w.write_u8(2).write_i16(-1).write_i16(1581);
        match kind {
            0 | 8 => {
                w.write_i32(200).write_i32(3);
                if kind == 8 {
                    w.write_i32(50);
                }
            }
            1 => {
                w.write_i64(2_000_000_000);
            }
            2 => {
                w.write_i16(20)
                    .write_i32(30)
                    .write_i32(40)
                    .write_i8(1)
                    .write_i32(50)
                    .write_i8(0);
            }
            3 => {
                w.write_i16(459).write_i32(9);
            }
            4 => {
                w.write_utf("Cần thêm điều kiện");
            }
            _ => unreachable!(),
        }
        w.write_u8(2)
            .write_i16(30)
            .write_i64(7_000_000_000)
            .write_i16(-1)
            .write_i64(0)
            .write_i8(1)
            .write_i8(1)
            .write_i16(10)
            .write_i16(11)
            .write_i16(12)
            .write_i16(13);
        let msg = Message::from_writer(-44, w);
        let shop = parse_shop(&msg).unwrap();
        assert_eq!(shop.shop_type, kind);
        assert!(shop.tabs[0].items[0].is_none());
        let item = shop.find(1581).unwrap();
        assert_eq!(
            item.options,
            [ItemOption {
                id: 30,
                param: 7_000_000_000
            }]
        );
        if kind == 3 {
            assert_eq!(item.special_currency, Some(459));
            assert_eq!(item.special_price, 9);
            assert_eq!(item.buy_type, 3);
        }
        if kind == 2 {
            assert_eq!(shop.tabs[0].max_pages, Some(4));
            assert_eq!(item.item_id, Some(20));
        }
        if kind == 1 {
            assert_eq!(item.power_required, 2_000_000_000);
        }
        for len in 0..msg.data.len() {
            assert!(
                parse_shop(&Message::new(-44, msg.data[..len].to_vec())).is_err(),
                "kind {kind}, prefix {len}"
            );
        }
    }
    assert!(parse_shop(&Message::new(-44, vec![99, 0])).is_err());

    // PC4.0 shop_type == 3 uses u16 iconSpec (65535 -> -1, >= 32768 stays positive)
    for (raw_icon, expected) in [(65535u16, -1i32), (40000u16, 40000i32)] {
        let mut w = MsgWriter::new();
        w.write_i8(3)
            .write_u8(1)
            .write_utf("Spec")
            .write_u8(1)
            .write_i16(1581)
            .write_u16(raw_icon)
            .write_i32(5)
            .write_u8(0)
            .write_i8(0)
            .write_i8(0);
        let shop = parse_shop(&Message::from_writer(-44, w)).unwrap();
        assert_eq!(shop.find(1581).unwrap().special_currency, Some(expected));
    }
}

#[test]
fn only_single_quantity_forms_are_eligible_for_automatic_reply() {
    assert!(is_quantity_input(&ClientInputPacket {
        title: "Nhập số lượng".into(),
        field_names: vec!["Số lượng mua".into()]
    }));
    assert!(!is_quantity_input(&ClientInputPacket {
        title: "Đổi mật khẩu".into(),
        field_names: vec!["Mật khẩu".into()]
    }));
    assert!(!is_quantity_input(&ClientInputPacket {
        title: "Số lượng".into(),
        field_names: vec!["A".into(), "B".into()]
    }));
    let mut w = MsgWriter::new();
    w.write_utf("Nhập")
        .write_u8(1)
        .write_utf("Số lượng")
        .write_i8(0);
    assert_eq!(
        parse_client_input(&Message::from_writer(-125, w))
            .unwrap()
            .field_names,
        ["Số lượng"]
    );
    assert!(parse_client_input(&Message::new(-125, vec![0, 0, 1])).is_err());
}
