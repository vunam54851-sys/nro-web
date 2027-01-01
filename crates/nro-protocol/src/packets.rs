//! Bộ dựng gói tin gửi lên server (`Service.cs`) và bộ giải mã gói tin nhận (`Controller.cs`).

use serde::{Deserialize, Serialize};

use crate::{Message, MsgWriter, ProtocolError, DEFAULT_IS_READ_INT};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemOption {
    pub id: i16,
    pub param: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BagItem {
    pub index_ui: usize,
    pub template_id: i16,
    pub quantity: i32,
    pub info: String,
    pub content: String,
    pub options: Vec<ItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyExchange {
    pub raw_key: Vec<u8>,
    pub ip2: Option<String>,
    pub port2: Option<i32>,
    pub is_connect2: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharLoginInfo {
    pub char_id: i32,
    pub gender: i8,
    pub name: String,
    pub power: i64,
    pub xu: i64,
    pub luong_khoa: i32,
    pub luong: i32,
    pub skill_ids: Vec<i16>,
    pub bag: Vec<Option<BagItem>>,
    pub box_items: Vec<Option<BagItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BagUpdate {
    Full(Vec<Option<BagItem>>),
    UpdateQuantity { slot: usize, quantity: i32 },
    Ignored(i8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharStats {
    pub hp_goc: i32,
    pub mp_goc: i32,
    pub dam_goc: i32,
    pub hp_full: i32,
    pub mp_full: i32,
    pub hp: i32,
    pub mp: i32,
    pub speed: i8,
    pub dam_full: i32,
    pub def_full: i32,
    pub critical_full: i8,
    pub tiem_nang: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharDiedInfo {
    pub pk: i8,
    pub x: i16,
    pub y: i16,
    pub power: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcEntry {
    pub index: usize,
    pub status: i8,
    pub x: i16,
    pub y: i16,
    pub template_id: i8,
    pub avatar: i16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapWaypointEntry {
    pub min_x: i16,
    pub min_y: i16,
    pub max_x: i16,
    pub max_y: i16,
    pub is_enter: bool,
    pub is_offline: bool,
    pub name: String,
}

impl MapWaypointEntry {
    /// Tâm X/Y để nhân vật di chuyển vào cổng chuyển map (`XmapController.cs`).
    pub fn target_xy(&self) -> (i16, i16) {
        let cx = ((self.min_x as i32 + self.max_x as i32) / 2) as i16;
        let cy = self.max_y;
        (cx, cy)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapMobEntry {
    pub mob_id: u8,
    pub template_id: u8,
    pub sys: i8,
    pub hp: i64,
    pub max_hp: i64,
    pub level: i8,
    pub x: i16,
    pub y: i16,
    pub x_first: i16,
    pub y_first: i16,
    pub status: i8,
    pub level_boss: i8,
    pub is_boss: bool,
}

impl MapMobEntry {
    pub fn is_alive(&self) -> bool {
        self.hp > 0 && self.status != 0 && self.status != 1
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapInfo {
    pub map_id: u8,
    pub planet_id: i8,
    pub tile_id: i8,
    pub bg_id: i8,
    pub type_map: i8,
    pub map_name: String,
    pub zone_id: i8,
    pub x: Option<i16>,
    pub y: Option<i16>,
    pub waypoints: Vec<MapWaypointEntry>,
    pub mobs: Vec<MapMobEntry>,
    pub npcs: Vec<NpcEntry>,
    pub items: Vec<crate::MapItemEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcMenuPacket {
    pub npc_id: i16,
    pub say: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcSayPacket {
    pub npc_id: i16,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemTextTimePacket {
    pub id: i8,
    pub text: String,
    pub seconds: i16,
}

/// Thời gian hiệu lực item/buff đang chạy do server gửi qua gói `65` (`GameScr.textTime`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveItemTime {
    pub id: i8,
    pub text: String,
    /// Mốc unix ms khi hiệu lực hết hạn (`0` nếu `seconds < 0` tức vĩnh viễn / không rõ).
    pub expires_at_ms: u64,
}

impl ActiveItemTime {
    pub fn remaining_secs(&self, now_ms: u64) -> u32 {
        if self.expires_at_ms == 0 {
            return 0;
        }
        (self.expires_at_ms.saturating_sub(now_ms) / 1_000) as u32
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.expires_at_ms == 0 || self.expires_at_ms > now_ms
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInputPacket {
    pub title: String,
    pub field_names: Vec<String>,
}

// =========================================================================
// BUILDERS: Client -> Server (khớp `Service.cs`)
// =========================================================================

pub fn build_get_key() -> Message {
    Message::empty(-27)
}

pub fn build_set_client_type(version: &str) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(2) // messageNotLogin(2)
        .write_i8(4) // Main.typeClient = PC (4)
        .write_i8(2) // zoomLevel
        .write_bool(false) // isGprs
        .write_i32(1024) // GameCanvas.w
        .write_i32(600) // GameCanvas.h
        .write_bool(true) // isQwerty
        .write_bool(false) // isTouch
        // Khớp chính xác `GameCanvas.getPlatformName() + "|" + GameMidlet.VERSION`
        .write_utf(&format!("Pc platform xxx|{version}"));
    Message::from_writer(-29, w)
}

pub fn build_update_caption(gender: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(gender);
    Message::from_writer(-41, w)
}

pub fn build_login(username: &str, password: &str, version: &str, login_type: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(0) // messageNotLogin(0)
        .write_utf(username)
        .write_utf(password)
        .write_utf(version)
        .write_i8(login_type);
    Message::from_writer(-29, w)
}

pub fn build_client_ok() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(13); // messageNotMap(13)
    Message::from_writer(-28, w)
}

pub fn build_finish_load_map() -> Message {
    Message::empty(-39)
}

pub fn build_finish_update() -> Message {
    Message::empty(-38)
}

pub fn build_request_map_template(map_id: u8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(10) // messageNotMap(10)
        .write_u8(map_id);
    Message::from_writer(-28, w)
}

pub fn build_chat(text: &str) -> Message {
    let mut w = MsgWriter::new();
    w.write_utf(text);
    Message::from_writer(44, w)
}

pub fn build_use_item(use_type: i8, where_loc: i8, index_ui: i8, template_id: i16) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(use_type).write_i8(where_loc).write_i8(index_ui);
    if index_ui == -1 {
        w.write_i16(template_id);
    }
    Message::from_writer(-43, w)
}

pub fn build_wake_up_from_dead() -> Message {
    Message::empty(-16)
}

pub fn build_return_town_from_dead() -> Message {
    Message::empty(-15)
}

pub fn build_request_change_zone(zone_id: i8, index_ui: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(zone_id).write_i8(index_ui);
    Message::from_writer(21, w)
}

/// Yêu cầu server trả danh sách khu vực & số người từng khu (`Service.openUIZone`, cmd `29`).
pub fn build_open_ui_zone() -> Message {
    Message::empty(29)
}

/// Thông tin 1 khu vực từ gói `29` (`GameScr.openUIZone`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneInfo {
    pub zone_id: i8,
    pub pts: i8,
    pub num_players: u8,
    pub max_players: u8,
}

/// Giải mã gói `29`: danh sách khu vực & số người từng khu (`GameScr.openUIZone`).
pub fn parse_open_ui_zone(msg: &Message) -> Result<Vec<ZoneInfo>, ProtocolError> {
    let mut r = msg.reader();
    let count = usize::from(r.read_u8()?);
    let mut zones = Vec::with_capacity(count);
    for _ in 0..count {
        let zone_id = r.read_i8()?;
        let pts = r.read_i8()?;
        let num_players = r.read_u8()?;
        let max_players = r.read_u8()?;
        let has_rank = r.read_i8()?;
        if has_rank == 1 {
            let _rank_name_1 = r.read_utf()?;
            let _rank_1 = r.read_i32()?;
            let _rank_name_2 = r.read_utf()?;
            let _rank_2 = r.read_i32()?;
        }
        zones.push(ZoneInfo {
            zone_id,
            pts,
            num_players,
            max_players,
        });
    }
    Ok(zones)
}

pub fn build_open_menu(npc_id: i16) -> Message {
    let mut w = MsgWriter::new();
    w.write_i16(npc_id);
    Message::from_writer(33, w)
}

pub fn build_confirm_menu(npc_id: i16, select: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i16(npc_id).write_i8(select);
    Message::from_writer(32, w)
}

pub fn build_buy_item(buy_type: i8, id: i16, quantity: i16) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(buy_type).write_i16(id);
    if quantity > 1 {
        w.write_i16(quantity);
    }
    Message::from_writer(6, w)
}

pub fn build_pick_item(item_map_id: i16) -> Message {
    let mut w = MsgWriter::new();
    w.write_i16(item_map_id);
    Message::from_writer(-20, w)
}

pub fn build_giaodich(action: i8, player_id: i32, index: i8, num: i32) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(action);
    if action == 0 || action == 1 {
        w.write_i32(player_id);
    } else if action == 2 {
        w.write_i8(index).write_i32(num);
    } else if action == 4 {
        w.write_i8(index);
    }
    Message::from_writer(-86, w)
}

pub fn build_client_input(values: &[&str]) -> Message {
    let mut w = MsgWriter::new();
    w.write_u8(values.len() as u8);
    for v in values {
        w.write_utf(v);
    }
    Message::from_writer(-125, w)
}

pub fn build_char_move(x: i16, y: i16, is_flying: bool) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(if is_flying { 1 } else { 0 })
        .write_i16(x)
        .write_i16(y);
    Message::from_writer(-7, w)
}

/// Gửi yêu cầu qua cổng waypoint (`Service.requestChangeMap`, `-23`).
pub fn build_request_change_map() -> Message {
    Message::empty(-23)
}

/// Gửi yêu cầu vào bản đồ offline (`Service.getMapOffline`, `-33`).
pub fn build_get_map_offline() -> Message {
    Message::empty(-33)
}

// =========================================================================
// PARSERS: Server -> Client (khớp `Controller.cs`)
// =========================================================================

pub fn parse_key_packet(msg: &Message) -> Result<KeyExchange, ProtocolError> {
    let mut r = msg.reader();
    let len = r.read_i8()?;
    if len <= 0 {
        return Err(ProtocolError::InvalidPacket(format!(
            "độ dài khóa -27 không hợp lệ: {len}"
        )));
    }
    let raw_key = r.read_bytes(len as usize)?;
    let ip2 = r.read_utf().ok();
    let port2 = r.read_i32().ok();
    let is_connect2 = r.read_u8().map(|b| b != 0).unwrap_or(false);
    Ok(KeyExchange {
        raw_key,
        ip2,
        port2,
        is_connect2,
    })
}

fn read_item_slot_array(
    r: &mut crate::MsgReader<'_>,
    count: usize,
) -> Result<Vec<Option<BagItem>>, ProtocolError> {
    let mut items = Vec::with_capacity(count);
    for slot in 0..count {
        let template_id = r.read_i16()?;
        if template_id == -1 {
            items.push(None);
            continue;
        }
        let quantity = r.read_i32()?;
        let info = r.read_utf()?;
        let content = r.read_utf()?;
        let opt_count = r.read_u8()? as usize;
        let mut options = Vec::with_capacity(opt_count);
        for _ in 0..opt_count {
            let opt_id = r.read_i16()?;
            let param = r.read_i64()?;
            if opt_id != -1 {
                options.push(ItemOption { id: opt_id, param });
            }
        }
        items.push(Some(BagItem {
            index_ui: slot,
            template_id,
            quantity,
            info,
            content,
            options,
        }));
    }
    Ok(items)
}

/// Giải mã gói `-30` (sub = `0`): thông tin nhân vật & hành trang/rương ban đầu khi đăng nhập (`Controller.cs:5520-5655`).
pub fn parse_sub_command_char_info(msg: &Message) -> Result<Option<CharLoginInfo>, ProtocolError> {
    let mut r = msg.reader();
    let sub = r.read_i8()?;
    if sub != 0 {
        return Ok(None);
    }

    let char_id = r.read_i32()?;
    let _task_id = r.read_i8()?;
    let gender = r.read_i8()?;
    let _head = r.read_i16()?;
    let name = r.read_utf()?;
    let _pk = r.read_i8()?;
    let _type_pk = r.read_i8()?;
    let power = r.read_i64()?;
    let _eff5_hp = r.read_i16()?;
    let _eff5_mp = r.read_i16()?;
    let _nclass = r.read_i8()?;

    let skill_count = r.read_u8()? as usize;
    let mut skill_ids = Vec::with_capacity(skill_count);
    for _ in 0..skill_count {
        skill_ids.push(r.read_i16()?);
    }

    let xu = r.read_i64()?;
    let luong_khoa = r.read_i32()?;
    let luong = r.read_i32()?;

    let body_len = r.read_u8()? as usize;
    let _body = read_item_slot_array(&mut r, body_len)?;

    let bag_len = r.read_u8()? as usize;
    let bag = read_item_slot_array(&mut r, bag_len)?;

    let box_items = if r.remaining() > 0 {
        let box_len = r.read_u8()? as usize;
        read_item_slot_array(&mut r, box_len).unwrap_or_default()
    } else {
        Vec::new()
    };

    Ok(Some(CharLoginInfo {
        char_id,
        gender,
        name,
        power,
        xu,
        luong_khoa,
        luong,
        skill_ids,
        bag,
        box_items,
    }))
}

/// Cập nhật HP bản thân `-30/5` (`Controller.cs:5742`, `Message.readLong`).
pub fn parse_sub_command_hp(msg: &Message) -> Result<Option<i32>, ProtocolError> {
    let mut r = msg.reader();
    if r.read_i8()? != 5 {
        return Ok(None);
    }
    // Message.readLong uses the server's isReadInt mode (same as map/char HP).
    let hp = if crate::DEFAULT_IS_READ_INT {
        r.read_i32()?
    } else {
        r.read_i64()?.clamp(i32::MIN as i64, i32::MAX as i64) as i32
    };
    Ok(Some(hp))
}

#[cfg(test)]
mod hp_update_tests {
    use super::*;

    #[test]
    fn hp_update_reads_server_int_mode_zero_positive_and_rejects_truncation() {
        for hp in [0, 100, i32::MAX] {
            let mut w = MsgWriter::new();
            w.write_i8(5).write_i32(hp);
            let msg = Message::from_writer(-30, w);
            assert_eq!(parse_sub_command_hp(&msg).unwrap(), Some(hp));
            for length in 0..msg.data.len() {
                assert!(
                    parse_sub_command_hp(&Message::new(-30, msg.data[..length].to_vec())).is_err()
                );
            }
        }
        assert_eq!(
            parse_sub_command_hp(&Message::new(-30, vec![6])).unwrap(),
            None
        );
    }
}

/// Giải mã gói `-36`: cập nhật hành trang (`Controller.cs:2462-2528`).
pub fn parse_bag_update(msg: &Message) -> Result<BagUpdate, ProtocolError> {
    let mut r = msg.reader();
    let action = r.read_i8()?;
    match action {
        0 => {
            let count = r.read_u8()? as usize;
            let items = read_item_slot_array(&mut r, count)?;
            Ok(BagUpdate::Full(items))
        }
        2 => {
            let slot = r.read_u8()? as usize;
            let quantity = r.read_i32()?;
            Ok(BagUpdate::UpdateQuantity { slot, quantity })
        }
        other => Ok(BagUpdate::Ignored(other)),
    }
}

/// Giải mã gói `-18`: rơi vật phẩm khỏi hành trang (`Controller.cs:2936-2944`).
pub fn parse_item_dropped_slot(msg: &Message) -> Result<usize, ProtocolError> {
    let mut r = msg.reader();
    Ok(r.read_u8()? as usize)
}

/// Giải mã gói `-42`: chỉ số HP/KI/Sức đánh (`Controller.cs:2378-2398`).
pub fn parse_char_stats(msg: &Message) -> Result<CharStats, ProtocolError> {
    let mut r = msg.reader();
    let hp_goc = r.read_i32()?;
    let mp_goc = r.read_i32()?;
    let dam_goc = r.read_i32()?;
    let hp_full = r.read_i32()?;
    let mp_full = r.read_i32()?;
    let hp = r.read_i32()?;
    let mp = r.read_i32()?;
    let speed = r.read_i8()?;
    let _hp_1000 = r.read_i8()?;
    let _mp_1000 = r.read_i8()?;
    let _dam_1000 = r.read_i8()?;
    let dam_full = r.read_i32()?;
    let def_full = r.read_i32()?;
    let critical_full = r.read_i8()?;
    let tiem_nang = r.read_i64()?;
    Ok(CharStats {
        hp_goc,
        mp_goc,
        dam_goc,
        hp_full,
        mp_full,
        hp,
        mp,
        speed,
        dam_full,
        def_full,
        critical_full,
        tiem_nang,
    })
}

/// Giải mã gói `-17`: nhân vật chết (`Controller.cs:3956-3969`).
pub fn parse_char_died(msg: &Message) -> Result<CharDiedInfo, ProtocolError> {
    let mut r = msg.reader();
    let pk = r.read_i8()?;
    let x = r.read_i16()?;
    let y = r.read_i16()?;
    let power = r.read_i64().ok();
    Ok(CharDiedInfo { pk, x, y, power })
}

/// Giải mã gói `-24`: thông tin bản đồ, khu, tọa độ và danh sách NPC (`Controller.cs:2764-2791`, `4823-4953`).
pub fn parse_map_info(msg: &Message) -> Result<MapInfo, ProtocolError> {
    let mut r = msg.reader();
    let map_id = r.read_u8()?;
    let planet_id = r.read_i8()?;
    let tile_id = r.read_i8()?;
    let bg_id = r.read_i8()?;
    let type_map = r.read_i8()?;
    let map_name = r.read_utf()?;
    let zone_id = r.read_i8()?;

    let mut x = None;
    let mut y = None;
    let mut waypoints = Vec::new();
    let mut mobs = Vec::new();
    let mut npcs = Vec::new();
    let mut items = Vec::new();

    if let (Ok(cx), Ok(cy)) = (r.read_i16(), r.read_i16()) {
        x = Some(cx);
        y = Some(cy);

        // Đọc danh sách waypoints (`Controller.cs:4868-4881`)
        if let Ok(wp_count) = r.read_u8() {
            let mut ok = true;
            for _ in 0..wp_count {
                if let (
                    Ok(min_x),
                    Ok(min_y),
                    Ok(max_x),
                    Ok(max_y),
                    Ok(is_enter),
                    Ok(is_offline),
                    Ok(name),
                ) = (
                    r.read_i16(),
                    r.read_i16(),
                    r.read_i16(),
                    r.read_i16(),
                    r.read_bool(),
                    r.read_bool(),
                    r.read_utf(),
                ) {
                    waypoints.push(MapWaypointEntry {
                        min_x,
                        min_y,
                        max_x,
                        max_y,
                        is_enter,
                        is_offline,
                        name,
                    });
                } else {
                    ok = false;
                    break;
                }
            }
            // Đọc danh sách mobs (`Controller.cs:4883-4890` với `DEFAULT_IS_READ_INT`)
            if ok {
                if let Ok(mob_count) = r.read_u8() {
                    for mob_id in 0..mob_count {
                        let flags_ok = r.read_bool().is_ok()
                            && r.read_bool().is_ok()
                            && r.read_bool().is_ok()
                            && r.read_bool().is_ok()
                            && r.read_bool().is_ok();
                        if !flags_ok {
                            ok = false;
                            break;
                        }
                        if let (
                            Ok(template_id),
                            Ok(sys),
                            Ok(hp),
                            Ok(level),
                            Ok(max_hp),
                            Ok(mx),
                            Ok(my),
                            Ok(status),
                            Ok(level_boss),
                            Ok(is_boss),
                        ) = (
                            r.read_u8(),
                            r.read_i8(),
                            r.read_long_compat(DEFAULT_IS_READ_INT),
                            r.read_i8(),
                            r.read_long_compat(DEFAULT_IS_READ_INT),
                            r.read_i16(),
                            r.read_i16(),
                            r.read_i8(),
                            r.read_i8(),
                            r.read_bool(),
                        ) {
                            mobs.push(MapMobEntry {
                                mob_id,
                                template_id,
                                sys,
                                hp,
                                max_hp,
                                level,
                                x: mx,
                                y: my,
                                x_first: mx,
                                y_first: my,
                                status,
                                level_boss,
                                is_boss,
                            });
                        } else {
                            ok = false;
                            break;
                        }
                    }
                } else {
                    ok = false;
                }
            }
            // Byte trống trước NPC (`Controller.cs:4927`)
            if ok {
                let _ = r.read_u8();
                if let Ok(npc_count) = r.read_u8() {
                    for idx in 0..(npc_count as usize) {
                        if let (Ok(status), Ok(nx), Ok(ny), Ok(tid), Ok(avatar)) = (
                            r.read_i8(),
                            r.read_i16(),
                            r.read_i16(),
                            r.read_i8(),
                            r.read_i16(),
                        ) {
                            npcs.push(NpcEntry {
                                index: idx,
                                status,
                                x: nx,
                                y: ny,
                                template_id: tid,
                                avatar,
                            });
                        } else {
                            ok = false;
                            break;
                        }
                    }
                } else {
                    ok = false;
                }
            }
            // Đọc vật phẩm rơi trên map sau danh sách NPC (`Controller.cs:4967-4997`)
            if ok {
                if let Ok(item_count) = r.read_u8() {
                    for _ in 0..item_count {
                        if let (Ok(item_map_id), Ok(template_id), Ok(ix), Ok(iy), Ok(player_id)) = (
                            r.read_i16(),
                            r.read_i16(),
                            r.read_i16(),
                            r.read_i16(),
                            r.read_i32(),
                        ) {
                            if player_id == -2 && r.read_i16().is_err() {
                                break;
                            }
                            items.push(crate::MapItemEntry {
                                item_map_id,
                                template_id,
                                x: ix,
                                y: iy,
                                player_id,
                            });
                        } else {
                            break;
                        }
                    }
                }
            }
        }
    }

    Ok(MapInfo {
        map_id,
        planet_id,
        tile_id,
        bg_id,
        type_map,
        map_name,
        zone_id,
        x,
        y,
        waypoints,
        mobs,
        npcs,
        items,
    })
}

pub fn parse_utf_message(msg: &Message) -> Result<String, ProtocolError> {
    msg.reader().read_utf()
}

/// Giải mã gói `65`: thời gian hiệu lực item/buff dạng text từ server (`Controller.cs:3711-3730`).
pub fn parse_item_text_time(msg: &Message) -> Result<ItemTextTimePacket, ProtocolError> {
    let mut r = msg.reader();
    let id = r.read_i8()?;
    let text = r.read_utf()?;
    let seconds = r.read_i16()?;
    Ok(ItemTextTimePacket { id, text, seconds })
}

pub fn parse_client_input(msg: &Message) -> Result<ClientInputPacket, ProtocolError> {
    let mut r = msg.reader();
    let title = r.read_utf()?;
    let count = r.read_u8()? as usize;
    let mut field_names = Vec::with_capacity(count);
    for _ in 0..count {
        field_names.push(r.read_utf()?);
        let _input_type = r.read_i8()?;
    }
    Ok(ClientInputPacket { title, field_names })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeEvent {
    Invite { player_id: i32 },
    Opened { player_id: i32 },
    ItemRemoved { slot: i8 },
    PartnerLocked,
    Closed,
    Other(i8),
}

/// Giải mã gói giao dịch từ server (`cmd = -86`, đối chiếu `Controller.cs`).
pub fn parse_trade_event(msg: &Message) -> Result<TradeEvent, ProtocolError> {
    let mut r = msg.reader();
    let action = r.read_i8()?;
    match action {
        0 => Ok(TradeEvent::Invite {
            player_id: r.read_i32()?,
        }),
        1 => Ok(TradeEvent::Opened {
            player_id: r.read_i32()?,
        }),
        2 => Ok(TradeEvent::ItemRemoved { slot: r.read_i8()? }),
        6 => Ok(TradeEvent::PartnerLocked),
        7 => Ok(TradeEvent::Closed),
        other => Ok(TradeEvent::Other(other)),
    }
}

/// Sự kiện hiệu ứng Rồng Thần (`cmd = -83`, đối chiếu `Controller.cs:838-891`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragonEffectEvent {
    Summoned {
        map_id: i16,
        zone_id: u8,
        char_id: i32,
        is_namek: bool,
    },
    Hidden,
    Other(i8),
}

pub fn parse_dragon_effect(msg: &Message) -> Result<DragonEffectEvent, ProtocolError> {
    let mut r = msg.reader();
    let action = r.read_i8()?;
    match action {
        0 => {
            let map_id = r.read_i16()?;
            let _bg_id = r.read_i16()?;
            let zone_id = r.read_u8()?;
            let char_id = r.read_i32()?;
            let _ = r.read_utf();
            let _x = r.read_i16().unwrap_or(0);
            let _y = r.read_i16().unwrap_or(0);
            let is_namek = r.read_i8().unwrap_or(0) == 1;
            Ok(DragonEffectEvent::Summoned {
                map_id,
                zone_id,
                char_id,
                is_namek,
            })
        }
        1 => Ok(DragonEffectEvent::Hidden),
        other => Ok(DragonEffectEvent::Other(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ITEM_ID_PHIEU_GIAM_GIA, ITEM_ID_RUONG_HONG_NGOC};

    #[test]
    fn parse_trade_events_match_controller() {
        let mut w0 = MsgWriter::new();
        w0.write_i8(0).write_i32(12345);
        assert_eq!(
            parse_trade_event(&Message::from_writer(-86, w0)).unwrap(),
            TradeEvent::Invite { player_id: 12345 }
        );

        let mut w1 = MsgWriter::new();
        w1.write_i8(1).write_i32(67890);
        assert_eq!(
            parse_trade_event(&Message::from_writer(-86, w1)).unwrap(),
            TradeEvent::Opened { player_id: 67890 }
        );

        let mut w2 = MsgWriter::new();
        w2.write_i8(2).write_i8(4);
        assert_eq!(
            parse_trade_event(&Message::from_writer(-86, w2)).unwrap(),
            TradeEvent::ItemRemoved { slot: 4 }
        );

        let mut w6 = MsgWriter::new();
        w6.write_i8(6).write_i32(0).write_i8(0);
        assert_eq!(
            parse_trade_event(&Message::from_writer(-86, w6)).unwrap(),
            TradeEvent::PartnerLocked
        );

        let mut w7 = MsgWriter::new();
        w7.write_i8(7);
        assert_eq!(
            parse_trade_event(&Message::from_writer(-86, w7)).unwrap(),
            TradeEvent::Closed
        );
    }

    #[test]
    fn parse_bag_update_full_and_quantity_for_1581_and_459() {
        let mut w = MsgWriter::new();
        w.write_i8(0); // cAction = 0 (Full bag)
        w.write_u8(4); // 4 slots

        // Slot 0: Rương Hồng Ngọc (1581) x 250
        w.write_i16(ITEM_ID_RUONG_HONG_NGOC)
            .write_i32(250)
            .write_utf("")
            .write_utf("")
            .write_u8(0);
        // Slot 1: Trống
        w.write_i16(-1);
        // Slot 2: Phiếu Giảm Giá (459) x 17
        w.write_i16(ITEM_ID_PHIEU_GIAM_GIA)
            .write_i32(17)
            .write_utf("Giảm giá")
            .write_utf("")
            .write_u8(1)
            .write_i16(30)
            .write_i64(5_000_000_000);
        // Slot 3: Rương Hồng Ngọc (1581) x 99 (ô gộp thứ 2)
        w.write_i16(ITEM_ID_RUONG_HONG_NGOC)
            .write_i32(99)
            .write_utf("")
            .write_utf("")
            .write_u8(0);

        let msg = Message::from_writer(-36, w);
        match parse_bag_update(&msg).unwrap() {
            BagUpdate::Full(slots) => {
                assert_eq!(slots.len(), 4);
                assert_eq!(slots[0].as_ref().unwrap().template_id, 1581);
                assert_eq!(slots[0].as_ref().unwrap().quantity, 250);
                assert!(slots[1].is_none());
                assert_eq!(slots[2].as_ref().unwrap().template_id, 459);
                assert_eq!(slots[2].as_ref().unwrap().quantity, 17);
                assert_eq!(
                    slots[2].as_ref().unwrap().options,
                    [ItemOption {
                        id: 30,
                        param: 5_000_000_000
                    }]
                );
                assert_eq!(slots[3].as_ref().unwrap().template_id, 1581);
                assert_eq!(slots[3].as_ref().unwrap().quantity, 99);
            }
            other => panic!("expected Full bag, got {other:?}"),
        }

        // cAction = 2: cập nhật số lượng ô 2 xuống 16
        let mut w2 = MsgWriter::new();
        w2.write_i8(2).write_u8(2).write_i32(16);
        let msg2 = Message::from_writer(-36, w2);
        assert_eq!(
            parse_bag_update(&msg2).unwrap(),
            BagUpdate::UpdateQuantity {
                slot: 2,
                quantity: 16
            }
        );
    }

    #[test]
    fn parse_char_died_and_stats() {
        let mut w = MsgWriter::new();
        w.write_i8(0)
            .write_i16(350)
            .write_i16(240)
            .write_i64(123456789);
        let died = parse_char_died(&Message::from_writer(-17, w)).unwrap();
        assert_eq!(died.x, 350);
        assert_eq!(died.y, 240);
        assert_eq!(died.power, Some(123456789));

        let mut ws = MsgWriter::new();
        ws.write_i32(1000)
            .write_i32(500)
            .write_i32(200)
            .write_i32(50000)
            .write_i32(30000)
            .write_i32(42000)
            .write_i32(28000)
            .write_i8(7)
            .write_i8(20)
            .write_i8(20)
            .write_i8(1)
            .write_i32(9000)
            .write_i32(400)
            .write_i8(5)
            .write_i64(555_000);
        let stats = parse_char_stats(&Message::from_writer(-42, ws)).unwrap();
        assert_eq!(stats.hp, 42000);
        assert_eq!(stats.hp_full, 50000);
        assert_eq!(stats.mp, 28000);
        assert_eq!(stats.mp_full, 30000);
    }

    #[test]
    fn login_handshake_builders_match_csharp_client() {
        let client_type = build_set_client_type("2.4.8");
        assert_eq!(client_type.cmd, -29);
        let mut r = client_type.reader();
        assert_eq!(r.read_i8().unwrap(), 2); // messageNotLogin(2)
        assert_eq!(r.read_i8().unwrap(), 4); // PC_VERSION
        assert_eq!(r.read_i8().unwrap(), 2); // zoomLevel
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.read_i32().unwrap(), 1024);
        assert_eq!(r.read_i32().unwrap(), 600);
        assert!(r.read_bool().unwrap());
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.read_utf().unwrap(), "Pc platform xxx|2.4.8");

        assert_eq!(build_client_ok().cmd, -28);
        assert_eq!(build_finish_update().cmd, -38);
        assert_eq!(build_update_caption(1).cmd, -41);
        assert_eq!(build_finish_load_map().cmd, -39);
    }

    #[test]
    fn parse_open_ui_zone_handles_plain_and_ranked_entries() {
        assert_eq!(build_open_ui_zone().cmd, 29);
        assert!(build_open_ui_zone().data.is_empty());

        let mut w = MsgWriter::new();
        w.write_u8(2)
            // Zone 0: 2/15 players, no rank
            .write_i8(0)
            .write_i8(0)
            .write_u8(2)
            .write_u8(15)
            .write_i8(0)
            // Zone 1: 0/15 players, with rank info
            .write_i8(1)
            .write_i8(0)
            .write_u8(0)
            .write_u8(15)
            .write_i8(1)
            .write_utf("PlayerA")
            .write_i32(100)
            .write_utf("PlayerB")
            .write_i32(90);

        let zones = parse_open_ui_zone(&Message::from_writer(29, w)).unwrap();
        assert_eq!(
            zones,
            vec![
                ZoneInfo {
                    zone_id: 0,
                    pts: 0,
                    num_players: 2,
                    max_players: 15,
                },
                ZoneInfo {
                    zone_id: 1,
                    pts: 0,
                    num_players: 0,
                    max_players: 15,
                },
            ]
        );
    }

    #[test]
    fn parse_dragon_effect_handles_summoned_hidden_and_short_payload() {
        let mut w0 = MsgWriter::new();
        w0.write_i8(0)
            .write_i16(7)
            .write_i16(2)
            .write_u8(4)
            .write_i32(9988)
            .write_utf("Whis")
            .write_i16(300)
            .write_i16(336)
            .write_i8(0);
        assert_eq!(
            parse_dragon_effect(&Message::from_writer(-83, w0)).unwrap(),
            DragonEffectEvent::Summoned {
                map_id: 7,
                zone_id: 4,
                char_id: 9988,
                is_namek: false,
            }
        );

        let mut w1 = MsgWriter::new();
        w1.write_i8(1);
        assert_eq!(
            parse_dragon_effect(&Message::from_writer(-83, w1)).unwrap(),
            DragonEffectEvent::Hidden
        );

        let w_short = MsgWriter::new();
        assert!(parse_dragon_effect(&Message::from_writer(-83, w_short)).is_err());

        // Short payload after char_id should still parse cleanly
        let mut w_min = MsgWriter::new();
        w_min
            .write_i8(0)
            .write_i16(0)
            .write_i16(1)
            .write_u8(2)
            .write_i32(42);
        assert_eq!(
            parse_dragon_effect(&Message::from_writer(-83, w_min)).unwrap(),
            DragonEffectEvent::Summoned {
                map_id: 0,
                zone_id: 2,
                char_id: 42,
                is_namek: false,
            }
        );
    }

    #[test]
    fn parse_sub_command_char_info_decodes_i64_item_options_in_body_bag_and_box() {
        let mut w = MsgWriter::new();
        w.write_i8(0) // sub = 0
            .write_i32(12345)
            .write_i8(1) // task_id
            .write_i8(0) // gender
            .write_i16(64) // head
            .write_utf("zhwng")
            .write_i8(0) // pk
            .write_i8(0) // type_pk
            .write_i64(99_999_999_999) // power
            .write_i16(0) // eff5_hp
            .write_i16(0) // eff5_mp
            .write_i8(0) // nclass
            .write_u8(1) // skill count
            .write_i16(0)
            .write_i64(1_000_000) // xu
            .write_i32(10) // luong_khoa
            .write_i32(20) // luong
            // Body: 1 item with 2 i64 options
            .write_u8(1)
            .write_i16(100)
            .write_i32(1)
            .write_utf("Áo thần linh")
            .write_utf("Mô tả áo")
            .write_u8(2)
            .write_i16(47)
            .write_i64(3_500_000_000)
            .write_i16(21)
            .write_i64(15)
            // Bag: 2 slots (1 empty, 1 with 2 i64 options + Vietnamese UTF-8)
            .write_u8(2)
            .write_i16(-1)
            .write_i16(1581)
            .write_i32(120)
            .write_utf("Rương Hồng Ngọc")
            .write_utf("Mở ngẫu nhiên")
            .write_i8(2)
            .write_i16(30)
            .write_i64(1)
            .write_i16(50)
            .write_i64(9_000_000_000)
            // Box: 1 item with 1 i64 option
            .write_u8(1)
            .write_i16(457)
            .write_i32(500)
            .write_utf("Thỏi vàng")
            .write_utf("Kho báu")
            .write_i8(1)
            .write_i16(30)
            .write_i64(7_000_000_000);

        let info = parse_sub_command_char_info(&Message::from_writer(-30, w))
            .unwrap()
            .expect("sub=0 returns CharLoginInfo");
        assert_eq!(info.name, "zhwng");
        assert_eq!(info.bag.len(), 2);
        assert!(info.bag[0].is_none());
        let bag_item = info.bag[1].as_ref().unwrap();
        assert_eq!(bag_item.template_id, 1581);
        assert_eq!(bag_item.info, "Rương Hồng Ngọc");
        assert_eq!(
            bag_item.options,
            vec![
                ItemOption { id: 30, param: 1 },
                ItemOption {
                    id: 50,
                    param: 9_000_000_000
                }
            ]
        );
        assert_eq!(info.box_items.len(), 1);
        let box_item = info.box_items[0].as_ref().unwrap();
        assert_eq!(box_item.info, "Thỏi vàng");
        assert_eq!(
            box_item.options,
            vec![ItemOption {
                id: 30,
                param: 7_000_000_000
            }]
        );
    }

    #[test]
    fn parse_char_info_succeeds_with_invalid_utf8_in_bag_item_info() {
        let mut raw_info = Vec::new();
        raw_info.extend_from_slice(b"Vat pham ");
        raw_info.push(0xE1); // invalid single byte sequence

        let mut w = MsgWriter::new();
        w.write_i8(0)
            .write_i32(777)
            .write_i8(1)
            .write_i8(0)
            .write_i16(64)
            .write_utf("tester")
            .write_i8(0)
            .write_i8(0)
            .write_i64(1_000)
            .write_i16(0)
            .write_i16(0)
            .write_i8(0)
            .write_u8(0) // skills
            .write_i64(500)
            .write_i32(10)
            .write_i32(20)
            .write_u8(0) // body
            .write_u8(1) // bag len = 1
            .write_i16(1581)
            .write_i32(5)
            .write_i16(raw_info.len() as i16)
            .write_bytes(&raw_info)
            .write_utf("mo ta")
            .write_i8(0)
            .write_u8(0); // box len = 0

        let info = parse_sub_command_char_info(&Message::from_writer(-30, w))
            .unwrap()
            .expect("sub=0 returns CharLoginInfo");
        assert_eq!(info.char_id, 777);
        assert_eq!(info.name, "tester");
        assert_eq!(info.bag.len(), 1);
        let bag_item = info.bag[0].as_ref().unwrap();
        assert_eq!(bag_item.template_id, 1581);
        assert_eq!(bag_item.quantity, 5);
        assert_eq!(bag_item.info, "Vat pham \u{FFFD}");
    }

    #[test]
    fn parse_char_info_handles_255_item_options_in_bag_and_box() {
        let mut w = MsgWriter::new();
        w.write_i8(0)
            .write_i32(1597)
            .write_i8(1)
            .write_i8(1)
            .write_i16(64)
            .write_utf("fluz")
            .write_i8(0)
            .write_i8(0)
            .write_i64(1_000_000)
            .write_i16(0)
            .write_i16(0)
            .write_i8(0)
            .write_u8(0) // skills
            .write_i64(500)
            .write_i32(10)
            .write_i32(20)
            .write_u8(0) // body
            .write_u8(2) // bag len = 2
            .write_i16(2070)
            .write_i32(1)
            .write_utf("")
            .write_utf("")
            .write_u8(255);
        for _ in 0..255 {
            w.write_i16(339).write_i64(40);
        }
        w.write_i16(1581)
            .write_i32(77)
            .write_utf("Rương HN")
            .write_utf("")
            .write_u8(0)
            .write_u8(1) // box len = 1
            .write_i16(457)
            .write_i32(9)
            .write_utf("Thỏi vàng")
            .write_utf("")
            .write_u8(255);
        for _ in 0..255 {
            w.write_i16(339).write_i64(40);
        }

        let info = parse_sub_command_char_info(&Message::from_writer(-30, w))
            .unwrap()
            .expect("sub=0 returns CharLoginInfo");
        assert_eq!(info.char_id, 1597);
        assert_eq!(info.bag.len(), 2);
        assert_eq!(info.bag[0].as_ref().unwrap().template_id, 2070);
        assert_eq!(info.bag[0].as_ref().unwrap().options.len(), 255);
        let next_bag = info.bag[1].as_ref().unwrap();
        assert_eq!(next_bag.template_id, 1581);
        assert_eq!(next_bag.quantity, 77);
        assert_eq!(info.box_items.len(), 1);
        let box_item = info.box_items[0].as_ref().unwrap();
        assert_eq!(box_item.template_id, 457);
        assert_eq!(box_item.quantity, 9);
        assert_eq!(box_item.options.len(), 255);
    }
}
