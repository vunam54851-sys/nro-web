use nro_protocol::{BagItem, CapsuleDestination, NpcEntry, NpcMenuPacket, NpcSayPacket, ITEM_ID_CAPSULE_VIP};

use crate::automation::{AutoContext, AutoEvent, AutoRunner};
use crate::config::{AutoTrichXuatConfig, ToolSettings, TrichXuatItemEntry};
use crate::trich_xuat::*;
use crate::{AutoKind, AutoRunStatus};

fn npc(id: i8, x: i16, y: i16) -> NpcEntry {
    NpcEntry {
        index: 0,
        status: 0,
        x,
        y,
        template_id: id,
        avatar: 0,
    }
}

fn bag_slot(id: i16, qty: i32) -> Option<BagItem> {
    Some(BagItem {
        template_id: id,
        quantity: qty,
        info: format!("Item {id}"),
        content: String::new(),
        index_ui: 0,
        options: Vec::new(),
    })
}

fn ctx<'a>(
    bag: &'a [Option<BagItem>],
    npcs: &'a [NpcEntry],
    map_id: u8,
    zone_id: i8,
    x: i16,
    y: i16,
) -> AutoContext<'a> {
    AutoContext {
        bag,
        npcs,
        mobs: &[],
        waypoints: &[],
        x,
        y,
        map_id,
        map_name: "",
        is_dead: false,
        bulk_buy_enabled: false,
        focused_npc: None,
        char_id: 1001,
        gender: 0,
        zone_id,
        hp: 100_000,
        hp_full: 100_000,
        mp: 50_000,
        mp_full: 50_000,
        map_chars: &[],
        item_maps: &[],
        active_item_times: &[],
        skills: &[],
    }
}

#[test]
fn confirm_dialog_parser_matches_real_dialog_and_never_reads_tao_ra_1_vien() {
    let real_chat = "|2|TIÊN THIÊN CHI KHÍ\nTiêu hao TOÀN BỘ linh khí hiện tại, tạo ra 1 viên Tiên Thiên Chi Khí.\nCần: 100.000 linh khí trở lên + 1 Bình Ngưng Khí (có 7.973)\n<color=#00ff00>Linh khí hiện tại: 104.510</color>";
    let inspect = inspect_confirm_dialog(real_chat);
    assert_eq!(inspect.result, ConfirmCheckResult::Ready);
    assert_eq!(inspect.required_linh_khi, Some(100_000));
    assert_eq!(inspect.current_linh_khi, Some(104_510));
    assert_eq!(inspect.binh_count, Some(7_973));
    assert!(!is_out_of_binh_text(real_chat));
    assert!(!is_not_enough_linh_khi_text(real_chat));
    assert!(!is_extract_success_text(real_chat));

    let low_lk = "Cần 100.000 linh khí + 1 Bình Ngưng Khí (có 12)\nLinh khí hiện tại: 99.999";
    let res_low = inspect_confirm_dialog(low_lk);
    assert_eq!(res_low.result, ConfirmCheckResult::NotEnoughLinhKhi);
    assert_eq!(res_low.current_linh_khi, Some(99_999));

    let out_binh = "Cần: 100.000 linh khí + 1 Bình Ngưng Khí (có 0)\nLinh khí hiện tại: 250.000";
    assert_eq!(
        inspect_confirm_dialog(out_binh).result,
        ConfirmCheckResult::OutOfBinh
    );
    assert!(is_out_of_binh_text("Không đủ Bình Ngưng Khí"));
    assert!(is_extract_success_text(
        "Bạn đã trích xuất thành công 1 viên Tiên Thiên Chi Khí"
    ));
}

#[test]
fn virtual_npc_confirm_menu_and_npc_say_complete_cycle_and_return_to_saved_coords() {
    let bag = vec![bag_slot(1800, 10), None];
    let npcs = vec![npc(21, 500, 336)];
    let mut cfg = AutoTrichXuatConfig::default();
    cfg.extract_delay_seconds = 60;
    cfg.use_saved_location = true;
    cfg.saved_map_id = 5;
    cfg.saved_map_name = "Đảo Kamê".into();
    cfg.saved_zone_id = 3;
    cfg.saved_x = 120;
    cfg.saved_y = 336;

    let mut runner = TrichXuatRunner::new(cfg);
    let context = ctx(&bag, &npcs, 5, 3, 120, 336);

    // Tick 0: đã ở đúng map 5, khu 3 -> di chuyển lại gần NPC 21 và mở menu (33)
    let out = runner.tick(1000, &context);
    assert!(out.packets.iter().any(|m| m.cmd == -7));
    assert!(out.packets.iter().any(|m| m.cmd == 33));

    // Bước 1: Menu chính Bà Hạt Mít
    let main_menu = NpcMenuPacket {
        npc_id: 21,
        say: "Ta có thể giúp gì?".into(),
        options: vec![
            "Pha lê hóa".into(),
            "Trích xuất Tiên Thiên".into(),
            "Đóng".into(),
        ],
    };
    let out = runner.on_event(1100, &context, AutoEvent::Menu(&main_menu));
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, 32);

    // Bước 2: Server dùng NPC ảo ID = 99
    let confirm_menu = NpcMenuPacket {
        npc_id: 99,
        say: "Tiêu hao TOÀN BỘ linh khí hiện tại, tạo ra 1 viên.\nCần: 100.000 linh khí + 1 Bình Ngưng Khí (có 50)\nLinh khí hiện tại: 120.000".into(),
        options: vec!["Trích xuất".into(), "Từ chối".into()],
    };
    let out = runner.on_event(1200, &context, AutoEvent::Menu(&confirm_menu));
    assert_eq!(out.packets.len(), 1);
    assert_eq!(out.packets[0].cmd, 32);
    // Phải gửi confirm tới đúng ID NPC ảo (99)
    assert_eq!(out.packets[0].reader().read_i16().unwrap(), 99);

    // Nhận NpcSay packet 38 từ NPC ảo 99 báo thành công -> đếm +1 và chạy về (120, 336)
    let say = NpcSayPacket {
        npc_id: 99,
        text: "Trích xuất thành công 1 viên Tiên Thiên Chi Khí!".into(),
    };
    let out = runner.on_event(1300, &context, AutoEvent::NpcSay(&say));
    let stats = out.trich_xuat_stats.unwrap();
    assert_eq!(stats.extracts_done, 1);
    assert_eq!(stats.last_linh_khi, Some(120_000));
    assert_eq!(stats.last_req_linh_khi, Some(100_000));
    assert_eq!(stats.last_binh_count, Some(50));
    // Kiểm tra có gói quay về tọa độ đã lưu (120, 336)
    assert!(out.packets.iter().any(|m| {
        if m.cmd != -7 {
            return false;
        }
        let mut r = m.reader();
        let _fly = r.read_i8().unwrap();
        r.read_i16().unwrap() == 120 && r.read_i16().unwrap() == 336
    }));
}

#[test]
fn wait_result_timeout_never_increments_and_low_linh_khi_polls_1s() {
    let bag = vec![bag_slot(1800, 10), None];
    let npcs = vec![npc(21, 500, 336)];
    let mut runner = TrichXuatRunner::new(AutoTrichXuatConfig::default());
    let context = ctx(&bag, &npcs, 5, 0, 500, 336);

    runner.tick(100, &context);
    let main_menu = NpcMenuPacket {
        npc_id: 21,
        say: "".into(),
        options: vec!["Luyện khí".into(), "Trích xuất Tiên Thiên".into(), "Đóng".into()],
    };
    runner.on_event(200, &context, AutoEvent::Menu(&main_menu));

    // Thiếu linh khí -> LowLinhKhiPoll (1s)
    let low_confirm = NpcMenuPacket {
        npc_id: 21,
        say: "Cần 100.000 linh khí\nLinh khí hiện tại: 50.000\nBình Ngưng Khí (có 10)".into(),
        options: vec!["Trích xuất".into(), "Đóng".into()],
    };
    let out = runner.on_event(300, &context, AutoEvent::Menu(&low_confirm));
    assert_eq!(out.trich_xuat_stats.as_ref().unwrap().next_extract_in_secs, 1);
    // Sau 500ms chưa quét lại
    let out_wait = runner.tick(800, &context);
    assert!(out_wait.packets.is_empty());
    // Đúng 1300ms (1s) mở lại menu
    let out_retry = runner.tick(1300, &context);
    assert!(out_retry.packets.iter().any(|m| m.cmd == 33));

    // Giả lập vào tới WaitResult rồi timeout 1500ms -> không tăng extracts_done
    runner.on_event(1400, &context, AutoEvent::Menu(&main_menu));
    let ok_confirm = NpcMenuPacket {
        npc_id: 21,
        say: "Cần 100.000 linh khí\nLinh khí hiện tại: 150.000\nBình Ngưng Khí (có 10)".into(),
        options: vec!["Trích xuất".into(), "Đóng".into()],
    };
    runner.on_event(1500, &context, AutoEvent::Menu(&ok_confirm));
    let out_timeout = runner.tick(3100, &context);
    assert_eq!(out_timeout.trich_xuat_stats.unwrap().extracts_done, 0);
}

#[test]
fn saved_location_travel_zone_retries_and_fallback_work_through_auto_runner() {
    let bag = vec![bag_slot(ITEM_ID_CAPSULE_VIP, 1), bag_slot(1800, 5), None];
    let npcs_home = vec![];
    let npcs_kame = vec![npc(21, 500, 336)];
    let mut settings = ToolSettings::default();
    settings.auto_trich_xuat.use_saved_location = true;
    settings.auto_trich_xuat.saved_map_id = 5;
    settings.auto_trich_xuat.saved_map_name = "Đảo Kamê".into();
    settings.auto_trich_xuat.saved_zone_id = 9;
    settings.auto_trich_xuat.saved_x = 180;
    settings.auto_trich_xuat.saved_y = 336;

    let mut runner = AutoRunner::new(AutoKind::AutoTrichXuat, &settings).unwrap();

    // 1. Đang ở Làng Aru (map 0) -> dùng Capsule VIP 194 bay về Đảo Kamê (map 5)
    let out = runner.tick(100, &ctx(&bag, &npcs_home, 0, 1, 100, 300), &settings);
    assert!(matches!(out.status, AutoRunStatus::Paused { .. }));
    assert!(out.packets.iter().any(|m| m.cmd == -43));

    let dests = vec![CapsuleDestination {
        map_name: "Đảo Kamê".into(),
        planet_name: "Trái Đất".into(),
    }];
    let out = runner.on_event(
        200,
        &ctx(&bag, &npcs_home, 0, 1, 100, 300),
        AutoEvent::CapsuleMaps(&dests),
        &settings,
    );
    assert!(out.packets.iter().any(|m| m.cmd == -91));

    // 2. Tới map 5 nhưng ở khu 1 -> chờ ổn định 1500ms rồi thử đổi khu 9 tối đa 5 lần
    let kame_zone1 = ctx(&bag, &npcs_kame, 5, 1, 300, 336);
    runner.tick(1000, &kame_zone1, &settings);
    let settled = runner.tick(2600, &kame_zone1, &settings);
    assert!(settled.packets.iter().any(|m| m.cmd == 21)); // lần 1 đổi khu 9

    for attempt in 2..=5 {
        let t = 2600 + (attempt as u64 - 1) * 3000;
        let out = runner.tick(t, &kame_zone1, &settings);
        assert!(out.packets.iter().any(|m| m.cmd == 21));
    }

    // Lần thứ 6 (hết 5 lần thử khu 9 thất bại vì khu đầy): tiếp tục auto tại khu 1, về (180, 336) và mở NPC 21!
    let fallback = runner.tick(2600 + 5 * 3000, &kame_zone1, &settings);
    assert!(matches!(fallback.status, AutoRunStatus::Running { .. }));
    assert!(fallback.packets.iter().any(|m| m.cmd == -7));
    assert!(fallback.packets.iter().any(|m| m.cmd == 33));
}

#[test]
fn multi_item_auto_runs_independently_and_rechecks_missing_items() {
    let bag = vec![bag_slot(2001, 5), bag_slot(2002, 1), None];
    let mut cfg = AutoTrichXuatConfig::default();
    cfg.extract_enabled = false;
    cfg.item_auto_enabled = true;
    cfg.items = vec![
        TrichXuatItemEntry {
            item_id: 2001,
            item_name: "Đan A".into(),
            delay_seconds: 10,
            delay_ms: None,
            enabled: true,
        },
        TrichXuatItemEntry {
            item_id: 2002,
            item_name: "Đan B".into(),
            delay_seconds: 3600,
            delay_ms: None,
            enabled: false,
        },
        TrichXuatItemEntry {
            item_id: 9999,
            item_name: "Không có".into(),
            delay_seconds: 60,
            delay_ms: None,
            enabled: true,
        },
    ];

    let mut runner = TrichXuatRunner::new(cfg);
    let context = ctx(&bag, &[], 5, 0, 100, 300);

    // Lần đầu dùng ngay Đan A (2001)
    let out1 = runner.tick(1000, &context);
    assert_eq!(out1.packets.len(), 1);
    assert_eq!(out1.packets[0].cmd, -43);
    assert_eq!(out1.trich_xuat_stats.unwrap().items_used, 1);

    // Sau 5s: Đan A đang cooldown 10s, Đan B bị tắt, 9999 thiếu trong túi (delay check lại 5s)
    let out2 = runner.tick(6000, &context);
    assert!(out2.packets.is_empty());

    // Đủ 10s (t=11000): Đan A dùng lại
    let out3 = runner.tick(11_000, &context);
    assert_eq!(out3.packets.len(), 1);
    assert_eq!(out3.trich_xuat_stats.unwrap().items_used, 2);
}

#[test]
fn legacy_tool_settings_json_without_auto_trich_xuat_deserializes() {
    let legacy = serde_json::json!({
        "client_version": "2.4.8",
        "auto_reconnect": true
    });
    let parsed: ToolSettings = serde_json::from_value(legacy).unwrap();
    assert!(parsed.auto_trich_xuat.extract_enabled);
    assert_eq!(parsed.auto_trich_xuat.extract_delay_seconds, 60);
    assert!(!parsed.auto_trich_xuat.use_saved_location);
}
